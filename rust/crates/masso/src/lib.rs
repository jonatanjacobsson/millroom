//! Session for the documented MASSO Link UDP channel.
//!
//! Connect, monitor and upload only. No Cycle Start, unlock, jog, home or other machine operation. Download and
//! directory listing are unavailable on the documented protocol.
mod link;
pub mod link3;
pub mod packet;
mod text;

use link::{os_text, Link};
use millroom_py::{get_true, item, os_error, type_name, value, Kind, PyError, Res};
use packet::Status;
pub use packet::upload_remote_name;
use serde_json::{json, Map, Value};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::{Duration, Instant};

pub const DOWNLOAD_UNAVAILABLE: &str = "The documented MASSO Link protocol has no file-download or directory-list \
    opcode. Official MASSO Link sends files to the controller USB drive and does not retrieve them. Use the USB \
    archive or a local file for review.";

pub const NEEDS_LINK3: &str = "This needs MASSO Link 3, for software V6: choose V6 under Connection in the app. The present link \
    to the controller cannot do it. See research/masso/v6-support.md";

#[derive(Clone, Debug)]
pub struct Config {
    /// Folder of the kept programs.
    pub kept: PathBuf,
    /// The documented host, used when a request names none. Empty: not known, and then nothing is looked for by itself.
    pub host: String,
    pub controller_port: u16,
    pub client_port: u16,
    pub timeout: Duration,
    pub upload_timeout: Duration,
    /// One lost UDP reply must not end the session; this long without any does.
    pub quiet_limit: Duration,
    /// Several open pages share one keepalive.
    pub share: Duration,
    /// Connect by itself while a page asks for the status. Only the LAN server turns this on, so a local copy never
    /// takes the link: the controller answers one client at a time.
    pub auto: bool,
    pub auto_retry: Duration,
    /// Ask MASSO Link 3 instead of the controller. Never chosen by itself.
    pub link3: Option<link3::Setup>,
}

impl Config {
    /// The production values, with automatic connection off.
    pub fn new(kept: impl Into<PathBuf>) -> Config {
        Config {
            kept: kept.into(),
            host: "10.0.0.164".into(),
            controller_port: 65535,
            client_port: 11000,
            timeout: Duration::from_secs(2),
            upload_timeout: Duration::from_secs(2),
            quiet_limit: Duration::from_secs(30),
            share: Duration::from_millis(800),
            auto: false,
            auto_retry: Duration::from_secs(15),
            link3: None,
        }
    }
}

#[derive(Default)]
struct State {
    linked: bool,
    host: Option<String>,
    firmware: Option<String>,
    serial: Option<u16>,
    status: Option<Status>,
    error: Option<String>,
    answered: Option<Instant>,
    held: bool,
    tried: Option<Instant>,
    busy: bool,
}

impl State {
    fn close(&mut self) {
        self.linked = false;
        self.firmware = None;
        self.serial = None;
        self.status = None;
    }

    fn answer(&mut self, status: Status) {
        self.status = Some(status);
        self.answered = Some(Instant::now());
        self.error = None;
    }
}

struct Inner {
    config: Config,
    /// Held during every exchange. Always taken before `state`.
    link: Mutex<Option<Link>>,
    /// Held only to read or change fields, never while waiting for the controller.
    state: Mutex<State>,
    /// Set: every question goes to MASSO Link 3, and no UDP packet is sent.
    link3: RwLock<Option<Arc<link3::Session>>>,
}

/// The one session with the controller. Clones share it.
#[derive(Clone)]
pub struct Controller(Arc<Inner>);

type Held<'a> = MutexGuard<'a, Option<Link>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn no_attribute<T>(v: &Value, name: &str) -> Res<T> {
    Err(PyError::new(Kind::Attribute, format!("'{}' object has no attribute '{name}'", type_name(v))))
}

/// `data.get(key) or ""` as a file name.
fn remote_name(data: &Value) -> Res<String> {
    upload_remote_name(data.get("name").and_then(Value::as_str).unwrap_or(""))
}

fn content_bytes(data: &Value) -> Res<Vec<u8>> {
    if let Some(raw) = data.get("content_b64") {
        return raw.as_str().and_then(text::b64decode).ok_or_else(|| "Invalid content_b64".into());
    }
    match data.get("content") {
        Some(Value::String(s)) => Ok(s.clone().into_bytes()),
        _ => value("Provide content or content_b64"),
    }
}

fn without_source(job: &Map<String, Value>) -> Value {
    job.iter().filter(|(k, _)| *k != "source").map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// The serial number as the controller says it, G3-12345, of one in a machine profile such as G3-Touch-12345.
pub fn serial_of(machine: &str) -> Option<String> {
    let mut parts = machine.split('-');
    let (model, number) = (parts.next()?, parts.next_back()?);
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| format!("{model}-{number}"))
}

impl Controller {
    pub fn new(config: Config) -> Controller {
        let link3 = config.link3.clone().map(|setup| link3::Session::new(setup, &config));
        Controller(Arc::new(Inner { config, link: Mutex::new(None), state: Mutex::default(), link3: RwLock::new(link3) }))
    }

    fn config(&self) -> &Config {
        &self.0.config
    }

    fn link3(&self) -> Option<Arc<link3::Session>> {
        self.0.link3.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The person chose the other link. The one before is let go first: the controller answers one client.
    pub fn use_link3(&self, setup: Option<link3::Setup>) {
        self.disconnect();
        *self.0.link3.write().unwrap_or_else(PoisonError::into_inner) = setup.map(|s| link3::Session::new(s, self.config()));
        self.state().held = false;
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0.state)
    }

    fn link(&self) -> Held<'_> {
        lock(&self.0.link)
    }

    /// The controller's own job counter, from the last status.
    pub fn job_count(&self) -> Option<Value> {
        if let Some(l) = self.link3() {
            return l.job_count();
        }
        self.state().status.as_ref().map(|s| s.job_count.into())
    }

    /// The session as last known. Sends nothing and never waits for an exchange.
    pub fn snapshot(&self) -> Value {
        if let Some(l) = self.link3() {
            return l.snapshot();
        }
        let s = self.state();
        let status = s.status.as_ref().map(|v| {
            json!({
                "progress": v.progress,
                "active": v.active,
                "undecoded_byte7": v.fault,
                "job_count": v.job_count,
                "prompt": v.prompt,
                "clock_s": v.clock_s,
                "file": v.file,
                "summary": v.describe(),
            })
        });
        let quiet = s.answered.filter(|_| status.is_some()).map(|at| millroom_py::round(at.elapsed().as_secs_f64(), 1));
        json!({
            "connected": s.linked && s.error.is_none(),
            "host": s.host.as_ref().unwrap_or(&self.config().host),
            "documented_host": self.config().host,
            "firmware": s.firmware,
            "serial": s.serial.map(|n| format!("G3-{n}")),
            "status": status,
            "quiet_s": quiet,
            "error": s.error,
            "auto": self.config().auto && !s.held && (s.host.is_some() || !self.config().host.is_empty()),
            "capabilities": text::capabilities(),
            "notes": text::notes(),
            "source": "research/masso/controller-link.md",
        })
    }

    fn fail<T>(&self, msg: String) -> Res<T> {
        self.state().error = Some(msg.clone());
        value(msg)
    }

    fn parse_host(&self, data: Option<&Value>) -> Res<(String, Ipv4Addr)> {
        let host = match data.filter(|d| millroom_py::truthy(d)) {
            Some(d) if !d.is_object() => return no_attribute(d, "get"),
            Some(d) => match get_true(d, "host") {
                Some(Value::String(s)) => s,
                Some(other) => return no_attribute(other, "strip"),
                None => &self.config().host,
            },
            None => &self.config().host,
        };
        let host = millroom_py::strip(host);
        if host.is_empty() && self.config().host.is_empty() {
            return value("Type the address of the machine first. It is on the F1 screen of the MASSO");
        }
        match host.parse() {
            Ok(ip) => Ok((host.into(), ip)),
            Err(_) => value("Controller host must be an IPv4 address"),
        }
    }

    pub fn connect(&self, data: Option<&Value>) -> Res<Value> {
        if let Some(l) = self.link3() {
            // MASSO Link knows the address, so it need not be named.
            let named = data.is_some_and(|d| !d.is_object() || get_true(d, "host").is_some());
            return if named { l.connect(Some(&self.parse_host(data)?.0)) } else { l.connect(None) };
        }
        let (host, ip) = self.parse_host(data)?;
        self.connect_held(&mut self.link(), host, ip)
    }

    fn connect_held(&self, held: &mut Held<'_>, host: String, ip: Ipv4Addr) -> Res<Value> {
        **held = None;
        {
            let mut s = self.state();
            s.close();
            s.host = Some(host.clone());
            s.error = None;
        }
        let link = match Link::open(ip, self.config()) {
            Ok(link) => link,
            Err(e) => return self.fail(format!("Cannot bind UDP 11000 · {}", os_text(&e))),
        };
        let answers = (|| Ok((link.version()?, link.serial()?, link.status()?)))();
        let (firmware, serial, status) = match answers {
            Ok((Some(firmware), Some(serial), Some(status))) if !firmware.is_empty() => (firmware, serial, status),
            Ok(_) => {
                return self.fail(format!(
                    "No documented reply from {host}. Check power, Wi-Fi, USB client occupancy and that UDP 11000 is free."
                ))
            }
            Err(e) => return self.fail(format!("Controller exchange failed · {}", PyError::text(&e))),
        };
        **held = Some(link);
        {
            let mut s = self.state();
            s.linked = true;
            s.firmware = Some(firmware);
            s.serial = Some(serial);
            s.answer(status);
        }
        Ok(self.snapshot())
    }

    /// Ask for the status first. A running program is only watched; the clock is set when the machine is idle.
    fn auto_connect(&self) {
        let host = self.state().host.clone().unwrap_or_else(|| self.config().host.clone());
        let mut held = self.link();
        if held.is_some() || self.state().held {
            return;
        }
        let tried = (|| {
            let (host, ip) = self.parse_host(Some(&json!({"host": host})))?;
            let link = Link::open(ip, self.config()).map_err(|e| PyError::new(Kind::Os, os_text(&e)))?;
            let Some(status) = link.status()? else { return Ok(()) };
            if status.running() {
                *held = Some(link);
                let mut s = self.state();
                s.linked = true;
                s.host = Some(host);
                s.answer(status);
                return Ok(());
            }
            drop(link);
            if !self.state().held {
                self.connect_held(&mut held, host, ip)?;
            }
            Ok::<(), PyError>(())
        })();
        if let Err(e) = tried {
            self.state().error = Some(e.text());
        }
    }

    /// Starts an automatic connection when one is due. True while one is under way.
    fn maybe_auto(&self) -> Res<bool> {
        struct Busy(Controller);
        impl Drop for Busy {
            fn drop(&mut self) {
                self.0.state().busy = false;
            }
        }
        {
            let mut s = self.state();
            if s.busy {
                return Ok(true);
            }
            let waiting = s.tried.is_some_and(|at| at.elapsed() < self.config().auto_retry);
            let unknown = s.host.is_none() && self.config().host.is_empty();
            if !self.config().auto || unknown || s.held || s.linked || waiting {
                return Ok(false);
            }
            s.tried = Some(Instant::now());
            s.busy = true;
        }
        let busy = Busy(self.clone());
        std::thread::Builder::new()
            .name("masso-auto".into())
            .spawn(move || busy.0.auto_connect())
            .map_err(|e| PyError::new(Kind::Other, format!("can't start new thread · {e}")))?;
        Ok(true)
    }

    /// Stays disconnected until the next manual connect.
    pub fn disconnect(&self) -> Value {
        if let Some(l) = self.link3() {
            return l.disconnect();
        }
        self.state().held = true;
        let mut held = self.link();
        *held = None;
        {
            let mut s = self.state();
            s.close();
            s.error = None;
        }
        self.snapshot()
    }

    /// The status, asked for again unless another page just did.
    pub fn refresh(&self) -> Value {
        if let Some(l) = self.link3() {
            return l.refresh();
        }
        let mut held = self.link();
        let Some(link) = held.as_ref() else { return self.snapshot() };
        let answered = self.state().answered;
        let within = |limit: Duration| answered.is_some_and(|at| at.elapsed() < limit);
        if within(self.config().share) {
            return self.snapshot();
        }
        let lost = match link.status() {
            Ok(Some(status)) => {
                self.state().answer(status);
                return self.snapshot();
            }
            Ok(None) if within(self.config().quiet_limit) => return self.snapshot(),
            Ok(None) => "Controller stopped answering keepalive".into(),
            Err(e) => format!("Controller monitor failed · {}", e.text()),
        };
        *held = None;
        {
            let mut s = self.state();
            s.close();
            s.error = Some(lost);
        }
        self.snapshot()
    }

    fn require<'a>(&self, held: &'a Held<'_>) -> Res<&'a Link> {
        match held.as_ref() {
            Some(link) => Ok(link),
            None => {
                let error = self.state().error.clone().filter(|e| !e.is_empty());
                value(error.unwrap_or_else(|| "Controller disconnected".into()))
            }
        }
    }

    pub fn tools(&self) -> Res<Value> {
        if let Some(l) = self.link3() {
            return l.tools();
        }
        let held = self.link();
        let link = self.require(&held)?;
        let mut found = Vec::new();
        // Indices 1-118 cover user tools and built-in heads. 119+ is uninitialised.
        for index in 1..=118 {
            let Some((index, name)) = link.tool(index)? else { break };
            if !name.is_empty() && text::printable(&name) {
                found.push(json!({"index": index, "name": name}));
            }
        }
        Ok(json!({"tools": found, "session": self.snapshot()}))
    }

    /// `expected`: the serial and the firmware, without its `@`, that the program was reviewed for.
    pub fn upload(&self, data: &Value, expected: Option<(&str, &str)>) -> Res<Value> {
        if !data.is_object() {
            return no_attribute(data, "get");
        }
        let name = remote_name(data)?;
        let payload = content_bytes(data)?;
        if let Some(l) = self.link3() {
            let result = l.upload(&name, &payload, expected)?;
            return self.stored(data, &name, result);
        }
        let held = self.link();
        let link = self.require(&held)?;
        let sent = (|| {
            if let Some((serial, firmware)) = expected {
                let s = self.state();
                let same = s.serial.is_some_and(|n| format!("G3-{n}") == serial)
                    && s.firmware.as_deref().unwrap_or("").trim_start_matches('@') == firmware;
                if s.error.is_some() || !same {
                    return value("Connected controller or firmware differs from review");
                }
            }
            Ok((link.upload(&name, &payload)?, link.status()?))
        })();
        let (result, status) = match sent {
            Ok(sent) => sent,
            Err(e) => return self.fail(e.text()),
        };
        {
            let mut s = self.state();
            s.error = None;
            if let Some(status) = status {
                s.answer(status);
            }
        }
        self.stored(data, &name, result)
    }

    fn stored(&self, data: &Value, name: &str, result: Value) -> Res<Value> {
        // An older copy no longer matches.
        let path = self.kept_path(name)?;
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(os_error(&e, &path)),
            _ => {}
        }
        if get_true(data, "job").is_some() {
            self.keep(data)?;
        }
        Ok(json!({
            "uploaded": result,
            "loaded": false,
            "machinable": false,
            "review_required": true,
            "session": self.snapshot(),
            "note": "Stored on the controller USB only. Select and Cycle Start stay at the controller. mill-review is still required.",
        }))
    }

    fn kept_path(&self, name: &str) -> Res<PathBuf> {
        let digest = millroom_py::sha256(upload_remote_name(name)?.as_bytes());
        Ok(self.config().kept.join(format!("{}.json", &digest[..24])))
    }

    /// Keep the text and setup of a stored program, so the app can show it while the machine runs it.
    pub fn keep(&self, data: &Value) -> Res<Value> {
        if !data.is_object() {
            return no_attribute(data, "get");
        }
        let Some(Value::Object(job)) = data.get("job") else { return value("Job required") };
        let name = remote_name(data)?;
        let source = String::from_utf8(content_bytes(data)?).map_err(|e| {
            let at = e.utf8_error().valid_up_to();
            PyError::from(format!("'utf-8' codec can't decode byte 0x{:02x} in position {at}", e.as_bytes()[at]))
        })?;
        let folder = &self.config().kept;
        std::fs::create_dir_all(folder).map_err(|e| os_error(&e, folder))?;
        let digest = millroom_py::sha256(source.as_bytes());
        let body = json!({"name": name, "job": without_source(job), "source": source});
        let path = self.kept_path(&name)?;
        let draft = path.with_extension("tmp");
        std::fs::write(&draft, millroom_py::dumps(&body)).map_err(|e| os_error(&e, &draft))?;
        std::fs::rename(&draft, &path).map_err(|e| os_error(&e, &draft))?;
        Ok(json!({"kept": name, "sha256": digest}))
    }

    pub fn kept(&self, name: &str, find_series: &dyn Fn(&str) -> Option<Value>) -> Res<Value> {
        let path = self.kept_path(name)?;
        if !path.exists() {
            return value("No copy of this program is kept in the app");
        }
        let mut body = millroom_py::loads(&std::fs::read(&path).map_err(|e| os_error(&e, &path))?)?;
        let job = item(&body, "job")?;
        if !job.is_object() {
            return no_attribute(job, "get");
        }
        if get_true(job, "series").is_none() {
            // Stored before it was put in a series: the same program there tells what is already cut out.
            let found = find_series(item(&body, "source")?.as_str().unwrap_or(""));
            if let Some(Value::Object(found)) = found.filter(millroom_py::truthy) {
                body["job"] = without_source(&found);
            }
        }
        Ok(body)
    }

    /// Changes of the machine's tool table: the list first, and then the write of exactly that list. `machine` is the
    /// serial number in the machine profile, with the model or without, such as G3-Touch-12345.
    pub fn change_tools(&self, route: &str, data: &Value, machine: &str) -> Res<Value> {
        let Some(l) = self.link3() else { return value(NEEDS_LINK3) };
        let Some(expected) = serial_of(machine) else {
            return value("The machine profile has no serial number, so it is not known which machine may be changed");
        };
        match route {
            "/api/controller/tools/plan" => l.plan_tools(data, &expected),
            _ => match data["plan"].as_str().filter(|p| !p.is_empty()) {
                Some(plan) => l.write_tools(plan, &expected),
                None => value("plan must be the digest of a list of changes. Make the list first, show it, and ask"),
            },
        }
    }

    /// Waits for the next thing that needs a person or ends the run.
    pub fn wait_alert(&self, data: &Value) -> Res<Value> {
        match self.link3() {
            Some(l) => l.wait_alert(data),
            None => value(NEEDS_LINK3),
        }
    }

    /// `data` is None for GET. `find_series` finds the saved series step with exactly this program.
    pub fn handle(
        &self,
        route: &str,
        data: Option<&Value>,
        find_series: &dyn Fn(&str) -> Option<Value>,
    ) -> Res<Value> {
        let data = data.filter(|d| !d.is_null());
        let Some(rest) = route.strip_prefix("/api/controller") else {
            return value("Unknown controller route");
        };
        let link3 = self.link3();
        if let ("/check" | "/screen" | "/machines" | "/live" | "/picture" | "/health", l) = (rest, &link3) {
            let Some(l) = l else { return value(NEEDS_LINK3) };
            return match (rest, data) {
                ("/check", Some(d)) => l.check(&remote_name(d)?, &content_bytes(d)?),
                ("/screen", None) => l.screen(),
                ("/live", None) => Ok(l.live()),
                ("/live", Some(d)) => match d["on"].as_bool() {
                    Some(on) => l.set_screen(on),
                    None => value("on must be true or false"),
                },
                ("/picture", None) => l.picture(),
                ("/health", None) => l.health(),
                ("/machines", None) => l.machines(),
                _ => value("Unknown controller route"),
            };
        }
        match (rest, data, &link3) {
            ("", None, Some(l)) => Ok(l.watch()),
            ("", None, None) => Ok(if self.maybe_auto()? { self.snapshot() } else { self.refresh() }),
            ("/connect", Some(_), l) => {
                self.state().held = false;
                if let Some(l) = l {
                    l.release();
                }
                self.connect(data)
            }
            ("/disconnect", Some(_), _) => Ok(self.disconnect()),
            ("/status", None, _) => Ok(self.refresh()),
            ("/program", Some(d), _) => self.keep(d),
            ("/tools", None, _) => self.tools(),
            ("/upload", Some(d), _) => self.upload(d, None),
            ("/download" | "/files", _, _) => value(DOWNLOAD_UNAVAILABLE),
            (_, None, _) if rest.starts_with("/program/") => {
                self.kept(&text::unquote(&rest["/program/".len()..]), find_series)
            }
            _ => value("Unknown controller route"),
        }
    }
}
