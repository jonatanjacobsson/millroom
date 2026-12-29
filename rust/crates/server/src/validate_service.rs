//! One long check at a time in its own low-priority process.
//!
//! The program, job, geometry and core version give a SHA-256 key; the same key is the id, the cache entry and
//! the folder out/validate/<key>. A result is never clean unless the core said so: a stopped, timed-out, failed
//! or interrupted check reports exactly that.
use crate::app::App;
use crate::core::binary;
use crate::os::kill_group;
use crate::util::{read_json, rename, without, write};
use millroom_py::{
    dumps, dumps_as, format_g as g, get_true, item, json, loads, os_text, round, sha256, strip, time::now, truthy,
    type_error, value, Kind, PyError, Res,
};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const TIME_LIMIT_S: f64 = 600.0;
/// Finished checks kept on disk.
const KEEP: usize = 40;
pub const TERMINAL: [&str; 5] = ["done", "error", "cancelled", "interrupted", "timeout"];

struct Live {
    progress: Value,
    cancel: bool,
}

#[derive(Default)]
struct Jobs {
    queue: VecDeque<String>,
    live: HashMap<String, Live>,
    working: bool,
}

struct Shared {
    store: PathBuf,
    jobs: Mutex<Jobs>,
    changed: Condvar,
}

#[derive(Clone)]
pub struct Service(Arc<Shared>);

fn progress(done: u64, total: u64, phase: &str) -> Value {
    json!({"done": done, "total": total, "phase": phase})
}

fn read_progress(line: &str) -> Option<Value> {
    let mut parts = line.split_whitespace();
    if parts.next() != Some("progress") {
        return None;
    }
    let (done, total) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let phase = parts.collect::<Vec<_>>().join(" ");
    Some(progress(done, total, if phase.is_empty() { "check" } else { &phase }))
}

/// Seconds from an environment variable.
pub fn seconds(name: &str, default: f64) -> f64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// A core left running by a server that went away is stopped: its answer would never be collected.
fn stop_orphan(pid: &Value) {
    let Some(pid) = pid.as_u64().filter(|p| (2..=i32::MAX as u64).contains(p)) else { return };
    if crate::os::runs_with(pid as u32, "validate") {
        kill_group(pid as u32);
    }
}

impl Service {
    pub fn new(store: PathBuf) -> Service {
        Service(Arc::new(Shared { store, jobs: Mutex::default(), changed: Condvar::new() }))
    }

    fn jobs(&self) -> MutexGuard<'_, Jobs> {
        self.0.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn dir(&self, id: &str) -> Res<PathBuf> {
        if id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            Ok(self.0.store.join(id))
        } else {
            value("Unknown validation id")
        }
    }

    /// Called with the lock held.
    fn write_state(&self, id: &str, change: Value) -> Res<Value> {
        let folder = self.dir(id)?;
        let path = folder.join("state.json");
        let mut state = match read_json(&path) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        };
        if let Value::Object(change) = change {
            millroom_py::update(&mut state, change);
        }
        let state = Value::Object(state);
        let tmp = folder.join("state.json.tmp");
        write(&tmp, dumps(&state))?;
        rename(&tmp, &path)?;
        Ok(state)
    }

    fn read_state(&self, id: &str) -> Res<Option<Value>> {
        let Ok(raw) = fs::read(self.dir(id)?.join("state.json")) else { return Ok(None) };
        let broken = || json!({"state": "error", "error": "State file unreadable"});
        Ok(Some(loads(&raw).ok().filter(Value::is_object).unwrap_or_else(broken)))
    }

    /// Queue a request and return its id at once.
    fn start(&self, request: &Value, moves: usize) -> Res<String> {
        let body = dumps_as(&json!([request, core_version()?]), json::Style { sort: true, ..json::COMPACT });
        let id = sha256(body.as_bytes());
        let folder = self.dir(&id)?;
        let mut jobs = self.jobs();
        if jobs.live.contains_key(&id) || jobs.queue.contains(&id) {
            return Ok(id);
        }
        let state = self.read_state(&id)?;
        if state.is_some_and(|s| s["state"] == "done") && folder.join("result.json").is_file() {
            return Ok(id);
        }
        crate::util::mkdirs(&folder)?;
        write(&folder.join("request.json"), dumps(request))?;
        for old in ["result.json", "stderr.txt"] {
            let _ = fs::remove_file(folder.join(old));
        }
        self.write_state(
            &id,
            json!({"id": id, "state": "queued", "queued": now(), "moves": moves, "progress": progress(0, 0, "queued"),
                   "error": null}),
        )?;
        jobs.queue.push_back(id.clone());
        if !jobs.working {
            let own = self.clone();
            std::thread::Builder::new()
                .name("validate-worker".into())
                .spawn(move || own.work())
                .map_err(|e| PyError::new(Kind::Os, os_text(&e)))?;
            jobs.working = true;
        }
        Ok(id)
    }

    fn work(&self) {
        loop {
            let id = {
                let mut jobs = self.jobs();
                let Some(id) = jobs.queue.pop_front() else {
                    jobs.working = false;
                    return;
                };
                jobs.live.insert(id.clone(), Live { progress: progress(0, 0, "start"), cancel: false });
                id
            };
            let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.execute(&id)));
            let (state, change) = match end {
                Ok(Ok(end)) => end,
                Ok(Err(e)) => ("error", json!({"error": format!("Validation service error · {}", e.text())})),
                Err(_) => ("error", json!({"error": "Validation service error · internal error"})),
            };
            self.finish(&id, state, change);
        }
    }

    fn finish(&self, id: &str, state: &str, mut change: Value) {
        {
            let mut jobs = self.jobs();
            change["state"] = state.into();
            change["finished"] = now().into();
            let _ = self.write_state(id, change);
            jobs.live.remove(id);
            self.0.changed.notify_all();
        }
        self.prune();
    }

    /// Runs one check to its end: the final state and what to store with it.
    fn execute(&self, id: &str) -> Res<(&'static str, Value)> {
        let folder = self.dir(id)?;
        let limit = seconds("MILLROOM_VALIDATE_LIMIT_S", TIME_LIMIT_S);
        let path = binary()?;
        if !path.is_file() {
            return Ok(("error", json!({"error": format!("Rust core is not built · {}", path.display())})));
        }
        let open = |f: std::io::Result<File>, name: &str| f.map_err(|e| millroom_py::os_error(&e, &folder.join(name)));
        let stdin = open(File::open(folder.join("request.json")), "request.json")?;
        let stdout = open(File::create(folder.join("result.json")), "result.json")?;
        let mut command = Command::new(&path);
        command.arg("validate").stdin(stdin).stdout(stdout).stderr(Stdio::piped());
        crate::os::background(&mut command, 19);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => return Ok(("error", json!({"error": format!("Rust core could not start · {}", os_text(&e))}))),
        };
        let ended = self.watch(id, &mut child, limit);
        if ended.is_err() {
            kill_group(child.id());
            let _ = child.wait();
        }
        let (code, tail, timed_out) = ended?;
        write(&folder.join("stderr.txt"), tail.join("\n"))?;
        let (seen, cancelled) = {
            let jobs = self.jobs();
            jobs.live.get(id).map_or((Value::Null, false), |l| (l.progress.clone(), l.cancel))
        };
        if cancelled {
            let error = "Cancelled · the program was not fully checked";
            return Ok(("cancelled", json!({"progress": seen, "error": error})));
        }
        if timed_out {
            let error = format!("Time limit of {} s reached · the program was not fully checked", g(limit));
            return Ok(("timeout", json!({"progress": seen, "error": error})));
        }
        let result = read_json(&folder.join("result.json")).ok().filter(Value::is_object);
        let good = code == Some(0) && result.as_ref().is_some_and(|r| r.get("error").is_none() && r.get("result").is_some());
        let Some(mut result) = result.clone().filter(|_| good) else {
            let detail = result
                .as_ref()
                .and_then(|r| get_true(r, "error"))
                .map(millroom_py::str)
                .or_else(|| tail.last().cloned())
                .unwrap_or_else(|| match code {
                    Some(c) => format!("exit code {c}"),
                    None => "stopped by a signal".into(),
                });
            let _ = fs::remove_file(folder.join("result.json"));
            return Ok(("error", json!({"progress": seen, "error": format!("Rust core · {detail}")})));
        };
        result["authorizes_machining"] = false.into();
        write(&folder.join("result.json"), dumps(&result))?;
        let mut done = seen;
        if truthy(&done["total"]) {
            done["done"] = done["total"].clone();
        }
        let started = self.read_state(id)?.and_then(|s| s["started"].as_f64()).unwrap_or_else(now);
        Ok(("done", json!({"progress": done, "error": null, "seconds": round(now() - started, 2)})))
    }

    /// Follows the process: exit code, the last lines of stderr and whether the time ran out.
    fn watch(&self, id: &str, child: &mut Child, limit: f64) -> Res<(Option<i32>, Vec<String>, bool)> {
        let pid = child.id();
        {
            let _jobs = self.jobs();
            self.write_state(id, json!({"state": "running", "started": now(), "pid": pid}))?;
        }
        let stderr = child.stderr.take();
        let own = self.clone();
        let key = id.to_string();
        let reader = std::thread::spawn(move || {
            let mut tail: VecDeque<String> = VecDeque::new();
            let Some(stderr) = stderr else { return tail };
            for raw in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                let text = String::from_utf8_lossy(&raw).trim_end().to_string();
                if let Some(p) = read_progress(&text) {
                    if let Some(live) = own.jobs().live.get_mut(&key) {
                        live.progress = p;
                    }
                } else if !text.is_empty() {
                    tail.push_back(text);
                    if tail.len() > 20 {
                        tail.pop_front();
                    }
                }
            }
            tail
        });
        let begun = Instant::now();
        let mut saved = Instant::now();
        let mut timed_out = false;
        let mut pause = Duration::from_millis(5);
        let code = loop {
            if let Some(status) = child.try_wait().map_err(|e| PyError::new(Kind::Os, os_text(&e)))? {
                break status.code();
            }
            let mut jobs = self.jobs();
            if jobs.live.get(id).is_some_and(|l| l.cancel) {
                kill_group(pid);
            } else if begun.elapsed().as_secs_f64() > limit {
                timed_out = true;
                kill_group(pid);
            } else if saved.elapsed() > Duration::from_secs(2) {
                saved = Instant::now();
                if let Some(live) = jobs.live.get_mut(id) {
                    self.write_state(id, json!({"progress": live.progress}))?;
                }
            }
            // A cancel wakes this up at once.
            drop(self.0.changed.wait_timeout(jobs, pause));
            pause = (pause * 2).min(Duration::from_millis(250));
        };
        Ok((code, reader.join().unwrap_or_default().into(), timed_out))
    }

    fn prune(&self) {
        let Ok(rows) = fs::read_dir(&self.0.store) else { return };
        let mut finished = Vec::new();
        for row in rows.flatten() {
            let (path, name) = (row.path(), row.file_name().to_string_lossy().into_owned());
            let Ok(state) = read_json(&path.join("state.json")) else { continue };
            if TERMINAL.iter().any(|t| state["state"] == *t) {
                if let Ok(at) = row.metadata().and_then(|m| m.modified()) {
                    finished.push((at, name, path));
                }
            }
        }
        finished.sort();
        let extra = finished.len().saturating_sub(KEEP);
        for (_, name, path) in finished.into_iter().take(extra) {
            // Held while deleting, so a check that starts again now is not emptied.
            let jobs = self.jobs();
            if !jobs.live.contains_key(&name) && !jobs.queue.contains(&name) {
                let _ = fs::remove_dir_all(path);
            }
        }
    }

    /// State, progress and, when done, the core's response. A check this process does not own is interrupted.
    pub fn status(&self, id: &str) -> Res<Value> {
        let jobs = self.jobs();
        let Some(mut state) = self.read_state(id)? else { return value("Unknown validation id") };
        if let Some(live) = jobs.live.get(id) {
            state["progress"] = live.progress.clone();
        } else if let Some(ahead) = jobs.queue.iter().position(|q| q == id) {
            state["state"] = "queued".into();
            state["ahead"] = ahead.into();
        } else if matches!(state["state"].as_str(), Some("queued" | "running")) {
            stop_orphan(&state["pid"]);
            state = self.write_state(
                id,
                json!({"state": "interrupted", "finished": now(),
                       "error": "The check was interrupted by a restart · the program was not fully checked"}),
            )?;
        }
        drop(jobs);
        let mut out = json!({"id": id});
        for k in ["state", "progress", "error", "moves", "seconds", "ahead"] {
            out[k] = state.get(k).cloned().unwrap_or_default();
        }
        out["authorizes_machining"] = false.into();
        if out["state"] == "done" {
            match read_json(&self.dir(id)?.join("result.json")) {
                Ok(result) => out["result"] = result,
                Err(_) => {
                    out["state"] = "error".into();
                    out["error"] = "Stored result is unreadable".into();
                }
            }
        }
        Ok(out)
    }

    fn cancel(&self, id: &str) -> Res<Value> {
        {
            let mut jobs = self.jobs();
            if self.read_state(id)?.is_none() {
                return value("Unknown validation id");
            }
            if let Some(i) = jobs.queue.iter().position(|q| q == id) {
                jobs.queue.remove(i);
                self.write_state(
                    id,
                    json!({"state": "cancelled", "finished": now(),
                           "error": "Cancelled · the program was not fully checked"}),
                )?;
            } else if let Some(live) = jobs.live.get_mut(id) {
                live.cancel = true;
                self.0.changed.notify_all();
            }
        }
        self.status(id)
    }

    /// Waits until the check ends. After the timeout the unfinished state is returned.
    pub fn wait(&self, id: &str, timeout: f64) -> Res<Value> {
        let begun = Instant::now();
        let mut pause = Duration::from_millis(10);
        loop {
            let out = self.status(id)?;
            if TERMINAL.iter().any(|t| out["state"] == *t) || begun.elapsed().as_secs_f64() > timeout {
                return Ok(out);
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(100));
        }
    }

    /// Stops the running check, for an orderly end of the server.
    pub fn stop(&self) {
        let ids: Vec<String> = self.jobs().live.keys().cloned().collect();
        for id in ids {
            if let Ok(Some(state)) = self.read_state(&id) {
                stop_orphan(&state["pid"]);
            }
        }
    }
}

/// A result belongs to the exact program that calculated it.
fn core_version() -> Res<String> {
    let path = binary()?;
    let failed = |e: String| PyError::new(Kind::Value, format!("Rust core is not available · {e}"));
    let own = std::env::current_exe().ok().as_ref() == Some(&path);
    let text = if own {
        crate::version().to_string()
    } else {
        let out = Command::new(&path).arg("version").output().map_err(|e| failed(os_text(&e)))?;
        strip(&String::from_utf8_lossy(&out.stdout)).to_string()
    };
    let st = fs::metadata(&path).map_err(|e| failed(os_text(&e)))?;
    let changed = st.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    Ok(format!("{}|{}|{}", millroom_py::clip(&text, 120), st.len(), changed))
}

impl App {
    /// The rotary unit for a program that turns the A axis. A given unit is used as it is.
    fn rotary_for(&self, nc: &str, job: &Value) -> Value {
        static A_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|\s)A\s*-?\d").unwrap());
        static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^)]*\)|;.*").unwrap());
        let given = job.get("rotary").unwrap_or(&Value::Null);
        if given.is_object() {
            return given.clone();
        }
        if !truthy(given) && !nc.split('\n').any(|l| A_WORD.is_match(&NOTE.replace_all(l, ""))) {
            return Value::Null;
        }
        json!({"unit": self.json("research/rotary/dimensions.json").ok()})
    }

    /// Feed and travel limits of the controller, as set now. The work offset of a job is never
    /// taken from there: without it the travel limits are reported as not checked.
    pub fn controller_limits(&self) -> Res<Value> {
        if let Some(own) = millroom_model::machine::limits(&self.root) {
            return Ok(own);
        }
        const LIMITS: &str = "docs/axis-limits.json";
        let file = self.json(LIMITS)?;
        let axes = item(&file, "axes")?;
        let read = |axis: &str, key: &str| item(axes, axis).and_then(|a| item(a, key)).cloned();
        let (mut feed, mut travel) = (json!({}), json!({}));
        for k in ["X", "Y", "Z"] {
            feed[k] = read(k, "max_feed_mm_min")?;
            travel[k] = read(k, "travel_mm")?;
        }
        feed["A"] = read("A", "max_feed_deg_min")?;
        travel["A"] = read("A", "travel_deg")?;
        // The manual states X 1222 mm, which matters only when the file above allows more.
        let manual = json!({"X": [travel["X"][0], 1222.0]});
        Ok(json!({"feed": feed, "travel": travel, "manual": manual, "source": LIMITS}))
    }

    fn validate_request(&self, nc: &str, job: &Value, options: Option<&Value>, limits: Option<&Value>) -> Res<Value> {
        let job = if job.is_object() { without(job, &["prior"]) } else { json!({}) };
        let (mut job, cutters) = crate::program_cutters::resolve(&job, nc);
        // The check takes `tool` as number 1. Any other number has to be named.
        if !cutters.known.is_empty() && !cutters.known.keys().eq([1].iter()) {
            job["tools"] = cutters.json();
            // It would stand in for a number 1 without sizes. Without it that number is reported as not checked.
            if cutters.unknown().iter().any(|(n, _)| *n == 1) {
                job = without(&job, &["tool"]);
            }
        }
        let mut own = without(&job, &["source", "_nc", "rotary"]);
        if get_true(&job, "series").is_some() {
            own["prior"] = self.earlier(&job)?["prior"].take();
        }
        let mut all = json!({"margin_mm": 1.0, "cell_mm": null, "max_groups": 200, "threads": 0, "time_limit_s": null});
        match options.filter(|o| truthy(o)) {
            None => {}
            Some(Value::Object(o)) => millroom_py::update(all.as_object_mut().expect("object"), o.clone()),
            Some(o) => return type_error(format!("'{}' object is not a mapping", millroom_py::type_name(o))),
        }
        let mut limits = match limits.filter(|l| !l.is_null()) {
            Some(l) => l.clone(),
            None => {
                let mut l = self.controller_limits()?;
                // The zero was read for these bytes. Where A has its zero is not asked for, so not with a rotary unit.
                if self.rotary_for(nc, &job).is_null() {
                    if let Some(zero) = self.measured_zero(&millroom_py::sha256(nc.as_bytes()))? {
                        l["g54"] = zero;
                    }
                }
                l
            }
        };
        let mut rotary = self.rotary_for(nc, &job);
        if crate::sunk::is_sunk(&job)? && rotary.is_object() {
            rotary["mount"] = self.sunk_bodies(crate::util::six(item(&job, "stock")?)?[0])?;
            limits = crate::sunk::limits(limits);
        }
        let machine = self.profile_for(&self.profile()?, &job, &millroom_py::sha256(nc.as_bytes()))?;
        Ok(json!({
            "nc": crate::sunk::seen(&job, nc)?, "job": own, "rotary": rotary,
            "geometry": millroom_model::machine::geometry(&self.root)?, "machine": machine, "index": self.gcodes(),
            "limits": limits, "options": all,
        }))
    }

    /// Queue a check and return its id at once. The same program, job and geometry share one id.
    pub fn validate_start(
        &self,
        nc: Option<&Value>,
        job: &Value,
        options: Option<&Value>,
        limits: Option<&Value>,
    ) -> Res<String> {
        let Some(nc) = nc.and_then(Value::as_str).filter(|s| !strip(s).is_empty()) else {
            return value("validate needs the program text");
        };
        let request = self.validate_request(nc, job, options, limits)?;
        self.validate.start(&request, nc.matches('\n').count() + 1)
    }

    pub fn validate_route(&self, route: &str, data: Option<&Value>) -> Res<Value> {
        let rest = route.trim_start_matches("/api/validate").trim_matches('/');
        let parts: Vec<&str> = rest.split('/').collect();
        match (&parts[..], data) {
            ([""], Some(d)) => {
                let job = get_true(d, "job").cloned().unwrap_or_else(|| json!({}));
                self.validate.status(&self.validate_start(d.get("nc"), &job, d.get("options"), d.get("limits"))?)
            }
            ([id], None) if !id.is_empty() => self.validate.status(id),
            ([id, "cancel"], Some(_)) => self.validate.cancel(id),
            _ => value("Unknown validate route"),
        }
    }
}
