//! `scripts/model_plan.py`: a model in, a machining plan out. Offline, never authorizes machining.
//!
//! The plan holds facts (stated by the user, a file, the inventory or the machine export), choices made here with the
//! reason, and questions only the user can answer. The design is never changed to make it easier to mill. Speeds,
//! feeds, stepdown and allowances are synthetic examples, not recommendations.
mod reach;
mod read;
mod rotary;
mod setups;
mod tools;
mod trig;
mod view;
mod voxel;

pub use read::Step;
pub use view::{dump, load, loop_view, main};

use crate::np::{self, P3};
use millroom_py::{
    dumps_as, format_g as g, json as style, os_error, repr, repr_float, round, sha256, truthy, type_error, type_name,
    value, Kind, Num, PyError, Res,
};
use reach::{Reach, Tool};
use rotary::Turned;
use serde_json::{json, Map, Value};
use std::f64::consts::PI;
use std::path::{Component, Path, PathBuf};
use tools::{general, Cutter, Machine};

const UNITS: [(&str, f64); 4] = [("mm", 1.0), ("cm", 10.0), ("inch", 25.4), ("m", 1000.0)];
const FEED: i64 = 300;
const STEPDOWN: f64 = 1.0;
const SCALLOP: f64 = 0.05;

struct Quality {
    name: &'static str,
    /// Sample spacing and height-field cell in millimetres, rotary step in degrees.
    spacing: f64,
    cell: f64,
    a_step: f64,
    /// Samples that are tested.
    test: usize,
    voxels: f64,
}

const QUALITIES: [Quality; 4] = [
    Quality { name: "test", spacing: 0.7, cell: 0.8, a_step: 24.0, test: 3000, voxels: 4e5 },
    Quality { name: "draft", spacing: 0.3, cell: 0.5, a_step: 10.0, test: 12000, voxels: 1.5e6 },
    Quality { name: "normal", spacing: 0.22, cell: 0.35, a_step: 6.0, test: 30000, voxels: 5e6 },
    Quality { name: "fine", spacing: 0.16, cell: 0.25, a_step: 3.0, test: 60000, voxels: 9e6 },
];

#[derive(Clone, Debug)]
pub struct Request {
    pub path: PathBuf,
    /// x0, y0, z0, x1, y1, z1. Never changed by the plan.
    pub stock: Option<[f64; 6]>,
    pub units: Option<String>,
    /// `auto`, `planar` or `rotary`
    pub mode: String,
    /// Question id to answer.
    pub answers: Value,
    pub quality: String,
    /// Where the plan and one STL per set-up go.
    pub out: Option<PathBuf>,
    pub min_wall: Option<f64>,
    pub tool_skus: Option<Vec<String>>,
    pub name: Option<String>,
}

impl Request {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Request {
            path: path.into(),
            stock: None,
            units: None,
            mode: "auto".into(),
            answers: Value::Null,
            quality: "normal".into(),
            out: None,
            min_wall: None,
            tool_skus: None,
            name: None,
        }
    }
}

pub struct Context<'a> {
    /// The project, with inventory/, research/, web/ and docs/.
    pub root: &'a Path,
    /// Triangles of a STEP file at a tolerance. An error of kind `Value` refuses the model.
    pub step: Step<'a>,
    /// The result does not depend on it.
    pub threads: usize,
}

/// `str(Path(path))`
fn text(path: &Path) -> String {
    let short: PathBuf = path.components().filter(|c| *c != Component::CurDir).collect();
    if short.as_os_str().is_empty() { ".".into() } else { short.to_string_lossy().into_owned() }
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn mkdirs(path: &Path) -> Res<()> {
    std::fs::create_dir_all(path).map_err(|e| os_error(&e, path))
}

/// Writes next to the file and moves it into place.
fn replace(path: &Path, raw: &[u8]) -> Res<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, raw).map_err(|e| os_error(&e, &tmp))?;
    std::fs::rename(&tmp, path).map_err(|e| os_error(&e, path))
}

/// `float(v)` of an answer.
fn float(v: &Value) -> Res<f64> {
    match v {
        Value::Number(n) => Ok(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => Ok(*b as u8 as f64),
        Value::String(s) => read::float(s),
        _ => type_error(format!("float() argument must be a string or a real number, not '{}'", type_name(v))),
    }
}

fn option(value: impl Into<Value>, label: impl Into<String>, effect: impl Into<String>) -> Value {
    json!({"value": value.into(), "label": label.into(), "effect": effect.into()})
}

#[derive(Default)]
struct Notes {
    facts: Vec<Value>,
    choices: Vec<Value>,
    questions: Vec<Value>,
    not_checked: Vec<Value>,
    answers: Map<String, Value>,
}

impl Notes {
    fn fact(&mut self, id: &str, text: impl Into<String>, value: impl Into<Value>, source: &str) {
        self.facts.push(json!({"id": id, "text": text.into(), "value": value.into(), "source": source}));
    }

    fn choose(&mut self, id: &str, what: &str, value: impl Into<Value>, reason: impl Into<String>, other: Vec<Value>) {
        let (value, reason) = (value.into(), reason.into());
        self.choices.push(json!({"id": id, "what": what, "value": value, "reason": reason, "alternatives": other}));
    }

    /// The answer, or null after the question is noted.
    fn ask(&mut self, id: &str, text: &str, why: &str, options: Vec<Value>, blocking: bool, default: impl Into<Value>) -> Value {
        if let Some(answer) = self.answers.get(id) {
            return answer.clone();
        }
        let default = default.into();
        self.questions.push(
            json!({"id": id, "text": text, "why": why, "blocking": blocking, "default": default, "choices": options}),
        );
        Value::Null
    }

    fn unchecked(&mut self, what: impl Into<String>, why: impl Into<String>) {
        self.not_checked.push(json!({"what": what.into(), "why": why.into()}));
    }
}

fn set(plan: &mut Value, more: Value) {
    if let (Value::Object(plan), Value::Object(more)) = (plan, more) {
        millroom_py::update(plan, more);
    }
}

/// How the model reads in one unit: its size in millimetres and whether it fits, flat on the table or round on the axis.
struct Reading {
    unit: &'static str,
    scale: f64,
    size: [f64; 3],
    fits: bool,
    tiny: bool,
}

fn readings(dims: P3, m: &Machine) -> Vec<Reading> {
    let [long, short] = m.area();
    UNITS
        .into_iter()
        .map(|(unit, scale)| {
            let mut d = np::scale(dims, scale);
            d.sort_unstable_by(|a, b| b.total_cmp(a));
            let flat = d[0] <= long && d[1] <= short && d[2] <= m.planar_height_max;
            let round_ok = d[0] <= long && d[1] <= 2.0 * m.rotary_r_max;
            Reading { unit, scale, size: d.map(|v| round(v, 3)), fits: flat || round_ok, tiny: d[0] < 10.0 }
        })
        .collect()
}

/// Which unit the file is in, why, and what the user must confirm.
fn units(all: &[Reading], longest: f64, kind: &str, stated: Option<&str>, n: &mut Notes) -> (Value, String) {
    if kind == "step" {
        n.fact("units", "STEP file units converted to mm by the reader", "mm", "file");
        return ("mm".into(), "STEP carries its units; the reader converts to mm".into());
    }
    if let Some(unit) = stated.filter(|u| !u.is_empty()) {
        n.fact("units", format!("Model units stated by the user: {unit}"), unit, "user");
        return (unit.into(), "stated by the user".into());
    }
    let (mm, inch) = (&all[0], &all[2]);
    let long = |r: &Reading| g(r.size[0]);
    let others = |tail: &str| {
        let texts: Vec<String> = all[1..].iter().map(|r| format!("{} -> {} mm{tail}", r.unit, long(r))).collect();
        texts.join("; ")
    };
    let scale = |r: &Reading| format!("scale {}", g(r.scale));
    if mm.fits && !mm.tiny {
        let how = format!(
            "STL has no units; read as mm. Other readings do not fit the machine: {}",
            others(" longest")
        );
        n.choose("units", "Model units", "mm", how.clone(), all[1..].iter().map(|r| r.unit.into()).collect());
        if inch.fits {
            let text = format!(
                "The STL has no units; is it mm (longest side {} mm) or inches ({} mm)?",
                long(mm),
                long(inch)
            );
            let fitting = all.iter().filter(|r| r.fits);
            let options = fitting.map(|r| option(r.unit, format!("{}: {} mm longest", r.unit, long(r)), scale(r))).collect();
            let answer = n.ask("units", &text, "both readings fit the machine", options, true, "mm");
            if truthy(&answer) {
                return (answer, "answer".into());
            }
        }
        return ("mm".into(), how);
    }
    let guess = if inch.fits && mm.tiny { "inch" } else { "mm" };
    let text = format!(
        "The STL has no units. Its longest side is {}. Is it mm, inches, cm or m?",
        general(longest, 4)
    );
    let trouble = if mm.tiny { "; that is tiny" } else { "; that does not fit the machine" };
    let why = format!("mm would give {} mm longest{trouble}; the other readings: {}", long(mm), others(""));
    let options = all
        .iter()
        .map(|r| {
            let fits = if r.fits { "" } else { " (does not fit the machine)" };
            option(r.unit, format!("{}: longest side {} mm{fits}", r.unit, long(r)), scale(r))
        })
        .collect();
    let answer = n.ask("units", &text, &why, options, true, guess);
    if truthy(&answer) { (answer, "answer".into()) } else { (guess.into(), "assumed until answered".into()) }
}

const AXES: [&str; 3] = ["X", "Y", "Z"];

/// Directions the tool can come from in a flat set-up. The rows of the rotation are the new axes: "up" becomes Z.
struct Up {
    name: &'static str,
    u: P3,
    rotation: [P3; 3],
}

const UPS: [Up; 6] = [
    Up { name: "+Z", u: [0.0, 0.0, 1.0], rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] },
    Up { name: "-Z", u: [0.0, 0.0, -1.0], rotation: [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]] },
    Up { name: "+X", u: [1.0, 0.0, 0.0], rotation: [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]] },
    Up { name: "-X", u: [-1.0, 0.0, 0.0], rotation: [[0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]] },
    Up { name: "+Y", u: [0.0, 1.0, 0.0], rotation: [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] },
    Up { name: "-Y", u: [0.0, -1.0, 0.0], rotation: [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]] },
];

enum Way {
    /// The sides the tool comes from, as places in `UPS`.
    Flat(Vec<usize>),
    /// The place among the turned parts.
    Round(usize),
}

/// A way to set up the part, and the surface it leaves.
struct Candidate {
    way: Way,
    fits: bool,
    /// Why it was not tested.
    skipped: Option<String>,
    codes: Vec<u8>,
    w_sub: f64,
    /// Volume of the bar against the part.
    waste: f64,
    axis: usize,
    radius: f64,
}

impl Candidate {
    fn mode(&self) -> &'static str {
        if self.is_flat() { "planar" } else { "rotary" }
    }

    fn is_flat(&self) -> bool {
        matches!(self.way, Way::Flat(_))
    }

    fn sides(&self) -> &'static str {
        match &self.way {
            Way::Flat(ups) if ups.len() == 1 => "one",
            Way::Flat(_) => "two",
            Way::Round(_) => "rotary",
        }
    }

    fn unreachable(&self) -> f64 {
        reach::missed(&self.codes) as f64 * self.w_sub
    }

    fn percent(&self, area: f64) -> f64 {
        100.0 * self.unreachable() / area
    }

    fn score(&self, area: f64) -> f64 {
        if !self.fits {
            return 1e9;
        }
        let (extra, waste) = match &self.way {
            Way::Flat(ups) => (if ups.len() == 1 { 0.0 } else { 1.5 }, 0.0),
            Way::Round(_) => (1.0, 1.5 * (self.waste.min(20.0) - 1.5).max(0.0)),
        };
        self.percent(area) + extra + waste
    }

    fn row(&self, area: f64) -> Value {
        let (axis, up) = match &self.way {
            Way::Flat(ups) => (AXES[self.axis].into(), UPS[ups[0]].name.into()),
            Way::Round(_) => (Value::from(self.axis), Value::Null),
        };
        let measured = self.is_flat() || (self.fits && self.skipped.is_none());
        let round_only = |v: f64| if self.is_flat() { Value::Null } else { round(v, 2).into() };
        json!({
            "mode": self.mode(), "axis": axis, "sides": self.sides(), "up": up, "fits": self.fits,
            "unreachable_percent": if measured { round(self.percent(area), 2).into() } else { Value::Null },
            "evaluated": self.skipped.is_none(), "not_evaluated_because": self.skipped,
            "radius_mm": round_only(self.radius), "waste_ratio": round_only(self.waste),
        })
    }
}

/// The first of the lowest scores.
fn lowest<'c>(all: impl Iterator<Item = &'c Candidate>, area: f64) -> Option<&'c Candidate> {
    all.fold(None, |best: Option<(&Candidate, f64)>, c| {
        let score = c.score(area);
        if best.is_some_and(|(_, s)| score >= s) { best } else { Some((c, score)) }
    })
    .map(|(c, _)| c)
}

/// The part as read, repaired and scaled, with what all set-ups share.
struct Part<'a> {
    mesh: crate::mesh::Mesh,
    size: P3,
    volume: f64,
    name: String,
    out: Option<PathBuf>,
    stock: Option<[f64; 6]>,
    machine: Machine,
    tools: Vec<Tool>,
    ctx: &'a Context<'a>,
}

impl Part<'_> {
    fn cutters(&self) -> Vec<&Cutter> {
        self.tools.iter().map(|t| &t.cutter).collect()
    }

    /// Path and digest of the model of one set-up.
    fn save(&self, n: usize, positions: Vec<P3>) -> Res<(Value, Value)> {
        let Some(out) = &self.out else { return Ok((Value::Null, Value::Null)) };
        let path = out.join(format!("{}-S{n}.stl", self.name));
        let digest = read::write_stl(&path, &crate::mesh::Mesh { positions, faces: self.mesh.faces.clone() })?;
        Ok((text(&path).into(), digest.into()))
    }
}

fn rounded(v: &[f64], digits: usize) -> Vec<f64> {
    v.iter().map(|v| round(*v, digits)).collect()
}

/// The rejected plan: `more` holds what is known besides status and reason.
fn reject(mut plan: Value, reason: String, more: Value) -> Value {
    set(&mut plan, json!({"status": "REJECTED", "reason": reason}));
    set(&mut plan, more);
    plan
}

pub fn plan(request: &Request, ctx: &Context) -> Res<Value> {
    let started = std::time::Instant::now();
    let Some(q) = QUALITIES.iter().find(|q| q.name == request.quality) else {
        return Err(PyError::new(Kind::Key, request.quality.as_str()));
    };
    let mut n = Notes::default();
    match &request.answers {
        Value::Object(m) => n.answers = m.clone(),
        v if truthy(v) => return type_error(format!("'{}' object is not a mapping of answers", type_name(v))),
        _ => {}
    }
    let machine = Machine::read(ctx.root);
    let path = PathBuf::from(text(&request.path));
    let name = request.name.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| stem(&path));
    let mut plan = json!({
        "schema": "millroom-plan/1", "authorizes_machining": false, "name": name, "status": null, "quality": q.name,
    });

    let raw = if path.exists() { std::fs::read(&path).map_err(|e| os_error(&e, &path))? } else { vec![] };
    let (tri, kind) = match read::model(&path, ctx.step) {
        Ok(read) => read,
        Err(read::Refused::Other(e)) => return Err(e),
        Err(read::Refused::Plan(e)) => {
            let options =
                [option("new_file", "Give another file (binary or ASCII STL, or STEP)", "plan is made again")];
            let question = json!({
                "id": "input", "text": e, "why": "the model cannot be read", "blocking": true, "default": null,
                "choices": options,
            });
            let more = json!({"facts": [], "choices": [], "questions": [question], "setups": []});
            return Ok(reject(plan, e, more));
        }
    };
    plan["model"] =
        json!({"path": text(&path), "format": kind, "sha256": sha256(&raw), "triangles_read": tri.len()});
    drop(raw);
    let (lo, hi) = np::bounds(tri.as_flattened());
    let diag = np::norm(np::sub(hi, lo));
    if diag <= 0.0 {
        let more = json!({"facts": [], "choices": [], "questions": [], "setups": []});
        return Ok(reject(plan, "model has no extent".into(), more));
    }
    let read::Repaired { mut mesh, repairs, problems } = read::repair(&tri, diag);
    drop(tri);
    plan["model"]["repairs"] = repairs.into();
    if !problems.is_empty() {
        let texts: Vec<&str> = problems.iter().filter_map(|p| p["text"].as_str()).collect();
        let reason = texts.join("; ");
        let question = json!({
            "id": "repair", "text": format!("The surface is not closed or not manifold: {reason}"),
            "why": "a plan needs a solid; closing large holes means inventing surface, which this tool will not do",
            "blocking": true, "default": "fix_source",
            "choices": [
                option("fix_source", "Fix the model in the CAD source and give the new file", "plan is made again"),
                option("close_with_cad", "Close the hole in CAD (the cut surface becomes part of the design) and give the new file",
                       "you decide what the closing surface is"),
            ],
        });
        let more = json!({"problems": problems, "facts": [], "choices": [], "questions": [question], "setups": []});
        return Ok(reject(plan, reason, more));
    }

    let (lo, hi) = np::bounds(&mesh.positions);
    let dims = np::sub(hi, lo);
    let read = readings(dims, &machine);
    let (used, how) = units(&read, np::max(dims), kind, request.units.as_deref(), &mut n);
    let Some((_, scale)) = UNITS.into_iter().find(|u| used == u.0) else {
        return Err(PyError::new(Kind::Key, millroom_py::str(&used)));
    };
    if scale != 1.0 {
        mesh.positions.iter_mut().for_each(|p| *p = np::scale(*p, scale));
    }
    let candidates: Map<String, Value> = read
        .iter()
        .map(|r| (r.unit.into(), json!({"size_mm": r.size, "fits_machine": r.fits, "plausibly_tiny": r.tiny})))
        .collect();
    let stated = request.units.as_ref().is_some_and(|u| !u.is_empty());
    let confirmed = stated || kind == "step" || n.answers.contains_key("units");
    plan["model"]["units"] = json!({
        "candidates": candidates, "detected": if kind == "stl" { "none in file" } else { "step" }, "used": used,
        "how": how, "confirmed": confirmed,
    });
    if scale != 1.0 {
        plan["model"]["scaled_by"] = scale.into();
    }
    let (lo, hi) = np::bounds(&mesh.positions);
    let size = np::sub(hi, lo);
    let s = reach::samples(&mesh, q.spacing);
    let area = s.area;
    let volume = mesh.volume();
    set(
        &mut plan["model"],
        json!({
            "bounds_mm": rounded(&[lo, hi].concat(), 3), "size_mm": rounded(&size, 3), "volume_mm3": round(volume, 1),
            "area_mm2": round(area, 1), "triangles": mesh.faces.len(),
        }),
    );

    let cutters = choose_tools(request, ctx.root, &mut n)?;
    let tips: Vec<f64> = cutters.iter().filter_map(Cutter::tip_radius).collect();
    let tools: Vec<Tool> =
        cutters.into_iter().map(|c| Tool { rings: c.rings(machine.collet_width, q.cell), cutter: c }).collect();
    let answered = n.answers.get("min_wall_mm").filter(|v| truthy(v)).map(float).transpose()?;
    let given = request.min_wall.filter(|v| *v != 0.0);
    let min_wall = answered.or(given).unwrap_or(1.0);
    let reason = if n.answers.contains_key("min_wall_mm") || given.is_some() {
        "stated by the user"
    } else {
        "wood and tool board; below this the plan asks"
    };
    n.choose("min_wall", "Thinnest wall accepted", min_wall, reason, vec![]);

    let found = voxel::checks(&mesh, (lo, hi), q.voxels, &tips, min_wall);
    let mut notes: Vec<Value> = vec![];
    if found["voxel_vs_mesh_volume_error_percent"].as_f64().is_some_and(|v| v > 5.0) {
        notes.push("the grid volume differs from the mesh volume by more than 5 %; the mesh may have overlapping shells or inverted parts".into());
    }
    ask_about_walls(&found, min_wall, &mut n);
    plan["model_check"] = found;

    let mut part = Part {
        mesh,
        size,
        volume,
        name,
        out: request.out.as_ref().map(|out| PathBuf::from(text(out))),
        stock: request.stock,
        machine,
        tools,
        ctx,
    };
    let flat = np::min(size) / np::max(size) < 0.25;
    let turned: Vec<Turned> = (0..3).map(|axis| Turned::new(axis, &part.mesh.positions)).collect();
    let rotary_asked = request.mode == "rotary" || n.answers.get("mode").is_some_and(|m| m == "rotary");
    let all = candidates_of(&part, &s, q, &turned, flat, rotary_asked);
    drop(s);

    let mut forced = match n.answers.get("mode") {
        Some(v) => v.clone(),
        None if request.mode == "planar" || request.mode == "rotary" => request.mode.as_str().into(),
        None => Value::Null,
    };
    let mut feasible: Vec<&Candidate> = all
        .iter()
        .filter(|c| forced.is_null() || forced == c.mode())
        .filter(|c| c.fits && c.skipped.is_none() && !(!c.is_flat() && flat && forced.is_null()))
        .collect();
    plan["candidates"] = all.iter().map(|c| c.row(area)).collect();
    if feasible.is_empty() && truthy(&forced) {
        let other: Vec<&Candidate> =
            all.iter().filter(|c| c.fits && c.skipped.is_none() && forced != c.mode()).collect();
        if !other.is_empty() {
            let text = format!("{} does not fit this part (see candidates).", millroom_py::str(&forced));
            let options = vec![option("other", "Use the set-up that fits", "plan continues with the best other kind")];
            n.ask("forced_mode_impossible", &text, "the part cannot be held or reached that way", options, true, "other");
            feasible = other;
            forced = Value::Null;
        }
    }
    let Some(mut best) = lowest(feasible.into_iter(), area) else {
        return Ok(too_large(plan, &part, &turned, n, notes));
    };
    let best_flat = lowest(all.iter().filter(|c| c.is_flat() && c.fits), area);
    if forced == "rotary" && !best.is_flat() {
        // A flat part forced onto the rotary axis is a question, never silent.
        if flat || best_flat.is_some_and(|f| f.score(area) + 1.0 < best.score(area)) {
            let text = format!(
                "This part is flat (thickness {:.1} mm of {:.0} mm). Rotary wastes {:.0}x its volume as chips and cuts it from a round bar.",
                np::min(size), np::max(size), best.waste
            );
            let options = vec![
                option("planar", "Use planar (recommended)", "plan uses the best flat set-up"),
                option("rotary", "Keep rotary anyway", "plan as requested"),
            ];
            let why = "a flat part belongs on the table: one or two set-ups, no chuck";
            if n.ask("rotary_for_flat_part", &text, why, options, true, "planar") == "planar" {
                let Some(f) = best_flat else { return type_error("'NoneType' object is not subscriptable") };
                best = f;
            }
        }
    } else if forced.is_null() {
        say_mode(best, best_flat, &all, area, part.machine.rotary_r_max, &mut n);
    }

    if let Some(out) = &part.out {
        mkdirs(out)?;
    }
    if let Some(stock) = part.stock {
        n.fact("stock", "Stock stated by the user [x0,y0,z0,x1,y1,z1]", stock.to_vec(), "user");
    }
    let mut setups = match &best.way {
        Way::Flat(ups) => setups::on_table(&part, ups, &mut n)?,
        Way::Round(i) => vec![setups::on_axis(&part, &turned[*i], &turned, &mut n)?],
    };
    part.mesh.positions = vec![];

    if !best.is_flat() {
        n.unchecked(
            "chuck jaw and headstock clearance against the holder and router",
            "the unit dimensions are estimates; the plan only keeps a grip zone",
        );
    }
    n.unchecked(
        "router body, dust boot and spindle housing against the part",
        "body radius and bristle height are not recorded",
    );
    n.unchecked(
        "collision of the tool with the remaining stock before the part is finished",
        "reach is tested against the finished part; rough passes are checked by the loop's validate step",
    );
    n.unchecked("work offsets and probing", "not recorded; G54 stays unset");
    if part.machine.source.starts_with("defaults") {
        n.unchecked("travel limits", "the controller export was not found; default numbers used");
    } else if !part.machine.assumed.is_empty() {
        n.unchecked("machine limits", format!("not stated: {}; those of an Elite Journeyman used", part.machine.assumed.join(", ")));
    }

    let missed = round(best.unreachable(), 1);
    let percent = best.percent(area);
    let mut reasons = Map::new();
    for (code, reason) in [
        (1, "tool flank or flute hits the part"),
        (2, "shank hits the part (deeper than the flute is long)"),
        (3, "collet nut / holder hits the part"),
        (reach::HIDDEN, "no line of sight from this axis"),
    ] {
        let count = best.codes.iter().filter(|c| **c == code).count();
        if count > 0 {
            reasons.insert(reason.into(), round(count as f64 * best.w_sub, 1).into());
        }
    }
    plan["expected"] = setups::expected(&setups, &part, missed, percent, reasons, area - best.unreachable());
    setups::finish(&mut setups, &part, percent);
    plan["undercuts"] = json!({
        "unreachable_mm2": missed, "unreachable_percent": round(percent, 2),
        "note": "surface no radial or vertical tool of this set-up can touch with the finish tool, split by cause in expected.unreachable_reasons_mm2",
    });

    let open = n.questions.iter().any(|q| q["blocking"] == true);
    let m = &part.machine;
    let pair = |v: [Num; 2]| v.map(Num::json);
    let limits = json!({
        "cutting_area_mm": [pair(m.x), pair(m.y)], "z_travel_mm": pair(m.z), "rotary_radius_max_mm": m.rotary_r_max,
        "planar_height_max_mm": m.planar_height_max, "source": m.source,
    });
    n.fact("machine", "Machine limits and Z plate (owner statements and controller export)", limits, "machine");
    let catalog: Vec<&Value> = part.tools.iter().map(|t| &t.cutter.json).collect();
    set(
        &mut plan,
        json!({
            "status": if open { "NEEDS_ANSWERS" } else { "READY" }, "facts": n.facts, "choices": n.choices,
            "questions": n.questions, "setups": setups, "not_checked": n.not_checked, "notes": notes,
            "tool_catalog": catalog, "design_tolerance_mm": 0.05, "answers": n.answers,
            "seconds": round(started.elapsed().as_secs_f64(), 1),
        }),
    );
    if let Some(out) = &part.out {
        replace(&out.join("plan.json"), dumps_as(&plan, style::INDENT).as_bytes())?;
    }
    Ok(plan)
}

/// The cutters in cutting order, from the inventory.
fn choose_tools(request: &Request, root: &Path, n: &mut Notes) -> Res<Vec<Cutter>> {
    let inventory = tools::inventory(root)?;
    let own = ["191.060.11", "191.635.11", "152.060.162"].map(String::from).to_vec();
    let skus = request.tool_skus.clone().filter(|s| !s.is_empty()).unwrap_or(own);
    // A cutter outside the inventory may be one of the common cutters, by its id.
    let rows: Vec<Value> = skus.iter().filter_map(|s| inventory.get(s).cloned().or_else(|| millroom_cutters::library_row(s))).collect();
    if rows.len() != skus.len() {
        return value("A tool SKU is not in inventory/cmt.json and not an id from list_cutters");
    }
    let names: Vec<Value> = inventory.keys().map(|k| k.as_str().into()).collect();
    n.fact("tools_available", "Cutters in the owner's inventory (inventory/cmt.json)", names, "inventory");
    // The catalogue has no stick-out. The plan needs one: flute + 3 mm, and it asks.
    let asked = n.answers.get("stickout").filter(|v| truthy(v)).map(float).transpose()?;
    let cutters: Vec<Cutter> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let role = ["rough", "semi", "finish"].get(i).unwrap_or(&"rest");
            Cutter::new(r, i + 1, role, tools::stickout(asked, r))
        })
        .collect::<Res<_>>()?;
    let order: Vec<String> = cutters
        .iter()
        .map(|c| format!("T{} {} {}", c.number, c.sku(), c.json["role"].as_str().unwrap_or_default()))
        .collect();
    n.choose(
        "tools",
        "Cutters in cutting order",
        order,
        "largest flat for roughing, Ø3.5 flat for the corners and slots the Ø6 cannot enter, tapered ball for the finish pass; all from the inventory",
        inventory.keys().filter(|k| !skus.contains(k)).map(|k| k.as_str().into()).collect(),
    );
    if !n.answers.contains_key("stickout") {
        let flute = cutters[cutters.len() - 1].flute.unwrap_or(10.0);
        let short = round(flute + 3.0, 1);
        let options = vec![
            option(short, "flute + 3 mm (assumed)", "shortest stick-out that exposes the whole flute"),
            option(round(flute + 10.0, 1), "flute + 10 mm", "reaches deeper, less stiff"),
        ];
        n.ask(
            "stickout",
            "How far do the cutters stand out of the collet (mm)? The catalog does not say.",
            "reach depends on it: the collet nut (25 mm wide) must clear the part; the plan assumes flute length + 3 mm",
            options,
            false,
            short,
        );
    }
    Ok(cutters)
}

fn ask_about_walls(found: &Value, min_wall: f64, n: &mut Notes) {
    let cavities = found["closed_cavities"].as_array().map_or(0, Vec::len);
    if cavities > 0 {
        let options = vec![
            option("keep", "Keep the design; it will not be milled (a hollow stays solid)", "the cavity stays filled; deviation reported there"),
            option("open", "Open the cavity to the outside in the design (you change the model)", "new file needed"),
        ];
        let text = format!("The model has {cavities} closed cavity(ies); no tool can make them.");
        n.ask("cavities", &text, "a closed air pocket cannot be milled", options, true, "keep");
    }
    let limit = g(min_wall);
    if let Some([w, rest @ ..]) = found["thin_walls"]["regions"].as_array().map(Vec::as_slice) {
        let thickness = repr(&w["thickness_mm"]);
        let text = format!(
            "{} wall region(s) are thinner than {limit} mm (thinnest {thickness} mm, about {} mm2 at {}).",
            rest.len() + 1, repr(&w["area_mm2"]), repr(&w["centre_mm"])
        );
        let options = vec![
            option("keep", "Keep the design and cut it with finish passes only", "risk of breakage; deviation reported"),
            option("limit", format!("Accept walls down to {thickness} mm (answer min_wall_mm)"), "plan continues without this question"),
            option("change", "Thicken the wall in the design (you change the model)", "new file needed"),
        ];
        let why = "a wall this thin breaks or chatters; the plan never thickens the design by itself";
        n.ask("thin_walls", &text, why, options, true, "keep");
    }
    if found["pitch_mm"].as_f64().is_some_and(|p| p > min_wall / 2.0 + 1e-9) {
        let pitch = repr(&found["pitch_mm"]);
        n.unchecked(
            format!("walls thinner than {limit} mm"),
            format!("the check grid is {pitch} mm (use --quality normal or fine to see walls down to {limit} mm)"),
        );
    }
}

/// All ways to set up the part: three axes from one side, the other or both, then round each axis.
fn candidates_of(part: &Part, s: &reach::Samples, q: &Quality, turned: &[Turned], flat: bool, rotary_asked: bool) -> Vec<Candidate> {
    let (m, tools, threads) = (&part.machine, &part.tools, part.ctx.threads);
    let r = Reach::new(&s.pos, &s.nrm, s.weight, q.cell, q.test, false);
    let codes: Vec<Vec<u8>> = UPS.iter().map(|up| reach::best(&r.run(up.u, tools, threads))).collect();
    let [long, short] = m.area();
    let mut all = vec![];
    for (first, axis) in [(0, 2), (2, 0), (4, 1)] {
        let height = part.size[axis];
        let (a, b) = (part.size[(axis + 1) % 3], part.size[(axis + 2) % 3]);
        let fits = a.max(b) + 12.0 <= long && a.min(b) + 12.0 <= short && height <= m.planar_height_max;
        for ups in [vec![first], vec![first + 1], vec![first, first + 1]] {
            let mut best = reach::best(ups.iter().map(|i| &codes[*i]));
            let thick = !part.stock.is_some_and(|s| ((s[5] - s[2]) - height).abs() > 0.01);
            if ups.len() == 1 && thick {
                // The face on the table is formed by the stock itself, not by a tool.
                let u = UPS[ups[0]].u;
                let table = np::min(s.pos.iter().map(|p| np::dot(*p, u))) + 0.05;
                for (code, (p, n)) in best.iter_mut().zip(&r.sub) {
                    if np::dot(*n, u) < -0.99 && np::dot(*p, u) <= table {
                        *code = 0;
                    }
                }
            }
            all.push(Candidate {
                way: Way::Flat(ups), fits, skipped: None, codes: best, w_sub: r.w_sub, waste: 0.0, axis, radius: 0.0,
            });
        }
    }
    let percents = all.iter().filter(|c| c.fits).map(|c| c.percent(s.area));
    let best_flat = percents.fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.min(b)))).unwrap_or(100.0);
    let wanted = rotary_asked || (best_flat > 1.0 && !flat);
    for (i, t) in turned.iter().enumerate() {
        let waste = PI * (t.radius + 0.5).powf(2.0) * (part.size[t.axis] + 20.0) / part.volume.max(1.0);
        let fits = t.radius + 0.5 <= m.rotary_r_max;
        let mut c = Candidate {
            way: Way::Round(i), fits, skipped: None, codes: vec![], w_sub: 0.0, waste, axis: t.axis, radius: t.radius,
        };
        if fits && !wanted {
            c.skipped = Some(if flat {
                "flat part".into()
            } else {
                format!("a flat set-up already leaves only {best_flat:.1} %")
            });
        } else if fits {
            let (pos, nrm) = (t.apply(&s.pos), t.turn(&s.nrm));
            let r = Reach::new(&pos, &nrm, s.weight, q.cell, q.test, true);
            let angles = np::arange(0.0, 360.0, q.a_step);
            let parts = np::parallel(angles.len(), threads, |span| {
                let codes = angles[span].iter().map(|a| {
                    let (sin, cos) = trig::sin_cos(a.to_radians());
                    reach::best(&r.run([0.0, sin, cos], tools, 1))
                });
                reach::best(&codes.collect::<Vec<_>>())
            });
            c.codes = reach::best(parts.iter().filter(|p| !p.is_empty()));
            c.w_sub = r.w_sub;
        }
        all.push(c);
    }
    all
}

/// The plan of a part that fits no set-up.
fn too_large(mut plan: Value, part: &Part, turned: &[Turned], mut n: Notes, notes: Vec<Value>) -> Value {
    let [long, short] = part.machine.area();
    let (least, most) = (np::min(part.size), np::max(part.size));
    let mut reasons = vec![];
    if most > long || least > short {
        reasons.push(format!("the part is {most:.0} mm long; the cutting area is {long:.0} x {short:.0} mm"));
    }
    reasons.push(format!(
        "rotary needs radius <= {} mm (Z plate); smallest axis radius found {:.1} mm",
        repr_float(part.machine.rotary_r_max),
        np::min(turned.iter().map(|t| t.radius))
    ));
    let reasons = reasons.join("; ");
    n.questions.push(json!({
        "id": "too_large", "text": format!("The part does not fit the machine as given ({reasons})."),
        "why": "the plan never scales or cuts the design itself", "blocking": true, "default": "check_units",
        "choices": [
            option("check_units", format!("The units may be wrong: it would be {:.1} mm if the file is in inches' hundredths... give units", most / 25.4), "plan is made again"),
            option("scale", "Scale the model (you decide the factor and give the new file)", "plan is made again"),
            option("split", "Split the part into pieces in CAD and plan each", "one plan per piece"),
        ],
    }));
    set(
        &mut plan,
        json!({
            "status": "REJECTED", "reason": format!("the part does not fit any set-up: {reasons}"), "facts": n.facts,
            "choices": n.choices, "setups": [], "notes": notes, "questions": n.questions,
        }),
    );
    plan
}

/// The reason for the kind of set-up when nobody asked for one.
fn say_mode(best: &Candidate, best_flat: Option<&Candidate>, all: &[Candidate], area: f64, r_max: f64, n: &mut Notes) {
    let percent = best.percent(area);
    if best.is_flat() {
        let why: Vec<String> = all
            .iter()
            .filter(|c| !c.is_flat())
            .map(|c| {
                let axis = AXES[c.axis];
                if !c.fits {
                    return format!("axis {axis}: too big for the Z plate (R {:.1} > {r_max:.1})", c.radius);
                }
                let missed = if c.skipped.is_some() { "nan".into() } else { format!("{:.1}", c.percent(area)) };
                format!("axis {axis}: unreachable {missed} %, wastes {:.1}x", c.waste)
            })
            .collect();
        let reason = format!("unreachable {percent:.1} % with the tools; rotary: {}", why.join("; "));
        n.choose("mode", "Set-up kind", format!("planar, {} side(s)", best.sides()), reason, vec![]);
    } else if let Some(f) = best_flat {
        let other = f.percent(area);
        let reason = format!("unreachable {percent:.1} % on the rotary axis against {other:.1} % for the best flat set-up");
        n.choose("mode", "Set-up kind", "rotary", reason, vec![format!("planar {} side ({other:.1} %)", f.sides()).into()]);
    }
}
