//! In-memory live preview for the open pages. Not machine control.
use millroom_py::{get, get_true, time::now, truthy, value, Res};
use serde_json::{json, Value};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub struct Live {
    state: Mutex<Value>,
    changed: Condvar,
}

impl Default for Live {
    fn default() -> Self {
        Live {
            state: Mutex::new(json!({
                "seq": 0, "updated": null, "origin": null, "job": null, "source": null, "report": null,
                "mill_review": null, "model": null, "status": null,
                "note": "No MCP preview yet. Preview cannot authorize machining.",
            })),
            changed: Condvar::new(),
        }
    }
}

fn seq(state: &Value) -> u64 {
    state["seq"].as_u64().unwrap_or(0)
}

impl Live {
    fn lock(&self) -> std::sync::MutexGuard<'_, Value> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> Value {
        self.lock().clone()
    }

    pub fn publish(&self, data: &Value) -> Res<Value> {
        if !data.is_object() {
            return value("Live preview needs a JSON object");
        }
        let Some(job) = data.get("job").filter(|j| j.is_object()) else {
            return value("Live preview needs a job");
        };
        let mut job = job.clone();
        if job.get("fixtures").is_none() {
            job["fixtures"] = json!([]);
        }
        let source = get_true(data, "source").or_else(|| get(&job, "source")).cloned().unwrap_or(Value::Null);
        if !(source.is_null() || source.is_string()) {
            return value("Live preview source must be text");
        }
        let object = |key: &str| data.get(key).filter(|v| v.is_object());
        let status = get_true(data, "status")
            .or_else(|| object("report").and_then(|r| get_true(r, "status")))
            .or_else(|| object("mill_review").and_then(|r| get(r, "status")))
            .or_else(|| get(data, "status"));
        // Anything but MANUAL REVIEW is shown as BLOCKED.
        let status = status.map(|s| if s == "MANUAL REVIEW" { "MANUAL REVIEW" } else { "BLOCKED" });
        let mut state = self.lock();
        let next = json!({
            "seq": seq(&state) + 1,
            "updated": now(),
            "origin": get_true(data, "origin").cloned().unwrap_or_else(|| "mcp".into()),
            "job": job,
            "source": source,
            "report": object("report"),
            "mill_review": object("mill_review"),
            "model": data.get("model").filter(|m| truthy(m)),
            "status": status,
            "note": get_true(data, "note").cloned().unwrap_or_else(|| {
                "MCP live preview. BLOCKED or MANUAL REVIEW only. Preview cannot authorize machining.".into()
            }),
        });
        *state = next.clone();
        self.changed.notify_all();
        Ok(next)
    }

    /// The state once it is newer than `last`, or None after the timeout.
    pub fn wait(&self, last: u64, timeout: Duration) -> Option<Value> {
        let end = Instant::now() + timeout;
        let mut state = self.lock();
        while seq(&state) <= last {
            let left = end.checked_duration_since(Instant::now())?;
            state = self.changed.wait_timeout(state, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        Some(state.clone())
    }
}

pub fn seq_of(state: &Value) -> u64 {
    seq(state)
}
