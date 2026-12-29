//! Offline preparation and separate explicit storage of reviewed XYZ drafts.
use crate::app::App;
use crate::geometry::{kind_of, shapes};
use crate::util::{list, mkdirs, mkdtemp, num, read, read_json, relative, six, text, write};
use millroom_draft::svg;
use millroom_py::{dumps, eq, get_true, item, sha256, str, truthy, value, Kind, PyError, Res};
use regex::Regex;
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::Path;
use std::sync::LazyLock;

/// Say why the review blocked the job.
fn blocked(report: &Value) -> PyError {
    let (findings, missing) = (list(report, "findings"), list(report, "missing"));
    let mut reasons: Vec<String> = findings
        .iter()
        .take(8)
        .map(|f| match get_true(f, "lines") {
            Some(lines) => format!("{} ({})", str(&f["message"]), str(lines)),
            None => str(&f["message"]),
        })
        .collect();
    if findings.len() > 8 {
        reasons.push(format!("{} more findings", findings.len() - 8));
    }
    if !missing.is_empty() {
        let names: Vec<String> = missing.iter().map(str).collect();
        reasons.push(format!("missing machine.json settings: {}", names.join(", ")));
    }
    if report["trace"].get("complete").is_some_and(|c| !truthy(c)) {
        reasons.push("trace incomplete".into());
    }
    if reasons.is_empty() {
        reasons.push(get_true(report, "status").map_or_else(|| "BLOCKED".into(), str));
    }
    let mut e = PyError::new(
        Kind::Value,
        format!("Blocked review. Resolve findings and missing settings first · {}", reasons.join(" · ")),
    );
    e.detail.insert("findings".into(), findings.into());
    e.detail.insert("missing".into(), missing.into());
    e
}

/// Stock removed by separate features. Overlapping features cannot be summed.
fn intended_volume(job: &Value) -> Res<f64> {
    let d = num(item(job, "tool")?, "diameter")?;
    let thickness = -six(item(job, "stock")?)?[2];
    let mut total = 0.0;
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    for (i, shape) in shapes(job)?.into_iter().enumerate() {
        let (x, y) = (num(shape, "x")?, num(shape, "y")?);
        let kind = shape.get("kind").and_then(Value::as_str);
        let (area, b) = if kind == Some("circle") {
            let r = num(shape, "diameter")? / 2.0;
            (PI * r * r, [x - r, y - r, x + r, y + r])
        } else {
            let (w, h) = (num(shape, "width")?, num(shape, "height")?);
            let corners = (4.0 - PI) * (d / 2.0) * (d / 2.0);
            if kind == Some("pocket") {
                (w * h - corners, [x, y, x + w, y + h])
            } else {
                let ring = (w + d) * (h + d) - (w - d).max(0.0) * (h - d).max(0.0);
                (ring - corners, [x - d / 2.0, y - d / 2.0, x + w + d / 2.0, y + h + d / 2.0])
            }
        };
        let meets = |o: &[f64; 4]| b[0] < o[2] && o[0] < b[2] && b[1] < o[3] && o[1] < b[3];
        if let Some(n) = boxes.iter().position(meets) {
            return value(format!(
                "operations[{i}] and operations[{n}] cut areas overlap, \
                 so CAD removal cannot be checked against separate features"
            ));
        }
        boxes.push(b);
        total += area * num(shape, "depth")?.min(thickness);
    }
    Ok(total)
}

fn required(data: &Value, keys: &[&str]) -> Res<()> {
    match keys.iter().find(|k| data.get(**k).is_none()) {
        Some(k) => value(format!("Missing request field {k}")),
        None => Ok(()),
    }
}

impl App {
    fn handoff_checked(&self, job: &Value, revision: &Value, digest: &Value) -> Res<(Value, Value)> {
        let profile = self.profile()?;
        let result = self.analyze(job, &profile, None)?;
        let report = &result["report"];
        let actual = sha256(text(&result, "source")?.as_bytes());
        let stale: Vec<&str> = [("revision", *revision == report["revision"]), ("sha256", *digest == actual.as_str())]
            .into_iter()
            .filter(|(_, ok)| !ok)
            .map(|(name, _)| name)
            .collect();
        if !stale.is_empty() {
            return value(format!("Setup, profile or NC changed ({} differs). Review again.", stale.join(" and ")));
        }
        if get_true(job, "synthetic").is_some() {
            return value("Synthetic examples stay offline · job.synthetic is set");
        }
        static EXAMPLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(demo|example|synthetic)\b").unwrap());
        let brief = match get_true(job, "brief") {
            Some(_) => text(job, "brief")?,
            None => "",
        };
        for (field, words) in
            [("brief", brief), ("material", text(job, "material")?), ("tool.name", text(item(job, "tool")?, "name")?)]
        {
            if EXAMPLE.is_match(words) {
                return value(format!(
                    "Synthetic examples stay offline · {field} says demo, example or synthetic"
                ));
            }
        }
        let supported = "Reviewed handoff supports generated XYZ rectangles, pockets and circles";
        if job.get("source").is_some() {
            return value(format!("{supported} · job has source"));
        }
        if get_true(job, "generator").is_some() {
            return value(format!("{supported} · job has generator"));
        }
        for (i, shape) in shapes(job)?.into_iter().enumerate() {
            let kind = kind_of(shape)?;
            if !matches!(kind, "rectangle" | "pocket" | "circle") {
                let field = if job.get("operations").is_some() { format!("operations[{i}]") } else { "shape".into() };
                return value(format!("{supported} · {field}.kind is {kind}"));
            }
        }
        if report["status"] != "MANUAL REVIEW" || !truthy(&report["trace"]["complete"]) {
            return Err(blocked(report));
        }
        if !profile["controller"].as_str().is_some_and(|c| c == "MASSO G3" || millroom_masso::serial_of(c).is_some()) {
            return value("Controller profile mismatch · machine.json controller");
        }
        Ok((result, profile))
    }

    pub fn handoff_prepare(&self, data: &Value) -> Res<Value> {
        required(data, &["job", "revision", "sha256"])?;
        let (result, profile) = self.handoff_checked(&data["job"], &data["revision"], &data["sha256"])?;
        let (job, report) = (&result["job"], &result["report"]);
        let expected = intended_volume(job)?;
        let stock = self.simulate_job_stock(job, report, None)?;
        let removed = num(&stock, "removedVolume")?;
        if (removed - expected).abs() > 1e-6 * removed.abs().max(expected.abs()) {
            return value(format!(
                "CAD removal differs from full feature volume. Inspect stock and path · \
                 CAD {removed:.3} mm³, features {expected:.3} mm³"
            ));
        }
        let base = self.root.join("out/handoff");
        mkdirs(&base)?;
        let folder = mkdtemp(&base, "part-")?;
        let made = self.handoff_write(&folder, &result, &profile, &stock, &data["sha256"]);
        if made.is_err() {
            let _ = std::fs::remove_dir_all(&folder);
        }
        made
    }

    fn handoff_write(&self, folder: &Path, result: &Value, profile: &Value, stock: &Value, digest: &Value) -> Res<Value> {
        let (job, report) = (&result["job"], &result["report"]);
        let name = format!("{}.nc", folder.file_name().unwrap_or_default().to_string_lossy());
        let own = folder.join("profile.json");
        write(&own, dumps(profile))?;
        let source = text(result, "source")?.as_bytes();
        let hooked = self.post_create_review(source, folder, Some(job), Some(&own), &name, false)?;
        if hooked["status"] != "MANUAL REVIEW" {
            return Err(blocked(&hooked["mill_review"]));
        }
        write(&folder.join("preview.svg"), svg(list(report, "moves")))?;
        for (label, v) in [("job", job), ("review", report), ("stock", stock)] {
            write(&folder.join(format!("{label}.json")), dumps(v))?;
        }
        let manifest = json!({
            "name": name, "revision": report["revision"], "sha256": digest, "kernel": stock["kernel"],
            "removed": stock["removedVolume"], "status": "MANUAL REVIEW", "folder": relative(folder, &self.root),
        });
        write(&folder.join("manifest.json"), dumps(&manifest))?;
        Ok(manifest)
    }

    pub fn handoff_send(&self, data: &Value) -> Res<Value> {
        required(data, &["name", "revision", "sha256"])?;
        static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^part-[a-z0-9_]+\.nc$").unwrap());
        let name = data["name"].as_str().filter(|n| NAME.is_match(n) && data.get("confirm") == Some(&Value::Bool(true)));
        let Some(name) = name else {
            return value("Confirm the prepared file for USB storage · confirm and name");
        };
        let folder = self.root.join("out/handoff").join(name.trim_end_matches(".nc"));
        let saved = read_json(&folder.join("manifest.json"))?;
        for k in ["name", "revision", "sha256"] {
            if !eq(item(&saved, k)?, &data[k]) {
                return value("Prepared revision mismatch");
            }
        }
        let job = read_json(&folder.join("job.json"))?;
        let (result, profile) = self.handoff_checked(&job, &data["revision"], &data["sha256"])?;
        let source = text(&result, "source")?;
        if read(&folder.join(name))? != source.as_bytes() {
            return value("Stored NC changed");
        }
        let Some(serial) = profile["controller"].as_str().and_then(millroom_masso::serial_of) else {
            return value("The machine profile has no serial number, so it is not known which machine was reviewed");
        };
        self.controller.upload(
            &json!({"name": name, "content": source, "job": job}),
            Some((&serial, text(&profile, "firmware")?)),
        )
    }
}
