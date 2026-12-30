//! The runs at the machine: which program, how long it cut and waited, and how it ended. Made from the status answers
//! that Millroom gets anyway. It only listens, and it does not know of runs while nobody asks the controller.
use crate::app::App;
use millroom_py::time::now;
use millroom_py::{sha256, Res};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

/// Longer than this without an answer is told in the history, seconds.
const GAP: f64 = 30.0;
/// The controller is asked this long after the last page did, so that a run that starts then is seen too.
const LINGER: f64 = 1800.0;
const SHOWN: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub file: String,
    pub digest: Option<String>,
    pub started: f64,
    /// Seconds with the clock of the program going, and seconds standing still or waiting for the operator.
    pub cut: f64,
    pub waited: f64,
    pub unseen: f64,
    pub progress: i64,
    /// Seen for the first time when it was already under way.
    pub joined: bool,
    /// The clock of the program was seen going. V6 says 100 % for some seconds before a start, with the clock still.
    ran: bool,
    clock: i64,
    seen: f64,
}

impl Run {
    fn json(&self, state: &str) -> Value {
        let whole = |v: f64| v.round() as i64;
        json!({
            "file": self.file, "digest": self.digest, "started": whole(self.started), "cut_s": whole(self.cut), "waited_s": whole(self.waited),
            "unseen_s": whole(self.unseen), "progress": self.progress, "joined": self.joined, "state": state,
        })
    }
}

/// Whether the clock went on and was not set back. It is one byte and begins again after 255.
fn forward(before: i64, clock: i64, passed: f64) -> bool {
    let went = (clock - before).rem_euclid(256) as f64;
    passed > 200.0 || (went > 0.0 && went <= passed + 3.0)
}

/// One status answer. Gives the run that goes on now, and the one that ended with how it ended.
pub fn follow(run: Option<Run>, status: &Value, now: f64) -> (Option<Run>, Option<(Run, &'static str)>) {
    let number = |k: &str| status[k].as_i64().unwrap_or(0);
    let (progress, clock) = (number("progress"), number("clock_s"));
    let file = status["file"].as_str().unwrap_or("");
    let active = number("active") == 2;
    // the percent goes back to 0 some seconds after the end
    let ended = |r: Run| match r.progress >= 100 {
        true => r.ran.then_some((r, "finished")),
        false => Some((r, "stopped")),
    };
    let Some(mut r) = run else {
        if !active || file.is_empty() {
            return (None, None);
        }
        let new = Run { file: file.into(), digest: None, started: now, cut: 0.0, waited: 0.0, unseen: 0.0, progress, joined: progress > 3, ran: false, clock, seen: now };
        return (Some(new), None);
    };
    if active && (file != r.file || progress < r.progress - 1) {
        let new = follow(None, status, now).0;
        return (new, ended(r));
    }
    let passed = (now - r.seen).max(0.0);
    if passed > GAP {
        r.unseen += passed;
    }
    if !active {
        r.progress = r.progress.max(progress);
        r.ran |= file == r.file && forward(r.clock, clock, passed);
        return (None, ended(r));
    }
    r.ran |= forward(r.clock, clock, passed);
    if number("prompt") == 0 || (clock == r.clock && passed > 0.0) {
        r.waited += passed;
    } else {
        r.cut += passed;
    }
    (r.progress, r.clock, r.seen) = (r.progress.max(progress), clock, now);
    (Some(r), None)
}

#[derive(Default)]
pub struct Runs {
    going: Mutex<Option<Run>>,
    asked: Mutex<f64>,
}

impl App {
    /// Called with every answer about the controller. A failure to write the history never hides the answer.
    pub fn watch_run(&self, link: &Value) {
        if link["connected"] != true || !link["status"].is_object() || link["quiet_s"].as_f64().is_some_and(|q| q > 4.0) {
            return;
        }
        let mut going = self.runs.going.lock().unwrap_or_else(|e| e.into_inner());
        let new = going.is_none();
        let (mut next, ended) = follow(going.take(), &link["status"], now());
        if let Some(r) = next.as_mut().filter(|_| new || ended.is_some()) {
            r.digest = self.kept_digest(&r.file);
        }
        *going = next;
        if let Some((r, state)) = ended {
            if let Err(e) = self.save("runs", r.json(state)) {
                eprintln!("The run of {} is not in the history · {}", r.file, e.text());
            }
        }
    }

    fn kept_digest(&self, file: &str) -> Option<String> {
        let kept = self.controller.kept(file, &|source| self.series_find(source)).ok()?;
        kept["source"].as_str().map(|s| sha256(s.as_bytes())[..16].to_string())
    }

    /// GET /api/runs: the run that goes on, and the earlier ones, newest first.
    pub fn run_history(&self) -> Res<Value> {
        let rows = self.saved("runs")?;
        let rows: Vec<Value> = rows.as_array().into_iter().flatten().map(|r| r["data"].clone()).collect();
        let going = self.runs.going.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|r| r.json("running"));
        // the time of the last whole run of exactly this program
        let before = going.as_ref().and_then(|g| rows.iter().find(|r| usual(r, g))).map(|r| r["cut_s"].clone());
        Ok(json!({"now": going, "before_s": before, "runs": rows.into_iter().take(SHOWN).collect::<Vec<_>>()}))
    }

    pub fn page_asked(&self) {
        *self.runs.asked.lock().unwrap_or_else(|e| e.into_inner()) = now();
    }

    /// Asks on when no page does: every 5 s while a program runs, every 10 s for a while after the last page.
    pub fn keep_watching(&self) {
        loop {
            let going = self.runs.going.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|r| r.seen);
            std::thread::sleep(Duration::from_secs(if going.is_some() { 5 } else { 10 }));
            let asked = *self.runs.asked.lock().unwrap_or_else(|e| e.into_inner());
            if now() - asked < 4.0 || (going.is_none() && now() - asked > LINGER) || self.controller.snapshot()["connected"] != true {
                continue;
            }
            self.watch_run(&self.controller.refresh());
        }
    }
}

fn usual(old: &Value, going: &Value) -> bool {
    old["state"] == "finished" && old["joined"] == false && old["unseen_s"] == 0 && old["digest"].is_string() && old["digest"] == going["digest"]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(active: i64, progress: i64, clock: i64, prompt: i64) -> Value {
        json!({"active": active, "progress": progress, "clock_s": clock % 256, "prompt": prompt, "file": "088-01-a.nc"})
    }

    #[test]
    fn a_run_is_timed_without_its_waits_and_told_apart_from_a_stopped_one() {
        let mut run = None;
        let mut step = |s: Value, t: f64| {
            let (next, ended) = follow(run.take(), &s, t);
            run = next;
            ended
        };
        assert!(step(status(0, 0, 0, 1), 0.0).is_none());
        for t in 1..=400 {
            // from 100 to 160 the machine waits for the operator
            let clock = if t < 100 { t } else { (t - 60).max(100) };
            assert!(step(status(2, t / 4, clock, ((100..160).contains(&t)) as i64 ^ 1), t as f64).is_none());
        }
        let (r, state) = step(status(0, 0, 0, 1), 401.0).unwrap();
        assert_eq!((state, r.joined, r.unseen), ("finished", false, 0.0));
        assert!((r.cut - 339.0).abs() <= 2.0 && (r.waited - 60.0).abs() <= 2.0, "{r:?}");
        step(status(2, 50, 7, 1), 500.0);
        step(status(2, 51, 60, 1), 560.0);
        let (r, state) = step(status(0, 0, 0, 1), 561.0).unwrap();
        assert_eq!((state, r.joined, r.unseen), ("stopped", true, 60.0));
        // started again before anyone saw it end
        step(status(2, 80, 7, 1), 600.0);
        assert_eq!(step(status(2, 1, 1, 1), 610.0).unwrap().1, "stopped");
    }

    /// As seen on 2026-12-29: V6 says 100 % and running for ten seconds before the start. That is no run.
    #[test]
    fn a_hundred_percent_before_the_start_is_not_in_the_history() {
        let mut run = None;
        let mut step = |s: Value, t: f64| {
            let (next, ended) = follow(run.take(), &s, t);
            run = next;
            ended
        };
        assert!(step(status(2, 100, 90, 1), 0.0).is_none());
        assert!(step(status(2, 100, 0, 1), 5.0).is_none());
        assert!(step(status(2, 100, 0, 1), 10.0).is_none());
        assert!(step(status(2, 0, 0, 1), 15.0).is_none());
        for t in 1..=10 {
            assert!(step(status(2, t * 10, t * 5, 1), (15 + t * 5) as f64).is_none());
        }
        let (r, state) = step(status(0, 100, 50, 1), 70.0).unwrap();
        assert_eq!((state, r.joined, r.cut), ("finished", false, 50.0));
        assert!(step(status(2, 100, 50, 1), 80.0).is_none());
        assert!(step(status(0, 100, 0, 1), 85.0).is_none());
    }
}
