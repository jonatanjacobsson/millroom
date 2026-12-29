//! Post-create review hook. Validate first, then mill-review exact NC bytes.
//!
//! Hooks cannot authorize machining. Status stays BLOCKED or MANUAL REVIEW.
use crate::app::App;
use crate::util::{decode_sig, list, mkdirs, read, read_json, relative, unique_dir, write};
use crate::validate_loop::{line_of, Covered, COLLISION_TEXT};
use millroom_draft::{group_findings, program_from, svg};
use millroom_py::{
    dumps_as, get, get_true, json::INDENT_SORTED, number, repr, sha256, split_lines, str, strip, time::stamp, truthy,
    value, Kind, PyError, Res,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const JOB_FIELDS: [&str; 4] = ["material", "stock", "fixtures", "tool"];
const TOOL_FIELDS: [&str; 7] = ["name", "diameter", "flute", "stickout", "holder", "rpm_limit", "center_cut"];
const PROGRAM_FIELDS: [&str; 4] = ["source", "rectangle", "shape", "operations"];
const RECT_FIELDS: [&str; 10] =
    ["x", "y", "width", "height", "depth", "stepdown", "clearance", "rpm", "feed", "plunge"];
const NOTE: &str = "Post-create hook completed validation, then mill-review. \
                    BLOCKED or MANUAL REVIEW cannot authorize machining.";
const STEP_NOTE: &str = "The router plate, Z reach, collet nut and router body against stock and fixture boxes are \
    checked by workshop.analyze (web/setup-geometry.json); this step adds paths by shape, rapid models and the tool \
    assembly by sweep. The router body is taken as unbounded upward. The dust boot is handled by the operator by hand \
    and is not part of this check.";
pub const DRAFT_NAME: &str = "path.nc.draft.txt";

/// A bare rectangle is a job as well. None for anything but an object.
pub fn normalize_job(data: &Value) -> Option<Value> {
    if !data.is_object() {
        return None;
    }
    let has = |k: &&str| data.get(*k).is_some();
    let bare = !PROGRAM_FIELDS.iter().chain(&JOB_FIELDS).any(has) && RECT_FIELDS.iter().all(has);
    if bare {
        return Some(json!({"rectangle": data}));
    }
    let source = data.get("source").and_then(Value::as_str).unwrap_or("");
    Some(match data.get("tools") {
        None if !data["tool"].is_object() => data.clone(),
        _ => crate::program_cutters::resolve(data, source).0,
    })
}

pub fn missing_job_fields(job: &Value) -> Vec<String> {
    let Some(job) = normalize_job(job) else { return vec!["job".into()] };
    let mut missing: Vec<String> = Vec::new();
    if get_true(&job, "material").is_none_or(|m| strip(&str(m)).is_empty()) {
        missing.push("material".into());
    }
    if !job.get("stock").and_then(Value::as_array).is_some_and(|s| s.len() == 6) {
        missing.push("stock".into());
    }
    if job.get("fixtures").is_some_and(|f| !f.is_array()) {
        missing.push("fixtures".into());
    }
    match job.get("tool").filter(|t| t.is_object()) {
        None => missing.push("tool".into()),
        Some(tool) => {
            let absent = |k: &&&str| get(tool, k).is_none_or(|v| v == "");
            missing.extend(TOOL_FIELDS.iter().filter(absent).map(|k| format!("tool.{k}")));
            for (n, t) in job.get("tools").and_then(Value::as_object).into_iter().flatten().filter(|(_, t)| *t != tool) {
                let absent = |k: &&&str| get(t, k).is_none_or(|v| v == "");
                missing.extend(TOOL_FIELDS.iter().filter(absent).map(|k| format!("tools.{n}.{k}")));
            }
        }
    }
    if PROGRAM_FIELDS.iter().filter(|k| job.get(**k).is_some()).count() != 1 {
        missing.push("rectangle, shape, operations or source".into());
    }
    missing
}

/// The result of the collision step. It never reports a clean result for something that was not checked.
fn step(change: Value) -> Value {
    let mut out = json!({
        "ran": false, "status": "NOT CHECKED", "verdict": null, "errors": [], "missing": [], "unknown": [],
        "not_checked": [], "attached": [], "reason": null, "ms": 0.0, "authorizes_machining": false,
        "source": "validate",
    });
    if let (Value::Object(out), Value::Object(change)) = (&mut out, change) {
        millroom_py::update(out, change);
    }
    out
}

/// What the tool lacks for the collision check.
fn missing_tool_sizes(tool: &Value, geo: Option<&Value>, missing: &mut Vec<String>) {
    let is_num = |v: Option<&Value>| v.and_then(number).is_some();
    for k in ["diameter", "flute", "stickout", "shank"] {
        if !is_num(tool.get(k)) {
            missing.push(format!("tool.{k}"));
        }
    }
    if get_true(tool, "tip").is_none() && tool.get("shape").is_some_and(|s| s != "straight") && millroom_cutters::resolve(tool).is_err() {
        missing.push("tool.tip".into());
    }
    let stated = |key: &str| {
        let part = tool.get(key).filter(|p| p.is_object());
        part.is_some_and(|p| is_num(p.get("diameter")) && is_num(p.get("length")))
    };
    let measured = |part: &str, key: &str| geo.is_some_and(|g| g[part].get(key).is_some());
    if !stated("collet_nut") && !(measured("nut", "diameter") && measured("body", "start_above_nut")) {
        missing.push("collet nut size (tool.collet_nut or web/setup-geometry.json)".into());
    }
    if !stated("body") && !measured("body", "diameter") {
        missing.push("router body (tool.body or web/setup-geometry.json)".into());
    }
}

/// `print(status, errors, missing)` of the review command.
pub fn summary_line(report: &Value) -> String {
    format!("{} {} {}", str(&report["status"]), repr(&report["errors"]), repr(&report["missing"]))
}

impl App {
    fn validate_nc(&self, raw: &[u8]) -> Res<Value> {
        let mut record = json!({
            "sha256": sha256(raw), "bytes": raw.len(), "parsed": false, "unparsed": [], "decode_error": null,
        });
        match decode_sig(raw) {
            Err(e) => record["decode_error"] = e.into(),
            Ok(text) => {
                let scanned = self.insight(&text)?;
                let rows = |key: &str| get_true(&scanned, key).cloned().unwrap_or_else(|| json!([]));
                record["parsed"] = true.into();
                record["unparsed"] = rows("unparsed");
                record["lines"] = split_lines(&text).len().into();
                record["unsupported"] = rows("unsupported");
            }
        }
        Ok(record)
    }

    pub fn profile_path(&self) -> PathBuf {
        millroom_model::machine::profile_path(&self.root)
    }

    /// The machine's own profile comes with what the user measured. Another file is taken as it is.
    fn profile_at(&self, path: &Path) -> Res<Value> {
        if path == self.profile_path() { self.profile() } else { read_json(path) }
    }

    /// `mill.py review`: writes review.json and preview.svg to the new folder `out`.
    pub fn mill_review_file(&self, raw: &[u8], nc: &Path, profile: &Path, out: &Path) -> Res<Value> {
        let source = decode_sig(raw).map_err(|e| PyError::new(Kind::Value, e))?;
        // As written, also a program for a bar in the sunk box: so its zero is not turned either.
        let cfg = self.profile_for(&self.profile_at(profile)?, &json!({}), &sha256(raw))?;
        let mut report = self.review(&source, &cfg, Some(nc))?;
        report["sha256"] = sha256(raw).into();
        report["findings"] = group_findings(list(&report, "errors"));
        std::thread::scope(|s| {
            let drawn = s.spawn(|| write(&out.join("preview.svg"), svg(list(&report, "moves"))));
            write(&out.join("review.json"), dumps_as(&report, INDENT_SORTED))?;
            drawn.join().unwrap_or_else(|_| value("preview.svg was not drawn"))
        })?;
        Ok(report)
    }

    fn mill_review_bytes(&self, raw: &[u8], folder: &Path, profile: &Path, name: &str) -> Res<Value> {
        let nc = folder.join(name);
        write(&nc, raw)?;
        let out = unique_dir(folder, "mill-review")?;
        // The stored file is what is reviewed.
        let stored = read(&nc)?;
        if stored != raw {
            return value("mill-review digest does not match the draft");
        }
        let mut report = self.mill_review_file(&stored, &nc, profile, &out).map_err(|e| {
            PyError::new(Kind::Value, format!("mill-review wrote no review.json · {}", e.text()))
        })?;
        let line = summary_line(&report);
        let exit = if report["status"] == "BLOCKED" { 2 } else { 0 };
        if report["status"] != "BLOCKED" && report["status"] != "MANUAL REVIEW" {
            report["status"] = "BLOCKED".into();
            crate::util::list_mut(&mut report, "errors").push("Review status was not BLOCKED or MANUAL REVIEW".into());
        }
        let mut out = json!({
            "status": report["status"],
            "errors": report["errors"],
            "missing": report["missing"],
            "sha256": report["sha256"],
            "out": relative(&out, &self.root),
            "preview_svg": relative(&out.join("preview.svg"), &self.root),
            "cli": line,
            "exit": exit,
            "first_error": list(&report, "errors").first(),
            "moves": list(&report, "moves").len(),
            "trace": report.get("trace"),
            "report": null,
            "authorized": false,
        });
        out["report"] = report;
        Ok(out)
    }

    /// Run the workshop checks on the exact bytes. A check that cannot run blocks.
    fn check_job(&self, raw: &[u8], job: &Value, profile: &Path) -> Value {
        let run = || -> Res<Value> {
            let cfg = self.profile_at(profile)?;
            let nc = decode_sig(raw).map_err(|e| PyError::new(Kind::Value, e))?;
            let mut result = self.analyze(&normalize_job(job).unwrap_or_default(), &cfg, Some(&nc))?;
            let report = result["report"].take();
            Ok(json!({
                "ran": true, "status": report["status"], "errors": report["errors"], "missing": report["missing"],
                "revision": report["revision"],
            }))
        };
        run().unwrap_or_else(|e| {
            let reason = if e.kind == Kind::Key { format!("missing field {}", e.text()) } else { e.text() };
            json!({"ran": false, "status": "BLOCKED", "errors": [format!("Job check did not run · {reason}")],
                   "missing": []})
        })
    }

    /// The collision check. Missing job data stays visible and stops the step (NOT CHECKED); an unchecked part of
    /// the program is INCOMPLETE, never clean; nothing here lifts BLOCKED or MANUAL REVIEW; a collision is
    /// reported once.
    fn validate_for(&self, raw: &[u8], job: Option<&Value>, reviewed: &mut Value) -> Value {
        if list(&reviewed["report"], "moves").is_empty() {
            return step(json!({"reason": "Validation not run: the review found no moves"}));
        }
        let Some(job) = job.filter(|j| j.is_object()) else {
            return step(json!({"missing": ["job setup"], "reason": "no job: validation needs stock and tool"}));
        };
        let text = String::from_utf8_lossy(raw);
        let (job, cutters) = crate::program_cutters::resolve(job, &text);
        let job = &job;
        let checked = (|| {
            let mut missing = Vec::new();
            let numbers = |s: &Vec<Value>| s.len() == 6 && s.iter().all(|v| number(v).is_some());
            if !job.get("stock").and_then(Value::as_array).is_some_and(numbers) {
                missing.push("stock".to_string());
            }
            match job.get("tool").filter(|t| t.is_object()) {
                Some(tool) => missing_tool_sizes(tool, self.setup_geometry(job)?.as_ref(), &mut missing),
                None => missing.push("tool".into()),
            }
            if cutters.many() {
                for (n, tool) in &cutters.known {
                    let mut own = Vec::new();
                    missing_tool_sizes(tool, self.setup_geometry(job)?.as_ref(), &mut own);
                    missing.extend(own.into_iter().map(|m| m.replacen("tool.", &format!("tools.{n}."), 1)));
                }
            }
            if !missing.is_empty() {
                missing.sort();
                missing.dedup();
                let reason = format!("Validation not run: {}", missing.join(", "));
                return Ok(Err(json!({"missing": missing, "reason": reason})));
            }
            let found = self.backend_check(job, &text)?;
            Ok::<_, PyError>(found.map_err(|reason| json!({"reason": reason})))
        })();
        let (groups, reasons) = match checked {
            Ok(Ok(found)) => found,
            Ok(Err(why)) => return step(why),
            Err(e) => return step(json!({"reason": format!("Validation did not run · {}", e.text())})),
        };
        // A review finding on a line a group already reports is not repeated.
        let covered = Covered::new(&groups);
        let known = |e: &Value| {
            let text = str(e);
            COLLISION_TEXT.is_match(&text) && line_of(&text).is_some_and(|(n, _)| covered.has(n))
        };
        let (dropped, kept): (Vec<Value>, Vec<Value>) = list(reviewed, "errors").iter().cloned().partition(known);
        reviewed["errors"] = kept.into();
        let errors: Vec<String> = groups
            .iter()
            .map(|g| {
                let g = &g.shown;
                let lines: Vec<String> = list(g, "lines").iter().take(3).map(str).collect();
                format!(
                    "L{} {}: {} · {} moves ({}) · {}",
                    get_true(g, "first_line").map_or_else(|| "1".into(), str),
                    str(&g["severity"]),
                    str(&g["finding"]),
                    str(&g["count"]),
                    if lines.is_empty() { "?".into() } else { lines.join(", ") },
                    str(&g["advice"])
                )
            })
            .collect();
        let status = if !errors.is_empty() {
            "FINDINGS"
        } else if !reasons.is_empty() {
            "INCOMPLETE"
        } else {
            "NO FINDINGS IN CHECKED GEOMETRY"
        };
        step(json!({
            "ran": true, "errors": errors, "not_checked": reasons, "duplicates_dropped": dropped.len(),
            "status": status, "groups": groups.iter().take(12).map(|g| g.shown.clone()).collect::<Vec<_>>(),
            "notes": [STEP_NOTE],
        }))
    }

    /// `defer`: the page asks /api/validate itself and shows progress; the review must stay quick.
    pub fn post_create_review(
        &self,
        raw: &[u8],
        folder: &Path,
        job: Option<&Value>,
        profile: Option<&Path>,
        name: &str,
        defer: bool,
    ) -> Res<Value> {
        let own = self.profile_path();
        let profile = profile.unwrap_or(&own);
        mkdirs(folder)?;
        let nc = self.validate_nc(raw)?;
        let validation = json!({
            "ok": nc["parsed"] == true && nc["decode_error"].is_null(),
            "job_missing": job.map_or_else(|| vec!["job setup".into()], missing_job_fields),
            "sha256": nc["sha256"],
            "nc": nc,
            "note": "Required fields are present or listed as missing. Missing setup stays explicit.",
        });
        write(&folder.join("validation.json"), dumps_as(&validation, INDENT_SORTED) + "\n")?;
        // Two readings of the same bytes, at the same time: seconds each for a long program.
        let (reviewed, checked) = std::thread::scope(|s| {
            let checked = job.map(|j| {
                let run = move || self.check_job(raw, j, profile);
                std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(s, run)
            });
            let reviewed = self.mill_review_bytes(raw, folder, profile, name);
            let checked = checked.map(|t| match t.map(|t| t.join()) {
                Ok(Ok(checked)) => checked,
                _ => json!({"ran": false, "status": "BLOCKED", "errors": ["Job check did not run"], "missing": []}),
            });
            (reviewed, checked)
        });
        let mut reviewed = reviewed?;
        match &checked {
            Some(checked) => merge_job_check(&mut reviewed, checked, name),
            None => regroup(&mut reviewed),
        }
        let clearance = if defer {
            step(json!({"reason": "Collision check runs separately · /api/validate"}))
        } else {
            self.validate_for(raw, job, &mut reviewed)
        };
        let found = list(&clearance, "errors");
        if !found.is_empty() {
            crate::util::list_mut(&mut reviewed, "errors").extend(found.iter().cloned());
            regroup(&mut reviewed);
            reviewed["status"] = "BLOCKED".into();
        }
        let status = if validation["ok"] == true { reviewed["status"].clone() } else { "BLOCKED".into() };
        let mut missing = list(&validation, "job_missing").to_vec();
        missing.extend(list(&reviewed, "missing").iter().cloned());
        let mut result = json!({
            "hook": "post-create-review",
            "validated": true,
            "reviewed": true,
            "job_check": checked,
            "clearance": clearance,
            "status": status,
            "sha256": validation["sha256"],
            "validation": validation,
            "mill_review": null,
            "authorized": false,
            "missing": missing,
            "note": NOTE,
            "out": folder.to_string_lossy(),
        });
        result["mill_review"] = reviewed;
        write(&folder.join("hook.json"), dumps_as(&result, INDENT_SORTED) + "\n")?;
        Ok(result)
    }

    pub fn draft_and_review(&self, job: &Value, folder: &Path) -> Res<Value> {
        let job = normalize_job(job).unwrap_or_default();
        self.post_create_review(program_from(&job)?.as_bytes(), folder, Some(&job), None, DRAFT_NAME, false)
    }

    pub fn unique_hook_out(&self, prefix: &str) -> Res<PathBuf> {
        unique_dir(&self.root.join("out/hook"), &format!("{prefix}-{}", stamp()))
    }

    /// Send an analyzed job's NC through the hook and keep the stricter result.
    pub fn review_analysis(&self, mut result: Value, profile: Option<&Path>) -> Res<Value> {
        let folder = self.unique_hook_out("review")?;
        let source = result["source"].as_str().unwrap_or("").as_bytes();
        let hooked = self.post_create_review(source, &folder, Some(&result["job"]), profile, DRAFT_NAME, true)?;
        let report = &mut result["report"];
        let own = crate::util::list_mut(report, "errors");
        let extra = without_seen(own, list(&hooked["mill_review"], "errors"));
        own.extend(extra);
        report["findings"] = group_findings(list(report, "errors"));
        if hooked["status"] == "BLOCKED" {
            report["status"] = "BLOCKED".into();
        }
        result["hook"] = json!({
            "status": hooked["status"], "sha256": hooked["sha256"], "out": relative(&folder, &self.root),
        });
        Ok(result)
    }
}

/// The new errors that are not in `have`.
fn without_seen(have: &[Value], new: &[Value]) -> Vec<Value> {
    let seen: std::collections::HashSet<String> = have.iter().map(str).collect();
    new.iter().filter(|e| !seen.contains(&str(e))).cloned().collect()
}

fn regroup(reviewed: &mut Value) {
    let findings = group_findings(list(reviewed, "errors"));
    reviewed["report"]["findings"] = findings.clone();
    reviewed["findings"] = findings;
}

/// Keep the stricter of mill-review and the workshop job check.
fn merge_job_check(reviewed: &mut Value, checked: &Value, name: &str) {
    let prefix = format!("{name} ");
    let mut errors: Vec<Value> = list(reviewed, "errors")
        .iter()
        .map(|e| match e.as_str().and_then(|s| s.strip_prefix(&prefix)) {
            Some(rest) => rest.into(),
            None => e.clone(),
        })
        .collect();
    let extra = without_seen(&errors, list(checked, "errors"));
    errors.extend(extra);
    let mut missing: Vec<Value> = Vec::new();
    for m in list(reviewed, "missing").iter().chain(list(checked, "missing")) {
        if !missing.contains(m) {
            missing.push(m.clone());
        }
    }
    if checked["status"] == "BLOCKED" {
        reviewed["status"] = "BLOCKED".into();
    }
    let findings = group_findings(&errors);
    let status = reviewed["status"].clone();
    reviewed["first_error"] = errors.first().cloned().unwrap_or_default();
    for (key, v) in [("status", status), ("errors", errors.into()), ("missing", missing.into()), ("findings", findings)] {
        reviewed["report"][key] = v.clone();
        reviewed[key] = v;
    }
}

/// True for a report that may not be used, for exit codes.
pub fn blocked(v: &Value) -> bool {
    v["status"] != "MANUAL REVIEW" || truthy(&v["authorized"])
}
