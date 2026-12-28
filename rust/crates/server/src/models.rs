//! Starts the 3D model loop in the background for the MCP tools run_model and model_status.
//!
//! The loop (model_loop.rs) runs as a process of its own, so it outlives the MCP server that started it. This module
//! only starts it, reads its files under out/loop/NAME and answers briefly. Nothing here authorizes machining.
use crate::app::App;
use crate::archive::index;
use crate::util::{mkdirs, read_json, read_text, write};
use millroom_py::{clip, dumps, get_true, os_error, str, strip, time::now, truthy, value, Res};
use serde_json::{json, Value};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn loop_name(v: Option<&Value>) -> Res<String> {
    let name: String = v.filter(|v| truthy(v)).map(str).unwrap_or_default();
    let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    if name.is_empty() { value("A loop id is letters and digits") } else { Ok(name) }
}

fn alive(pid: i32) -> bool {
    pid > 0
        && std::fs::read(format!("/proc/{pid}/cmdline"))
            .is_ok_and(|raw| String::from_utf8_lossy(&raw).contains("model_loop"))
}

impl App {
    fn loops(&self) -> PathBuf {
        std::env::var_os("MILLROOM_LOOP_DIR")
            .filter(|p| !p.is_empty())
            .map_or_else(|| self.root.join("out/loop"), PathBuf::from)
    }

    pub fn run_model(&self, args: &Value) -> Res<Value> {
        let plan = match args.get("plan") {
            Some(Value::String(path)) => read_json(path.as_ref())?,
            Some(plan) => plan.clone(),
            None => Value::Null,
        };
        if !plan.is_object() {
            return Ok(json!({
                "started": false, "status": "NEEDS INPUT",
                "missing": ["plan (part, mode, stock, tolerance_mm, tools, setups) or a model_path that model_plan can plan"],
                "note": "Keep missing setup explicit. Ask the user for the stock, the tools and the tolerance.",
            }));
        }
        let name = loop_name(plan["part"].get("name"))?;
        let base = self.loops();
        let folder = base.join(&name);
        if folder.join("state.json").exists() {
            let mut state = self.model_status(&json!({"id": name}))?;
            if state["status"] == "running" {
                state["started"] = false.into();
                state["note"] = "This loop is already running. Poll model_status.".into();
                return Ok(state);
            }
        }
        mkdirs(&folder)?;
        let file = folder.join("plan.in.json");
        write(&file, dumps(&plan))?;
        let count = |key: &str, default: i64| get_true(args, key).map_or(Ok(default), index).map(|n| n.to_string());
        let program = std::env::current_exe().map_err(|e| os_error(&e, "millroom".as_ref()))?;
        let mut command = Command::new(&program);
        // `alive` finds the process by the text model_loop.
        command.arg("--root").arg(&self.root).args(["model_loop", "run"]).arg(&file).arg("--out").arg(&base);
        command.args(["--threads", &count("threads", 2)?, "--rounds", &count("rounds", 8)?]);
        if get_true(args, "coarse").is_some() {
            command.arg("--coarse");
        }
        let log = folder.join("run.log");
        let opened = std::fs::OpenOptions::new().append(true).create(true).open(&log);
        let out = opened.map_err(|e| os_error(&e, &log))?;
        let err = out.try_clone().map_err(|e| os_error(&e, &log))?;
        command.current_dir(&self.root).stdin(Stdio::null()).stdout(out).stderr(err);
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                libc::nice(10);
                Ok(())
            })
        };
        let mut child = command.spawn().map_err(|e| os_error(&e, &program))?;
        write(&folder.join("run.pid"), child.id().to_string())?;
        std::thread::spawn(move || child.wait());
        Ok(json!({
            "started": true, "id": name, "status": "running", "authorizes_machining": false,
            "note": "Running in the background. Call model_status with this id until it says finished, then read answer and questions.",
        }))
    }

    pub fn model_status(&self, args: &Value) -> Res<Value> {
        let name = loop_name(args.get("id"))?;
        let folder = self.loops().join(&name);
        if !folder.is_dir() {
            return value(format!("Unknown loop {name}"));
        }
        if get_true(args, "stop").is_some() {
            write(&folder.join("STOP"), "stop")?;
        }
        let saved = read_json(&folder.join("state.json")).unwrap_or_else(|_| json!({}));
        let pid = read_text(&folder.join("run.pid")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        let file = folder.join("result.json");
        let result = if file.exists() && get_true(&saved, "done").is_some() { Some(read_json(&file)?) } else { None };
        let state = if result.as_ref().is_some_and(truthy) {
            "finished"
        } else if alive(pid) {
            "running"
        } else if saved["status"] == "stopped" {
            "stopped"
        } else {
            "interrupted"
        };
        let rounds: Vec<Value> = crate::util::list(&saved, "rounds")
            .iter()
            .map(|r| {
                json!({"round": r.get("round"), "findings": r.get("findings"),
                       "deviation_mm": r.get("deviation_mm"), "kept": r.get("kept")})
            })
            .collect();
        let mut out = json!({
            "id": name, "status": state, "rounds": rounds[rounds.len().saturating_sub(8)..],
            "round_count": rounds.len(), "authorizes_machining": false,
        });
        let log = folder.join("run.log");
        if state == "running" && log.exists() {
            let text = String::from_utf8_lossy(&crate::util::read(&log)?).into_owned();
            out["last_line"] = clip(strip(&text).lines().last().unwrap_or(""), 200).into();
        }
        match result.filter(truthy) {
            Some(result) => {
                for k in ["answer", "reason", "best_round", "deviation_mm", "tolerance_mm", "estimated_seconds", "note"] {
                    out[k] = result.get(k).cloned().unwrap_or_default();
                }
                out["questions"] = get_true(&result, "questions").cloned().unwrap_or_else(|| json!([]));
            }
            None if state != "running" => {
                out["note"] = "The loop is not running and has no final answer. Call run_model with the same plan to \
                               resume it; nothing is clean."
                    .into();
            }
            None => {}
        }
        out["checked_at"] = now().into();
        Ok(out)
    }
}
