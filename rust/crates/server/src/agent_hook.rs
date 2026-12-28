//! Agent hook: after job or NC creation, validate then mill-review. Reads Cursor, Codex or Claude hook JSON on
//! stdin. Never authorizes machining.
use crate::app::App;
use crate::job_hook::DRAFT_NAME;
use crate::util::{list, read, read_json, relative, resolve};
use millroom_py::{get_true, sha256, str, Res};
use regex::Regex;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static CREATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(scripts/mill\.py\s+draft|scripts/job_hook\.py|scripts\.mcp|--call\s+(draft_nc|run_job)|draft_nc|run_job|millroom\s+(mill\s+draft|job-hook))").unwrap()
});
static OUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"--out\s+(\S+)").unwrap());
static NC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\w./-]+\.(?:nc|ngc|tap)|[\w./-]*path\.nc\.draft\.txt|[\w./-]*source\.nc").unwrap()
});

fn strings<'a>(v: &'a Value, found: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => found.push(s),
        Value::Object(m) => m.values().for_each(|v| strings(v, found)),
        Value::Array(a) => a.iter().for_each(|v| strings(v, found)),
        _ => {}
    }
}

impl App {
    /// An NC file inside the project, outside its private folders.
    fn hook_nc(&self, path: &Path) -> Option<PathBuf> {
        let full = resolve(&self.root.join(path));
        let rel = full.strip_prefix(&self.root).ok()?;
        let named = full.file_name().is_some_and(|n| n == DRAFT_NAME || n == "source.nc");
        let suffix = full.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let is_nc = named || matches!(suffix.as_str(), "nc" | "ngc" | "tap");
        let private = rel.components().any(|c| c.as_os_str() == "private");
        (is_nc && !private && full.is_file()).then_some(full)
    }

    fn hook_paths(&self, payload: &Value) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut add = |path: &Path| {
            if let Some(full) = self.hook_nc(path).filter(|f| !paths.contains(f)) {
                paths.push(full);
            }
        };
        let mut texts = Vec::new();
        strings(payload, &mut texts);
        for text in texts {
            NC.find_iter(text).for_each(|m| add(m.as_str().as_ref()));
            if let Some(out) = OUT.captures(text).filter(|_| CREATE.is_match(text)) {
                add(&Path::new(&out[1]).join(DRAFT_NAME));
            }
        }
        let input = get_true(payload, "tool_input").or_else(|| get_true(payload, "arguments"));
        for (of, keys) in [
            (Some(payload), ["file_path", "path", "file", "nc"]),
            (input, ["path", "file_path", "file", "target_notebook"]),
        ] {
            for key in keys {
                if let Some(path) = of.and_then(|v| v.get(key)).and_then(Value::as_str) {
                    add(path.as_ref());
                }
            }
        }
        if let Some(command) = input.and_then(|v| v.get("command")).and_then(Value::as_str) {
            if let Some(out) = OUT.captures(command) {
                add(&Path::new(&out[1]).join(DRAFT_NAME));
            }
        }
        paths
    }

    fn already_reviewed(&self, nc: &Path, digest: &str) -> Option<Value> {
        let folder = nc.parent()?;
        ["review.json", "mill-review/review.json", "hook.json"].iter().map(|f| folder.join(f)).find_map(|file| {
            let data = read_json(&file).ok()?;
            let of = |key: &str| get_true(&data, key).or_else(|| get_true(&data["mill_review"], key)).cloned();
            (of("sha256")? == digest).then(|| {
                let status = of("status").filter(|s| s == "MANUAL REVIEW").unwrap_or_else(|| "BLOCKED".into());
                json!({
                    "status": status, "sha256": digest, "reused": true,
                    "out": file.parent().unwrap_or(folder).to_string_lossy(),
                })
            })
        })
    }

    fn hook_review(&self, nc: &Path) -> Res<Value> {
        let raw = read(nc)?;
        if let Some(known) = self.already_reviewed(nc, &sha256(&raw)) {
            return Ok(known);
        }
        let stem = nc.file_stem().unwrap_or_default().to_string_lossy().replace('.', "-");
        let folder = self.unique_hook_out(if stem.is_empty() { "nc" } else { &stem })?;
        let result = self.post_create_review(&raw, &folder, None, None, DRAFT_NAME, false)?;
        Ok(json!({
            "status": result["status"], "sha256": result["sha256"], "out": result["out"],
            "missing": result["missing"], "reused": false, "authorized": false,
        }))
    }

    /// The answer to one hook call.
    pub fn agent_hook(&self, input: &str) -> Res<Value> {
        let payload = if input.trim().is_empty() {
            json!({})
        } else {
            match millroom_py::loads(input.as_bytes()) {
                Ok(v) if v.is_object() => v,
                Ok(v) => json!({"value": v}),
                Err(_) => json!({"raw": input}),
            }
        };
        let mut results = Vec::new();
        for nc in self.hook_paths(&payload) {
            let mut reviewed = self.hook_review(&nc)?;
            reviewed["nc"] = relative(&nc, &self.root).into();
            results.push(reviewed);
        }
        let mut lines: Vec<String> = Vec::new();
        if !results.is_empty() {
            lines.push("Post-create hook ran basic validation, then mill-review.".into());
            lines.push("Result stays BLOCKED or MANUAL REVIEW. This cannot authorize machining.".into());
        }
        for row in &results {
            lines.push(format!("{} · digest {} · {}", str(&row["status"]), str(&row["sha256"]), str(&row["nc"])));
            let missing: Vec<String> = list(row, "missing").iter().take(12).map(str).collect();
            if !missing.is_empty() {
                lines.push(format!("Missing setup stays explicit: {}", missing.join(", ")));
            }
        }
        let summary = lines.join("\n");
        let mut out = json!({
            "additional_context": summary, "hook": "post-create-review", "authorized": false, "results": results,
        });
        if !summary.is_empty() {
            out["agent_message"] = summary.into();
        }
        Ok(out)
    }
}
