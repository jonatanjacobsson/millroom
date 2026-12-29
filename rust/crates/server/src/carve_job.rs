//! Model to checked NC (`scripts/carve_job.py`). Offline, synthetic, never a controller transfer.
//!
//! model STL -> carve -> post -> mill-review -> remaining stock from the reviewed moves -> part check -> packed
//! bench case NAME.{json,mesh.gz,nc.gz,stl.gz}
//!
//! Only the posted bytes are judged. Their SHA-256 is checked after the post, after the review, before the stock run
//! and before packing. Status stays BLOCKED or MANUAL REVIEW: nothing here authorizes machining.
use crate::app::App;
use crate::carve_mesh::{
    animation_meshes, check_closed, coarse_rays, grid_solid, heightmap, read_stl, signed_volume, CHECK_NODES,
};
use crate::carve_post::{from_npy, npy, program, Row, Tool};
use crate::util::{float, list, mkdirs, num, read, read_json, six, without, write};
use flate2::{Compression, GzBuilder};
use millroom_model::mesh::{stl_bytes, Mesh};
use millroom_model::np;
use millroom_model::part_check::{self, Checked};
use millroom_py::{
    dumps, dumps_as, format_g, get, get_true, item,
    json::{COMPACT, INDENT, SORTED},
    number, os_error, repr, round, sha256, split_lines, str,
    time::local,
    truthy, type_error, type_name, update, value, Kind, Res,
};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Instant;

pub const INVENTORY: &str = "inventory/cmt.json";
const CONTROLLER: &str = "research/masso/controller-settings-2026-12-22.json";
/// Cuts at or below the rotary axis are drawn at this radius: a radial surface cannot show them.
const CORE_MM: f64 = 0.05;
/// Catalog fields that a stock or collision judgement needs and that the catalog leaves empty.
const NEEDED: [&str; 4] = ["stickout", "holder", "rpm_limit", "center_cut"];

const LIMITS: [&str; 10] = [
    "Synthetic simulation. Speeds, feeds, stepdown, allowance and tolerances are stated examples, not recommendations.",
    "When A turns, MASSO counts a degree as a millimetre beside X, Y and Z in F: one move timed by hand at the workshop's controller on 2026-12-26. The speed at the wood is therefore not F, but depends on the distance from the axis.",
    "Cutters come from inventory/cmt.json. Missing catalog values are listed under missing and were not guessed.",
    "For the tapered ball cutter the largest cutting diameter is derived from the 0.8 mm tip radius, the assumed 4.5 degrees per side and the 25 mm flute (about 5.5 mm); the catalog diameter is its 1.6 mm tip.",
    "The 4.5 degrees of the tapered ball cutter are assumed to be per side, the 35 degrees of the engraving cutter to be the whole angle; the catalog does not say.",
    "Setup, stock position, work offset, holder and fixture clearance are unverified.",
    "The router is switched by the controller's outlet; S does not set its speed, the dial does (3.5). The outlet's behaviour at feed hold and E-stop is untested. A tool change needs a program stop to unplug, change tool and set Z by hand.",
    "Relay wiring per Onefinity FAQ 29352: the ROUTER outlet follows the spindle output (M3 on, M5 off) and the VAC outlet, with the dust collector, follows flood coolant (M8 on, M9 off). At a tool change the NC still gives M5, M9, a program stop with the unplug comment, then the change, and M8 again afterwards. Feed hold is reported to stop the vacuum but not the router; E-stop behaviour of the outlets is untested. Set vacuum_m8 to false in the settings to leave M8 out.",
    "The spin-up dwell uses G4 P in milliseconds, as MASSO documents G04; the time comes from the controller export.",
    "The review, the remaining stock and the part check are illustrative and cannot authorize machining.",
];

/// SYNTHETIC EXAMPLES. The only place where speeds, feeds, stepdown, allowance and tolerances are stated. They are
/// test values, not recommendations. Lists have one entry per cutter, in order; a single number is repeated.
/// `rough_allowance_mm` applies to every tool but the last.
pub fn synthetic() -> Map<String, Value> {
    let Value::Object(m) = json!({
        "spindle_rpm": 8000,
        "feed_mm_min": 300,
        "plunge_mm_min": 90,
        "stepdown_mm": 1.0,
        "scallop_mm": 0.05,
        "tolerance_mm": 0.02,
        "clearance_mm": 5.0,
        "rough_allowance_mm": 0.3,
        "check_tolerance_mm": 0.05,
        "vacuum_m8": true, // dust collector in the VAC outlet, which follows M8 on / M9 off
    }) else {
        unreachable!()
    };
    m
}

/// `dict(SYNTHETIC, **settings)`
fn settings_of(settings: &Value) -> Map<String, Value> {
    let mut all = synthetic();
    update(&mut all, settings.as_object().cloned().unwrap_or_default());
    all
}

/// `float(v)`
fn to_float(v: &Value) -> Res<f64> {
    match v {
        Value::Bool(b) => Ok(*b as u8 as f64),
        Value::Number(n) => Ok(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => match s.trim().parse() {
            Ok(v) => Ok(v),
            Err(_) => value(format!("could not convert string to float: {}", repr(v))),
        },
        _ => type_error(format!("float() argument must be a string or a real number, not '{}'", type_name(v))),
    }
}

/// Carve options for `count` tools, and the tolerance of the part check.
pub fn make_options(count: usize, settings: &Value) -> Res<(Value, f64)> {
    let values = settings_of(settings);
    let known = synthetic();
    let mut unknown: Vec<Value> =
        values.keys().filter(|k| !known.contains_key(*k)).map(|k| k.as_str().into()).collect();
    if !unknown.is_empty() {
        unknown.sort_by_key(str);
        return value(format!("Unknown setting {}", repr(&unknown.into())));
    }
    let each = |key: &str| -> Res<Vec<f64>> {
        let all: Option<Vec<f64>> = match &values[key] {
            Value::Array(a) => a.iter().map(|v| number(v).map(|n| n.f())).collect(),
            v => number(v).map(|n| vec![n.f(); count]),
        };
        match all.filter(|a| a.len() == count) {
            Some(a) => Ok(a),
            None => value(format!("Setting {key} needs {count} finite numbers")),
        }
    };
    let one = |key: &str| to_float(&values[key]);
    let mut allowance = vec![one("rough_allowance_mm")?; count - 1];
    allowance.push(0.0);
    let options = json!({
        "tolerance_mm": one("tolerance_mm")?, "scallop_mm": one("scallop_mm")?, "allowance_mm": allowance,
        "stepdown_mm": each("stepdown_mm")?, "feed_mm_min": one("feed_mm_min")?,
        "plunge_mm_min": one("plunge_mm_min")?, "spindle_rpm": each("spindle_rpm")?,
        "clearance_mm": one("clearance_mm")?,
    });
    let single = ["tolerance_mm", "scallop_mm", "feed_mm_min", "plunge_mm_min", "clearance_mm"];
    let bad = |v: &Value| v.as_f64().is_some_and(|v| v <= 0.0);
    if single.iter().any(|k| bad(&options[*k]))
        || list(&options, "stepdown_mm").iter().chain(list(&options, "spindle_rpm")).any(bad)
    {
        return value("Settings must be positive");
    }
    Ok((options, one("check_tolerance_mm")?))
}

pub fn catalog_row<'a>(catalog: &'a Value, sku: &Value) -> Option<&'a Value> {
    // The last of two rows with the same number counts, as in a dict.
    catalog.as_array()?.iter().rev().find(|r| r["sku"] == *sku)
}

/// Cutters in the shape of rust/CARVE.md, plus a list of every missing value. `numbers` are the controller's.
pub fn load_cutters(catalog: &Value, skus: &[Value], numbers: &[Value]) -> Res<(Vec<Value>, Vec<String>)> {
    let own: Vec<i64> = numbers.iter().filter_map(Value::as_i64).filter(|n| (1..=99).contains(n)).collect();
    if own.len() != skus.len() || own.len() != numbers.len() || own.iter().collect::<HashSet<_>>().len() != own.len() {
        return value("Give one distinct tool number from 1 to 99 per cutter");
    }
    let (mut cutters, mut missing) = (Vec::new(), Vec::new());
    for (n, sku) in own.iter().zip(skus) {
        let name = str(sku);
        let common = sku.as_str().and_then(millroom_cutters::library_row);
        let Some(row) = catalog_row(catalog, sku).or(common.as_ref()) else {
            return value(format!("Cutter {name} is not in the inventory and not one of the common cutters"));
        };
        let shape = millroom_cutters::carving(row).or_else(|e| value(format!("Cutter {name} {e}")))?;
        let tip = str(&shape["tip"]);
        let of = |key: &str| row.get(key).cloned().unwrap_or_default();
        if tip == "tapered_ball" && get(row, "shank").is_none() {
            return value(format!("Cutter {name} has no shank diameter"));
        }
        let cutter = json!({
            "number": n, "sku": sku, "tip": tip, "diameter": shape["diameter"], "tip_radius": shape["tip_radius"],
            "corner_radius": shape["corner_radius"], "angle_deg": shape["angle_deg"], "flute": of("flute"), "shank": of("shank"),
            "length": of("length"), "stickout": of("stickout"),
        });
        let empty = NEEDED.iter().filter(|k| get(row, k).is_none());
        missing.extend(empty.map(|k| format!("T{n} {name}: {k}")));
        if tip == "vee" && get(row, "tip_diameter").is_none() {
            missing.push(format!("T{n} {name}: tip_radius (flat width of the point)"));
        }
        if tip == "flat" {
            missing.push(format!("T{n} {name}: corner_radius (treated as sharp, not in the catalog)"));
        }
        cutters.push(cutter);
    }
    Ok((cutters, missing))
}

pub struct Notes {
    pub blockers: Vec<String>,
    pub conflicts: Vec<String>,
    pub missing: Vec<String>,
}

/// What the controller's settings export says about these tools. Never from memory.
pub fn controller_notes(settings: &Path, catalog: &Value, cutters: &[Value], per_tool: bool) -> Res<Notes> {
    let mut notes = Notes { blockers: vec![], conflicts: vec![], missing: vec![] };
    let Ok(data) = read_json(settings) else {
        notes.missing.push(format!("controller settings export ({CONTROLLER})"));
        return Ok(notes);
    };
    let change = |key: &str| data["tool_change"].get(key).map(str).unwrap_or_default().to_lowercase();
    let by_hand = change("auto_tool_zero") != "enabled" || change("tool_z_offsets").starts_with("all 0");
    if by_hand && cutters.len() > 1 && !per_tool {
        notes.blockers.push(
            "BLOCKER: Auto Tool Zero is disabled and all tool Z offsets are 0, so G43 H# corrects nothing. \
             A multi-tool program cuts the next tool at the wrong depth unless Z is set again by hand. \
             Post one program per tool (per_tool) and set Z before each."
                .into(),
        );
    }
    if by_hand && per_tool {
        notes.missing.extend(cutters.iter().map(|c| {
            format!(
                "T{}: Z zero set by hand before this program (Auto Tool Zero disabled, tool offsets 0)",
                c["number"]
            )
        }));
    }
    static MM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\d.]+)\s*mm").unwrap());
    static DIAMETER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"diameter\s+([\d.]+)").unwrap());
    for c in cutters {
        let (n, sku) = (&c["number"], str(&c["sku"]));
        let Some(text) = get(&data["tools"], &n.to_string()).map(str) else {
            notes.conflicts.push(format!("T{n} ({sku}) is not in the controller tool table; its entry is unknown"));
            continue;
        };
        let nominal = num(catalog_row(catalog, &c["sku"]).unwrap_or(&Value::Null), "diameter")?;
        let size =
            MM.captures(&text).or_else(|| DIAMETER.captures(&text)).map(|m| to_float(&m[1].into())).transpose()?;
        if size.is_none_or(|s| (s - nominal).abs() > 0.01) {
            notes
                .conflicts
                .push(format!("T{n} is {sku} Ø{} here but the controller tool table has '{text}'", format_g(nominal)));
        }
    }
    Ok(notes)
}

/// Progress with the peak memory of this process, on stderr.
pub fn log(message: &str) {
    #[cfg(unix)]
    // SAFETY: getrusage fills the plain data it is given.
    let peak = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        // macOS counts bytes, Linux kilobytes
        usage.ru_maxrss / if cfg!(target_os = "macos") { 1 << 20 } else { 1024 }
    };
    #[cfg(not(unix))]
    let peak = "?";
    say(&format!("{message} (peak {peak} MB)"));
}

pub fn say(message: &str) {
    let t = local();
    eprintln!("[{:02}:{:02}:{:02}] {message}", t.hour, t.minute, t.second);
}

/// The path rows of a carve answer, taken out of it and checked.
pub fn path_rows(result: &mut Value, cutters: &[Value]) -> Res<Vec<Row>> {
    let Value::Array(raw) = result["path"].take() else { return value("carve returned no complete path rows") };
    let mut rows: Vec<Row> = Vec::with_capacity(raw.len());
    for r in raw {
        let Some(r) = r.as_array().filter(|r| r.len() == 7) else {
            return value("carve returned no complete path rows");
        };
        rows.push(std::array::from_fn(|i| {
            r[i].as_bool().map_or(r[i].as_f64().unwrap_or(f64::NAN), |b| b as u8 as f64)
        }));
    }
    if rows.is_empty() {
        return value("carve returned no complete path rows");
    }
    let numbers: Vec<f64> = cutters.iter().filter_map(|c| c["number"].as_f64()).collect();
    if rows.iter().any(|r| !numbers.contains(&r[0])) {
        return value("carve used a tool that was not requested");
    }
    if !rows.iter().all(|r| r[2..6].iter().all(|v| v.is_finite())) {
        return value("carve returned a pose that is not complete");
    }
    if rows.iter().any(|r| (r[1] != 0.0) == r[6].is_finite()) {
        return value("carve feed must be null for rapids and set for cuts");
    }
    Ok(rows)
}

/// Run time in hours of a path under the three readings of F in a block that moves A and XYZ together (MASSO's
/// reading is unverified). arc: F along sqrt(dist(XYZ)^2 + (dA * stock radius)^2), the carve estimate. linear: F
/// along XYZ only and A limited by its own maximum rate. degrees: F along sqrt(dist^2 + dA^2) with A in degrees.
/// Rapids and every axis limit apply to all three.
fn time_by_meaning(path: &[Row], max_feed: Option<&Value>, stock_radius: f64) -> Value {
    let limit = ["x", "y", "z", "a"].map(|k| max_feed.and_then(|m| m.get(k)?.as_f64()).unwrap_or(f64::INFINITY));
    let mut minutes = [const { Vec::new() }; 3];
    for w in path.windows(2) {
        let d: [f64; 4] = std::array::from_fn(|i| (w[1][2 + i] - w[0][2 + i]).abs());
        let slowest = np::max(d.iter().zip(limit).map(|(d, l)| d / l));
        let line = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let ways = [line.hypot(d[3] * stock_radius.to_radians()), line, line.hypot(d[3])];
        for (all, way) in minutes.iter_mut().zip(ways) {
            all.push(if w[1][1] == 0.0 { slowest.max(way / w[1][6]) } else { slowest.max(0.0) });
        }
    }
    let [arc, linear, degrees] = minutes.map(|m| round(np::sum(&m) / 60.0, 2));
    json!({"arc": arc, "linear": linear, "degrees": degrees})
}

/// Spin-up time from the controller export, in seconds; None when the export is missing.
fn spin_up_s(settings: &Path) -> Option<f64> {
    Some(read_json(settings).ok()?["spindle"]["spin_up_ms"].as_f64()? / 1000.0)
}

/// Blockers and a limit text for the A range of the path against the controller export.
pub fn a_travel_notes(path: &[Row], settings: &Path) -> (Vec<String>, String) {
    let known = || -> Res<([f64; 2], bool, bool)> {
        let data = read_json(settings)?;
        let travel = item(item(item(&data, "axes")?, "A")?, "travel_deg")?;
        let Some([low, high]) = travel.as_array().map(Vec::as_slice) else { return value("two numbers are required") };
        let general = item(&data, "general")?;
        let off = |key: &str| item(general, key).map(truthy);
        Ok(([float(low)?, float(high)?], off("soft_limits_disabled")?, off("hard_limits_disabled")?))
    };
    let Ok(([low, high], soft_off, hard_off)) = known() else {
        let text = "The A travel and the limit switch settings could not be read from the controller export; \
                    they are unverified.";
        return (vec![], text.into());
    };
    let (least, most) = (np::min(path.iter().map(|r| r[5])), np::max(path.iter().map(|r| r[5])));
    let [a_min, a_max, from, to] = [least, most, low, high].map(format_g);
    let mut blockers = vec![];
    if least < low || most > high {
        blockers.push(format!(
            "BLOCKER: the path needs A {a_min} to {a_max} degrees; the controller A travel is {from} to {to}"
        ));
    }
    let state = |off: bool| if off { "disabled" } else { "enabled" };
    let text = format!(
        "A runs {a_min} to {a_max} degrees, continuous and unwrapped; the controller export gives A travel \
         {from} to {to} degrees, soft limits {}, hard limits {}. Running a program with such large A values has not been \
         tested on the machine.",
        state(soft_off),
        state(hard_off)
    );
    (blockers, text)
}

static TOOL_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:N\d+\s*)?(?:T(\d+)\s*M0?6|M0?6\s*T(\d+))\b").unwrap());

/// Blockers when the posted NC lacks what a hand tool change needs: an M0 with a comment before every M6 after the
/// first, M5 before it, and M3 with a G4 dwell before the first feed.
pub fn program_stops(nc: &str, spin_up: Option<f64>) -> Vec<String> {
    let rx = |text: &str| Regex::new(text).expect("a fixed pattern");
    let (m0, other_m, stop) = (rx(r"^\s*M0?0?\b"), rx(r"^\s*M0?[1-9]"), rx(r"\bSTOP\b"));
    let (m3, m5, m9) = (rx(r"^\s*M0?3\b"), rx(r"^\s*M0?5\b"), rx(r"^\s*M0?9\b"));
    let (g1, g4) = (rx(r"^\s*G0?1\b"), rx(r"^\s*G0?4\b"));
    let has = |lines: &[&str], r: &Regex| lines.iter().any(|l| r.is_match(l));
    let mut problems = Vec::new();
    let lines = split_lines(nc);
    let changes: Vec<usize> = (0..lines.len()).filter(|i| TOOL_LINE.is_match(lines[*i])).collect();
    for (k, pair) in changes.windows(2).enumerate() {
        let (k, i) = (k + 2, pair[1]);
        let window = &lines[pair[0] + 1..i];
        if !window.iter().any(|l| m0.is_match(l) && !other_m.is_match(l)) {
            problems.push(format!(
                "BLOCKER: no M0 program stop before tool change {k} (line {}); \
                 the router must be unplugged, the tool changed and Z set by hand",
                i + 1
            ));
        } else if !window.iter().any(|l| stop.is_match(&l.to_uppercase()) && millroom_py::strip(l).starts_with('(')) {
            problems.push(format!(
                "BLOCKER: the stop before tool change {k} has no comment telling the operator what to do"
            ));
        }
        if !has(window, &m5) {
            problems.push(format!("BLOCKER: no M5 before tool change {k} (line {})", i + 1));
        } else if !has(window, &m9) {
            problems.push(format!(
                "BLOCKER: no M9 after M5 before tool change {k}; M5 alone in mid-program \
                 is not proven to stop the router"
            ));
        }
    }
    if let Some(first) = lines.iter().position(|l| g1.is_match(l)) {
        if !has(&lines[..first], &m3) {
            problems.push("BLOCKER: no M3 before the first feed move".into());
        } else if spin_up.is_some_and(|s| s != 0.0) && !has(&lines[..first], &g4) {
            problems.push("BLOCKER: no G4 dwell for spin-up between M3 and the first feed move".into());
        }
    }
    if !has(&lines[lines.len().saturating_sub(12)..], &m5) {
        problems.push("BLOCKER: no M5 at the end of the program".into());
    }
    problems
}

/// Line and tool of each T/M6 line.
pub fn nc_tools(nc: &str) -> Vec<(u64, i64)> {
    let tool = |l: &str| {
        let m = TOOL_LINE.captures(l)?;
        m.get(1).or(m.get(2))?.as_str().parse().ok()
    };
    nc.split('\n').zip(1..).filter_map(|(l, n)| Some((n, tool(l)?))).collect()
}

/// The tool of every move, from the posted T/M6 lines. A move before the first tool is an error.
pub fn tag_moves(moves: &mut [Value], changes: &[(u64, i64)], tools: &[Value]) -> Res<()> {
    let posted: Vec<i64> = changes.iter().map(|c| c.1).collect();
    if !posted.iter().map(|n| Some(*n)).eq(tools.iter().map(|c| c["number"].as_i64())) {
        return value(format!("Posted tool sequence {posted:?} differs from the carve order"));
    }
    for m in moves {
        let line = item(m, "line")?.as_u64().unwrap_or(0);
        match changes.partition_point(|c| c.0 <= line) {
            0 => return value("A move precedes the first T/M6 line"),
            i => m["tool"] = posted[i - 1].into(),
        }
    }
    Ok(())
}

/// Raises the cuts at or below the rotary axis to a thin core, for the radial animation only. Returns the moves as
/// they were, to put them back: the true moves are used for everything else.
fn clip_to_core(moves: &mut [Value]) -> Vec<(usize, Value)> {
    let low = |p: &Value| p["Z"].as_f64().is_some_and(|z| z < CORE_MM);
    let mut was = Vec::new();
    for (i, m) in moves.iter_mut().enumerate() {
        if truthy(&m["rapid"]) || !(low(&m["end"]) || list(m, "path").iter().any(low)) {
            continue;
        }
        was.push((i, m.clone()));
        let raise = |p: &mut Value| {
            if low(p) {
                p["Z"] = CORE_MM.into();
            }
        };
        raise(&mut m["end"]);
        m.get_mut("path").and_then(Value::as_array_mut).into_iter().flatten().for_each(raise);
    }
    was
}

/// Gzip with a fixed time, so that equal content gives equal files.
fn pack(path: &Path, data: &[u8]) -> Res<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.strip_suffix(".gz").unwrap_or(&name).to_string();
    let file = std::fs::File::create(path).map_err(|e| os_error(&e, path))?;
    let mut out = GzBuilder::new().filename(name).mtime(0).write(file, Compression::new(2));
    out.write_all(data).and_then(|_| out.finish()).map_err(|e| os_error(&e, path))?;
    Ok(())
}

pub fn sha256_file(path: &Path) -> Res<String> {
    Ok(sha256(&read(path)?))
}

/// One posted and reviewed program.
struct Program {
    name: String,
    nc: PathBuf,
    digest: String,
    cutters: Vec<Value>,
    changes: Vec<(u64, i64)>,
    rows: usize,
    lines: u64,
    offset: u64,
    stops: Vec<String>,
    /// Status and missing data of the hook.
    status: Value,
    missing: Vec<Value>,
    /// The review report without its moves.
    report: Value,
    moves: usize,
}

struct Stage {
    label: String,
    line: u64,
    program: String,
    start: usize,
}

/// What a round asks for. `numbers` are the controller tool numbers, one per cutter. With `per_tool` there is one
/// program and one bench case per cutter, named NAME + 'T' + number. `options` go over the synthetic carve options:
/// the correction loop's only way to change a path. In `cache` a carve result is kept under the digest of its
/// request, so a round that changes nothing about the carve does not carve again.
pub struct Build<'a> {
    pub name: String,
    pub model: PathBuf,
    pub mode: &'a str,
    pub stock: &'a Value,
    pub skus: Vec<Value>,
    pub numbers: Vec<Value>,
    pub work: PathBuf,
    pub dest: PathBuf,
    pub settings: &'a Value,
    pub title: Option<String>,
    pub per_tool: bool,
    pub options: Value,
    pub cache: PathBuf,
}

pub struct Built {
    /// The meta data of each bench case.
    pub cases: Vec<Value>,
    pub seconds: Map<String, Value>,
    pub programs: Value,
    pub carve_key: String,
    pub carve_cached: bool,
    pub carve_stats: Value,
    pub time_by_feed_meaning_h: Value,
    pub strikes: Vec<String>,
    pub last: Value,
    pub final_fallback: bool,
    pub remaining_stl: String,
}

/// Seconds per step.
struct Clock {
    seconds: Map<String, Value>,
    mark: Instant,
}

impl Clock {
    fn tick(&mut self, label: &str) {
        self.seconds.insert(label.into(), round(self.mark.elapsed().as_secs_f64(), 2).into());
        self.mark = Instant::now();
    }
}

/// The digest of a carve request: the same as Python's, so that either side finds the other's results.
fn carve_key(b: &Build, cutters: &[Value], options: &Value, design: &Mesh) -> String {
    let mut mesh: Vec<u8> = design.positions.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    mesh.extend(design.faces.iter().flatten().flat_map(|i| (*i as i64).to_le_bytes()));
    let request = json!([b.mode, b.stock, cutters, options, sha256(&mesh)]);
    sha256(dumps_as(&request, SORTED).as_bytes())
}

fn numbered(cutters: &[Value]) -> Vec<Value> {
    let with = |(i, c): (usize, &Value)| {
        let mut c = c.clone();
        c["index"] = i.into();
        c
    };
    cutters.iter().enumerate().map(with).collect()
}

impl App {
    /// The carve path and the rest of the answer, from the cache when it has them.
    fn carve_path(
        &self,
        b: &Build,
        key: &str,
        cutters: &[Value],
        options: &Value,
        design: &Mesh,
    ) -> Res<(Vec<Row>, Value, bool)> {
        let (file, notes) = (b.cache.join(format!("{key}.npy")), b.cache.join(format!("{key}.json")));
        if file.exists() && notes.exists() {
            let Some(path) = from_npy(&read(&file)?) else {
                return value(format!("The carve cache cannot be read · {}", file.display()));
            };
            let carved = read_json(&notes)?;
            log("carve result from cache");
            return Ok((path, carved, true));
        }
        let positions: Vec<Value> = design.positions.iter().flatten().map(|v| (*v).into()).collect();
        let indices: Vec<Value> = design.faces.iter().flatten().map(|v| (*v).into()).collect();
        let mut request = json!({"mode": b.mode, "stock": b.stock, "model": {}, "tools": cutters, "options": options});
        request["model"]["positions"] = positions.into();
        request["model"]["indices"] = indices.into();
        let mut carved = self.core_carve(request)?;
        let path = path_rows(&mut carved, cutters)?;
        let carved = without(&carved, &["path"]);
        mkdirs(&b.cache)?;
        write(&file, npy(&path))?;
        write(&notes, dumps(&carved))?;
        Ok((path, carved, false))
    }

    /// Post one program, review its exact bytes and tag its moves.
    fn post_and_review(
        &self,
        b: &Build,
        name: String,
        cutters: &[Value],
        path: &[Row],
        options: &Value,
        vacuum: bool,
    ) -> Res<(Program, Vec<Value>)> {
        let folder = b.work.join(&name);
        let numbers: Vec<f64> = cutters.iter().filter_map(|c| c["number"].as_f64()).collect();
        let rows: Vec<Row> = path.iter().filter(|r| numbers.contains(&r[0])).copied().collect();
        let mut tools = Vec::new();
        for c in cutters {
            let rpm = item(options, "spindle_rpm")?.get(c["index"].as_u64().unwrap_or(0) as usize);
            tools.push(Tool {
                number: c["number"].as_i64().unwrap_or(0),
                sku: str(&c["sku"]),
                rpm: float(rpm.unwrap_or(&Value::Null))?,
            });
        }
        let spin_up = spin_up_s(&self.root.join(CONTROLLER));
        mkdirs(&folder)?;
        write(&folder.join("path.npy"), npy(&rows))?;
        let listed: Vec<Value> = tools
            .iter()
            .zip(cutters)
            .map(|(t, c)| json!({"number": t.number, "sku": c["sku"], "rpm": t.rpm}))
            .collect();
        let meta = json!({"name": name, "tools": listed, "spin_up_s": spin_up, "vacuum": vacuum});
        write(&folder.join("meta.json"), dumps(&meta))?;
        let text = program(&name, &tools, &rows, spin_up, vacuum)?;
        let nc = folder.join(format!("{name}.nc"));
        write(&nc, &text)?;
        let digest = sha256(text.as_bytes());
        if sha256_file(&nc)? != digest {
            return value("NC digest changed after the post");
        }
        let job = json!({
            "brief": format!("Synthetic carve {name}"), "material": "Synthetic stock", "stock": b.stock, "fixtures": [],
            "tool": cutters[0], "tools": cutters,
        });
        let source_name = format!("{name}.nc");
        let mut hook =
            self.post_create_review(text.as_bytes(), &folder.join("review"), Some(&job), None, &source_name, false)?;
        if hook["sha256"] != digest.as_str() || hook["mill_review"]["sha256"] != digest.as_str() {
            return value("Review digest differs from the posted NC");
        }
        if hook["status"] != "BLOCKED" && hook["status"] != "MANUAL REVIEW" {
            return value("Review status is not BLOCKED or MANUAL REVIEW");
        }
        let mut report = hook["mill_review"]["report"].take();
        if !truthy(&report["trace"]["complete"]) {
            let errors: Vec<String> = list(&report, "errors").iter().take(3).map(str).collect();
            return value(format!("Review trace is incomplete: {}", errors.join("; ")));
        }
        let changes = nc_tools(&text);
        let Value::Array(mut moves) = report["moves"].take() else { return value("The review has no moves") };
        tag_moves(&mut moves, &changes, cutters)?;
        let done = Program {
            stops: program_stops(&text, spin_up),
            lines: text.matches('\n').count() as u64 + u64::from(!text.ends_with('\n')),
            rows: rows.len(),
            moves: moves.len(),
            status: hook["status"].take(),
            missing: list(&hook, "missing").to_vec(),
            cutters: cutters.to_vec(),
            offset: 0,
            name,
            nc,
            digest,
            changes,
            report,
        };
        Ok((done, moves))
    }

    /// Remaining stock after some moves, as `simulate_job_stock` gives it for a job with a tool table, without
    /// copying the moves.
    fn stock_after(&self, job: &Value, moves: &[Value], rotary: bool) -> Res<(Value, Mesh)> {
        let moves = serde_json::to_string(moves).map_err(|e| e.to_string())?;
        self.core_stock_mesh(format!(r#"{{"job":{job},"moves":{moves},"rotary":{rotary}}}"#))
    }

    /// Runs the chain.
    pub fn carve_build(&self, b: &Build) -> Res<Built> {
        if b.name.is_empty() || !b.name.chars().all(|c| c.is_ascii_alphanumeric()) {
            return value("The bench id must be letters and digits");
        }
        if b.mode != "rotary" && b.mode != "planar" {
            return value("mode is rotary or planar");
        }
        let started = Instant::now();
        mkdirs(&b.work)?;
        mkdirs(&b.dest)?;
        let catalog = self.json(INVENTORY)?;
        let (request_cutters, mut missing) = load_cutters(&catalog, &b.skus, &b.numbers)?;
        let cutters = numbered(&request_cutters);
        let (mut options, check_tolerance) = make_options(cutters.len(), b.settings)?;
        if let (Some(all), Value::Object(own)) = (options.as_object_mut(), &b.options) {
            update(all, own.clone());
        }
        let mut clock = Clock { seconds: Map::new(), mark: Instant::now() };
        let controller = self.root.join(CONTROLLER);
        let notes = controller_notes(&controller, &catalog, &cutters, b.per_tool)?;
        missing.extend(notes.missing);
        let rotary = b.mode == "rotary";
        let stock = six(b.stock)?;

        let design = read_stl(&b.model)?;
        check_closed(&design)?;
        log("model read");
        clock.tick("read");
        let key = carve_key(b, &request_cutters, &options, &design);
        let (path, carved, carve_cached) = self.carve_path(b, &key, &request_cutters, &options, &design)?;
        let path_len = path.len();
        log(&format!("carved {path_len} rows"));
        clock.tick("carve");

        let time_by_feed_meaning_h =
            time_by_meaning(&path, get(&options, "max_feed"), if rotary { stock[4] } else { 0.0 });
        let (a_blockers, a_text) = a_travel_notes(&path, &controller);
        let settings = settings_of(b.settings);
        let groups: Vec<&[Value]> = if b.per_tool { cutters.chunks(1).collect() } else { vec![&cutters] };
        // One combined list of moves for the stock engine. Line numbers are offset so they stay in order.
        let (mut programs, mut moves, mut offset) = (Vec::new(), Vec::new(), 0);
        for group in groups {
            let name = if b.per_tool { format!("{}T{}", b.name, group[0]["number"]) } else { b.name.clone() };
            let (mut program, mut own) =
                self.post_and_review(b, name, group, &path, &options, truthy(&settings["vacuum_m8"]))?;
            log(&format!("posted and reviewed {}", program.name));
            program.offset = offset;
            for m in &mut own {
                m["line"] = (m["line"].as_u64().unwrap_or(0) + offset).into();
            }
            moves.append(&mut own);
            offset += program.lines;
            programs.push(program);
        }
        drop(path);
        clock.tick("post_review");

        let job = json!({
            "brief": format!("Synthetic carve {}", b.name), "material": "Synthetic stock", "stock": b.stock,
            "fixtures": [], "tool": request_cutters[0], "tools": request_cutters, "rotary": rotary,
        });
        let line_of = |v: &Value| v.as_u64().unwrap_or(0);
        let mut report = json!({"moves": null});
        report["moves"] = moves.into();
        let lines: Vec<u64> = if rotary {
            crate::stock::segments(&report).iter().map(|s| line_of(&s.line)).collect()
        } else {
            list(&report, "moves").iter().map(|m| line_of(&m["line"])).collect()
        };
        let mut stages = Vec::new();
        for p in &programs {
            for ((line, tool), c) in p.changes.iter().zip(&p.cutters) {
                let at = line + p.offset;
                stages.push(Stage {
                    label: format!("T{tool} · Ø{} {}", format_g(num(c, "diameter")?), str(&c["tip"])),
                    line: *line,
                    program: p.name.clone(),
                    start: lines.partition_point(|l| *l < at),
                });
            }
        }
        log("moves tagged");
        let unchanged = |when: &str| {
            for p in &programs {
                if sha256_file(&p.nc)? != p.digest {
                    return value(format!("NC digest changed before {when}"));
                }
            }
            Ok(())
        };
        unchanged("the stock run")?;
        let ends: Vec<usize> = stages.iter().skip(1).map(|s| s.start).chain([lines.len()]).collect();
        let mut limitations: Vec<Value> = Vec::new(); // of the stock engine, searched for a shank strike
        let mut note = |answer: &Value| limitations.extend(list(answer, "limitations").iter().cloned());
        let (mut animation, mut clipped) = (Value::Null, 0);
        let (final_stock, final_mesh, meshes);
        if rotary {
            let was = clip_to_core(crate::util::list_mut(&mut report, "moves"));
            clipped = was.len();
            let mut preview = self.rotary_preview(&job, &report)?;
            for (i, m) in was {
                report["moves"][i] = m;
            }
            note(&preview);
            animation = preview["animation"].take();
            meshes = animation_meshes(&animation, &ends)?;
            (final_stock, final_mesh) = self.stock_after(&job, list(&report, "moves"), true)?;
            note(&final_stock);
        } else {
            let mut done = Vec::new();
            let mut last = Value::Null;
            for end in &ends {
                let (answer, mesh) = self.stock_after(&job, &list(&report, "moves")[..*end], false)?;
                note(&answer);
                done.push(mesh);
                last = answer;
            }
            final_stock = last;
            final_mesh = done.pop().unwrap_or_default();
            meshes = done;
        }
        drop(report);
        let mut strikes: Vec<String> = Vec::new();
        for text in limitations.iter().map(str).filter(|t| t.to_uppercase().contains("SHANK STRIKE")) {
            if !strikes.contains(&text) {
                strikes.push(text);
            }
        }
        log("stock done");
        clock.tick("stock");

        // Rotary: stock beyond the design's ends (the chuck grip, the centre end) stays standing; samples outside
        // the design's X range are left out of the comparison (the part check reports how many).
        let (low, high) = np::bounds(&design.positions);
        let x_limits = rotary.then_some((low[0] - 1e-3, high[0] + 1e-3));
        let checked = |label: &str, mesh: &Mesh| -> Res<Checked> {
            match part_check::check(&design, mesh, check_tolerance, x_limits) {
                Ok(out) => {
                    log(&format!("part check {label}: {} faces", mesh.faces.len()));
                    Ok(out)
                }
                Err(e) if e.kind == Kind::Value => {
                    let file = b.work.join("failed-remaining.stl");
                    write(&file, stl_bytes(mesh)?)?;
                    value(format!("{label}: {} (mesh saved to {})", e.text(), file.display()))
                }
                Err(e) => Err(e),
            }
        };
        let pitch = round((stock[3] - stock[0]) / 800.0, 2).max(0.25);
        let footprint = [low[0], low[1], high[0], high[1]];
        let mut layers = Vec::new();
        if !rotary {
            let all = [&design].into_iter().chain(&meshes).chain([&final_mesh]);
            layers = all.map(|m| heightmap(m, &stock, pitch, 8)).collect();
            log("height grids done");
            clock.tick("grids");
        }
        let solid = |layer: usize| grid_solid(&layers[layer], &stock, pitch, CHECK_NODES, footprint);
        let mut grid_spacing = 0.0;
        let mut shown = Vec::new();
        for (i, stage) in stages.iter().enumerate() {
            let mesh = if rotary {
                coarse_rays(&meshes[i].positions, num(&animation, "degrees")?)?
            } else {
                let (mesh, spacing) = solid(i + 1)?;
                grid_spacing = spacing;
                mesh
            };
            let d = checked(&format!("stage {}", stage.label), &mesh)?;
            shown.push(json!({
                "label": stage.label, "line": stage.line, "start": stage.start, "rms": d.rms, "p95": d.p95,
                "excess": d.excess, "gouge": d.gouge,
            }));
        }
        let mut final_fallback = false;
        let end = if rotary {
            match checked("final stock", &final_mesh) {
                Err(e) if e.msg.contains("used twice") || e.msg.contains("mesh is open") => {
                    // The full rotary stock mesh can carry non-manifold edges; the radial surface of the last
                    // animation stage is the same cut, so it stands in and the limits say so.
                    log("final stock mesh is non-manifold; part check uses the last animation stage");
                    final_fallback = true;
                    checked("final stage surface", &meshes[meshes.len() - 1])?
                }
                other => other?,
            }
        } else {
            checked("final stock", &solid(layers.len() - 1)?.0)?
        };
        log("part check done");
        clock.tick("part_check");
        unchanged("packing")?;
        let volume = signed_volume(&final_mesh);
        if volume.is_nan() || volume <= 0.0 {
            return value("Remaining mesh has inconsistent winding");
        }
        let kernel_volume = num(&final_stock, "remainingVolume")?;

        let blocked = notes.blockers.into_iter().chain(a_blockers);
        let struck = strikes.iter().map(|s| {
            if s.to_uppercase().contains("SHANK STRIKE") {
                s.clone()
            } else {
                format!("SHANK STRIKE · {s}")
            }
        });
        let conflicts = notes.conflicts;
        let numbers = conflicts.iter().map(|c| format!("Tool number conflict · {c}"));
        let problems: Vec<String> = blocked.chain(struck).chain(numbers).collect();
        let mut texts: Vec<String> = LIMITS.iter().map(|l| l.to_string()).collect();
        texts.push(if rotary { a_text } else { String::new() });
        texts.extend(list(&carved, "limitations").iter().map(str));
        let mut limits = texts.join(" ").replace("  ", " ");
        if rotary {
            limits += " The per-stage deviation is measured on the radial animation surface (one outer radius per ray), \
                       which cannot show undercuts, compares only the design's own X range (stock beyond its ends, such as the \
                       chuck grip, is not an excess), and is sampled on every 4th ring and ray (about 1.6 mm by 4.6 degrees \
                       at the stock radius; the sag of that grid is part of the stage numbers); ";
            limits += if final_fallback {
                "the final deviation is measured on the last stage as well, because the full stock mesh \
                 has non-manifold edges that the part check rejects."
            } else {
                "only the final deviation uses the full stock mesh."
            };
            limits += &format!(
                " The animation shows {clipped} feed moves at or below the rotary axis raised to a \
                 {CORE_MM} mm core; the final surface and the part check use the true moves."
            );
        } else {
            limits += &format!(
                " The planar deviation is measured on a closed solid built from the height grid at \
                 {grid_spacing:.2} mm node spacing (the stock mesh is not manifold, so part_check cannot read it); \
                 half the spacing is part of every number. Only the area under the design is compared: stock around it \
                 that the program leaves standing is not counted as an excess."
            );
        }
        if b.per_tool {
            limits += " One program per tool. Stage deviations and the animation include the programs before it; \
                       their NC is in the other cases.";
        }
        let title_note = format!(
            "{}Synthetic carve · {} tools · {path_len} path rows · final RMS {:.3} mm, 95th {:.3} mm, \
             excess {:.3} mm, overcut {:.3} mm",
            if strikes.is_empty() { "" } else { "SHANK STRIKE · " },
            cutters.len(),
            end.rms,
            end.p95,
            end.excess,
            end.gouge
        );
        let mesh_gz = if rotary {
            dumps_as(&animation, COMPACT).into_bytes()
        } else {
            // Like numpy's cast, a height outside 65 mm wraps around.
            let scaled = |z: &f64| ((z * 500.0).round_ties_even() as i32 as i16).to_le_bytes();
            layers.iter().flat_map(|l| l.z.iter().flat_map(scaled)).collect()
        };
        let extra = if rotary {
            json!({"segments": lines.len(), "frames": list(&animation, "frames").len(),
                   "grid": [animation["dx"], animation["degrees"]],
                   "size": [minus(b.stock, 3, 0), twice(b.stock, 4), twice(b.stock, 4)]})
        } else {
            json!({"segments": lines.len(), "pitch": pitch, "shape": [layers[0].rows, layers[0].cols],
                   "faces": final_mesh.faces.len()})
        };
        let remaining = b.work.join("remaining.stl");
        let remaining_stl = stl_bytes(&final_mesh)?;
        write(&remaining, &remaining_stl)?;

        let stat = |key: &str| carved.get(key).cloned().unwrap_or_default();
        let mut cases = Vec::new();
        for p in &programs {
            let stages: Vec<&Value> =
                shown.iter().zip(&stages).filter(|(_, s)| !b.per_tool || s.program == p.name).map(|(v, _)| v).collect();
            let own: Vec<String> = problems.iter().chain(&p.stops).cloned().collect();
            let mut errors: Vec<Value> = own.iter().map(|e| e.as_str().into()).collect();
            errors.extend(list(&p.report, "errors").iter().cloned());
            errors.truncate(16 + own.len());
            let mut lacking: Vec<Value> = Vec::new();
            let texts = missing.iter().map(|m| Value::from(m.as_str()));
            for m in list(&p.report, "missing").iter().chain(&p.missing).cloned().chain(texts) {
                if !lacking.contains(&m) {
                    lacking.push(m);
                }
            }
            let mut title = b.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Carve {}", b.name));
            if b.per_tool {
                title += &format!(" · T{}", p.cutters[0]["number"]);
            }
            let raw = read(&p.nc)?;
            let mut meta = json!({
                "id": p.name, "lines": p.lines, "bytes": raw.len(), "sha256": p.digest,
                "status": if own.is_empty() { p.status.clone() } else { "BLOCKED".into() },
                "trace": p.report["trace"], "errors": errors, "problems": own, "missing": lacking,
                "toolConflicts": conflicts, "title": title, "rotary": rotary, "stages": stages,
                "removed": num(&final_stock, "removedVolume")?, "meshVolume64": volume, "kernelVolume": kernel_volume,
                "kernelDifference": (volume - kernel_volume).abs() / volume, "limits": limits, "titleNote": title_note,
                "clippedMoves": clipped, "version": str(&final_stock["kernel"]), "partCheck": end.raw,
                "carveStats": stat("stats"), "carveOps": stat("ops"), "tools": request_cutters, "settings": settings,
                "settingsNote": "Synthetic examples, not recommendations.", "postRows": p.rows,
                "postMotionBlocks": p.moves,
            });
            if let (Some(meta), Value::Object(extra)) = (meta.as_object_mut(), &extra) {
                update(meta, extra.clone());
            }
            let file = |ending: &str| b.dest.join(format!("{}.{ending}", p.name));
            // The shared mesh and STL are stored once per case.
            pack(&file("mesh.gz"), &mesh_gz)?;
            pack(&file("stl.gz"), &remaining_stl)?;
            pack(&file("nc.gz"), &raw)?;
            meta["packSeconds"] = round(started.elapsed().as_secs_f64(), 2).into();
            write(&file("json"), dumps_as(&meta, INDENT))?;
            cases.push(meta);
        }
        let programs = programs.iter().map(|p| {
            let tools: Vec<&Value> = p.cutters.iter().map(|c| &c["number"]).collect();
            json!({"name": p.name, "nc": p.nc.to_string_lossy(), "digest": p.digest, "lines": p.lines, "tools": tools})
        });
        Ok(Built {
            cases,
            seconds: clock.seconds,
            programs: programs.collect(),
            carve_key: key,
            carve_cached,
            carve_stats: get_true(&carved, "stats").cloned().unwrap_or_else(|| json!({})),
            time_by_feed_meaning_h,
            strikes,
            last: json!({"rms": end.rms, "p95": end.p95, "excess": end.excess, "gouge": end.gouge}),
            final_fallback,
            remaining_stl: remaining.to_string_lossy().into_owned(),
        })
    }
}

/// `stock[a] - stock[b]` and `stock[a] * 2` in Python's kind of number.
fn minus(stock: &Value, a: usize, b: usize) -> Value {
    match (number(&stock[a]), number(&stock[b])) {
        (Some(a), Some(b)) => (a - b).json(),
        _ => Value::Null,
    }
}

fn twice(stock: &Value, a: usize) -> Value {
    number(&stock[a]).map_or(Value::Null, |v| (v * 2.into()).json())
}
