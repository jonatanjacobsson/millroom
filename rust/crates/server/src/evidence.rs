//! Operator notes next to F7 and F8 checks. They cannot authorize machining, Cycle Start or USB load,
//! and they do not update machine.json.
use crate::app::App;
use crate::db;
use millroom_py::{clip, str, strip, value, Res};
use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};

const DISCLAIMER: &str = "Recorded check values cannot authorize machining, Cycle Start, or USB load. \
                          Empty fields stay Missing. Notes do not update machine.json.";

fn cleaned(v: &Value, limit: usize) -> String {
    let text = if v.is_null() { String::new() } else { str(v) };
    let text: String = text.chars().filter(|c| !matches!(c, '\0'..='\x1f' | '\x7f')).collect();
    clip(strip(&text), limit).to_string()
}

impl App {
    fn evidence_db(&self) -> Res<Connection> {
        let con = self.db()?;
        con.execute_batch(
            "CREATE TABLE IF NOT EXISTS evidence (page TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, \
             PRIMARY KEY (page, key))",
        )
        .map_err(db::error)?;
        Ok(con)
    }

    fn evidence_load(&self) -> Res<Value> {
        let mut data = json!({
            "f7": {}, "f8": {}, "authorizes_machining": false, "authorizes_cycle_start": false,
            "authorizes_usb_load": false, "disclaimer": DISCLAIMER,
        });
        let con = self.evidence_db()?;
        let mut rows = con.prepare("SELECT page, key, value FROM evidence ORDER BY page, key").map_err(db::error)?;
        let rows = rows
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .map_err(db::error)?;
        for row in rows {
            let (page, key, text) = row.map_err(db::error)?;
            if matches!(page.as_str(), "f7" | "f8") && !key.is_empty() && !text.is_empty() {
                data[page.as_str()][key.as_str()] = text.into();
            }
        }
        Ok(data)
    }

    pub fn evidence(&self, data: Option<&Value>) -> Res<Value> {
        let Some(data) = data else { return self.evidence_load() };
        let page = match data.get("page").and_then(Value::as_str) {
            Some(p @ ("f7" | "f8")) => p,
            _ => return value("Evidence page must be f7 or f8"),
        };
        let mut incoming = data.get("values").cloned().unwrap_or(Value::Null);
        if incoming.is_null() {
            if let Some(key) = data.get("key") {
                let mut one = Map::new();
                one.insert(cleaned(key, usize::MAX), data.get("value").cloned().unwrap_or_else(|| "".into()));
                incoming = Value::Object(one);
            }
        }
        let Value::Object(incoming) = incoming else {
            return value("Evidence values must be an object");
        };
        let mut entries: Vec<(String, String)> = Vec::new();
        for (key, text) in &incoming {
            let key = cleaned(&Value::from(key.as_str()), 200);
            if key.is_empty() {
                continue;
            }
            let text = cleaned(text, 240);
            match entries.iter_mut().find(|(k, _)| *k == key) {
                Some(e) => e.1 = text,
                None => entries.push((key, text)),
            }
        }
        {
            let mut con = self.evidence_db()?;
            let tx = con.transaction().map_err(db::error)?;
            for (key, text) in &entries {
                if text.is_empty() {
                    tx.execute("DELETE FROM evidence WHERE page=? AND key=?", params![page, key])
                } else {
                    tx.execute(
                        "INSERT INTO evidence(page, key, value) VALUES (?,?,?) \
                         ON CONFLICT(page, key) DO UPDATE SET value=excluded.value",
                        params![page, key, text],
                    )
                }
                .map_err(db::error)?;
            }
            tx.commit().map_err(db::error)?;
        }
        let mut stored = self.evidence_load()?;
        stored["saved_page"] = page.into();
        let mut keys: Vec<String> = entries.into_iter().map(|(k, _)| k).collect();
        keys.sort();
        stored["saved_keys"] = keys.into();
        Ok(stored)
    }
}
