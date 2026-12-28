//! Offline geometry regression suite. No controller transport.
use crate::app::App;
use crate::process::checked;
use crate::stock::segments;
use crate::util::{list, mkdirs, mkdtemp, num, read_json, rename, text, without, write};
use millroom_draft::program_from;
use millroom_py::{dumps, get_true, sha256, str, value, Res};
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

/// Each expectation is [point on ray, outward unit normal, surface coordinate].
static CASES: LazyLock<Vec<(&str, Value)>> = LazyLock::new(|| {
    let (z, y, ny, nz) = (json!([0, 0, 1]), json!([0, 1, 0]), json!([0, -1, 0]), json!([0, 0, -1]));
    let h = 0.5f64.sqrt();
    vec![
        ("groove", json!([[[15, 10, 0], z, -2], [[30, 22, 0], z, 0], [[50, 22, 0], z, -2]])),
        ("pocket", json!([[[27, 22, 0], z, -2], [[11, 22, 0], z, 0], [[40, 22, 0], z, -2]])),
        ("circle", json!([[[40, 27.5, 0], z, -2], [[46, 27.5, 0], z, -2], [[49, 27.5, 0], z, 0]])),
        ("sector", json!([[[18, 0, 0], [0, h, h], 8], [[18, 0, 0], ny, 10], [[25, 0, 0], z, 10]])),
        ("indexed", json!([[[9, 0, 0], z, 8], [[24, 0, 0], y, 7], [[24, 0, 0], ny, 10]])),
        ("flutes", json!([[[12, 0, 0], ny, 8], [[25, 0, 0], nz, 8], [[12, 0, 0], y, 10]])),
    ]
});

/// Finished geometry, independent of the NC path and the CAD kernel.
fn reference_volume(name: &str) -> f64 {
    let corners = (4.0 - PI) * 9.0;
    match name {
        "pocket" => (30.0 * 20.0 - corners) * 2.0,
        "groove" => (46.0 * 31.0 - corners - 34.0 * 19.0) * 2.0,
        "circle" => PI * 64.0 * 2.0,
        _ => {
            // Integrate the cylinder surface above each flat-bottom capsule.
            let total: f64 = (0..2000)
                .map(|i| {
                    let y = (i as f64 + 0.5) * 6.0 / 2000.0 - 3.0;
                    let top = (100.0 - y * y).sqrt();
                    let chord = 2.0 * (9.0 - y * y).sqrt();
                    match name {
                        "sector" => chord * (top - 8.0),
                        "indexed" => chord * (2.0 * top - 15.0),
                        _ => (19.0 + 2.0 * chord) * (top - 8.0),
                    }
                })
                .sum();
            // A quarter turn adds a quarter-annulus across the tool width.
            total * 6.0 / 2000.0 + if name == "sector" { 54.0 * PI } else { 0.0 }
        }
    }
}

impl App {
    pub fn render_route(&self, route: &str) -> Res<Value> {
        let base = self.root.join("out/render");
        let rest = route.trim_start_matches("/api/render/");
        if rest == "latest" {
            let latest = base.join("latest.json");
            return if latest.exists() { read_json(&latest) } else { Ok(json!({"cases": []})) };
        }
        let run_ok = |r: &str| {
            r.strip_prefix("run-").is_some_and(|n| {
                !n.is_empty() && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            })
        };
        match rest.split_once('/') {
            Some((run, case)) if run_ok(run) && CASES.iter().any(|(n, _)| *n == case) => {
                read_json(&base.join(run).join(case).join("scene.json"))
            }
            _ => value("Unknown render case"),
        }
    }

    fn render_fixture(&self, name: &str) -> Res<(Value, String, bool)> {
        let mut job = self.json("examples/setup.json")?;
        job["synthetic"] = true.into();
        job["brief"] = format!("Synthetic render test {name}").into();
        job["fixtures"] = json!([]);
        if name == "groove" {
            let source = program_from(&job)?;
            return Ok((job, source, false));
        }
        job = without(&job, &["rectangle"]);
        if matches!(name, "indexed" | "flutes" | "sector") {
            let source = self.text(&format!("examples/render/{name}.nc.draft.txt"))?;
            job["stock"] = json!([0, -10, -10, 36, 10, 10]);
            job["source"] = source.clone().into();
            return Ok((job, source, true));
        }
        if let (Value::Object(job), Value::Object(own)) = (&mut job, self.json(&format!("examples/{name}.json"))?) {
            millroom_py::update(job, own);
        }
        let source = program_from(&job)?;
        Ok((job, source, false))
    }

    fn render_case(&self, name: &str, probes: &Value, folder: &Path) -> Res<Value> {
        let (job, source, rotary) = self.render_fixture(name)?;
        mkdirs(&folder.join("review"))?;
        write(&folder.join("job.json"), dumps(&job))?;
        let nc = folder.join("part.nc.draft.txt");
        write(&nc, &source)?;
        let raw = crate::util::read(&nc)?;
        let mut report = self.mill_review_file(&raw, &nc, &self.profile_path(), &folder.join("review"))?;
        if report["sha256"] != sha256(source.as_bytes()).as_str() {
            return value("NC digest mismatch");
        }
        if !rotary {
            let mut setup = self.analyze(&job, &self.profile()?, None)?;
            if text(&setup, "source")? != source {
                return value("Workshop source mismatch");
            }
            if let (Value::Object(report), Value::Object(own)) = (&mut report, setup["report"].take()) {
                millroom_py::update(report, own);
            }
        }
        if report["trace"]["complete"] != true {
            return value(str(&report["trace"]));
        }
        let stock = self.simulate_job_stock(&job, &report, Some(rotary))?;
        let scene = json!({
            "name": name, "rotary": rotary, "source": source, "report": report, "mesh": stock["mesh"],
            "blank": stock["checkpoints"][0]["mesh"], "probes": probes,
            "segments": segments(&report).iter().map(|s| s.json()).collect::<Vec<_>>(),
        });
        let path = folder.join("scene.json");
        write(&path, dumps(&scene))?;
        let mut command = Command::new("node");
        command.arg("scripts/render_check.mjs").arg(&path).current_dir(&self.root);
        let out = checked(&mut command, None, Duration::from_secs(30))?.stdout;
        let checks = millroom_py::loads(out.as_bytes())?;
        let mut failures = list(&checks, "failures").to_vec();
        let removed = num(&stock, "removedVolume")?;
        if !(0.0 < removed && removed < num(&stock, "initialVolume")?) {
            failures.push("Invalid material removal".into());
        }
        let expected = reference_volume(name);
        // Sampling error budget for rotary only. These are regression thresholds.
        let tolerance = if rotary { 0.04 } else { 0.0001 };
        if (removed - expected).abs() > tolerance * removed.abs().max(expected.abs()) {
            failures.push("Removed volume outside reference range".into());
        }
        let mut row = json!({
            "name": name, "expected": expected, "kernel": stock["kernel"], "removed": removed,
            "limitations": stock["limitations"], "sha256": report["sha256"], "status": report["status"],
        });
        if let (Value::Object(row), Value::Object(checks)) = (&mut row, checks) {
            millroom_py::update(row, checks);
        }
        row["failures"] = failures.into();
        if let Some(errors) = get_true(&report, "errors") {
            row["review_findings"] = errors.clone();
        }
        Ok(row)
    }

    pub fn render_suite(&self, names: Option<&Value>) -> Res<Value> {
        let mut wanted: Vec<&(&str, Value)> = Vec::new();
        match names.filter(|n| !n.is_null()) {
            None => wanted.extend(CASES.iter()),
            Some(given) => {
                let given = given.as_array().filter(|g| !g.is_empty()).ok_or("Provide known render cases")?;
                for name in given {
                    let case = CASES.iter().find(|(n, _)| name == *n).ok_or("Provide known render cases")?;
                    if !wanted.iter().any(|w| w.0 == case.0) {
                        wanted.push(case);
                    }
                }
            }
        }
        let base = self.root.join("out/render");
        let latest = base.join("latest.json");
        let previous = if latest.exists() { read_json(&latest)? } else { json!({}) };
        mkdirs(&base)?;
        let run = mkdtemp(&base, "run-")?;
        let mut rows = Vec::new();
        for (name, probes) in wanted {
            let mut row = self
                .render_case(name, probes, &run.join(name))
                .unwrap_or_else(|e| json!({"name": name, "failures": [e.text(), ""]}));
            let prior = list(&previous, "cases").iter().find(|c| c["name"] == *name);
            if let Some((prior, was, is)) =
                prior.and_then(|p| Some((p, p.get("removed")?.as_f64()?, row.get("removed")?.as_f64()?)))
            {
                row["removed_delta"] = (is - was).into();
                row["same_nc"] = (prior["sha256"] == row["sha256"]).into();
            }
            rows.push(row);
        }
        let failed: Vec<Value> =
            rows.iter().filter(|r| !list(r, "failures").is_empty()).map(|r| r["name"].clone()).collect();
        let summary = json!({
            "run": run.file_name().unwrap_or_default().to_string_lossy(), "previous": previous.get("run"),
            "cases": rows, "failed": failed, "machine_release": "BLOCKED · synthetic fixtures",
        });
        write(&run.join("summary.json"), dumps(&summary))?;
        let draft = run.join("publish.tmp");
        write(&draft, dumps(&summary))?;
        rename(&draft, &latest)?;
        Ok(summary)
    }
}
