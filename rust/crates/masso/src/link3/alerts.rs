//! What needs a person, or ends the run: a tool change, an alarm, an E-stop, the end of the program, lost contact.
//! Made from the status answers and events that Millroom gets anyway. No picture is taken for it, and the machine is
//! asked nothing more. An alert is information: it starts, stops and approves nothing.
use super::base::*;
use super::Session;
use millroom_py::{value, Res};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

const KEPT: usize = 100;
/// A program that stands still this long without being at its end has stopped. A tool change says ready for a moment.
const SETTLE: f64 = 3.0;
/// After an E-stop the machine reports several motor alarms. They belong to it, also with a moment of ready between.
const TOGETHER: f64 = 10.0;
const ESTOP: u64 = 129;
/// MCP clients and proxies give up after about a minute.
pub const LONGEST: f64 = 50.0;
/// MASSO Link is asked itself when the event stream was silent this long.
const SILENT: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct Alert {
    number: u64,
    at: f64,
    kind: &'static str,
    text: String,
    status: Value,
    alarms: Vec<Value>,
}

impl Alert {
    fn json(&self, now: f64) -> Value {
        let s = &self.status;
        let job = &s["job"];
        json!({
            "cursor": self.number, "kind": self.kind, "text": self.text, "at": self.at.round(), "seconds_ago": (now - self.at).max(0.0).round(),
            "file": job["file"].as_str().filter(|f| !f.is_empty()), "percent": job["percent"], "run_time_s": job["runTimeSec"],
            "active_tool": s["toolInSpindle"], "alarms": self.alarms,
        })
    }
}

/// The program that goes on: seen running, and how far it was when it was first and last seen.
struct Going {
    file: String,
    /// Its clock was seen going. Before a start V6 says running at 100 % for some seconds with the clock standing still,
    /// so 100 % alone is no end.
    ran: bool,
    first: (f64, f64),
    last: (f64, f64),
}

#[derive(Default)]
pub struct Alerts {
    list: VecDeque<Alert>,
    /// The number of the last alert. It begins at the clock, so a cursor from before a restart is older than all.
    last: u64,
    begun: u64,
    going: Option<Going>,
    /// The end of a program that is not told yet: it may go on in a moment.
    ending: Option<Alert>,
    /// The number of the alert that still holds: the machine waits, is in alarm, or has no contact.
    open: Option<u64>,
    contact: bool,
}

fn place(status: &Value) -> (f64, f64) {
    let job = &status["job"];
    (job["percent"].as_f64().unwrap_or(0.0), job["runTimeSec"].as_f64().unwrap_or(0.0))
}

impl Alerts {
    fn begin(&mut self, now: f64) {
        if self.begun == 0 {
            self.begun = (now.max(1.0) * 1000.0) as u64;
            self.last = self.begun;
        }
    }

    fn add(&mut self, mut alert: Alert) -> u64 {
        self.last += 1;
        alert.number = self.last;
        if self.list.len() == KEPT {
            self.list.pop_front();
        }
        self.list.push_back(alert);
        self.last
    }

    fn opened(&mut self) -> Option<&mut Alert> {
        let number = self.open?;
        self.list.iter_mut().find(|a| a.number == number)
    }

    /// The end that has waited long enough is told.
    fn settle(&mut self, now: f64) {
        if self.ending.as_ref().is_some_and(|e| now - e.at >= SETTLE) {
            let ending = self.ending.take().expect("seen above");
            self.add(ending);
        }
    }

    /// No answer from MASSO Link, or no contact between it and the machine. Told once, until there is contact again.
    pub fn lose(&mut self, why: &str, now: f64) {
        self.begin(now);
        // The end was seen before the contact was lost.
        if let Some(ending) = self.ending.take() {
            self.add(ending);
        }
        if !self.contact {
            return;
        }
        self.contact = false;
        let status = self.going.as_ref().map_or(Value::Null, |g| json!({"job": {"file": g.file, "percent": g.last.0, "runTimeSec": g.last.1}}));
        let during = if self.going.is_some() { ". A program was running. Whether it still runs is not known" } else { "" };
        self.open = Some(self.add(Alert { number: 0, at: now, kind: "lost_contact", text: format!("Lost contact: {why}{during}"), status, alarms: Vec::new() }));
    }

    /// Every status answer and status event comes through here.
    pub fn see(&mut self, status: &Value, now: f64) {
        self.begin(now);
        if let Some(why) = trouble(status) {
            return self.lose(&why, now);
        }
        let state = word(status, "state");
        if matches!(state, "" | "unknown") {
            return;
        }
        if !std::mem::replace(&mut self.contact, true) {
            self.open = None;
        }
        self.settle(now);
        let alert = |kind, text: String| Alert { number: 0, at: now, kind, text, status: status.clone(), alarms: Vec::new() };
        match state {
            "alarm" => self.alarm(status, now),
            "waiting" => {
                let change = word(&status["waiting"], "reason") == "tool_change";
                let (kind, text) = if change { ("tool_change", "Waits for a tool change") } else { ("operator", "Waits for the operator. The machine does not say for what") };
                match self.opened().filter(|a| matches!(a.kind, "tool_change" | "operator")) {
                    // The reason may come a moment after the state.
                    Some(open) if change && open.kind == "operator" => (open.kind, open.text) = (kind, text.into()),
                    Some(_) => {}
                    None => self.open = Some(self.add(alert(kind, text.into()))),
                }
                self.follow(status);
            }
            "running" => {
                self.open = None;
                self.follow(status);
            }
            _ => {
                self.open = None;
                let Some(going) = self.going.take() else { return };
                let (percent, time) = place(status);
                let same = word(&status["job"], "file") == going.file;
                // A move typed at the machine is also running, with the percent and the time standing still.
                if !going.ran && going.first == going.last && (!same || going.first == (percent, time)) {
                    return;
                }
                let ran = going.ran || same && time > going.last.1;
                if !ran && (same && percent >= 100.0 || going.last.0 >= 100.0) {
                    return;
                }
                let file = &going.file;
                if same && percent >= 100.0 {
                    self.ending = None;
                    self.add(alert("finished", format!("{file} is done")));
                    return;
                }
                let reached = going.last.0;
                let (kind, text) = if going.last.0 >= 100.0 {
                    ("finished", format!("{file} is done"))
                } else if same && percent > 0.0 && percent >= reached {
                    ("stopped", format!("{file} stands still at {percent:.0} %, before its end. Whether it was stopped or only paused is not known"))
                } else if same && percent < reached && reached < 95.0 {
                    ("rewound", format!("{file} was stopped at about {reached:.0} % and is back at {percent:.0} %"))
                } else {
                    ("ended", format!("{file} no longer runs. It was last seen at {reached:.0} %. Whether it was done or was stopped is not known"))
                };
                let mut ending = alert(kind, text);
                // What the program had reached says more than a job that is back at its start.
                ending.status["job"] = json!({"file": going.file, "percent": reached.max(if same { percent } else { 0.0 }), "runTimeSec": going.last.1.max(if same { time } else { 0.0 })});
                if kind == "finished" { self.add(ending); } else { self.ending = Some(ending) }
            }
        }
    }

    fn follow(&mut self, status: &Value) {
        let (file, at) = (word(&status["job"], "file"), place(status));
        if file.is_empty() {
            return;
        }
        // It went on after a moment of ready: no end.
        let before = self.ending.take_if(|e| word(&e.status["job"], "file") == file && at.0 + 1.0 >= e.status["job"]["percent"].as_f64().unwrap_or(0.0));
        if let Some(ended) = self.ending.take() {
            self.add(ended);
        }
        match &mut self.going {
            Some(g) if g.file == file => {
                g.ran |= at.1 > g.last.1;
                g.last = at;
            }
            _ => {
                let goes_on = before.is_some();
                let first = before.map_or(at, |e| (0.0, e.status["job"]["runTimeSec"].as_f64().unwrap_or(0.0)));
                // What stood still for a moment and goes on is the same run.
                self.going = Some(Going { file: file.into(), ran: goes_on, first, last: at });
            }
        }
    }

    fn alarm(&mut self, status: &Value, now: f64) {
        let alarm = &status["alarm"];
        let code = alarm["code"].as_u64();
        let one = json!({"code": alarm["code"], "text": alarm["text"], "at": now.round()});
        // The run ends in the alarm. One that goes on after it is a run that begins again.
        self.going = None;
        self.ending = None;
        let open = self.open;
        let last = self.list.back_mut().filter(|a| matches!(a.kind, "alarm" | "estop"));
        if let Some(a) = last {
            let seen = a.alarms.last().map_or(a.at, |l| l["at"].as_f64().unwrap_or(a.at));
            let known = a.alarms.iter().any(|l| l["code"] == alarm["code"] && l["text"] == alarm["text"]);
            if open == Some(a.number) || (a.kind == "estop" && now - seen < TOGETHER) {
                if !known {
                    a.alarms.push(one);
                }
                self.open = Some(a.number);
                return;
            }
        }
        let (kind, text) = if code == Some(ESTOP) {
            ("estop", "Emergency stop".to_string())
        } else {
            ("alarm", format!("Alarm: {}", alarm["text"].as_str().unwrap_or("see the machine")))
        };
        self.open = Some(self.add(Alert { number: 0, at: now, kind, text, status: status.clone(), alarms: vec![one] }));
    }

    /// What came after the cursor. Without one: what holds now, if anything does.
    fn after(&self, cursor: Option<u64>, now: f64) -> Vec<Value> {
        let wanted = |a: &&Alert| cursor.map_or(Some(a.number) == self.open, |c| a.number > c);
        self.list.iter().filter(wanted).map(|a| a.json(now)).collect()
    }
}

impl Session {
    /// Waits for the next alert after `cursor`, or answers at once with one that is there. Nothing yet is an answer too.
    pub fn wait_alert(self: &Arc<Self>, data: &Value) -> Res<Value> {
        let cursor = match &data["cursor"] {
            Value::Null => None,
            v => match v.as_u64() {
                Some(n) => Some(n),
                None => return value("cursor must be the number from the answer before"),
            },
        };
        let wait = match &data["seconds"] {
            Value::Null => 45.0,
            v => match v.as_f64().filter(|s| (0.0..=LONGEST).contains(s)) {
                Some(s) => s,
                None => return value(format!("seconds must be 0 to {LONGEST}")),
            },
        };
        self.watch();
        let begun = Instant::now();
        let start = {
            let s = self.state();
            if s.held {
                return value("Millroom was disconnected from the machine by hand. Press Connect in Millroom first");
            }
            // Never in contact since the start: there is nothing to wait for.
            if s.alerts.begun == 0 || (!s.linked && s.alerts.list.is_empty()) {
                return value(s.error.clone().unwrap_or_else(|| "There is no contact with the machine".into()));
            }
            cursor.unwrap_or(s.alerts.last)
        };
        let mut from = cursor;
        loop {
            {
                let mut s = self.state();
                let now = millroom_py::time::now();
                s.alerts.settle(now);
                let found = s.alerts.after(from, now);
                if !found.is_empty() || begun.elapsed().as_secs_f64() >= wait {
                    let status = s.status.as_ref().filter(|_| s.linked && s.error.is_none());
                    return Ok(json!({
                        "alerts": found, "nothing_yet": found.is_empty(), "cursor": s.alerts.last,
                        // Events between the old cursor and the start of this server were not seen.
                        "missed": cursor.is_some_and(|c| c < s.alerts.begun || s.alerts.list.front().is_some_and(|a| s.alerts.list.len() == KEPT && c + 1 < a.number)),
                        "now": {
                            "state": status.map_or("no contact", |v| word(v, "state")), "file": status.map(|v| v["job"]["file"].clone()),
                            "percent": status.map(|v| v["job"]["percent"].clone()), "run_time_s": status.map(|v| v["job"]["runTimeSec"].clone()),
                            "active_tool": status.map(|v| v["toolInSpindle"].clone()),
                        },
                    }));
                }
            }
            // What holds now was looked at once. From here on only what is new counts.
            from = Some(start);
            std::thread::sleep(Duration::from_millis(200));
            if self.state().linked {
                self.ask_status(SILENT);
            } else {
                self.watch();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: &str, percent: f64, time: f64) -> Value {
        json!({"connection": "connected", "state": state, "job": {"file": "a.nc", "percent": percent, "runTimeSec": time}, "toolInSpindle": 6})
    }

    fn alarm(code: u64) -> Value {
        let mut s = status("alarm", 42.0, 300.0);
        s["alarm"] = json!({"code": code, "text": format!("Alarm {code}")});
        s
    }

    /// The kinds that come of these statuses, one each second, and some time after them.
    fn kinds(all: &[Value]) -> Vec<&'static str> {
        let mut a = Alerts::default();
        for (n, s) in all.iter().enumerate() {
            a.see(s, 1000.0 + n as f64);
        }
        a.settle(5000.0);
        a.list.iter().map(|a| a.kind).collect()
    }

    #[test]
    fn the_end_of_a_program_is_told_apart() {
        let run = [status("ready", 0.0, 0.0), status("running", 0.0, 0.0), status("running", 60.0, 300.0)];
        let end = |last: Value| kinds(&[&run[..], &[last]].concat());
        assert_eq!(end(status("ready", 100.0, 500.0)), ["finished"]);
        assert_eq!(end(status("ready", 60.0, 300.0)), ["stopped"]);
        assert_eq!(end(status("ready", 0.0, 0.0)), ["rewound"]);
        assert_eq!(end(alarm(129)), ["estop"]);
        let near = [&run[..], &[status("running", 98.0, 490.0), status("ready", 0.0, 0.0)]].concat();
        assert_eq!(kinds(&near), ["ended"]);
        let all = [&run[..], &[status("running", 100.0, 500.0), status("ready", 0.0, 0.0)]].concat();
        assert_eq!(kinds(&all), ["finished"]);
    }

    /// Seen on the machine on 2026-12-29: three times "done" with the clock at 0, one of them just before the start.
    #[test]
    fn a_hundred_percent_with_the_clock_standing_still_is_no_end() {
        let before = [status("ready", 0.0, 12.0), status("running", 0.0, 12.0), status("running", 100.0, 0.0), status("ready", 100.0, 0.0)];
        assert_eq!(kinds(&before), [""; 0]);
        assert_eq!(kinds(&[status("running", 100.0, 2138.0), status("running", 100.0, 0.0), status("ready", 0.0, 0.0)]), [""; 0]);
        let cut = [status("running", 0.0, 0.0), status("running", 40.0, 1043.0), status("running", 99.0, 2130.0), status("ready", 100.0, 2138.0)];
        assert_eq!(kinds(&[&before[..], &cut].concat()), ["finished"]);
        // The same program once more: it begins with the time of the run before.
        let again = [status("running", 100.0, 2138.0), status("running", 0.0, 0.0), status("running", 100.0, 2138.0), status("ready", 100.0, 2138.0)];
        assert_eq!(kinds(&again), ["finished"]);
        // So short that it was seen running once only.
        assert_eq!(kinds(&[status("running", 0.0, 0.0), status("ready", 100.0, 1.0)]), ["finished"]);
    }

    #[test]
    fn a_tool_change_in_a_program_is_one_alert_and_no_end() {
        let mut change = status("waiting", 40.0, 200.0);
        change["waiting"] = json!({"reason": "tool_change"});
        let all = [status("running", 10.0, 50.0), status("running", 40.0, 200.0), status("waiting", 40.0, 200.0), change.clone(), change, status("ready", 40.0, 200.0), status("running", 40.0, 201.0), status("running", 100.0, 300.0), status("ready", 100.0, 300.0)];
        assert_eq!(kinds(&all), ["tool_change", "finished"]);
    }

    #[test]
    fn a_tool_change_typed_at_the_machine_ends_no_program() {
        let mut change = status("waiting", 42.0, 300.0);
        change["waiting"] = json!({"reason": "tool_change"});
        assert_eq!(kinds(&[status("ready", 42.0, 300.0), change, status("running", 42.0, 300.0), status("ready", 42.0, 300.0)]), ["tool_change"]);
    }

    #[test]
    fn the_alarms_after_an_estop_belong_to_it() {
        let mut a = Alerts::default();
        for (n, s) in [status("running", 1.0, 1.0), status("running", 42.0, 300.0), alarm(129), alarm(1), alarm(2), status("ready", 42.0, 300.0), alarm(3), alarm(3)].iter().enumerate() {
            a.see(s, 1000.0 + n as f64);
        }
        a.settle(5000.0);
        assert_eq!((a.list.len(), a.list[0].kind, a.list[0].alarms.len()), (1, "estop", 4));
        assert_eq!(a.list[0].json(5000.0)["percent"], 42.0);
        a.see(&status("ready", 42.0, 300.0), 1100.0);
        a.see(&alarm(156), 1200.0);
        assert_eq!((a.list.len(), a.list[1].kind), (2, "alarm"));
    }

    #[test]
    fn lost_contact_is_told_once() {
        let off = json!({"connection": "offline"});
        assert_eq!(kinds(&[off.clone(), status("running", 1.0, 1.0), off.clone(), off.clone(), status("running", 9.0, 9.0), status("ready", 100.0, 99.0)]), ["lost_contact", "finished"]);
    }

    #[test]
    fn a_cursor_misses_nothing() {
        let mut a = Alerts::default();
        a.see(&status("ready", 0.0, 0.0), 1000.0);
        let start = a.last;
        assert!(a.after(None, 0.0).is_empty() && a.after(Some(start), 0.0).is_empty());
        a.see(&alarm(130), 1001.0);
        a.see(&status("ready", 0.0, 0.0), 1002.0);
        a.see(&alarm(156), 1050.0);
        assert_eq!(a.after(Some(start), 0.0).len(), 2);
        assert_eq!(a.after(Some(start + 1), 0.0).len(), 1);
        assert_eq!(a.after(None, 0.0)[0]["alarms"][0]["code"], 156);
        assert!(a.after(Some(a.last), 0.0).is_empty());
    }
}
