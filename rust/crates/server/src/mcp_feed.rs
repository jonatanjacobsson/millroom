//! MCP sessions and activity as reported by the MCP server process. In memory only: it cannot review,
//! load or start anything.
use crate::app::App;
use millroom_py::{clip, get, str, time::now, truthy, value, Res};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::Mutex;

const STALE_AFTER: f64 = 16.0;
const MAX_SESSIONS: usize = 20;
const MAX_ACTIVITY: usize = 60;

/// Sessions by name, oldest first, and the latest calls.
type Known = (Vec<(String, Value)>, VecDeque<Value>);

#[derive(Default)]
pub struct Feed(Mutex<Known>);

fn text(data: &Value, key: &str, limit: usize) -> Option<String> {
    get(data, key).map(str).filter(|s| !s.is_empty()).map(|s| clip(&s, limit).to_string())
}

impl App {
    pub fn mcp_feed(&self, data: Option<&Value>) -> Res<Value> {
        let Some(data) = data else { return Ok(self.feed_state()) };
        let event = data.get("event").and_then(Value::as_str).unwrap_or("");
        let key = match text(data, "session", 80) {
            Some(key) if matches!(event, "hello" | "heartbeat" | "call" | "bye") => key,
            _ => return value("Unknown MCP report"),
        };
        let now = now();
        let mut feed = self.feed.0.lock().unwrap_or_else(|e| e.into_inner());
        let (sessions, activity) = &mut *feed;
        let old = sessions.iter().position(|(k, _)| *k == key).map(|i| sessions.remove(i).1);
        let mut row = old.unwrap_or_else(|| json!({"since": now, "calls": 0}));
        row["client"] = text(data, "client", 80).unwrap_or_else(|| "Unnamed client".into()).into();
        row["version"] = text(data, "version", 40).into();
        row["host"] = text(data, "host", 80).into();
        row["root"] = text(data, "root", 300).into();
        row["seen"] = now.into();
        row["closed"] = (event == "bye").into();
        if event == "call" {
            row["calls"] = (row["calls"].as_u64().unwrap_or(0) + 1).into();
            activity.push_front(json!({
                "at": now,
                "client": row["client"],
                "tool": text(data, "tool", 60).unwrap_or_else(|| "unknown".into()),
                "status": text(data, "status", 60),
                "title": text(data, "title", 200),
                "detail": text(data, "detail", 300),
                "ok": data.get("ok") != Some(&Value::Bool(false)),
                "ms": data.get("ms").filter(|v| v.is_i64() || v.is_u64() || v.is_boolean()),
            }));
            activity.truncate(MAX_ACTIVITY);
        }
        sessions.push((key, row));
        if sessions.len() > MAX_SESSIONS {
            sessions.remove(0);
        }
        Ok(json!({"recorded": true}))
    }

    fn current_job(&self) -> Value {
        let live = self.live.snapshot();
        let job = &live["job"];
        if !truthy(job) {
            return Value::Null;
        }
        json!({
            "title": job.get("brief"),
            "status": live["status"],
            "synthetic": job.get("synthetic").is_some_and(truthy),
            "sha256": live["mill_review"].get("sha256"),
            "updated": live["updated"],
        })
    }

    fn feed_state(&self) -> Value {
        let now = now();
        let (mut sessions, activity) = {
            let feed = self.feed.0.lock().unwrap_or_else(|e| e.into_inner());
            (feed.0.iter().rev().map(|(_, row)| row.clone()).collect::<Vec<_>>(), feed.1.clone())
        };
        let mut connected = 0;
        for s in &mut sessions {
            let on = s["closed"] == false && now - s["seen"].as_f64().unwrap_or(0.0) < STALE_AFTER;
            connected += on as u32;
            s["connected"] = on.into();
        }
        json!({
            "now": now,
            "connected": connected,
            "sessions": sessions,
            "activity": activity,
            "job": self.current_job(),
            "note": "Reported by the MCP server process. Kept until this app restarts.",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_that_has_been_silent_is_not_connected() {
        let app = App::new(std::env::temp_dir().join("millroom-feed-test"), false);
        app.mcp_feed(Some(&json!({"event": "heartbeat", "session": "a"}))).unwrap();
        assert_eq!(app.feed_state()["connected"], 1);
        let last_seen = |ago: f64| app.feed.0.lock().unwrap().0[0].1["seen"] = (now() - ago).into();
        last_seen(STALE_AFTER - 2.0);
        assert_eq!(app.feed_state()["connected"], 1);
        last_seen(STALE_AFTER + 1.0);
        let state = app.feed_state();
        assert_eq!((&state["connected"], &state["sessions"][0]["connected"]), (&json!(0), &json!(false)));
        app.mcp_feed(Some(&json!({"event": "heartbeat", "session": "a"}))).unwrap();
        assert_eq!(app.feed_state()["connected"], 1);
    }
}
