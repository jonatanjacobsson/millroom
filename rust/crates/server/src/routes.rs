//! `workshop.api`: one JSON answer per route. `data` is None for GET.
use crate::app::App;
use crate::util::{mkdirs, read_json, write};
use crate::workshop::valid_tool;
use millroom_model::machine;
use millroom_py::{strip, value, Res};
use serde_json::Value;
use std::sync::Arc;

/// An answer; a large archive replay is shared with the cache instead of copied.
pub enum Reply {
    Own(Value),
    Shared(Arc<Value>),
    /// JSON text.
    Text(String),
}

/// `route == base` or below it.
fn under(route: &str, base: &str) -> bool {
    route.strip_prefix(base).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

impl App {
    pub fn api(&self, route: &str, data: Option<&Value>) -> Res<Reply> {
        if let (Some(rest), None) = (route.strip_prefix("/api/archive"), data) {
            if rest.is_empty() {
                return self.archive_catalog().map(Reply::Own);
            }
            return match rest.strip_prefix('/').filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
                Some(n) => self.archive_load(n.parse().unwrap_or(i64::MAX)).map(Reply::Shared),
                None => value("Invalid archive route"),
            };
        }
        if let ("/api/stock", Some(d)) = (route, data) {
            return self.handle_stock(d);
        }
        self.answer(route, data).map(Reply::Own)
    }

    fn answer(&self, route: &str, data: Option<&Value>) -> Res<Value> {
        match (route, data) {
            ("/api/bench", None) => self.bench_list(),
            ("/api/cad", None) => Ok(self.detect()),
            ("/api/profile", None) => self.profile(),
            ("/api/front", Some(_)) => Ok(self.show_window()),
            ("/api/connect", _) => self.connect(data),
            ("/api/machine", _) => self.machine(data),
            ("/api/measures", _) => self.measures(data),
            ("/api/measured", None) => self.json("docs/machine-measured.json"),
            ("/api/playbook", _) => self.playbook_request(data, None),
            ("/api/evidence", _) => self.evidence(data),
            ("/api/review", Some(d)) => self.review_job(d),
            ("/api/path", Some(d)) => match d.get("source").and_then(Value::as_str) {
                Some(s) if !strip(s).is_empty() => self.path_only(s),
                _ => value("Empty program"),
            },
            ("/api/export", Some(d)) => self.export(d),
            ("/api/mcp", _) => self.mcp_feed(data),
            ("/api/handoff", Some(d)) => self.handoff_prepare(d),
            ("/api/handoff/send", Some(d)) => self.handoff_send(d),
            ("/api/cutters", d) => cutters(d),
            ("/api/runs", None) => self.run_history(),
            ("/api/offcuts", d) => self.offcuts(d),
            ("/api/insight", Some(d)) => match d.get("source").and_then(Value::as_str) {
                Some(s) if !strip(s).is_empty() => self.insight(s),
                _ => value("Empty program"),
            },
            ("/api/probe", Some(d)) => millroom_inspect::probe::handle(d),
            ("/api/live", None) => Ok(self.live.snapshot()),
            ("/api/live", Some(d)) => self.live.publish(d),
            ("/api/tools", _) => self.tools(data),
            ("/api/jobs", None) => self.saved(route),
            ("/api/jobs", Some(d)) => self.save(route, self.review_job(d)?),
            _ if route.starts_with("/api/render/") && data.is_none() => self.render_route(route),
            _ if under(route, "/api/series") => self.series(route, data),
            ("/api/controller/tools/plan" | "/api/controller/tools/write", Some(d)) => {
                let profile = self.profile()?;
                self.controller.change_tools(route, d, profile["controller"].as_str().unwrap_or(""))
            }
            ("/api/controller/alerts", Some(d)) => {
                // Somebody waits for the run, so it is followed for the history too.
                self.page_asked();
                let answer = self.controller.wait_alert(d)?;
                self.page_asked();
                Ok(answer)
            }
            _ if under(route, "/api/link") => self.link_route(route, data),
            _ if route.starts_with("/api/controller") => {
                self.before_controller(route, data);
                let answer = self.controller.handle(route, data, &|source| self.series_find(source))?;
                if matches!((route, data), ("/api/controller" | "/api/controller/status", None)) {
                    self.page_asked();
                    self.watch_run(&answer);
                }
                if route == "/api/controller/connect" && machine::is_installed(&self.root) {
                    if let (true, Some(host)) = (answer["connected"] == true, answer["host"].as_str()) {
                        mkdirs(&self.root.join("out"))?;
                        write(&self.root.join(crate::app::CONTROLLER_AT), host)?;
                    }
                }
                Ok(answer)
            }
            _ if route.starts_with("/api/cameras") => millroom_inspect::cameras::handle(route, data),
            _ if under(route, "/api/validate") => self.validate_route(route, data),
            _ => value("Unknown route"),
        }
    }

    /// POST /api/review
    pub fn review_job(&self, job: &Value) -> Res<Value> {
        self.review_analysis(self.analyze(job, &self.profile()?, None)?, None)
    }

    pub fn tools(&self, data: Option<&Value>) -> Res<Value> {
        match data {
            None => self.saved("/api/tools"),
            Some(tool) => {
                let tool = millroom_cutters::from_codes(tool).or_else(value)?;
                valid_tool(&tool, true)?;
                self.save("/api/tools", tool)
            }
        }
    }

    fn bench_list(&self) -> Res<Value> {
        let mut files: Vec<_> = std::fs::read_dir(self.root.join("out/bench"))
            .map(|rows| rows.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        files.retain(|p| {
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            p.extension().is_some_and(|e| e == "json") && stem.bytes().all(|b| b.is_ascii_alphanumeric())
        });
        files.sort();
        files.iter().map(|p| read_json(p)).collect::<Res<Vec<_>>>().map(Value::from)
    }
}

/// The cutter library, or one tool with its outline and start speeds for a material.
pub fn cutters(data: Option<&Value>) -> Res<Value> {
    let empty = Value::Object(Default::default());
    if data.is_some_and(|d| !d["tool"].is_object()) {
        return value("tool must be an object");
    }
    millroom_cutters::answer(data.unwrap_or(&empty)).or_else(value)
}
