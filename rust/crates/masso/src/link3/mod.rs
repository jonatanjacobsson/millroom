//! The controller through MASSO Link 3, chosen with MILLROOM_CONTROLLER=link3. See research/masso/v6-support.md.
//!
//! MASSO Link holds the connection and the access code; this asks its local API. The API has no command that moves the
//! machine, and only the questions below are used: status, tool table, screen, events, and files to the USB drive.
mod alerts;
mod http;
mod screen;
mod table;
mod watch;

use crate::packet::upload_remote_name;
use crate::text;
use base::*;
use http::{next_event, segment, Api, Failure};
use millroom_py::{os_error, value, Res};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Constants and small readers of the answers.
mod base {
    use super::*;

    pub const QUESTION: Duration = Duration::from_secs(5);
    /// A new picture takes about a second, and up to 5 s more while the machine cuts.
    pub const PICTURE: Duration = Duration::from_secs(20);
    /// A keep-alive comes every 15 s.
    pub const SILENCE: Duration = Duration::from_secs(40);
    /// The caller of an upload waits 300 s.
    pub const LONGEST_SEND: Duration = Duration::from_secs(270);
    pub const SEND_MAX: usize = 40_000_000;
    pub const KEPT_EVENTS: usize = 20;

    pub fn word<'a>(v: &'a Value, key: &str) -> &'a str {
        v[key].as_str().unwrap_or("")
    }

    pub fn serial(v: &Value) -> Option<String> {
        let model = v["model"].as_str().unwrap_or("G3");
        v["serial"].as_u64().map(|n| format!("{model}-{n}"))
    }

    pub fn working(status: &Value) -> bool {
        matches!(word(status, "state"), "running" | "waiting")
    }

    /// The fields that the pages know from the UDP packet.
    pub fn known(v: &Value) -> Value {
        let state = word(v, "state");
        if matches!(state, "" | "unknown") {
            return Value::Null;
        }
        let progress = v["job"]["percent"].as_f64().map_or(0, |p| p.clamp(0.0, 100.0) as u8);
        let file = word(&v["job"], "file");
        let said = match state {
            "waiting" => "waiting for operator",
            "ready" => "idle",
            other => other,
        };
        let shown = if file.is_empty() { String::new() } else { format!("  file={file}") };
        json!({
            "progress": progress,
            "active": if working(v) { 2 } else { 0 },
            "undecoded_byte7": null,
            "job_count": v["partsCounter"].as_u64().unwrap_or(0),
            "prompt": u8::from(state != "waiting"),
            "clock_s": v["job"]["runTimeSec"].as_f64().map_or(0, |s| s.max(0.0) as u64 % 256),
            "file": file,
            "summary": format!("{said}  {progress}%{shown}"),
        })
    }

    /// Why MASSO Link has no contact with the machine. None when it has.
    pub fn trouble(v: &Value) -> Option<String> {
        Some(match word(v, "connection") {
            "connected" => return None,
            "connecting" => "MASSO Link is connecting to the machine".into(),
            "pin_required" => match v["pinWaitSec"].as_u64().filter(|s| *s > 0) {
                Some(s) => format!("The access code is wrong. The machine takes a new one in {s} s. {}", http::NEEDS_CODE),
                None => format!("The access code is wrong. {}", http::NEEDS_CODE),
            },
            "no_pin" => http::NEEDS_CODE.into(),
            "other_client" => match word(v, "holderIp") {
                "" => "Another MASSO Link is connected to the machine. Close it first".into(),
                ip => format!("Another MASSO Link, at {ip}, is connected to the machine. Close it first"),
            },
            "offline" => http::OFFLINE.into(),
            other => format!("MASSO Link has no contact with the machine · {other}"),
        })
    }

    /// What the machine says beside the fields of `known`.
    pub fn details(v: &Value) -> Value {
        json!({
            "id": v["id"], "name": v["name"], "connection": v["connection"], "state": v["state"], "busy": v["busy"],
            "alarm": v["alarm"], "waiting": v["waiting"], "tool_in_spindle": v["toolInSpindle"], "active_head": v["activeHead"],
            "run_time_s": v["job"]["runTimeSec"], "parts_counter": v["partsCounter"], "machine_type": v["machineType"],
            "wifi": v["wifi"], "clock": v["clock"], "last_seen": v["lastSeen"], "code_wait_s": v["pinWaitSec"], "held_by": v["holderIp"],
        })
    }

    pub fn transfer(v: &Value) -> Value {
        json!({"file": v["file"], "state": v["state"], "percent": v["percent"], "bytes": v["size"]})
    }

    /// The state in words, to see what changed.
    pub fn situation(v: &Value) -> String {
        if let Some(text) = trouble(v) {
            return text;
        }
        match word(v, "state") {
            "alarm" => format!("Alarm: {}", v["alarm"]["text"].as_str().unwrap_or("see the machine")),
            "waiting" if word(&v["waiting"], "reason") == "tool_change" => "Waits for a tool change".into(),
            "waiting" => "Waits for the operator".into(),
            "running" => format!("Runs {}", word(&v["job"], "file")),
            "ready" => "Ready".into(),
            _ => String::new(),
        }
    }

    /// The line for the log, or None for an event that says nothing new.
    pub fn story(name: &str, v: &Value) -> Option<String> {
        let file = word(v, "file");
        Some(match name {
            "machine.address" => format!("The machine has a new address: {}", word(v, "ip")),
            "transfer.done" => format!("Stored {file} on the USB drive"),
            "transfer.failed" => format!("Could not store {file}: {}", word(&v["error"], "message")),
            "transfer.cancelled" => format!("Cancelled {file}"),
            "tools.changed" => "The tool table of the machine was changed".into(),
            "tools.sent" if v["ok"] == true => "A tool table was sent to the machine".into(),
            "tools.sent" => format!("A tool table was not sent: {}", word(v, "message")),
            "sync.done" => "A folder sync is done".into(),
            "sync.failed" => "A folder sync failed".into(),
            _ => return None,
        })
    }

    /// Firmware packages are binary, and MASSO Link knows them by their content whatever the name is.
    pub fn is_text(raw: &[u8]) -> bool {
        raw.iter().all(|b| *b >= 32 || matches!(b, b'\t' | b'\n' | b'\r' | 0x0C | 0x1A))
    }

    /// The same software: the texts of the two links differ, so the version number decides.
    pub fn same_version(a: &str, b: &str) -> bool {
        let clean = |s: &str| s.trim_start_matches('@').to_string();
        clean(a) == clean(b) || millroom_py::firmware::version(a).is_some_and(|v| Some(v) == millroom_py::firmware::version(b))
    }
}

#[derive(Clone, Debug)]
pub struct Setup {
    /// Full path of MASSO Link's api.json.
    pub api: PathBuf,
    /// Name, id, serial or address. Needed only when MASSO Link has several machines.
    pub machine: Option<String>,
    /// A send that stands still this long is cancelled.
    pub patience: Duration,
    /// Looks for the machine this often by itself, whatever the server does. For a MASSO Link that runs for Millroom.
    pub auto: Option<Duration>,
}

impl Setup {
    pub fn new(api: impl Into<PathBuf>) -> Setup {
        Setup { api: api.into(), machine: None, patience: Duration::from_secs(60), auto: None }
    }
}

#[derive(Default)]
struct State {
    linked: bool,
    held: bool,
    id: String,
    version: Value,
    status: Option<Value>,
    error: Option<String>,
    answered: Option<Instant>,
    tried: Option<Instant>,
    transfer: Option<Value>,
    events: VecDeque<Value>,
    told: String,
    alerts: alerts::Alerts,
    /// Changes of the tool table that Millroom gave MASSO Link, and that may still wait there.
    leftover: bool,
    /// While it is open the events tell what happened, in the right order.
    stream: Option<TcpStream>,
    /// Counts the events about the status.
    heard: u64,
    /// What an answer said before any event did.
    unsure: Option<String>,
    /// Counts the sessions, so that the event thread of an old one ends.
    turn: u64,
}

impl State {
    fn note(&mut self, text: String) {
        if self.events.len() == KEPT_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(json!({"at": millroom_py::time::now().round(), "text": text}));
    }

    fn answer(&mut self, status: Value) {
        let now = situation(&status);
        if now != self.told && !now.is_empty() {
            if !self.told.is_empty() {
                self.note(now.clone());
            }
            self.told = now;
        }
        self.error = trouble(&status);
        self.alerts.see(&status, millroom_py::time::now());
        self.status = Some(status);
        self.answered = Some(Instant::now());
    }

    /// An answer to a question can be older than an event that came meanwhile, or ahead of one that is on its way. Taken
    /// at once it would tell of a stop or an alarm twice. So it is told only when the next answer says the same and no
    /// event did.
    fn asked(&mut self, status: Value, heard: u64) {
        if self.heard != heard {
            return;
        }
        let now = situation(&status);
        if self.stream.is_some() && now != self.told && self.unsure.as_ref() != Some(&now) {
            self.unsure = Some(now);
            self.error = trouble(&status);
            self.status = Some(status);
            self.answered = Some(Instant::now());
            return;
        }
        self.unsure = None;
        self.answer(status);
    }

    fn close(&mut self) {
        self.linked = false;
        self.unsure = None;
        self.status = None;
        self.turn += 1;
        if let Some(stream) = self.stream.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

pub struct Session {
    api: Api,
    setup: Setup,
    /// The address that pages send when nobody typed another.
    documented: String,
    share: Duration,
    quiet_limit: Duration,
    auto: Option<Duration>,
    outgoing: PathBuf,
    kept: PathBuf,
    watch: Mutex<watch::Watch>,
    /// One picture, and one question about the signal, at a time.
    shooting: Mutex<()>,
    checking: Mutex<()>,
    state: Mutex<State>,
    /// One status question at a time.
    asking: Mutex<()>,
    /// One file or tool table at a time.
    sending: Mutex<()>,
    plans: Mutex<Vec<table::Plan>>,
}

/// A program on disk for MASSO Link, which takes a path. Removed when the send has ended.
struct Outgoing(PathBuf);

impl Drop for Outgoing {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Session {
    pub fn new(setup: Setup, config: &crate::Config) -> Arc<Session> {
        Arc::new(Session {
            api: Api { file: setup.api.clone() },
            auto: setup.auto.or(config.auto.then_some(config.auto_retry)),
            setup,
            documented: config.host.clone(),
            share: config.share,
            quiet_limit: config.quiet_limit,
            outgoing: config.kept.join("outgoing"),
            kept: config.kept.clone(),
            watch: Mutex::default(),
            shooting: Mutex::default(),
            checking: Mutex::default(),
            state: Mutex::default(),
            asking: Mutex::default(),
            sending: Mutex::default(),
            plans: Mutex::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        crate::lock(&self.state)
    }

    pub fn job_count(&self) -> Option<Value> {
        self.state().status.as_ref().filter(|s| trouble(s).is_none()).map(|s| s["partsCounter"].clone())
    }

    pub fn snapshot(&self) -> Value {
        let s = self.state();
        let machine = s.status.as_ref();
        let connected = s.linked && s.error.is_none();
        let quiet = s.answered.filter(|_| connected).map(|at| millroom_py::round(at.elapsed().as_secs_f64(), 1));
        json!({
            "connected": connected,
            "host": machine.and_then(|m| m["ip"].as_str()).unwrap_or(&self.documented),
            "documented_host": self.documented,
            "firmware": machine.map(|m| m["firmware"].clone()),
            "serial": machine.and_then(serial),
            "status": machine.filter(|_| connected).map(known),
            "quiet_s": quiet,
            "error": s.error,
            "auto": self.auto.is_some() && !s.held,
            "capabilities": text::link3_capabilities(),
            "notes": text::link3_notes(),
            "source": "research/masso/v6-support.md",
            "backend": "link3",
            "link": s.version,
            "machine": machine.map(details),
            "transfer": s.transfer,
            "events": s.events,
            "screen": self.last(),
        })
    }

    fn list(&self) -> Result<Vec<Value>, Failure> {
        let got = self.api.call("GET", "/machines", None, QUESTION)?;
        Ok(got.as_array().cloned().unwrap_or_default())
    }

    /// The machines that are set up in MASSO Link.
    pub fn machines(&self) -> Res<Value> {
        let rows = self.list()?;
        let row = |m: &Value| json!({"id": m["id"], "name": m["name"], "host": m["ip"], "connection": m["connection"], "busy": m["busy"], "code_set": m["pinSet"]});
        Ok(json!({"machines": rows.iter().map(row).collect::<Vec<_>>()}))
    }

    /// Never another machine than the one asked for.
    fn pick(&self, host: Option<&str>) -> Res<String> {
        let rows = self.list()?;
        let typed = host.filter(|h| *h != self.documented);
        let wanted = typed.or(self.setup.machine.as_deref());
        let matches = |m: &&Value, want: &str| {
            let same = |key: &str| word(m, key).eq_ignore_ascii_case(want);
            let number = want.rsplit('-').next().and_then(|n| n.parse::<u64>().ok());
            same("id") || same("name") || word(m, "ip") == want || (number.is_some() && m["serial"].as_u64() == number)
        };
        let found: Vec<&Value> = match wanted {
            Some(want) => rows.iter().filter(|m| matches(m, want)).collect(),
            None => match rows.iter().filter(|m| word(m, "ip") == self.documented).collect::<Vec<_>>() {
                none if none.is_empty() => rows.iter().collect(),
                some => some,
            },
        };
        let names = || rows.iter().map(|m| format!("{} ({})", word(m, "name"), word(m, "ip"))).collect::<Vec<_>>().join(", ");
        match (&found[..], rows.is_empty()) {
            ([one], _) => Ok(segment(word(one, "id"))?.to_string()),
            (_, true) => value("MASSO Link does not know the machine yet. Type its address and access code under Connection"),
            ([], _) => value(format!("MASSO Link has no machine {}. It has: {}", wanted.unwrap_or(""), names())),
            _ => value(format!("MASSO Link has several machines: {}. Choose one with MILLROOM_LINK3_MACHINE", names())),
        }
    }

    pub fn connect(self: &Arc<Self>, host: Option<&str>) -> Res<Value> {
        let one = crate::lock(&self.asking);
        self.state().close();
        let found = (|| {
            let version = self.api.call("GET", "/version", None, QUESTION)?;
            let id = self.pick(host)?;
            let status = self.api.call("GET", &format!("/machines/{id}/status"), None, QUESTION)?;
            Ok((json!({"link": version["link"], "api": version["api"]}), id, status))
        })();
        let turn = {
            let mut s = self.state();
            let (version, id, status) = match found {
                Ok(found) => found,
                Err(e) => {
                    s.error = Some(millroom_py::PyError::text(&e));
                    return Err(e);
                }
            };
            (s.linked, s.version, s.id) = (true, version, id);
            s.answer(status);
            s.turn
        };
        drop(one);
        let own = self.clone();
        // Without the thread the status is still asked for; only the log is missing.
        let _ = std::thread::Builder::new().name("masso-events".into()).spawn(move || own.listen(turn));
        Ok(self.snapshot())
    }

    /// Follows the event stream while this session lasts.
    fn listen(&self, turn: u64) {
        while self.state().turn == turn {
            if let Ok((handle, mut events)) = self.api.events(SILENCE) {
                let id = {
                    let mut s = self.state();
                    if s.turn != turn {
                        return;
                    }
                    s.stream = Some(handle);
                    s.id.clone()
                };
                while let Some((name, data)) = next_event(&mut events) {
                    let mut s = self.state();
                    if s.turn != turn {
                        return;
                    }
                    let own = word(&data, "id") == id || word(&data, "machine") == id;
                    if !own {
                        continue;
                    }
                    if matches!(name.as_str(), "machine.status" | "machine.connected" | "machine.offline" | "machine.pin_required") {
                        s.heard += 1;
                        s.unsure = None;
                        s.answer(data);
                    } else if let Some(text) = story(&name, &data) {
                        s.note(text);
                    }
                }
                let mut s = self.state();
                if s.turn == turn {
                    s.stream = None;
                }
            }
            for _ in 0..25 {
                if self.state().turn != turn {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }

    /// Stops asking until the next connect. MASSO Link keeps its own connection.
    pub fn disconnect(&self) -> Value {
        {
            let mut s = self.state();
            s.held = true;
            s.close();
            s.error = None;
        }
        self.snapshot()
    }

    pub fn release(&self) {
        self.state().held = false;
    }

    /// The status for a page: connects first when that is allowed and due.
    pub fn watch(self: &Arc<Self>) -> Value {
        let due = {
            let mut s = self.state();
            let due = !s.linked && !s.held && self.auto.is_some_and(|every| s.tried.is_none_or(|at| at.elapsed() >= every));
            if due {
                s.tried = Some(Instant::now());
            }
            due
        };
        if due {
            // The reason is kept in the state.
            let _ = self.connect(None);
        }
        self.refresh()
    }

    pub fn refresh(&self) -> Value {
        self.ask_status(self.share);
        self.snapshot()
    }

    fn ask_status(&self, share: Duration) {
        let _one = crate::lock(&self.asking);
        let (id, turn, heard) = {
            let s = self.state();
            if !s.linked || s.answered.is_some_and(|at| at.elapsed() < share) {
                return;
            }
            (s.id.clone(), s.turn, s.heard)
        };
        let got = self.api.call("GET", &format!("/machines/{id}/status"), None, QUESTION);
        let mut s = self.state();
        if s.turn != turn {
            return;
        }
        match got {
            Ok(status) => s.asked(status, heard),
            Err(e) if e.passing() && s.answered.is_some_and(|at| at.elapsed() < self.quiet_limit) => {}
            Err(e) => {
                s.close();
                s.alerts.lose(&e.text(), millroom_py::time::now());
                s.error = Some(e.text());
            }
        }
    }

    /// The id of the machine, when MASSO Link has contact with it.
    fn require(&self) -> Res<String> {
        let s = self.state();
        match (&s.error, s.linked) {
            (Some(error), _) => value(error.clone()),
            (None, false) => value("Controller disconnected"),
            (None, true) => Ok(s.id.clone()),
        }
    }

    pub fn tools(&self) -> Res<Value> {
        let id = self.require()?;
        let table = self.api.call("GET", &format!("/machines/{id}/tools"), None, QUESTION)?;
        let row = |t: &Value| {
            json!({
                "index": t["tool"], "name": word(t, "name"), "type": t["type"],
                "diameter": table::shown(&t["diameter"]), "z_offset": table::shown(&t["zOffset"]),
                "flutes": t["flutes"], "max_rpm": t["maxRpm"], "life_percent": t["lifePercent"], "worn_out": t["wornOut"],
                "in_spindle": t["inSpindle"], "head": t["head"]["name"], "read_only": t["readOnly"], "not_sent": t["changed"], "notes": t["notes"],
            })
        };
        let tools: Vec<Value> = table["tools"].as_array().into_iter().flatten().map(row).collect();
        Ok(json!({
            "tools": tools,
            "table": {
                "read_at": table["readAt"], "live": table["live"], "all_fields": table["extended"], "units": table["units"],
                "changes_not_sent": table["changes"],
            },
            "session": self.snapshot(),
        }))
    }

    fn put_out(&self, name: &str, payload: &[u8]) -> Res<(Outgoing, String)> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        if payload.is_empty() {
            return value("Empty upload refused");
        }
        if payload.len() > SEND_MAX {
            return value("Upload larger than 40 MB");
        }
        if !is_text(payload) {
            return value("Only programs in plain text are sent to the machine");
        }
        let name = upload_remote_name(name)?;
        let folder = self.outgoing.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&folder).map_err(|e| os_error(&e, &folder))?;
        let out = Outgoing(folder);
        let path = out.0.join(&name);
        std::fs::write(&path, payload).map_err(|e| os_error(&e, &path))?;
        let full = std::fs::canonicalize(&path).map_err(|e| os_error(&e, &path))?;
        match full.to_str() {
            Some(full) => Ok((out, full.to_string())),
            None => value("The folder of Millroom has a name that MASSO Link cannot be given"),
        }
    }

    /// Which cutters a program uses, and which of them have no name in the machine's table. Nothing is sent.
    pub fn check(&self, name: &str, payload: &[u8]) -> Res<Value> {
        let id = self.require()?;
        let (_file, path) = self.put_out(name, payload)?;
        let got = self.api.call("POST", &format!("/machines/{id}/files/check"), Some(&json!({"path": path})), QUESTION)?;
        // MASSO Link counts the heads of F1, such as T101, as missing although its own table names them.
        let missing = |v: &Value| v["missing"] == true;
        let named: Vec<(Value, Value)> = if got["tools"].as_array().into_iter().flatten().any(missing) {
            let table = self.api.call("GET", &format!("/machines/{id}/tools"), None, QUESTION)?;
            table["tools"].as_array().into_iter().flatten().filter(|t| !word(t, "name").is_empty()).map(|t| (t["tool"].clone(), t["name"].clone())).collect()
        } else {
            Vec::new()
        };
        let name = |n: &Value| named.iter().find(|(number, _)| number == n).map(|(_, name)| name);
        let row = |t: &Value| match name(&t["number"]).filter(|_| missing(t)) {
            Some(name) => json!({"index": t["number"], "name": name, "missing": false}),
            None => json!({"index": t["number"], "name": t["name"], "missing": t["missing"]}),
        };
        Ok(json!({
            "file": got["file"],
            "table_read": got["toolTableRead"],
            "tools": got["tools"].as_array().into_iter().flatten().map(row).collect::<Vec<_>>(),
            // null: MASSO Link has not read the table yet, so it is not known.
            "missing": got["missing"].as_array().map(|m| m.iter().filter(|n| name(n).is_none()).collect::<Vec<_>>()),
        }))
    }

    /// Stores a file on the USB drive in the controller. Does not load or run it.
    pub fn upload(&self, name: &str, payload: &[u8], expected: Option<(&str, &str)>) -> Res<Value> {
        let Ok(_one) = self.sending.try_lock() else {
            return value("Another file or a tool table is being sent. Try again when it is done");
        };
        self.ask_status(Duration::ZERO);
        let id = self.require()?;
        {
            let s = self.state();
            let status = s.status.as_ref().unwrap_or(&Value::Null);
            // Sending during a job is allowed, as over UDP, but not over the program that runs.
            if working(status) && word(&status["job"], "file").eq_ignore_ascii_case(&upload_remote_name(name)?) {
                return value("The machine is running this program. Nothing was sent. Use another name");
            }
            if let Some((want, firmware)) = expected {
                let same = serial(status).as_deref() == Some(want) && same_version(word(status, "firmware"), firmware);
                if !same {
                    return value("Connected controller or firmware differs from review");
                }
            }
        }
        let (_file, path) = self.put_out(name, payload)?;
        let asked = json!({"path": path, "ifBusy": "fail"});
        let queued = self.api.call("POST", &format!("/machines/{id}/files"), Some(&asked), QUESTION)?;
        let ended = self.follow(queued);
        self.state().transfer = None;
        let ended = ended?;
        match word(&ended, "state") {
            "done" => Ok(json!({"name": word(&ended, "file"), "bytes": payload.len(), "chunks": null})),
            "cancelled" => value("The send was cancelled. The file is not on the machine"),
            _ => value(match word(&ended["error"], "error") {
                "no_usb_drive" => "No USB flash drive connected to the controller".into(),
                "usb_write_error" => "Unable to write file to USB".into(),
                "machine_offline" => http::OFFLINE.into(),
                _ => format!("The file was not stored · {}", word(&ended["error"], "message")),
            }),
        }
    }

    /// Waits until the transfer has ended. One that stands still is cancelled, so that it does not arrive later.
    fn follow(&self, mut now: Value) -> Res<Value> {
        const UNSURE: &str = "The contact with MASSO Link was lost during the send. Look on F6 at the machine whether the file is there and whole";
        let at = format!("/transfers/{}", segment(word(&now, "id"))?);
        let (begun, mut moved, mut seen) = (Instant::now(), Instant::now(), String::new());
        loop {
            self.state().transfer = Some(transfer(&now));
            if !matches!(word(&now, "state"), "queued" | "sending") {
                return Ok(now);
            }
            let mark = format!("{} {} {}", now["state"], now["percent"], now["allFiles"]["bytesSent"]);
            if mark != seen {
                (moved, seen) = (Instant::now(), mark);
            }
            if moved.elapsed() > self.setup.patience || begun.elapsed() > LONGEST_SEND {
                return match self.api.call("DELETE", &at, None, QUESTION) {
                    Ok(_) => value("The send took too long and was cancelled. The file is not whole on the machine"),
                    // It ended while it was being cancelled.
                    Err(e) if e.is("transfer_finished") => Ok(self.api.call("GET", &at, None, QUESTION).or_else(|_| value(UNSURE))?),
                    Err(_) => value(UNSURE),
                };
            }
            std::thread::sleep(Duration::from_millis(300));
            now = match self.api.call("GET", &at, None, QUESTION) {
                Ok(v) => v,
                Err(e) if e.passing() => continue,
                Err(_) => return value(UNSURE),
            };
        }
    }
}

/// MASSO Link runs and takes the token of this api.json.
pub fn answers(api: &std::path::Path) -> bool {
    let api = Api { file: api.into() };
    let known = api.call("GET", "/version", None, QUESTION).is_ok_and(|v| v["link"].is_string());
    known && api.call("GET", "/machines", None, QUESTION).is_ok()
}

/// Asks a MASSO Link without a window to end. False when it did not take it.
pub fn shut_down(api: &std::path::Path) -> bool {
    Api { file: api.into() }.call("POST", "/shutdown", None, QUESTION).is_ok()
}

/// Gives MASSO Link a machine with its access code, or a new code for one that it has. The code is kept nowhere here.
/// `only`: this is the only machine, so a new address belongs to the one that MASSO Link has.
pub fn add_machine(api: PathBuf, ip: std::net::Ipv4Addr, name: Option<&str>, code: &str, only: bool) -> Res<Value> {
    if !(1..=6).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_graphic()) {
        return value("The access code has up to 6 characters and no spaces");
    }
    let api = Api { file: api };
    let ip = ip.to_string();
    // An answer that repeats what was sent must not show the code.
    let safe = |e: Failure| millroom_py::PyError::from(e.text().replace(code, "…"));
    let rows = api.call("GET", "/machines", None, QUESTION).map_err(safe)?;
    let rows = rows.as_array().map_or(&[][..], Vec::as_slice);
    let known = rows.iter().find(|m| word(m, "ip") == ip).or(rows.first().filter(|_| only && rows.len() == 1));
    let made = match known {
        Some(m) => {
            let mut body = json!({"pin": code});
            if word(m, "ip") != ip {
                body["ip"] = ip.clone().into();
                // Named by its address, as below, when nobody named it.
                if word(m, "name") == word(m, "ip") {
                    body["name"] = ip.clone().into();
                }
            }
            if let Some(name) = name {
                body["name"] = name.into();
            }
            api.call("PATCH", &format!("/machines/{}", segment(word(m, "id"))?), Some(&body), QUESTION)
        }
        None => api.call("POST", "/machines", Some(&json!({"name": name.unwrap_or(&ip), "ip": ip, "pin": code})), QUESTION),
    }
    .map_err(safe)?;
    let id = segment(word(&made, "id"))?.to_string();
    let mut status = made;
    for _ in 0..20 {
        if word(&status, "connection") != "connecting" {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
        status = api.call("GET", &format!("/machines/{id}/status"), None, QUESTION).map_err(safe)?;
    }
    Ok(json!({"id": id, "name": status["name"], "host": status["ip"], "connection": status["connection"], "problem": trouble(&status)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_keeps_the_meaning_of_the_known_fields() {
        let v = |state: &str| json!({"connection": "connected", "state": state, "job": {"file": "a.nc", "percent": 42, "runTimeSec": 372}, "partsCounter": 12});
        let run = known(&v("running"));
        assert_eq!((&run["active"], &run["prompt"], &run["progress"], &run["clock_s"]), (&json!(2), &json!(1), &json!(42), &json!(116)));
        assert_eq!((&run["job_count"], &run["file"], &run["summary"]), (&json!(12), &json!("a.nc"), &json!("running  42%  file=a.nc")));
        let wait = known(&v("waiting"));
        assert_eq!((&wait["active"], &wait["prompt"]), (&json!(2), &json!(0)));
        assert_eq!(known(&v("alarm"))["active"], 0);
        assert_eq!(known(&v("unknown")), Value::Null);
        // nothing loaded
        assert_eq!(known(&json!({"state": "ready", "job": null}))["file"], "");
    }

    #[test]
    fn only_text_is_sent_and_versions_are_compared_by_number() {
        assert!(is_text("G21\r\n(å)\nM30\n%".as_bytes()));
        assert!(!is_text(b"G3-12345\x00\x01"));
        assert!(same_version("v5.09", "5-Axis v5.09") && same_version("@5-Axis v5.09", "5-Axis v5.09"));
        assert!(!same_version("6.00.04b", "5-Axis v5.09") && !same_version("", "5-Axis v5.09"));
    }
}
