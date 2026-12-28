//! `out/workshop.sqlite`, the same tables as the Python app.
use crate::app::App;
use crate::util::mkdirs;
use millroom_py::{dumps, loads, Kind, PyError, Res};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::time::Duration;

pub fn error(e: rusqlite::Error) -> PyError {
    PyError::new(Kind::Os, e.to_string())
}

impl App {
    pub fn db(&self) -> Res<Connection> {
        let folder = self.root.join("out");
        mkdirs(&folder)?;
        let con = Connection::open(folder.join("workshop.sqlite")).map_err(error)?;
        con.busy_timeout(Duration::from_secs(5)).map_err(error)?;
        Ok(con)
    }

    fn items(&self) -> Res<Connection> {
        let con = self.db()?;
        con.execute_batch("CREATE TABLE IF NOT EXISTS items (id INTEGER PRIMARY KEY, category TEXT, body TEXT)")
            .map_err(error)?;
        Ok(con)
    }

    /// Records of `/api/tools` or `/api/jobs`, newest first.
    pub fn saved(&self, category: &str) -> Res<Value> {
        let con = self.items()?;
        let mut rows = con.prepare("SELECT id,body FROM items WHERE category=? ORDER BY id DESC").map_err(error)?;
        let rows =
            rows.query_map([category], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).map_err(error)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, body) = row.map_err(error)?;
            out.push(json!({"id": id, "data": loads(body.as_bytes())?}));
        }
        Ok(out.into())
    }

    pub fn save(&self, category: &str, data: Value) -> Res<Value> {
        let con = self.items()?;
        con.execute("INSERT INTO items(category,body) VALUES (?,?)", params![category, dumps(&data)]).map_err(error)?;
        Ok(json!({"id": con.last_insert_rowid(), "data": data}))
    }
}
