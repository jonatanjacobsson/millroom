//! Remaining stock from the Rust core. A returned mesh is illustrative and cannot authorize machining.
use crate::app::App;
use crate::routes::Reply;
use crate::util::{list, num, read, six, without};
use crate::workshop::turns_bar;
use millroom_draft::program_from;
use millroom_geom::Section;
use millroom_py::{get, get_true, item, number, sha256, strip, truthy, value, Res};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::f64::consts::TAU;
use std::path::PathBuf;

/// Enough columns for the eye, not for measuring: two boards go to the browser, also to a phone.
const VIEW_CELLS: f64 = 200_000.0;
const NOTE: &str = "CAD remaining stock cannot authorize machining.";

/// The last dense rotary animation, by its input fingerprint.
pub type RotaryCache = Option<(String, Value)>;

pub struct Segment {
    pub line: Value,
    pub rapid: bool,
    pub diameter: Value,
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub a0: f64,
    pub a1: f64,
}

impl Segment {
    pub fn json(&self) -> Value {
        json!({"line": self.line, "rapid": self.rapid, "diameter": self.diameter, "from": self.from, "to": self.to,
               "a0": self.a0, "a1": self.a1})
    }
}

fn finite(v: Option<&Value>) -> Option<f64> {
    v.and_then(number).map(|n| n.f())
}

fn xyz(p: &Value) -> Option<[f64; 3]> {
    Some([finite(p.get("X"))?, finite(p.get("Y"))?, finite(p.get("Z"))?])
}

pub fn segments(report: &Value) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut previous: Option<[f64; 3]> = None;
    let mut angle = 0.0;
    for m in list(report, "moves") {
        let end = &m["end"];
        let Some(next) = xyz(end) else {
            previous = None;
            continue;
        };
        let points = match m.get("path").and_then(Value::as_array).filter(|p| !p.is_empty()) {
            Some(path) => path.iter().map(xyz).collect::<Option<Vec<_>>>(),
            None => Some(vec![next]),
        };
        let Some(points) = points else {
            previous = None;
            continue;
        };
        let a = finite(end.get("A")).unwrap_or(0.0);
        if let Some(mut start) = previous {
            let mut a0 = angle;
            for to in points {
                out.push(Segment {
                    line: m["line"].clone(),
                    rapid: truthy(&m["rapid"]),
                    diameter: m["diameter"].clone(),
                    from: start,
                    to,
                    a0,
                    a1: a,
                });
                start = to;
                a0 = a;
            }
        }
        angle = a;
        previous = Some(next);
    }
    out
}

/// Triangles as `{positions, indices}` with shared vertices.
fn box_mesh(s: &[f64; 6]) -> Value {
    crate::blank::box_mesh(s)
}

fn blank_mesh(job: &Value, rotary: bool) -> Res<Value> {
    let s = six(item(job, "stock")?)?;
    Ok(if rotary { crate::blank::bar_mesh(&s, &section(job, &s)?) } else { box_mesh(&s) })
}

fn blank_volume(job: &Value, rotary: bool) -> Res<f64> {
    let s = six(item(job, "stock")?)?;
    Ok(if rotary { section(job, &s)?.outer().volume(s[4], s[3] - s[0]) } else { crate::blank::volume(&s) })
}

fn section(job: &Value, stock: &[f64; 6]) -> Res<Section> {
    Section::read(job.get("section"), stock[4]).or_else(value)
}

/// The core wants a flute at least as high as a shaped tip. Only the drawing uses this height.
fn whole(tool: &Value) -> Res<Value> {
    let vee = tool["tip"] == "vee";
    if !vee && tool["tip"] != "tapered_ball" {
        return Ok(tool.clone());
    }
    let (a, r) = (num(tool, "angle_deg")? * (TAU / 360.0), num(tool, "tip_radius")?);
    let half = num(tool, "diameter")? / 2.0;
    let rise = if vee { (half - r) / a.tan() } else { r * (1.0 - a.sin()) + (half - r * a.cos()) / a.tan() } + 0.01;
    let mut out = tool.clone();
    if rise > num(tool, "flute")? {
        out["flute"] = rise.into();
    }
    Ok(out)
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))).find(|p| crate::os::is_program(p))
}

pub fn find_program(names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|n| which(n))
}

/// The answer; a mesh that comes apart is written in place of null, there and in the last checkpoint.
fn with_mesh(answer: Value, mesh: Option<String>) -> Reply {
    let Some(mesh) = mesh else { return Reply::Own(answer) };
    // A quote inside a string is escaped, so this can only be the field itself.
    let text = millroom_py::dumps(&answer);
    let parts: Vec<&str> = text.split(r#""mesh": null"#).collect();
    Reply::Text(parts.join(&format!(r#""mesh": {mesh}"#)))
}

/// True when a feed segment touches or crosses the rotary axis: a radial replay cannot show it.
fn cuts_at_or_below_axis(report: &Value) -> bool {
    let mut previous: Option<f64> = None;
    for m in list(report, "moves") {
        let z = finite(m["end"].get("Z"));
        if let Some(from) = previous {
            if !truthy(&m["rapid"]) {
                let low = |v: Option<f64>| v.is_some_and(|z| z <= 0.0);
                let below = match m.get("path").and_then(Value::as_array).filter(|p| !p.is_empty()) {
                    Some(path) => path.iter().any(|p| low(finite(p.get("Z")))),
                    None => low(z),
                };
                if from <= 0.0 || below {
                    return true;
                }
            }
        }
        previous = z;
    }
    false
}

impl App {
    pub fn detect(&self) -> Value {
        let show = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned());
        let freecad = find_program(&["freecadcmd", "FreeCADCmd", "freecad", "FreeCAD"]);
        let solidcraft = find_program(&["solidcraft-cli"]);
        let version = solidcraft.as_ref().and_then(|p| {
            let out = std::process::Command::new(p).arg("--version").output().ok()?;
            let raw = if out.stdout.is_empty() { out.stderr } else { out.stdout };
            Some(strip(&String::from_utf8_lossy(&raw)).to_string()).filter(|s| !s.is_empty())
        });
        let core = crate::core::binary().ok();
        json!({
            "kernel": "millroom-rust",
            "freecad": {
                "available": freecad.is_some(),
                "path": show(&freecad),
                "note": if freecad.is_some() { None } else {
                    Some("FreeCAD is not installed. Install freecad / freecadcmd to use that kernel.")
                },
            },
            "solidcraft": {"available": solidcraft.is_some(), "path": show(&solidcraft), "version": version},
            "manifold_authority": false,
            "note": "Millroom visualizes the mesh returned by its Rust core. Remaining stock cannot authorize machining.",
            "rust": {"available": true, "path": show(&core), "note": null},
        })
    }

    /// Remaining stock. Errors are raised, never replaced by another engine.
    pub fn simulate_job_stock(&self, job: &Value, report: &Value, rotary: Option<bool>) -> Res<Value> {
        let (mut answer, mesh) = self.stock_and_mesh(job, report, rotary)?;
        let mesh = millroom_py::loads(mesh.as_bytes())?;
        answer["checkpoints"][1]["mesh"] = mesh.clone();
        answer["mesh"] = mesh;
        Ok(answer)
    }

    /// The same with null for the mesh, which comes apart as JSON text. It belongs in `mesh` and in the last
    /// checkpoint.
    pub fn stock_and_mesh(&self, job: &Value, report: &Value, rotary: Option<bool>) -> Res<(Value, String)> {
        let rotary = rotary.unwrap_or_else(|| report.get("rotary").is_some_and(truthy));
        let mut own = without(job, &["prior"]);
        let mut moves = None;
        let before = if get_true(job, "series").is_some() { self.earlier(job)? } else { json!({}) };
        let prior = list(&before, "prior");
        // A step that changed cutter is there once for each of them.
        let mut before_names: Vec<Value> = prior.iter().map(|p| p["name"].clone()).collect();
        before_names.dedup();
        // A carve job lists its cutters the way the core wants them. A program's own are named by number.
        let many = get_true(job, "tools").is_some_and(Value::is_array);
        let own_cutters: Vec<(u64, Value)> = match job.get("tools").and_then(Value::as_object) {
            Some(m) => m.iter().filter_map(|(n, t)| Some((n.parse().ok()?, crate::series::cutter(t)))).collect(),
            None => {
                let tool = job.get("tool").filter(|t| t.is_object() && !many);
                tool.map(|t| (900, crate::series::cutter(t))).into_iter().collect()
            }
        };
        let changes = !own_cutters.is_empty() && job.get("tools").is_some_and(Value::is_object);
        if changes && own_cutters.iter().any(|(n, _)| *n > 900) {
            return value("Remaining stock takes cutter numbers up to 900");
        }
        if !many {
            own = without(&own, &["tools"]);
        }
        let mut start: Option<Value> = None;
        let mut grid = None;
        let round_tip = own_cutters.iter().any(|(_, c)| c["tip"].as_str().is_some_and(|t| t != "flat"));
        if !many && (changes || !prior.is_empty() || !rotary && round_tip) {
            // Every cutter with its own shape, and what earlier jobs of the series took away first.
            let (cuts, first) = crate::series::stock_moves(prior)?;
            let cuts = cuts.iter().map(whole).collect::<Res<Vec<_>>>()?;
            if !rotary {
                let s = six(item(job, "stock")?)?;
                grid = Some(((s[3] - s[0]) * (s[4] - s[1]) / VIEW_CELLS).sqrt().max(0.05));
            }
            if !prior.is_empty() {
                let mut with = own.clone();
                with["tools"] = cuts.clone().into();
                let request = json!({"job": with, "moves": first, "rotary": rotary, "gridMm": grid});
                start = Some(self.core_stock("stock", request)?);
            }
            let mut tools = cuts;
            for (n, shape) in &own_cutters {
                let mut one = json!({"number": n});
                millroom_py::update(one.as_object_mut().expect("object"), shape.as_object().cloned().unwrap_or_default());
                tools.push(whole(&one)?);
            }
            own["tools"] = tools.into();
            let mut all = first;
            all.push(json!({"line": 0, "rapid": true, "end": {}}));
            all.extend(list(report, "moves").iter().cloned().map(|mut m| {
                if !changes {
                    m["tool"] = own_cutters.first().map_or(900, |c| c.0).into();
                }
                m
            }));
            moves = Some(Value::Array(all));
        }
        // Written out directly: a copy of the moves of a long program takes a gigabyte.
        let none = json!([]);
        let own_moves = report.get("moves").filter(|m| truthy(m)).unwrap_or(&none);
        let given = moves.as_ref().unwrap_or(own_moves);
        let grid = grid.map_or(String::new(), |g| format!(r#","gridMm":{}"#, Value::from(g)));
        let request = format!(r#"{{"job":{own},"moves":{given},"rotary":{rotary}{grid}}}"#);
        drop(moves);
        let (cad, mesh) = self.core_stock_text_mesh(request)?;
        let approximate = !truthy(&cad["planar"]);
        let method = millroom_py::str(&cad["method"]);
        let kernel = &cad["kernel"];
        let remaining = num(&cad, "remainingVolume")?;
        let blank = match &mut start {
            Some(s) => s["mesh"].take(),
            None => blank_mesh(job, rotary)?,
        };
        let initial = start.as_ref().map_or(&cad["initialVolume"], |s| &s["remainingVolume"]);
        let removed = match &start {
            Some(_) => (crate::util::float(initial)? - remaining).max(0.0).into(),
            None => cad["removedVolume"].clone(),
        };
        let n = match &start {
            Some(_) => segments(report).len() as u64,
            None => num(&cad, "segments")? as u64,
        };
        let mut limits: Vec<Value> = Vec::new();
        let unknown: BTreeSet<u64> = list(report, "moves").iter().filter_map(|m| m.get("no_sizes")?.as_u64()).collect();
        for n in &unknown {
            limits.push(
                format!("Cutter T{n} has no sizes in the job. What it cuts is shown with another cutter and is wrong").into(),
            );
        }
        if approximate {
            limits.push(
                format!(
                    "APPROXIMATE remaining stock. The {method} method resolves material on a {:.3} mm grid, \
                     so walls, floors and tabs are only as exact as that cell. Do not judge features smaller than \
                     a few cells from it.",
                    num(&cad, "resolution")?
                )
                .into(),
            );
        }
        limits.push(
            format!(
                "Remaining stock is a {} solid ({method} method). Millroom only visualizes the returned mesh.",
                millroom_py::str(kernel)
            )
            .into(),
        );
        limits.push("Estimated stock and tooling. Remaining material is not a setup certificate.".into());
        limits.push("Manifold is not the remaining-stock authority for this view.".into());
        limits.extend(list(&cad, "limitations").iter().cloned());
        limits.extend(list(&before, "notes").iter().cloned());
        let mut answer = json!({
            "fieldKind": kernel,
            "kernel": kernel,
            "method": cad["method"],
            "approximate": approximate,
            "resolution": cad["resolution"],
            "stock": item(job, "stock")?,
            "rotary": rotary,
            "initialVolume": initial,
            "before": before_names,
            "remainingVolume": cad["remainingVolume"],
            "removedVolume": removed,
            "mesh": null,
            "checkpoints": [
                {"t": 0, "volume": initial, "mesh": null},
                {"t": n, "volume": cad["remainingVolume"], "mesh": null},
            ],
            "moves": n,
            "cutters": cad["cutters"],
            "limitations": limits,
            "kernels": self.detect(),
            "note": NOTE,
        });
        answer["checkpoints"][0]["mesh"] = blank;
        if !unknown.is_empty() {
            answer["missing"] = unknown.iter().map(|n| format!("tools.{n}")).collect();
        }
        Ok((answer, mesh))
    }

    /// The latest checksum-pinned archive animation, reused across restarts.
    fn progressive_rotary(&self, loaded: &Value) -> Res<Value> {
        let (report, job) = (&loaded["report"], &loaded["job"]);
        let count = list(report, "moves").len();
        let key = crate::replay_cache::fingerprint(&[
            millroom_py::dumps(&report["sha256"]).as_bytes(),
            millroom_py::dumps_as(job, millroom_py::json::SORTED).as_bytes(),
            b"millroom-rust",
            self.build_id()?.as_bytes(),
        ]);
        let persistent = count > 2000 && report["status"] == "BLOCKED";
        let mut cache = self.rotary.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, v)) = cache.as_ref().filter(|(k, _)| *k == key) {
            return Ok(v.clone());
        }
        if persistent {
            if let Some(v) = self.cache_read("animation", &key) {
                *cache = Some((key, v.clone()));
                return Ok(v);
            }
        }
        let preview = self.rotary_preview(job, report)?;
        if persistent {
            self.cache_write("animation", &key, &preview);
        }
        *cache = Some((key, preview.clone()));
        Ok(preview)
    }

    /// The animation itself, without a cache.
    pub fn rotary_preview(&self, job: &Value, report: &Value) -> Res<Value> {
        if cuts_at_or_below_axis(report) {
            return value("Radial replay requires cuts above the rotary axis");
        }
        let request = format!(r#"{{"job":{job},"moves":{}}}"#, report["moves"]);
        let mut animation = self.core_stock_text("rotary", request)?;
        let fields = animation.as_object_mut().ok_or("Rust core failed · expected a JSON object")?;
        let notes = fields.shift_remove("limitations").unwrap_or_default();
        let measured = fields.shift_remove("initialVolume").unwrap_or_default();
        // The engine measures both volumes on one grid, so their difference has no faceting error.
        let removed = crate::util::float(&measured)? - num(&animation, "volume")?;
        let initial = blank_volume(job, true)?;
        let remaining = initial - removed;
        if !(0.0 < remaining && remaining <= initial * (1.0 + 1e-9)) {
            return value("Invalid rotary mesh volume");
        }
        let mut limits: Vec<Value> = vec![
            "Approximate radial mesh measured by the Millroom Rust core from the closed surface.".into(),
            format!("Grid {:.3} mm along X, {:.3}° about X.", num(&animation, "dx")?, num(&animation, "degrees")?).into(),
            "One outer radius per ray. No undercuts, cutter sides, taper or ball-end profile.".into(),
            "Material behind a cutter wall on the same ray is not shown, so this preview can show LESS \
             material remaining than the NC leaves."
                .into(),
            "Inferred blank and cutter diameters. No rapid removal or machine clearance.".into(),
        ];
        if job["section"]["wall"].is_number() {
            limits.push("The hole of the pipe is not shown, and the volumes are those of a bar without it. The collision check knows the hole.".into());
        }
        limits.extend(notes.as_array().into_iter().flatten().cloned());
        Ok(json!({
            "rotary": true, "kernel": "Millroom Rust radial preview", "animation": animation,
            "moves": list(report, "moves").len(),
            "stock": job["stock"], "initialVolume": initial, "remainingVolume": remaining,
            "removedVolume": initial - remaining, "limitations": limits,
        }))
    }

    /// What the calculations are built from: a new build does not reuse old cached results.
    fn build_id(&self) -> Res<String> {
        static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        if let Some(id) = ID.get() {
            return Ok(id.clone());
        }
        let path = std::env::current_exe().map_err(|e| millroom_py::PyError::from(e.to_string()))?;
        let id = sha256(&read(&path)?);
        Ok(ID.get_or_init(|| id).clone())
    }

    pub fn replay_key(&self, digest: &str, name: &str, profile: &[u8]) -> Res<String> {
        let codes = read(&self.root.join("docs/gcodes.json"))?;
        Ok(crate::replay_cache::fingerprint(&[
            digest.as_bytes(),
            name.as_bytes(),
            profile,
            self.build_id()?.as_bytes(),
            &codes,
        ]))
    }

    /// What earlier steps of the series cut, for a browser that works out the wood itself: no solid is made here.
    /// Each path is a row of x, y, z, x, y, z, … through which one cutter feeds. Only `series` and `stock` are read.
    fn earlier_cuts(&self, job: &Value) -> Res<Value> {
        let before = self.earlier(job)?;
        // The browser works out flat boards only.
        let bar = crate::workshop::is_bar(&six(item(job, "stock")?)?);
        let prior = if bar { &[] } else { list(&before, "prior") };
        let mut names: Vec<&Value> = prior.iter().map(|p| &p["name"]).collect();
        names.dedup();
        let short = |v: f64| (v * 1e4).round() / 1e4;
        let mut cuts = Vec::new();
        for p in prior {
            let mut paths: Vec<Vec<f64>> = Vec::new();
            let mut at: Option<[f64; 3]> = None;
            for m in list(p, "moves") {
                let m = six(m)?;
                if !at.is_some_and(|a| crate::util::dist(&a, &[m[0], m[1], m[2]]) < 1e-9) {
                    paths.push(m[..3].iter().copied().map(short).collect());
                }
                if let Some(path) = paths.last_mut() {
                    path.extend(m[3..].iter().copied().map(short));
                }
                at = Some([m[3], m[4], m[5]]);
            }
            cuts.push(json!({"tool": whole(&p["tool"])?, "paths": paths}));
        }
        Ok(json!({"before": names, "cuts": cuts, "limitations": before["notes"]}))
    }

    pub fn handle_stock(&self, data: &Value) -> Res<Reply> {
        if let Some(archive) = get(data, "archive") {
            let loaded = self.archive_load(crate::archive::index(archive)?)?;
            let (job, report) = (&loaded["job"], &loaded["report"]);
            let moves = list(report, "moves");
            let dense = data.get("progressive").is_some_and(truthy)
                && truthy(&report["rotary"])
                && moves.len() > 2000
                && moves.iter().all(|m| m["end"].get("Z").map_or(Ok(1.0), crate::util::float).is_ok_and(|z| z > 0.0));
            let (mut stock, mesh) = if dense {
                (self.progressive_rotary(&loaded)?, None)
            } else {
                let (stock, mesh) = self.stock_and_mesh(job, report, Some(truthy(&report["rotary"])))?;
                (stock, Some(mesh))
            };
            stock["status"] = report["status"].clone();
            stock["sha256"] = report["sha256"].clone();
            stock["review_status"] = report["review_status"].clone();
            stock["path_source"] = "archive-replay".into();
            return Ok(with_mesh(stock, mesh));
        }
        let Some(job) = data.get("job").filter(|j| j.is_object()) else {
            return value("Job setup required");
        };
        if data.get("earlier").is_some_and(truthy) {
            return self.earlier_cuts(job).map(Reply::Own);
        }
        let source = match data.get("source").and_then(Value::as_str).filter(|s| !strip(s).is_empty()) {
            Some(s) => s.to_string(),
            None => program_from(job)?,
        };
        let mut report = self.review(&crate::sunk::seen(job, &source)?, &self.profile()?, None)?;
        let (job, cutters) = crate::program_cutters::resolve(job, &source);
        cutters.tag(crate::util::list_mut(&mut report, "moves"));
        let rotary = get_true(data, "rotary").is_some()
            || get_true(&report, "rotary").is_some()
            || job.get("stock").and_then(|b| six(b).ok()).is_some_and(|b| turns_bar(&b, &source));
        let seen = rotary && data.get("progressive").is_some_and(truthy) && !cuts_at_or_below_axis(&report);
        let (mut stock, mesh) = if seen {
            (self.rotary_preview(&job, &report)?, None)
        } else {
            let (stock, mesh) = self.stock_and_mesh(&job, &report, Some(rotary))?;
            (stock, Some(mesh))
        };
        stock["status"] = report["status"].clone();
        stock["sha256"] = sha256(source.as_bytes()).into();
        stock["review_status"] = report["status"].clone();
        stock["path_source"] = "mill-review".into();
        Ok(with_mesh(stock, mesh))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mesh_that_comes_apart_is_put_back() {
        let answer = || {
            json!({"note": "\"mesh\": null", "mesh": null, "checkpoints": [{"mesh": {"indices": []}}, {"mesh": null}]})
        };
        assert!(matches!(with_mesh(answer(), None), Reply::Own(v) if v == answer()));
        let Reply::Text(text) = with_mesh(answer(), Some(r#"{"indices":[0,1,2]}"#.into())) else { panic!("not text") };
        let mut want = answer();
        want["mesh"] = json!({"indices": [0, 1, 2]});
        want["checkpoints"][1]["mesh"] = want["mesh"].clone();
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), want);
    }
    #[test]
    fn a_cut_at_the_rotary_axis_has_no_radial_replay() {
        let app = App::new(std::env::temp_dir().join("millroom-stock-test"), false);
        let cut = |z: f64| json!({"moves": [{"rapid": true, "end": {"X": 0, "Z": 5}}, {"mode": "G1", "start": {"X": 0, "Z": 5}, "end": {"X": 5, "Z": z}}]});
        let said = |z| app.rotary_preview(&json!({}), &cut(z)).unwrap_err().to_string();
        assert!(said(0.0).contains("above the rotary axis"));
        assert!(!said(1.0).contains("above the rotary axis"));
    }
}
