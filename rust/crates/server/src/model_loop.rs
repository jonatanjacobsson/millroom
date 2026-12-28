//! Correction loop from a 3D model to a validated NC program (`scripts/model_loop.py`, research/validate/CONTRACT.md
//! section 3).
//!
//! plan -> carve -> post -> mill-review -> validate -> part check against the design -> correct -> repeat
//!
//! Rules (the contract, stated once):
//!   * A correction is a carve option (clearance, stepdown, entry, avoid regions), never an edit of posted text.
//!   * A change is kept only when the findings go down and the deviation stays inside the tolerance (or, when a round
//!     already was outside it, does not grow). The best round wins, never the last one by default.
//!   * It stops at zero findings, after MAX_ROUNDS, when a round changes nothing, or when only fixes that need the
//!     user are left. It never changes the user's dimensions, tolerance, stock, fixtures or tools. It asks.
//!   * Final answer: VALIDATED IN MODEL, NEEDS DECISION or NOT SOLVED, with the reason.
//!
//! A clean result means no known collision in the stated geometry. It never lifts BLOCKED or MANUAL REVIEW and never
//! authorizes machining.
//!
//! Files per loop, under out/loop/NAME/: plan.json, state.json (resume), cache/ (carve results by request digest),
//! round-N/round.json, round-N/bench/ (the bench cases, so the app can show the round), best.json, result.json.
//! Either backend continues a loop of the other.
use crate::app::App;
use crate::carve_job::{load_cutters, make_options, say, synthetic, Build, INVENTORY};
use crate::carve_mesh::read_stl;
use crate::util::{list, mkdirs, num, read_json, read_text, rename, without, write};
use millroom_model::mesh::stl_bytes;
use millroom_model::np;
use millroom_py::{
    dumps, dumps_as, get, get_true, item,
    json::{INDENT, SORTED},
    loads, number, os_error, repr, round, sha256, str, strip, truthy, type_error, type_name, update, value, Kind, Num,
    PyError, Res,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_ROUNDS: usize = 8;
const THREADS: i64 = 4;
const MIN_STEPDOWN: f64 = 0.1;
/// A kept change must remove a group or at least this share of the occurrences.
const MIN_GAIN: f64 = 0.02;
const CLEARANCE_STEP: f64 = 2.0;
const AVOID_PAD_MM: f64 = 3.0;
const AVOID_PAD_DEG: f64 = 15.0;
const FEED_FACTOR: f64 = 0.7;
const MIN_FEED_SHARE: f64 = 0.5;
const VALIDATE_LIMIT: Duration = Duration::from_secs(300);
const NEEDS_USER: [&str; 6] =
    ["increase_stickout", "longer_tool", "move_fixture", "raise_plate", "ask_breakthrough", "define_tool"];

/// Which correction can be sent to the carve calculation today. Another one is not applied: it is recorded as
/// unavailable with its reason and the finding stays. Update this when carve gains an option.
fn carve_option(action: &str) -> Option<&'static str> {
    Some(match action {
        "raise_clearance" | "retract_before_rapid" => "clearance_mm",
        "reduce_stepdown" => "stepdown_mm",
        "reduce_feed" => "feed_mm_min",
        "ramp_entry" => "entry",
        "avoid_region" => "avoid_regions",
        _ => return None,
    })
}

fn severity(group: &Value) -> usize {
    let order = ["collision", "limit", "margin", "process"];
    order.iter().position(|s| group["severity"] == *s).unwrap_or(9)
}

fn digest(v: &Value) -> String {
    sha256(dumps_as(v, SORTED).as_bytes())
}

fn or_null(v: Option<&Value>) -> Value {
    v.cloned().unwrap_or_default()
}

fn index_error<T>() -> Res<T> {
    Err(PyError::new(Kind::Other, "list index out of range"))
}

/// `list(v)`
fn listed(v: &Value) -> Res<Vec<Value>> {
    match v {
        Value::Array(a) => Ok(a.clone()),
        _ => type_error(format!("'{}' object is not iterable", type_name(v))),
    }
}

/// `pathlib.Path(text)`: without a leading `./` and doubled or trailing slashes.
fn py_path(text: &str) -> PathBuf {
    let path: PathBuf = Path::new(text).components().filter(|c| *c != Component::CurDir).collect();
    if path.as_os_str().is_empty() {
        ".".into()
    } else {
        path
    }
}

// ----------------------------------------------------------------------------------------------- plan

/// A job plan from a millroom-plan/1 file for one set-up (the first by default).
pub fn from_millroom_plan(raw: &Value, setup: Option<&str>) -> Res<Value> {
    if raw["status"] != "READY" {
        let mut blocking = Vec::new();
        for q in list(raw, "questions").iter().filter(|q| get_true(q, "blocking").is_some()) {
            blocking.push(str(item(q, "text")?));
        }
        let status = str(&raw["status"]);
        return value(format!("The plan is {status}, not READY. Questions: {}", blocking.join(" | ")));
    }
    let mut chosen = None;
    for s in item(raw, "setups")?.as_array().into_iter().flatten() {
        if setup.is_none_or(|wanted| s["id"] == wanted) {
            chosen = Some(s);
            break;
        }
    }
    let Some(chosen) = chosen else {
        return value(format!("The plan has no set-up {}", setup.unwrap_or("None")));
    };
    let carve = item(chosen, "carve")?;
    let none = json!({});
    let opts = get_true(carve, "options").unwrap_or(&none);
    let mut settings = Map::new();
    for k in
        ["tolerance_mm", "scallop_mm", "feed_mm_min", "plunge_mm_min", "stepdown_mm", "spindle_rpm", "clearance_mm"]
    {
        if let Some(v) = opts.get(k) {
            settings.insert(k.into(), v.clone());
        }
    }
    let rough = get_true(opts, "allowance_mm").map_or(Ok(json!(0.3)), |a| match a.as_array() {
        Some(a) => Ok(a[0].clone()),
        None => type_error(format!("'{}' object is not subscriptable", type_name(a))),
    })?;
    settings.insert("rough_allowance_mm".into(), rough);
    let mut per_tool_feed = Value::Null;
    if let Some(Value::Array(feeds)) = settings.get("feed_mm_min") {
        // make_options takes one number; the list is kept in the state.
        let feeds = feeds.iter().map(crate::util::float).collect::<Res<Vec<f64>>>()?;
        if feeds.is_empty() {
            return value("max() iterable argument is empty");
        }
        settings.insert("feed_mm_min".into(), np::max(feeds.iter().copied()).into());
        per_tool_feed = feeds.into();
    }
    // Per-tool allowance, stepover, y_limit_mm, region_limits and the like go to carve as they are.
    let known =
        ["synthetic", "stepdown_mm", "feed_mm_min", "clearance_mm", "plunge_mm_min", "spindle_rpm", "tolerance_mm"];
    let extra: Map<String, Value> = opts
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| !settings.contains_key(*k) && !known.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let path = get_true(raw, "model").and_then(|m| m.get("path")).map_or("part".into(), str);
    let base = Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let id = str(item(chosen, "id")?);
    let mut tools = Vec::new();
    for t in item(carve, "tools")?.as_array().into_iter().flatten() {
        tools.push(json!({"number": item(t, "number")?, "sku": item(t, "sku")?, "role": or_null(t.get("role")),
                          "stickout_mm": or_null(t.get("stickout"))}));
    }
    Ok(json!({
        "version": 1, "source_schema": raw["schema"],
        "part": {"name": format!("{base}{id}"), "model": item(chosen, "model_path")?},
        "mode": item(carve, "mode")?, "stock": item(carve, "stock")?, "tolerance_mm": item(raw, "design_tolerance_mm")?,
        "tools": tools, "setups": [{"name": id, "fixtures": [], "rotary": or_null(chosen.get("rotary"))}],
        "settings": settings, "carve_extra": extra, "per_tool_feed": per_tool_feed,
        "avoid": get_true(carve, "avoid").cloned().unwrap_or_else(|| json!([])),
        "plan_avoid_regions": chosen.get("avoid_regions").cloned().unwrap_or_else(|| json!([])), "per_tool": true,
        "questions": raw.get("questions").cloned().unwrap_or_else(|| json!([])),
        "synthetic": get_true(opts, "synthetic").is_some(), "title": format!("{base} {id} (loop)"),
    }))
}

/// A job plan: millroom-plan/1 or the plain one (part, mode, stock, tolerance_mm, tools, setups, settings, per_tool,
/// questions). Anything the loop needs and the plan lacks is an error, never a guess.
pub fn load_plan(path: &Path, setup: Option<&str>) -> Res<Value> {
    let mut plan = loads(read_text(path)?.as_bytes())?;
    if plan["schema"] == "millroom-plan/1" {
        plan = from_millroom_plan(&plan, setup)?;
    }
    for key in ["part", "mode", "stock", "tolerance_mm", "tools"] {
        if get(&plan, key).is_none_or(|v| *v == json!([]) || v == "") {
            return value(format!("The plan has no {key}"));
        }
    }
    if plan["mode"] != "rotary" && plan["mode"] != "planar" {
        return value("mode is rotary or planar");
    }
    if plan["stock"].as_array().is_none_or(|s| s.len() != 6) {
        return value("stock is x0 y0 z0 x1 y1 z1");
    }
    let name: String =
        plan["part"].get("name").map(str).unwrap_or_default().chars().filter(char::is_ascii_alphanumeric).collect();
    if name.is_empty() {
        return value("The part needs a name of letters and digits");
    }
    plan["part"]["bench_id"] = name.into();
    // One program per tool while Auto Tool Zero is off.
    for (key, default) in [("per_tool", json!(true)), ("settings", json!({})), ("questions", json!([]))] {
        if plan.get(key).is_none() {
            plan[key] = default;
        }
    }
    let numbers = list(&plan, "tools").iter().map(|t| item(t, "number")).collect::<Res<Vec<_>>>()?;
    if (1..numbers.len()).any(|i| numbers[..i].iter().any(|n| millroom_py::eq(n, numbers[i]))) {
        return value("Tool numbers must be distinct");
    }
    Ok(plan)
}

fn tool_values(plan: &Value, key: &str) -> Res<Vec<Value>> {
    list(plan, "tools").iter().map(|t| item(t, key).cloned()).collect()
}

// --------------------------------------------------------------------------------------- the options state

/// A plan's avoid region (cylinder_x or box with x0 x1) or a carve region as carve's `avoid_regions` entry.
fn carve_region(r: &Value, mode: &str) -> Res<Value> {
    let mut out = if r.get("x").is_some() {
        r.clone()
    } else {
        let mut out = json!({"x": [item(r, "x0")?, item(r, "x1")?]});
        if mode == "rotary" {
            out["a_deg"] = r.get("a_deg").map_or(Ok(vec![0.into(), 360.into()]), listed)?.into();
        } else {
            out["y"] = match get_true(r, "y") {
                Some(y) => listed(y)?.into(),
                None => json!([item(r, "y0")?, item(r, "y1")?]),
            };
        }
        out
    };
    if out.get("reason").is_none() {
        let reason = get_true(r, "role").or_else(|| get_true(r, "reason"));
        out["reason"] = reason.cloned().unwrap_or_else(|| "plan".into());
    }
    let known = ["x", "a_deg", "y", "tool", "reason", "pad_mm", "pad_a_deg"];
    if let Some(m) = out.as_object_mut() {
        m.retain(|k, _| known.contains(&k.as_str()));
    }
    Ok(out)
}

/// The options a round starts from: the synthetic ones plus the plan's settings.
pub fn initial_state(plan: &Value, threads: i64) -> Res<Value> {
    let count = list(plan, "tools").len();
    let known = synthetic();
    let given = plan["settings"].as_object().cloned().unwrap_or_default();
    let (settings, other): (Map<_, _>, Map<_, _>) = given.into_iter().partition(|(k, _)| known.contains_key(k));
    let mut ignored: Vec<String> = other.into_iter().map(|(k, _)| k).collect();
    ignored.sort();
    let settings = Value::Object(settings);
    let (options, _) = make_options(count, &settings)?;
    let feed =
        get_true(plan, "per_tool_feed").cloned().unwrap_or_else(|| vec![options["feed_mm_min"].clone(); count].into());
    let mode = str(&plan["mode"]);
    let avoid = list(plan, "avoid").iter().map(|r| carve_region(r, &mode)).collect::<Res<Vec<_>>>()?;
    Ok(json!({
        "settings": settings, "extra": get_true(plan, "carve_extra").cloned().unwrap_or_else(|| json!({})),
        "ignored_settings": ignored, "stepdown": options["stepdown_mm"],
        "clearance": vec![options["clearance_mm"].clone(); count], "entry": vec!["plunge"; count], "avoid": avoid,
        "feed": feed, "feed0": feed, "threads": threads,
    }))
}

impl App {
    /// `{x, y, z, a}` feed limits of the controller export, or None when the export is missing.
    fn controller_feed_limits(&self) -> Option<Value> {
        let limits = self.controller_limits().ok()?;
        let feed = limits["feed"].as_object()?;
        Some(Value::Object(feed.iter().map(|(k, v)| (k.to_lowercase(), v.clone())).collect()))
    }

    pub fn carve_overrides(&self, state: &Value) -> Value {
        let mut out = get_true(state, "extra").cloned().unwrap_or_else(|| json!({}));
        if out.get("max_feed").is_none() {
            // The controller's axis limits: the time estimate and the A rate need them.
            if let Some(limits) = self.controller_feed_limits() {
                out["max_feed"] = limits;
            }
        }
        for (option, own) in [
            ("stepdown_mm", "stepdown"),
            ("clearance_mm", "clearance"),
            ("feed_mm_min", "feed"),
            ("threads", "threads"),
            ("entry", "entry"),
        ] {
            out[option] = state[own].clone();
        }
        let avoid: Vec<Value> = list(&out, "avoid_regions").iter().chain(list(state, "avoid")).cloned().collect();
        if !avoid.is_empty() {
            out["avoid_regions"] = avoid.into();
        }
        out
    }
}

// ------------------------------------------------------------------------------------------- validate

/// A posted program inside the joined text: name, first and last line, digest.
pub type Span = (String, usize, usize, String);

/// The posted programs joined in cutting order, byte for byte: validation runs on one continuing stock.
pub fn sequence_nc(programs: &Value) -> Res<(String, Vec<Span>)> {
    let (mut all, mut spans, mut line) = (String::new(), Vec::new(), 1);
    for p in programs.as_array().into_iter().flatten() {
        let (name, digest) = (str(item(p, "name")?), str(item(p, "digest")?));
        let text = read_text(Path::new(&str(item(p, "nc")?)))?;
        // Posted programs have no CR; Python reads one as a line end, which changes the digest.
        if text.contains('\r') || sha256(text.as_bytes()) != digest {
            return value(format!("{name} changed after it was posted"));
        }
        let open = !text.is_empty() && !text.ends_with('\n');
        let count = text.matches('\n').count() + usize::from(open);
        spans.push((name, line, (line + count).saturating_sub(1), digest));
        all += &text;
        if open {
            all.push('\n');
        }
        line += count;
    }
    Ok((all, spans))
}

/// The cutter of the catalog plus what the plan states about its mounting (stickout_mm, holder, collet_nut, body).
/// Nothing is guessed here: a value neither source has stays missing and the core reports it.
fn tool_body(cutter: &Value, plan: &Value) -> Value {
    let mut body = without(cutter, &["number"]);
    let given = list(plan, "tools").iter().find(|t| t["number"] == cutter["number"]).unwrap_or(&Value::Null);
    for (key, own) in
        [("stickout_mm", "stickout"), ("holder", "holder"), ("collet_nut", "collet_nut"), ("body", "body")]
    {
        if let Some(v) = get(given, key) {
            body[own] = v.clone();
        }
    }
    body
}

fn first_setup(plan: &Value) -> &Value {
    list(plan, "setups").first().unwrap_or(&Value::Null)
}

pub fn validate_job(plan: &Value, cutters: &[Value]) -> Value {
    let setup = first_setup(plan);
    let tools: Map<String, Value> = cutters.iter().map(|c| (str(&c["number"]), tool_body(c, plan))).collect();
    json!({
        "stock": plan["stock"], "fixtures": setup.get("fixtures").cloned().unwrap_or_else(|| json!([])), "tools": tools,
        "breakthrough_allowance_mm": or_null(setup.get("breakthrough_allowance_mm")),
        "plate_height_mm": or_null(setup.get("plate_height_mm")),
    })
}

impl App {
    /// The `rotary` of a validate request. A rotary plan always gets a unit, never a flat-block check: the plan's own
    /// unit (dimensions, or a path to the dimensions file) else the project's K12-100 table.
    pub fn rotary_unit_for(&self, plan: &Value) -> Res<Value> {
        if plan["mode"] != "rotary" {
            return Ok(Value::Null);
        }
        let given = match first_setup(plan)["rotary"].get("unit") {
            Some(Value::String(path)) => self.json(path)?,
            Some(unit) => unit.clone(),
            None => Value::Null,
        };
        Ok(json!({"unit": if truthy(&given) { given } else { self.json("research/rotary/dimensions.json")? }}))
    }

    /// Contract section 1, in a process of its own: its progress lines stay out of the log and its memory is
    /// returned at the end.
    fn validate_programs(&self, programs: &Value, plan: &Value, cutters: &[Value], threads: &Value) -> Res<Value> {
        let (nc, spans) = sequence_nc(programs)?;
        // The rotary unit and the controller's feed and travel limits are project facts (research/rotary,
        // research/masso); a plan may state its own unit. G54 is never guessed: without it travel is not checked.
        let mut limits = self.controller_limits()?;
        if let Some(g54) = get_true(first_setup(plan), "g54") {
            limits["g54"] = g54.clone();
        }
        let request = json!({
            "nc": nc, "job": validate_job(plan, cutters), "rotary": self.rotary_unit_for(plan)?,
            "geometry": self.json("web/setup-geometry.json")?, "machine": self.profile()?, "index": self.gcodes(),
            "limits": limits, "options": {"margin_mm": 1.0, "threads": threads},
        });
        let mut result = run_validate(&request)?;
        let core = &result["core"];
        let stub = if get_true(core, "stub").is_some() { " (stub)" } else { "" };
        result["backend"] = format!("core {}{stub}", str(&core["version"])).into();
        let spans = spans.into_iter().map(|(n, a, b, d)| json!({"name": n, "first": a, "last": b, "sha256": d}));
        result["sequence"] = json!({"sha256": sha256(nc.as_bytes()), "programs": spans.collect::<Vec<_>>()});
        result["authorizes_machining"] = false.into();
        Ok(result)
    }
}

fn run_validate(request: &Value) -> Res<Value> {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(crate::core::binary()?);
    command.arg("validate");
    // SAFETY: prctl is async-signal-safe. The check ends with the loop's thread that started it.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        })
    };
    let out = crate::process::run(&mut command, Some(&request.to_string()), VALIDATE_LIMIT).map_err(|e| {
        let text = if e.kind == Kind::Value {
            "timed out · validate".into()
        } else {
            format!("could not start · {}", e.text())
        };
        PyError::from(format!("Rust core {text}"))
    })?;
    let Ok(result @ Value::Object(_)) = loads(out.stdout.as_bytes()) else {
        let detail = strip(&out.stderr);
        let skip = detail.chars().count().saturating_sub(500);
        let detail: String = detail.chars().skip(skip).collect();
        return value(format!("Rust core failed · {detail}"));
    };
    match result.get("error") {
        None if out.code == Some(0) => Ok(result),
        e => value(format!("Rust core · {}", e.map_or_else(|| out.code.unwrap_or(-1).to_string(), str))),
    }
}

/// Smaller is better: collisions first, then groups, then occurrences.
pub fn findings_key(groups: &[Value]) -> [i64; 3] {
    let count = |g: &Value| g.get("count").map_or(1, |c| c.as_i64().or(c.as_f64().map(|v| v as i64)).unwrap_or(0));
    let hits = groups.iter().filter(|g| g["severity"] == "collision").count();
    [hits as i64, groups.len() as i64, groups.iter().map(count).sum()]
}

// ---------------------------------------------------------------------------------------- corrections

/// `(option, tools, new value)` as text: what a tried change is remembered by.
type Signature = [String; 3];

fn signature(c: &Value) -> Signature {
    [str(&c["option"]), dumps(&c["indices"]), dumps(&c["new"])]
}

#[derive(Default)]
pub struct Proposal {
    pub changes: Vec<Value>,
    pub questions: Vec<Value>,
    pub unavailable: Vec<Value>,
}

/// `state[key][i]`
fn at<'a>(state: &'a Value, key: &str, i: usize) -> Res<&'a Value> {
    list(state, key).get(i).map_or_else(index_error, Ok)
}

fn whole(v: &Value) -> Res<Num> {
    number(v).map_or_else(|| type_error(format!("a number is required, not '{}'", type_name(v))), Ok)
}

/// Changes of the options state, questions for the user, and fixes that carve cannot take yet. Nothing here touches
/// stock, fixtures, tools or tolerance.
pub fn propose(
    catalog: &Value,
    groups: &[Value],
    state: &Value,
    plan: &Value,
    cutters: &[Value],
    tabu: &BTreeSet<Signature>,
) -> Res<Proposal> {
    let mut out = Proposal::default();
    let mut seen = BTreeSet::new();
    let mut groups: Vec<&Value> = groups.iter().collect();
    groups.sort_by_key(|g| severity(g));
    for g in groups {
        let id = item(g, "id")?;
        let none = json!({});
        let fix = get_true(g, "fix").unwrap_or(&none);
        let action = fix.get("action").map_or("none".into(), str);
        let asks = get_true(fix, "needs_user").is_some();
        if action == "none" {
            if asks {
                out.questions.push(ask(catalog, g, fix, cutters)?);
            }
            continue;
        }
        if g["code"] == "feed_over_limit" {
            // What F means in a block that moves A and XYZ is unverified: measure, do not slow the cut.
            let text = format!(
                "{} moves ask for more A rate than the controller allows if F is read along XYZ only. \
                 How MASSO reads F in a block with A is not measured here.",
                g.get("count").map_or("0".into(), str)
            );
            out.questions.push(json!({
                "id": id, "action": "measure_feed_meaning", "code": "feed_over_limit", "line": g["worst"]["line"], "text": text,
                "choices": ["Run the short feed test (one A + X move, timed) and state the result",
                            "Accept the slower of the two readings as the run time"],
            }));
            continue;
        }
        let why = format!(
            "{} ({}, {}, {}x): {}",
            str(id),
            str(item(g, "kind")?),
            str(item(g, "severity")?),
            g.get("count").map_or("1".into(), str),
            fix.get("text").map(str).unwrap_or_default()
        );
        if asks || NEEDS_USER.contains(&action.as_str()) {
            out.questions.push(ask(catalog, g, fix, cutters)?);
            continue;
        }
        let mut refuse = |why: String| out.unavailable.push(json!({"action": action, "group": id, "why": why}));
        let Some(option) = carve_option(&action) else {
            refuse("the loop has no carve option for it".into());
            continue;
        };
        let tool = or_null(g.get("tool"));
        let own = cutters.iter().position(|c| millroom_py::eq(&c["number"], &tool));
        let indices = own.map_or_else(|| (0..cutters.len()).collect(), |i| vec![i]);
        let old = |key: &str| indices.iter().map(|i| at(state, key, *i)).collect::<Res<Vec<_>>>();
        let wanted = fix.get("value").unwrap_or(&Value::Null);
        let mut change = json!({"action": action, "tool": tool, "option": option});
        match option {
            "clearance_mm" => {
                let old = old("clearance")?;
                let least = if truthy(wanted) { whole(wanted)?.f() } else { 0.0 };
                let new =
                    old.iter().map(|o| Ok((whole(o)?.f() + CLEARANCE_STEP).max(least))).collect::<Res<Vec<_>>>()?;
                change["indices"] = indices.clone().into();
                change["old"] = json!(old);
                change["new"] = new.into();
            }
            "entry" => {
                let old = old("entry")?;
                if old.iter().all(|e| *e == "ramp") {
                    refuse("entry is already a ramp".into());
                    continue;
                }
                change["indices"] = indices.clone().into();
                change["old"] = json!(old);
                change["new"] = vec!["ramp"; indices.len()].into();
            }
            "avoid_regions" => {
                let Some(region) = region_around(g, &tool, &str(item(plan, "mode")?))? else {
                    refuse("the finding has no point to put a region around".into());
                    continue;
                };
                change["old"] = Value::Null;
                change["new"] = region;
            }
            "stepdown_mm" => {
                let old = old("stepdown")?;
                let mut new = Vec::new();
                for o in &old {
                    let half = whole(o)? / 2.into();
                    let less = if truthy(wanted) { half.min(whole(wanted)?) } else { half };
                    new.push(Num::F(MIN_STEPDOWN).max(less));
                }
                if old.iter().zip(&new).all(|(a, b)| a.as_f64().is_some_and(|a| (a - b.f()).abs() < 1e-9)) {
                    refuse(format!("stepdown is already at {MIN_STEPDOWN} mm"));
                    continue;
                }
                change["indices"] = indices.clone().into();
                change["old"] = json!(old);
                change["new"] = new.into_iter().map(Num::json).collect();
            }
            _ => {
                // Never below half of the stated feed: a slower program is a cost the user should weigh.
                let feeds = |key: &str| list(state, key).iter().map(|f| Ok(whole(f)?.f())).collect::<Res<Vec<_>>>();
                let now = feeds("feed")?;
                let stated = if state.get("feed0").is_some() { feeds("feed0")? } else { now.clone() };
                let new: Vec<f64> =
                    now.iter().zip(&stated).map(|(f, s)| (f * FEED_FACTOR).max(s * MIN_FEED_SHARE)).collect();
                if new.iter().zip(&now).all(|(n, f)| *n >= f - 1e-9) {
                    refuse("feed is already at 50% of the stated feed".into());
                    continue;
                }
                change["tool"] = Value::Null;
                change["old"] = state["feed"].clone();
                change["new"] = new.into();
            }
        }
        change["why"] = strip(&why).into();
        change["group"] = id.clone();
        let sign = signature(&change);
        if !tabu.contains(&sign) && seen.insert(sign) {
            out.changes.push(change);
        }
    }
    out.questions = merge_questions(out.questions);
    Ok(out)
}

/// An avoid region of the tool around the worst and first point of a finding: x +-3 mm, and +-15 degrees of A (rotary)
/// or +-3 mm of Y (planar). A guess at the extent, stated in `reason`.
fn region_around(group: &Value, tool: &Value, mode: &str) -> Res<Option<Value>> {
    let points: Vec<&Value> = ["worst", "first"].iter().filter_map(|k| get_true(&group[*k], "point")).collect();
    if points.is_empty() || tool.is_null() {
        return Ok(None);
    }
    let span = |axis: usize, turn: bool, pad: f64| -> Res<Value> {
        let mut all = Vec::new();
        for p in &points {
            let v = whole(p.get(axis).map_or_else(index_error, Ok)?)?.f();
            all.push(if turn { v.rem_euclid(360.0) } else { v });
        }
        Ok(json!([round(np::min(all.iter().copied()) - pad, 3), round(np::max(all.iter().copied()) + pad, 3)]))
    };
    let code = or_null(group.get("code").or(group.get("kind")));
    let mut region = json!({"tool": tool, "x": span(0, false, AVOID_PAD_MM)?,
                            "reason": format!("loop: {} {}", str(item(group, "id")?), str(&code))});
    if mode == "rotary" {
        region["a_deg"] = span(3, true, AVOID_PAD_DEG)?;
    } else {
        region["y"] = span(1, false, AVOID_PAD_MM)?;
    }
    Ok(Some(region))
}

pub fn apply_changes(state: &Value, changes: &[Value]) -> Value {
    let mut new = state.clone();
    for c in changes {
        let key = match c["option"].as_str() {
            Some("clearance_mm") => "clearance",
            Some("entry") => "entry",
            Some("avoid_regions") => {
                crate::util::list_mut(&mut new, "avoid").push(c["new"].clone());
                continue;
            }
            Some("feed_mm_min") => {
                new["feed"] = c["new"].clone();
                continue;
            }
            _ => "stepdown",
        };
        for (i, v) in list(c, "indices").iter().zip(list(c, "new")) {
            new[key][i.as_u64().unwrap_or(0) as usize] = v.clone();
        }
    }
    new
}

/// A question with concrete choices; never an answer taken for the user.
fn ask(catalog: &Value, group: &Value, fix: &Value, cutters: &[Value]) -> Res<Value> {
    let action = fix.get("action").map_or("none".into(), str);
    let text = match get_true(fix, "text") {
        Some(t) => t.clone(),
        None => format!("{} on {}", str(item(group, "kind")?), str(&group["target"])).into(),
    };
    let or = |key: &str, other: &str| get_true(group, key).map_or(other.into(), str);
    let mut choices: Vec<String> = Vec::new();
    let fixed: &[&str] = match action.as_str() {
        "longer_tool" | "increase_stickout" => {
            for row in longer_candidates(catalog, cutters, &group["tool"])? {
                let [sku, length, flute] = ["sku", "length", "flute"].map(|k| str(&row[k]));
                choices.push(format!("Use {sku} (length {length} mm, flute {flute} mm) instead"));
            }
            &["Allow more stickout and state the value in mm", "Accept that this part is left uncut"]
        }
        "move_fixture" => &["Move the fixture and state its new place", "Accept the finding for this set-up"],
        "raise_plate" => &["Raise the Z plate and state plate_height_mm", "Remove the plate for this cut"],
        "ask_breakthrough" => &["State a breakthrough allowance in mm", "Keep the cut above the spoilboard"],
        "define_tool" => &["Define the tool in the controller table and state its number", "Remove that tool change"],
        _ => {
            let (target, part) = (or("target", "body"), or("part", "tool"));
            choices.push(format!("Move or remove the {target} that the {part} reaches"));
            &["Keep the cut away from that region (needs carve's avoid-region option)", "Accept the finding"]
        }
    };
    choices.extend(fixed.iter().map(|c| c.to_string()));
    Ok(json!({"id": item(group, "id")?, "action": action, "code": group["code"], "text": text, "choices": choices,
              "line": group["worst"]["line"]}))
}

/// One question per kind of fix: the groups that share it are listed in `groups` with their first lines.
pub fn merge_questions(questions: Vec<Value>) -> Vec<Value> {
    let mut merged: Vec<Value> = Vec::new();
    for q in questions {
        let (id, line) = (q["id"].clone(), q["line"].clone());
        let known = merged.iter().position(|m| m["action"] == q["action"] && m["code"] == q["code"]);
        let i = known.unwrap_or_else(|| {
            let mut first = q;
            first["groups"] = json!([]);
            first["lines"] = json!([]);
            merged.push(first);
            merged.len() - 1
        });
        crate::util::list_mut(&mut merged[i], "groups").push(id);
        if !line.is_null() {
            crate::util::list_mut(&mut merged[i], "lines").push(line);
        }
    }
    for m in &mut merged {
        if list(m, "groups").len() > 1 {
            m["id"] = format!("{}:{}", str(&m["action"]), str(&m["code"])).into();
        }
    }
    merged
}

/// Rows of the inventory with the shape of this cutter, but not the cutter itself.
fn same_shape<'a>(catalog: &'a Value, current: &'a Value) -> impl Iterator<Item = &'a Value> {
    let tip = |r: &Value| r["shape"].as_str().and_then(millroom_cutters::carving_tip);
    let rows = catalog.as_array().into_iter().flatten();
    rows.filter(move |r| tip(r).is_some() && tip(r) == current["tip"].as_str() && r["sku"] != current["sku"])
}

fn longer_candidates<'a>(catalog: &'a Value, cutters: &'a [Value], tool: &Value) -> Res<Vec<&'a Value>> {
    let Some(current) = cutters.iter().find(|c| millroom_py::eq(&c["number"], tool)).or(cutters.last()) else {
        return Ok(vec![]);
    };
    let Some(length) = get_true(current, "length").and_then(Value::as_f64) else { return Ok(vec![]) };
    let diameter = num(current, "diameter")?;
    let longer = |r: &&Value| {
        r["length"].as_f64().is_some_and(|l| l > length)
            && r["diameter"].as_f64().is_some_and(|d| (d - diameter).abs() < 0.01)
    };
    let mut found: Vec<&Value> = same_shape(catalog, current).filter(longer).collect();
    found.sort_by(|a, b| a["length"].as_f64().partial_cmp(&b["length"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
    found.truncate(3);
    Ok(found)
}

/// Inventory cutters of the same kind as the last tool with a smaller tip, as choices for the user.
fn smaller_finishing<'a>(catalog: &'a Value, cutters: &'a [Value]) -> Vec<&'a Value> {
    let tip = |r: &Value| get_true(r, "tip_radius").and_then(Value::as_f64).or(r["diameter"].as_f64().map(|d| d / 2.0));
    let Some((current, radius)) = cutters.last().and_then(|c| Some((c, tip(c)?))) else { return vec![] };
    let mut found: Vec<&Value> = same_shape(catalog, current).filter(|r| tip(r).is_some_and(|t| t < radius)).collect();
    found.sort_by(|a, b| tip(b).partial_cmp(&tip(a)).unwrap_or(std::cmp::Ordering::Equal));
    found.truncate(3);
    found
}

// ----------------------------------------------------------------------------------------- the rounds

/// Why a loop ended without an answer.
#[derive(Debug)]
pub enum End {
    Stopped,
    Error(PyError),
}

impl From<PyError> for End {
    fn from(e: PyError) -> End {
        End::Error(e)
    }
}

/// What one round works with.
pub struct Round<'a> {
    pub plan: &'a Value,
    pub state: &'a Value,
    pub folder: PathBuf,
    pub cache: PathBuf,
    pub stop: &'a dyn Fn() -> bool,
}

impl App {
    /// One round: carve (cached), post, review, validate, part check. Returns the round record.
    pub fn run_round(&self, r: &Round) -> Result<Value, End> {
        let (plan, state) = (r.plan, r.state);
        mkdirs(&r.folder)?;
        let bench = r.folder.join("bench");
        let started = Instant::now();
        let (skus, numbers) = (tool_values(plan, "sku")?, tool_values(plan, "number")?);
        let part = &plan["part"];
        let chosen = truthy(&plan["coarse"]).then_some(part).and_then(|p| get_true(p, "coarse"));
        let model = str(chosen.map_or_else(|| item(part, "model"), Ok)?);
        let round_name = r.folder.file_name().unwrap_or_default().to_string_lossy().replace("round-", "r");
        let options = self.carve_overrides(state);
        let mode = str(&plan["mode"]);
        let built = self.carve_build(&Build {
            name: str(&part["bench_id"]) + &round_name,
            model: self.root.join(py_path(&model)),
            mode: &mode,
            stock: &plan["stock"],
            skus: skus.clone(),
            numbers: numbers.clone(),
            work: r.folder.join("work"),
            dest: bench.clone(),
            settings: &state["settings"],
            title: get_true(plan, "title").map(str),
            per_tool: truthy(&plan["per_tool"]),
            options: options.clone(),
            cache: r.cache.clone(),
        })?;
        if (r.stop)() {
            return Err(End::Stopped);
        }
        let (cutters, _) = load_cutters(&self.json(INVENTORY)?, &skus, &numbers)?;
        let begun = Instant::now();
        let result = self.validate_programs(&built.programs, plan, &cutters, &state["threads"])?;
        let mut seconds = built.seconds;
        seconds.insert("validate".into(), round(begun.elapsed().as_secs_f64(), 2).into());
        seconds.insert("round".into(), round(started.elapsed().as_secs_f64(), 2).into());
        let metas = &built.cases;
        let problems: BTreeSet<String> = metas.iter().flat_map(|m| list(m, "problems")).map(str).collect();
        let of = |key: &str| result.get(key).cloned().unwrap_or_default();
        let stat = |key: &str| built.carve_stats.get(key).cloned().unwrap_or_default();
        let (first, last) = (&metas[0], &metas[metas.len() - 1]);
        let statuses: Vec<&Value> = metas.iter().map(|m| &m["status"]).collect();
        let cases: Vec<String> =
            metas.iter().map(|m| bench.join(str(&m["id"]) + ".json").to_string_lossy().into_owned()).collect();
        Ok(json!({
            "options": options, "carve_key": built.carve_key, "carve_cached": built.carve_cached,
            "programs": built.programs, "sequence": of("sequence"), "statuses": statuses, "problems": problems,
            "validate": {"result": item(&result, "result")?, "backend": of("backend"), "groups": item(&result, "groups")?,
                         "checked": of("checked"), "not_checked": of("not_checked")},
            "findings": findings_key(list(&result, "groups")), "deviation_mm": deviation(&built.last)?,
            "final": built.last, "final_fallback": built.final_fallback, "stages": last["stages"],
            "estimated_seconds": stat("est_run_seconds"), "estimate_complete": stat("est_complete"),
            "time_by_feed_meaning_h": built.time_by_feed_meaning_h, "seconds": seconds, "bench": cases,
            "remaining_stl": built.remaining_stl, "limits": first["limits"], "not_applied": [],
        }))
    }
}

/// The number held against the tolerance: the larger of the 95th percentile and the overcut, in mm.
fn deviation(last: &Value) -> Res<f64> {
    Ok(num(last, "p95")?.max(num(last, "gouge")?))
}

fn findings(round: &Value) -> Vec<i64> {
    list(round, "findings").iter().filter_map(Value::as_i64).collect()
}

/// The contract's rule: findings down, deviation inside the tolerance (or not worse than before).
pub fn keep(new: &Value, best: &Value, tolerance: &Value) -> Res<(bool, String)> {
    let (nf, bf) = (findings(new), findings(best));
    if nf[..2] == bf[..2] && nf[2] < bf[2] {
        // Fewer occurrences of the same groups only count when the program does not get much slower.
        let time = |r: &Value| r["estimated_seconds"].as_f64().unwrap_or(0.0);
        if time(new) > time(best) * 1.1 {
            let why = "only the number of occurrences went down and the program became more than 10 % slower";
            return Ok((false, why.into()));
        }
    } else if nf >= bf {
        return Ok((false, "findings did not go down".into()));
    }
    let (nd, bd, tol) = (num(new, "deviation_mm")?, num(best, "deviation_mm")?, whole(tolerance)?.f());
    if nd <= tol || nd <= bd * 1.1 + 1e-9 {
        let how = if nd <= tol { "inside the tolerance" } else { "not worse" };
        return Ok((true, format!("findings went down and the deviation is {how}")));
    }
    Ok((
        false,
        format!("deviation {nd:.3} mm is outside the tolerance {} mm and worse than {bd:.3} mm", str(tolerance)),
    ))
}

pub fn final_answer(
    catalog: &Value,
    best: &Value,
    plan: &Value,
    questions: &[Value],
    reason: &str,
    cutters: &[Value],
) -> Res<Value> {
    let tolerance = item(plan, "tolerance_mm")?;
    let v = item(best, "validate")?;
    let deviation = num(best, "deviation_mm")?;
    let inside = deviation <= whole(tolerance)?.f();
    let groups = list(v, "groups");
    if groups.is_empty() && v["result"] == "CLEAN" && inside {
        return Ok(json!({"answer": "VALIDATED IN MODEL",
                         "reason": "zero findings, nothing unchecked, deviation inside the tolerance"}));
    }
    let mut why = Vec::new();
    if !groups.is_empty() {
        why.push(format!("{} finding groups remain", groups.len()));
    }
    if v["result"] == "INCOMPLETE" || get_true(v, "not_checked").is_some() {
        let open: Vec<String> = list(v, "not_checked").iter().map(|n| str(&n["what"])).collect();
        why.push(format!("not everything was checked: {}", open.join("; ")));
    }
    let mut asks = questions.to_vec();
    if !inside {
        why.push(format!("deviation {deviation:.3} mm is outside the tolerance {} mm", str(tolerance)));
        let mut choices: Vec<String> = smaller_finishing(catalog, cutters)
            .iter()
            .map(|r| format!("Use {} (Ø{}) as the finishing tool", str(&r["sku"]), str(&r["diameter"])))
            .collect();
        choices.push(format!("Accept a deviation of {deviation:.2} mm"));
        asks.push(json!({"id": "deviation", "action": "smaller_finishing_tool",
                         "text": "The finishing tool cannot follow the surface inside the tolerance.", "choices": choices}));
    }
    let answer = if asks.is_empty() { "NOT SOLVED" } else { "NEEDS DECISION" };
    Ok(json!({"answer": answer, "reason": format!("{}. Stopped: {reason}.", why.join("; ")), "questions": asks}))
}

/// Writes state.json, and knows what to write there when the loop is interrupted.
pub struct Saver {
    file: PathBuf,
    stopped: Mutex<Option<String>>,
}

impl Saver {
    fn put(&self, text: &str) -> Res<()> {
        let tmp = self.file.with_extension("tmp");
        write(&tmp, text)?;
        rename(&tmp, &self.file)
    }

    fn save(&self, saved: &Value) -> Res<()> {
        let mut stopped = self.stopped.lock().unwrap_or_else(|e| e.into_inner());
        self.put(&dumps_as(saved, INDENT))?;
        *stopped = Self::as_stopped(saved);
        Ok(())
    }

    fn as_stopped(saved: &Value) -> Option<String> {
        let mut saved = saved.clone();
        saved["status"] = "stopped".into();
        (!truthy(&saved["done"])).then(|| dumps_as(&saved, INDENT))
    }

    fn begin(&self, saved: &Value) {
        *self.stopped.lock().unwrap_or_else(|e| e.into_inner()) = Self::as_stopped(saved);
    }

    /// Python's KeyboardInterrupt: the state is saved as stopped. False when no round was going on.
    fn interrupt(&self) -> bool {
        // The lock stays taken: a save that is waiting for it must not come after this one.
        let stopped = std::mem::ManuallyDrop::new(self.stopped.lock().unwrap_or_else(|e| e.into_inner()));
        let Some(text) = stopped.as_ref() else { return false };
        if let Err(e) = self.put(text) {
            say(&e.text());
        }
        say("stopped; run `resume` to continue");
        true
    }
}

pub struct Loop<'a> {
    app: &'a App,
    plan: Value,
    folder: PathBuf,
    threads: i64,
    max_rounds: usize,
    pub saver: Arc<Saver>,
}

impl<'a> Loop<'a> {
    pub fn new(
        app: &'a App,
        plan: &Path,
        out: &Path,
        threads: i64,
        rounds: usize,
        coarse: bool,
        setup: Option<&str>,
    ) -> Res<Self> {
        let mut plan = load_plan(plan, setup)?;
        plan["coarse"] = coarse.into();
        let folder = out.join(str(&plan["part"]["bench_id"]));
        mkdirs(&folder)?;
        write(&folder.join("plan.json"), dumps_as(&plan, INDENT))?;
        let saver = Arc::new(Saver { file: folder.join("state.json"), stopped: Mutex::new(None) });
        Ok(Loop { app, plan, folder, threads, max_rounds: rounds, saver })
    }

    pub fn run(&self) -> Result<Value, End> {
        self.run_with(&mut |r| self.app.run_round(r))
    }

    pub fn run_with(&self, one_round: &mut dyn FnMut(&Round) -> Result<Value, End>) -> Result<Value, End> {
        let plan = &self.plan;
        let key = digest(&json!({"plan": plan, "threads": self.threads}));
        let mut saved = if self.saver.file.exists() { read_json(&self.saver.file)? } else { json!({}) };
        if saved["plan_digest"] != key.as_str() {
            saved = json!({"plan_digest": key, "rounds": [], "state": initial_state(plan, self.threads)?, "tabu": [],
                           "best": null, "pending": [], "status": "running", "done": false});
        }
        if truthy(&saved["done"]) {
            return Ok(read_json(&self.folder.join("result.json"))?);
        }
        let stop_file = self.folder.join("STOP");
        match std::fs::remove_file(&stop_file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(os_error(&e, &stop_file).into()),
            _ => {}
        }
        let catalog = self.app.json(INVENTORY)?;
        let (cutters, _) = load_cutters(&catalog, &tool_values(plan, "sku")?, &tool_values(plan, "number")?)?;
        // `now` is what a save writes. The end of the loop writes `saved`: state, pending and tabu of the start.
        let mut now = saved.clone();
        self.saver.begin(&now);
        let mut tabu: BTreeSet<Signature> = BTreeSet::new();
        for t in list(&saved, "tabu") {
            tabu.insert(std::array::from_fn(|i| str(&t[i])));
        }
        let (mut questions, mut reason) = (Vec::new(), format!("{} rounds", self.max_rounds));
        let stop = || stop_file.exists();
        while list(&now, "rounds").len() < self.max_rounds {
            let n = list(&now, "rounds").len() + 1;
            let folder = self.folder.join(format!("round-{n}"));
            let done = if stop() {
                Err(End::Stopped)
            } else {
                say(&format!("round {n}"));
                let cache = self.folder.join("cache");
                one_round(&Round { plan, state: &now["state"], folder: folder.clone(), cache, stop: &stop })
            };
            let mut rec = match done {
                Err(End::Stopped) => {
                    self.saver.interrupt();
                    return Err(End::Stopped);
                }
                other => other?,
            };
            rec["round"] = n.into();
            rec["state_in"] = now["state"].clone();
            rec["applied"] = now["pending"].clone();
            let (ok, why) = match now["best"].as_u64() {
                None => (true, "first round".into()),
                Some(best) => keep(&rec, &now["rounds"][best as usize], item(plan, "tolerance_mm")?)?,
            };
            rec["kept"] = ok.into();
            rec["kept_reason"] = why.into();
            if ok {
                now["best"] = (n - 1).into();
            } else {
                tabu.extend(list(&now, "pending").iter().map(signature)); // the whole batch is not tried again
            }
            crate::util::list_mut(&mut now, "rounds").push(rec);
            let rounds = list(&now, "rounds");
            let best = &rounds[now["best"].as_u64().unwrap_or(0) as usize];
            let groups = list(&best["validate"], "groups");
            let next = propose(&catalog, groups, &best["state_in"], plan, &cutters, &tabu)?;
            let (rec, earlier) = (&rounds[n - 1], n.checked_sub(2).map(|i| &rounds[i]));
            let mut state = None;
            let gained = earlier.filter(|e| ok && truthy(&e["kept"])).map(|e| (findings(rec), findings(e)));
            let slow = gained.filter(|(f, e)| f[..2] == e[..2] && f[2] as f64 > e[2] as f64 * (1.0 - MIN_GAIN));
            let stop_reason = if let Some((f, e)) = slow {
                let less = e[2] - f[2];
                Some(format!("the change removed no finding group and only {less} of {} occurrences", e[2]))
            } else if groups.is_empty() {
                Some("zero findings".into())
            } else if next.changes.is_empty() {
                Some("only fixes that need the user (or that carve cannot take yet) are left".into())
            } else {
                let changed = apply_changes(&best["state_in"], &next.changes);
                let options = dumps_as(&self.app.carve_overrides(&changed), SORTED);
                state = Some(changed);
                let known = rounds.iter().any(|r| dumps_as(&r["options"], SORTED) == options);
                known.then(|| "the next change repeats an earlier round".into())
            };
            let summary = json!({"round": n, "bench": best["bench"], "deviation_mm": best["deviation_mm"],
                                 "findings": best["findings"]});
            let mut summary = summary;
            summary["round"] = (now["best"].as_u64().unwrap_or(0) + 1).into();
            if let Some(state) = state {
                now["state"] = state;
            }
            now["pending"] = if stop_reason.is_none() { next.changes.clone().into() } else { json!([]) };
            now["tabu"] = json!(tabu);
            now["status"] = "running".into();
            let rec = &mut now["rounds"][n - 1];
            rec["proposed"] = next.changes.into();
            rec["questions"] = next.questions.clone().into();
            rec["unavailable"] = next.unavailable.into();
            questions = next.questions;
            mkdirs(&folder)?;
            write(&folder.join("round.json"), dumps_as(rec, INDENT))?;
            self.saver.save(&now)?;
            write(&self.folder.join("best.json"), dumps_as(&summary, INDENT))?;
            if let Some(why) = stop_reason {
                reason = why;
                break;
            }
        }
        saved["rounds"] = now["rounds"].take();
        saved["best"] = now["best"].take();
        Ok(self.finish(&catalog, saved, &questions, &reason, &cutters)?)
    }

    fn finish(
        &self,
        catalog: &Value,
        mut saved: Value,
        questions: &[Value],
        reason: &str,
        cutters: &[Value],
    ) -> Res<Value> {
        let Some(at) = saved["best"].as_u64() else {
            return type_error("list indices must be integers or slices, not NoneType");
        };
        let rounds = list(&saved, "rounds");
        let best = &rounds[at as usize];
        let mut result = json!({"part": self.plan["part"]["name"]});
        let answer = final_answer(catalog, best, &self.plan, questions, reason, cutters)?;
        let per_round: Vec<Value> = rounds
            .iter()
            .map(|r| {
                let keys = ["round", "findings", "deviation_mm", "kept", "seconds"];
                keys.iter().map(|k| (k.to_string(), r[*k].clone())).collect::<Map<_, _>>().into()
            })
            .collect();
        let rest = json!({
            "best_round": at + 1, "rounds": rounds.len(), "tolerance_mm": self.plan["tolerance_mm"],
            "deviation_mm": best["deviation_mm"], "estimated_seconds": best["estimated_seconds"],
            "findings_per_round": per_round, "sequence": best["sequence"],
            "validate_backend": best["validate"]["backend"], "statuses": best["statuses"], "authorizes_machining": false,
            "note": "Not a clean machining release: the review status stays BLOCKED or MANUAL REVIEW.",
        });
        for part in [answer, rest] {
            if let (Some(all), Value::Object(part)) = (result.as_object_mut(), part) {
                update(all, part);
            }
        }
        write(&self.folder.join("result.json"), dumps_as(&result, INDENT))?;
        saved["status"] = "done".into();
        saved["done"] = true.into();
        self.saver.save(&saved)?;
        Ok(result)
    }
}

// ------------------------------------------------------------------------------------ the command line

const USAGE: &str = "\
usage: millroom model_loop run PLAN.json [--out out/loop] [--threads 4] [--rounds 8] [--coarse] [--setup ID]
       millroom model_loop resume PLAN.json   (the same as run: state.json decides what is done)
       millroom model_loop coarse PLAN.json COARSE.stl [--setup ID]
       millroom model_loop stop NAME [--out out/loop]   (asks a running loop to stop after its step)";

/// Positional arguments and options of one command, as argparse reads them.
struct Given {
    positional: Vec<String>,
    options: Vec<(&'static str, String)>,
}

impl Given {
    fn read(args: Vec<String>, names: &[&str], known: &[&'static str]) -> Result<Given, String> {
        let mut out = Given { positional: vec![], options: vec![] };
        let mut unknown = Vec::new();
        let mut args = args.into_iter();
        while let Some(a) = args.next() {
            if !a.starts_with("--") {
                let known = out.positional.len() < names.len();
                if known { &mut out.positional } else { &mut unknown }.push(a);
                continue;
            }
            let (name, mut given) = a.split_once('=').map_or((a.as_str(), None), |(n, v)| (n, Some(v.to_string())));
            let fits: Vec<&'static str> = known.iter().filter(|k| k.starts_with(name)).copied().collect();
            let option = match (known.iter().find(|k| **k == name), &fits[..]) {
                (Some(exact), _) => exact,
                (None, [one]) => one,
                (None, []) => {
                    unknown.push(a);
                    continue;
                }
                (None, _) => return Err(format!("ambiguous option: {name} could match {}", fits.join(", "))),
            };
            if *option == "--coarse" {
                if let Some(v) = given {
                    return Err(format!("argument --coarse: ignored explicit argument {}", repr(&v.into())));
                }
                given = Some(String::new());
            }
            let Some(v) = given.or_else(|| args.next().filter(|v| !v.starts_with("--"))) else {
                return Err(format!("argument {option}: expected one argument"));
            };
            out.options.push((option, v));
        }
        if out.positional.len() < names.len() {
            let missing = names[out.positional.len()..].join(", ");
            return Err(format!("the following arguments are required: {missing}"));
        }
        if !unknown.is_empty() {
            return Err(format!("unrecognized arguments: {}", unknown.join(" ")));
        }
        Ok(out)
    }

    fn option(&self, name: &str) -> Option<&str> {
        self.options.iter().rev().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }

    fn whole(&self, name: &str, default: i64) -> Result<i64, String> {
        self.option(name).map_or(Ok(default), |v| {
            v.trim().parse().map_err(|_| format!("argument {name}: invalid int value: {}", repr(&v.into())))
        })
    }
}

/// Writes a job plan of a millroom-plan/1 file whose model is a coarse STL of the same design: the set-up's own
/// transform (planar: rotation then shift; rotary: axis order then minus shift) is applied to the coarse mesh.
pub fn coarse_plan(path: &Path, coarse: &Path, setup: Option<&str>, out: &Path) -> Res<PathBuf> {
    let raw = loads(read_text(path)?.as_bytes())?;
    let mut plan = from_millroom_plan(&raw, setup)?;
    let id = &plan["setups"][0]["name"];
    let chosen = list(&raw, "setups").iter().find(|s| s["id"] == *id).unwrap_or(&Value::Null);
    let mut mesh = read_stl(coarse)?;
    let none = json!({});
    let t = get_true(chosen, "transform").unwrap_or(&none);
    let three = |v: &Value| -> Res<[f64; 3]> {
        let v = v.as_array().map_or(&[][..], Vec::as_slice);
        if v.len() != 3 {
            return value("The transform of the set-up needs three numbers");
        }
        Ok([whole(&v[0])?.f(), whole(&v[1])?.f(), whole(&v[2])?.f()])
    };
    if let Some(rotation) = t.get("rotation") {
        let rows = rotation.as_array().map_or(&[][..], Vec::as_slice).iter().map(three).collect::<Res<Vec<_>>>()?;
        let [a, b, c] = rows[..] else { return value("The transform of the set-up needs three rows") };
        let shift = three(item(t, "translation")?)?;
        mesh.positions.iter_mut().for_each(|p| *p = np::add([a, b, c].map(|row| np::dot(*p, row)), shift));
    } else {
        let shift = t.get("translation").map_or(Ok([0.0; 3]), three)?;
        let order = t.get("axis_order").map_or(Ok([0.0, 1.0, 2.0]), three)?.map(|k| k as usize);
        if order.iter().any(|k| *k > 2) {
            return index_error();
        }
        mesh.positions.iter_mut().for_each(|p| *p = np::sub(order.map(|k| p[k]), shift));
    }
    let name = format!("{}coarse", str(&plan["part"]["name"]));
    mkdirs(out)?;
    let stl = out.join(format!("{name}.stl"));
    write(&stl, stl_bytes(&mesh)?)?;
    plan["part"] = json!({"name": name, "model": stl.to_string_lossy(), "source": coarse.to_string_lossy()});
    plan["title"] = format!("{} coarse", str(&plan["title"])).into();
    let target = out.join(format!("{name}.plan.json"));
    write(&target, dumps_as(&plan, INDENT))?;
    Ok(target)
}

/// Ends the process as Python does on Ctrl-C: the state is saved as stopped, with exit code 3. Call before any
/// other thread starts. The signal stays ignored where the caller ignores it (a job in the background).
fn on_interrupt(app: &Arc<App>, saver: Arc<Saver>) {
    // SAFETY: the set and the action are plain data that the calls fill. Later threads inherit the mask, so only the
    // waiting thread sees the signal. std resets the mask of child processes.
    let set = unsafe {
        let mut old: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGINT, std::ptr::null(), &mut old);
        if old.sa_sigaction == libc::SIG_IGN {
            return;
        }
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let mut signal = 0;
        // SAFETY: waits for the blocked signal.
        unsafe { libc::sigwait(&set, &mut signal) };
        let saved = saver.interrupt();
        app.validate.stop();
        std::process::exit(if saved { 3 } else { 130 });
    });
}

/// `millroom model_loop ARGS`
pub fn main(app: Arc<App>, args: Vec<String>) -> Res<ExitCode> {
    let refuse = |why: String| {
        eprintln!("{USAGE}\nmodel_loop: error: {why}");
        Ok(ExitCode::from(2))
    };
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let mut args = args;
    if args.is_empty() {
        return refuse("the following arguments are required: command".into());
    }
    let command = args.remove(0);
    let loops = app.root.join("out/loop");
    let (names, known): (&[&str], &[&'static str]) = match command.as_str() {
        "run" | "resume" => (&["plan"], &["--out", "--threads", "--rounds", "--coarse", "--setup"]),
        "coarse" => (&["plan", "stl"], &["--setup"]),
        "stop" => (&["name"], &["--out"]),
        _ => {
            let choices = "(choose from run, resume, coarse, stop)";
            return refuse(format!("argument command: invalid choice: {} {choices}", repr(&command.into())));
        }
    };
    let given = match Given::read(args, names, known) {
        Ok(given) => given,
        Err(why) => return refuse(why),
    };
    let first = &given.positional[0];
    let out = given.option("--out").map_or(loops.clone(), py_path);
    match command.as_str() {
        "coarse" => {
            let stl = py_path(&given.positional[1]);
            let made = coarse_plan(&py_path(first), &stl, given.option("--setup"), &loops.join("plans"))?;
            println!("{}", made.display());
            return Ok(ExitCode::SUCCESS);
        }
        "stop" => {
            write(&out.join(first).join("STOP"), "stop")?;
            return Ok(ExitCode::SUCCESS);
        }
        _ => {}
    }
    let (threads, rounds) = match (given.whole("--threads", THREADS), given.whole("--rounds", MAX_ROUNDS as i64)) {
        (Ok(threads), Ok(rounds)) => (threads, rounds.max(0) as usize),
        (Err(why), _) | (_, Err(why)) => return refuse(why),
    };
    let coarse = given.option("--coarse").is_some();
    let own = Loop::new(&app, &py_path(first), &out, threads, rounds, coarse, given.option("--setup"))?;
    on_interrupt(&app, own.saver.clone());
    let done = own.run();
    app.validate.stop();
    let result = match done {
        Ok(result) => result,
        Err(End::Stopped) => return Ok(ExitCode::from(3)),
        Err(End::Error(e)) => return Err(e),
    };
    let mut shown = Map::new();
    for k in ["part", "answer", "reason", "best_round", "rounds", "deviation_mm", "estimated_seconds"] {
        shown.insert(k.into(), item(&result, k)?.clone());
    }
    println!("{}", dumps_as(&shown.into(), INDENT));
    Ok(ExitCode::SUCCESS)
}
