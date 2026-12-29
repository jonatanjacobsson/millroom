//! MASSO mill dialect review. Preview coverage is not machine clearance.
//!
//! The request and response are specified in rust/CONTRACT.md. Differences from the
//! Python reference are listed in rust/DIFFERENCES.md.
mod arcs;
pub mod firmware;
mod insight;
mod out;
mod parse;
mod pose;
mod profile;
mod pyfmt;
mod tracer;
mod unitables;

use arcs::PyErr;
use insight::{IndexSets, Insight, Units, INCH_MM};
use out::Json;
use pose::Pose;
use serde_json::{Map, Value};
use std::io::Write;
#[cfg(not(windows))]
use std::path::Component;
use std::path::{Path, PathBuf};
use tracer::{posix_name, Tracer};

const LIMITATIONS: [&str; 7] = [
    "Unknown starting pose and first approach",
    "Verify tool length, fixtures, stock, spindle readiness and controller modes independently",
    "Preview coverage is not machine clearance. Missing setup stays explicit",
    "G41/G42 compensation, G10 offsets, G38 probe hits and G28 home poses stay unknown",
    "Rotary A is recorded as a commanded angle. Swept rotary collision is not modeled",
    "Semicolon comments are parsed for review; MASSO documents parentheses",
    "Subprograms are followed only when a sibling numeric file is present",
];

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The full path with links followed as far as it exists. Windows knows its drives and its kinds of links best.
#[cfg(windows)]
fn resolve(path: &Path) -> Result<PathBuf, String> {
    let full = std::path::absolute(path).map_err(|e| e.to_string())?;
    let known = full.ancestors().find_map(|at| at.canonicalize().ok().map(|real| (at, real)));
    Ok(match known {
        Some((at, real)) if at == full => real,
        Some((at, real)) => real.join(full.strip_prefix(at).unwrap_or(&full)),
        None => full,
    })
}

/// Python `Path.resolve()` without requiring the path to exist.
#[cfg(not(windows))]
fn resolve(path: &Path) -> Result<PathBuf, String> {
    let mut pending: Vec<std::ffi::OsString> = Vec::new();
    let mut result = PathBuf::from("/");
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    for c in abs.components().rev() {
        match c {
            Component::RootDir | Component::Prefix(_) => {}
            Component::CurDir => {}
            Component::ParentDir => pending.push("..".into()),
            Component::Normal(n) => pending.push(n.to_os_string()),
        }
    }
    let mut links = 0;
    while let Some(part) = pending.pop() {
        if part == ".." {
            result.pop();
            continue;
        }
        let candidate = result.join(&part);
        match std::fs::symlink_metadata(&candidate) {
            Ok(meta) if meta.file_type().is_symlink() => {
                links += 1;
                if links > 40 {
                    return Err("Symlink loop".into());
                }
                let target = std::fs::read_link(&candidate).map_err(|e| e.to_string())?;
                if target.is_absolute() {
                    result = PathBuf::from("/");
                }
                for c in target.components().rev() {
                    match c {
                        Component::RootDir | Component::Prefix(_) | Component::CurDir => {}
                        Component::ParentDir => pending.push("..".into()),
                        Component::Normal(n) => pending.push(n.to_os_string()),
                    }
                }
            }
            _ => result = candidate,
        }
    }
    Ok(result)
}

fn err(e: PyErr) -> String {
    e.msg
}

/// Python text and number formatting, shared with the server.
pub mod py {
    pub use crate::parse::split_lines;
    pub use crate::pyfmt::{format_g, py_float_repr, py_isspace as is_space, py_repr_str};
}

/// The whole-file scan alone. `compat` gives the exact result of Python's `masso_trace.insight`.
pub fn insight(source: &str, index: &Value, compat: bool) -> Result<Value, String> {
    let index = IndexSets::from_json(index).map_err(err)?;
    let prog = parse::parse_program(source, compat)?;
    let scanned = insight::run(&prog, &index, compat).map_err(err)?;
    let mut out = Json::default();
    write_insight(&mut out, &scanned, compat);
    serde_json::from_slice(&out.buf).map_err(|e| e.to_string())
}

/// Request and response are specified in rust/CONTRACT.md.
pub fn review(request: &Value) -> Result<Value, String> {
    let mut buf = Vec::new();
    review_to(request, &mut buf)?;
    serde_json::from_slice(&buf).map_err(|e| e.to_string())
}

/// Run the review and write the response JSON to `w`. Nothing is written on error.
pub fn review_to<W: Write>(request: &Value, w: &mut W) -> Result<(), String> {
    let Value::Object(req) = request else {
        return Err("review request must be an object".into());
    };
    let Some(Value::String(source)) = req.get("source") else {
        return Err("review request needs a source string".into());
    };
    let empty = Map::new();
    let cfg: &Map<String, Value> = match req.get("cfg") {
        None => &empty,
        Some(v) if !truthy(v) => &empty,
        Some(Value::Object(m)) => m,
        Some(_) => return Err("'cfg' has no attribute 'get'".into()),
    };
    let source_path: Option<String> = match req.get("source_path") {
        None => None,
        Some(v) if !truthy(v) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("source_path must be a string".into()),
    };
    let index = IndexSets::from_json(req.get("index").unwrap_or(&Value::Null)).map_err(err)?;

    let compat = matches!(req.get("compat"), Some(Value::String(m)) if m == "python");
    let prog = parse::parse_program(source, compat)?;
    let scanned = insight::run(&prog, &index, compat).map_err(err)?;
    let (profile_errors, missing) = profile::validate(cfg, compat).map_err(err)?;

    let mut head = Json::default();
    let mut tail = Json::default();
    if !profile_errors.is_empty() {
        head.raw("{\"status\":\"BLOCKED\",\"missing\":");
        write_str_list(&mut head, missing.iter().copied());
        head.raw(",\"errors\":");
        write_str_list(&mut head, profile_errors.iter().map(String::as_str));
        head.raw(",\"moves\":[],\"insight\":");
        write_insight(&mut head, &scanned, compat);
        head.byte(b'}');
        return finish(w, &head, &[], &tail);
    }

    let prof = profile::build(cfg);
    let label = match &source_path {
        Some(p) => posix_name(p),
        None => "program".to_string(),
    };
    let source_dir: Option<PathBuf> = match &source_path {
        Some(p) => {
            let resolved = resolve(Path::new(p))?;
            Some(resolved.parent().map(Path::to_path_buf).unwrap_or(resolved))
        }
        None => None,
    };
    let mut tracer = Tracer::new(&prof, &index, &label, compat);
    tracer
        .run_lines(&prog, &source_dir, 0, false)
        .map_err(err)?;

    let mut errors: Vec<String> = Vec::with_capacity(tracer.issues.len() + 3);
    for issue in &tracer.issues {
        let name = &tracer.labels[issue.label as usize].name;
        if !name.is_empty() && name != "program" {
            errors.push(format!("{name} L{} {}", issue.line, issue.msg));
        } else {
            errors.push(format!("L{} {}", issue.line, issue.msg));
        }
    }
    if !tracer.ended {
        errors.push("M30 missing or trace incomplete".into());
    }
    if !tracer.any_xyz {
        errors.push(
            if tracer.move_count > 0 || tracer.ended {
                "no commanded XYZ path"
            } else {
                "incomplete XYZ path"
            }
            .into(),
        );
    } else if !tracer.pos.has_xyz() {
        errors.push("incomplete XYZ path".into());
    }
    if let (Some(clear), Some(z)) = (prof.clear, tracer.pos.get(2)) {
        let z_mm = if tracer.units == Some(Units::Inch) {
            z * INCH_MM
        } else {
            z
        };
        if z_mm < clear {
            errors.push("final clearance missing".into());
        }
    }
    let status = if !errors.is_empty() || !missing.is_empty() {
        "BLOCKED"
    } else {
        "MANUAL REVIEW"
    };
    head.raw("{\"status\":");
    head.string(status);
    head.raw(",\"errors\":");
    write_str_list(&mut head, errors.iter().map(String::as_str));
    head.raw(",\"missing\":");
    write_str_list(&mut head, missing.iter().copied());
    head.raw(",\"moves\":[");

    tail.byte(b']');
    tail.raw(",\"insight\":");
    write_insight(&mut tail, &scanned, compat);
    tail.raw(",\"trace\":{\"complete\":");
    tail.boolean(tracer.ended && !tracer.stopped);
    tail.raw(",\"stopped\":");
    tail.boolean(tracer.stopped);
    tail.raw(",\"stopped_at\":");
    match tracer.stop_line {
        Some(n) => tail.uint(n as u64),
        None => tail.raw("null"),
    }
    tail.raw(",\"last_position_mm\":");
    match &tracer.last_position {
        None => tail.raw("null"),
        Some(p) => {
            let mm = tracer.to_mm_pose(p);
            write_pose_plain(&mut tail, &mm);
        }
    }
    tail.raw(",\"units\":");
    write_units(&mut tail, tracer.units);
    tail.raw(",\"file\":");
    tail.string(&tracer.labels[tracer.label].name);
    tail.raw("},\"limitations\":");
    write_str_list(&mut tail, LIMITATIONS.iter().copied());
    tail.byte(b'}');
    if tracer.moves.nonfinite {
        head.nonfinite = true;
    }
    let moves = std::mem::take(&mut tracer.moves.buf);
    finish(w, &head, &moves, &tail)
}

fn finish<W: Write>(w: &mut W, head: &Json, moves: &[u8], tail: &Json) -> Result<(), String> {
    if head.nonfinite || tail.nonfinite {
        return Err("review result holds a non-finite number".into());
    }
    w.write_all(&head.buf)
        .and_then(|_| w.write_all(moves))
        .and_then(|_| w.write_all(&tail.buf))
        .map_err(|e| e.to_string())
}

fn write_str_list<'a>(j: &mut Json, items: impl Iterator<Item = &'a str>) {
    j.byte(b'[');
    for (i, s) in items.enumerate() {
        if i > 0 {
            j.byte(b',');
        }
        j.string(s);
    }
    j.byte(b']');
}

fn write_units(j: &mut Json, u: Option<Units>) {
    j.opt_string(match u {
        Some(Units::Inch) => Some("inch"),
        Some(Units::Mm) => Some("mm"),
        None => None,
    });
}

fn write_pose_plain(j: &mut Json, p: &Pose) {
    j.byte(b'{');
    for (i, (a, v)) in p.iter().enumerate() {
        if i > 0 {
            j.byte(b',');
        }
        j.byte(b'"');
        j.byte(pose::AX[a as usize] as u8);
        j.raw("\":");
        j.f64(v);
    }
    j.byte(b'}');
}

fn write_f64_list(j: &mut Json, items: impl Iterator<Item = f64>) {
    j.byte(b'[');
    for (i, v) in items.enumerate() {
        if i > 0 {
            j.byte(b',');
        }
        j.f64(v);
    }
    j.byte(b']');
}

fn write_code(j: &mut Json, c: &insight::CodeRec) {
    j.raw("{\"code\":");
    j.string(&c.code);
    j.raw(",\"line\":");
    j.uint(c.line as u64);
    j.raw(",\"class\":");
    j.string(c.class);
    j.byte(b'}');
}

fn write_insight(j: &mut Json, s: &Insight, compat: bool) {
    j.raw("{\"extents_mm\":{");
    for (k, name) in ["X", "Y", "Z"].iter().enumerate() {
        if k > 0 {
            j.byte(b',');
        }
        j.string(name);
        j.byte(b':');
        match s.extents[k] {
            Some((lo, hi)) => write_f64_list(j, [lo, hi].into_iter()),
            None => j.raw("null"),
        }
    }
    let unit_note = match s.units {
        Some(Units::Inch) => "Program units G20 inch. Linear extents and feeds converted to mm.",
        Some(Units::Mm) => "Program units G21 mm.",
        None => "Program units unset. Numeric words are not assumed to be millimetres.",
    };
    j.raw("},\"extents_note\":");
    j.string(&format!(
        "Commanded XYZ words, plus planar arc extrema when the start pose is known. {unit_note} Unknown starts and machine transforms are not inferred."
    ));
    j.raw(",\"units\":");
    write_units(j, s.units);
    j.raw(",\"tools\":");
    write_f64_list(j, s.tools.iter().copied());
    j.raw(",\"feeds_native\":");
    write_f64_list(j, s.feeds_native.iter().copied());
    j.raw(",\"feeds_mm_min\":");
    match s.units {
        None => j.raw("[]"),
        Some(last) if compat => write_f64_list(
            j,
            s.feeds_native
                .iter()
                .map(|f| if last == Units::Inch { f * INCH_MM } else { *f }),
        ),
        Some(last) => {
            // Equal feeds in mm/min are listed once, whatever unit they were read in (D-002).
            let mut seen: Vec<f64> = Vec::new();
            for (f, u) in &s.feeds_by_unit {
                let mm = if u.unwrap_or(last) == Units::Inch {
                    f * INCH_MM
                } else {
                    *f
                };
                if !seen
                    .iter()
                    .any(|x| (x - mm).abs() <= 1e-9 * mm.abs().max(1.0))
                {
                    seen.push(mm);
                }
            }
            write_f64_list(j, seen.into_iter())
        }
    }
    j.raw(",\"feeds_note\":");
    j.string(match s.units {
        None => {
            "feeds_mm_min is empty until G20 or G21 is seen. Native F words stay in feeds_native."
        }
        Some(Units::Inch) => "Inch feeds converted at 25.4 mm per inch.",
        Some(Units::Mm) => "Millimetre feeds.",
    });
    j.raw(",\"spindle_s\":");
    write_f64_list(j, s.spindle_s.iter().copied());
    j.raw(",\"codes\":[");
    for (i, c) in s.codes.iter().enumerate() {
        if i > 0 {
            j.byte(b',');
        }
        write_code(j, c);
    }
    j.raw("],\"unsupported\":[");
    let mut first = true;
    for c in s.codes.iter().filter(|c| c.class != insight::HANDLED) {
        if !first {
            j.byte(b',');
        }
        first = false;
        write_code(j, c);
    }
    j.raw("],\"unparsed\":[");
    for (i, u) in s.unparsed.iter().enumerate() {
        if i > 0 {
            j.byte(b',');
        }
        use insight::Unparsed::*;
        let text = match u {
            Semicolon(n) => format!("L{n} semicolon comment parsed; MASSO documents parentheses"),
            Syntax(n, r) => format!("L{n} unparsed syntax {r}"),
            InvalidNumber(n) => format!("L{n} invalid number"),
            RArc(n) => format!("L{n} R-word arc sweep exceeds MASSO 90 degree limit"),
            ArcNotExpanded(n) => format!("L{n} arc extents not expanded"),
            MachineFrame(n) => {
                format!(
                    "L{n} G53 machine coordinates are not program coordinates; left out of extents"
                )
            }
            G92Unknown(n) => {
                format!("L{n} G92 offset unknown; word left out of extents")
            }
            G92Declared(n) => {
                format!("L{n} G92 declares program coordinates; left out of extents")
            }
            IncrementalUnknown(n) => {
                format!("L{n} G91 incremental move from unknown position; left out of extents")
            }
        };
        j.string(&text);
    }
    j.raw("],\"r_word_arcs\":");
    j.boolean(s.saw_r);
    j.raw(",\"rotary_a\":");
    j.boolean(s.saw_a);
    j.raw(",\"rapid_blocks\":");
    j.uint(s.rapids);
    j.raw(",\"rapid_rate\":null,\"rapid_note\":");
    j.string("Unknown rapids stay unknown. No rapid feed is programmed or inferred.");
    j.byte(b'}');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn profile() -> Value {
        json!({
            "setup_source": "s", "installed_tool": "t", "firmware": "f",
            "g54_tool_center_bounds_mm": {"X": [-500, 500], "Y": [-500, 500], "Z": [-50, 50]},
            "clearance_z_mm": 1, "lowest_tip_z_mm": -40,
            "max_feed_mm_min": 5000, "max_plunge_mm_min": 3000, "rpm_range": [1000, 24000]
        })
    }

    fn run(src: &str, cfg: Value, compat: bool) -> Value {
        let mut req = json!({"source": src, "cfg": cfg, "source_path": null, "index": {
            "local_subset": ["G00"], "documented_but_blocked": ["G10"]}});
        if compat {
            req["compat"] = json!("python");
        }
        review(&req).unwrap()
    }

    const HEAD: &str = "G21 G90 G17 G54\nS12000 M3\nG0 Z5\nG0 X10 Y0 Z5\n";

    fn errors(r: &Value) -> Vec<String> {
        r["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e.as_str().unwrap().to_string())
            .collect()
    }

    fn near(a: &Value, b: f64) {
        let a = a.as_f64().unwrap();
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    // D-001: a sweep of k * 5 degrees takes k steps whatever the last bit of the sweep says.
    #[test]
    fn d001_arc_steps_are_whole_for_multiples_of_five_degrees() {
        for k in 1..=35 {
            let t = (k as f64 * 5.0).to_radians();
            let src = format!(
                "G21 G90 G17 G54\nS12000 M3\nG0 Z5\nG0 X8 Y0 Z5\nG3 X{:.10} Y{:.10} I-8 J0 F300\nM5\nM30\n",
                8.0 * t.cos(),
                8.0 * t.sin()
            );
            let r = run(&src, profile(), false);
            let arc = r["moves"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m.get("arc").is_some())
                .unwrap_or_else(|| panic!("k={k} {:?}", errors(&r)));
            assert_eq!(arc["path"].as_array().unwrap().len(), k, "k={k}");
            near(&arc["arc"]["sweep_deg"], k as f64 * 5.0 + 0.0);
        }
    }

    // D-002: a feed keeps the units that were in force where it was read.
    #[test]
    fn d002_feeds_follow_their_units() {
        let r = run("G21 F100\nG20 F100\nG1 X1\n", json!({}), false);
        assert_eq!(r["insight"]["feeds_native"], json!([100.0]));
        assert_eq!(r["insight"]["feeds_mm_min"], json!([100.0, 2540.0]));
        let c = run("G21 F100\nG20 F100\nG1 X1\n", json!({}), true);
        assert_eq!(c["insight"]["feeds_mm_min"], json!([2540.0]));
    }

    // D-003: the insight pose is in mm, so G21 then G20 arcs expand correctly. The radius
    // tolerance still counts in program units (O-1).
    #[test]
    fn d003_insight_arcs_use_mm_poses() {
        let src = "G21 G90 G17\nG0 X25.4 Y0 Z0\nG20\nG3 X0 Y1 I-1 J0 F10\n";
        let r = run(src, json!({}), false);
        near(&r["insight"]["extents_mm"]["Y"][1], 25.4);
        near(&r["insight"]["extents_mm"]["X"][0], 0.0);
        near(&r["insight"]["extents_mm"]["X"][1], 25.4);
        let c = run(src, json!({}), true);
        assert_eq!(
            c["insight"]["unparsed"],
            json!(["L4 arc extents not expanded"])
        );
        assert_eq!(r["insight"]["unparsed"], json!([]));
        // An inch arc with 0.01 inch of endpoint radius mismatch is still accepted.
        let src =
            "G20 G90 G17 G54\nS12000 M3\nG0 Z1\nG0 X1 Y0 Z1\nG2 X0 Y0.99 I-1 J0 F10\nM5\nM30\n";
        let r = run(src, profile(), false);
        assert!(!errors(&r)
            .iter()
            .any(|e| e.contains("unequal endpoint radii")));
    }

    // D-004: a unit change converts the pose and says so.
    #[test]
    fn d004_unit_switch_converts_the_pose() {
        let src = "G21 G90 G17 G54\nS12000 M3\nG0 Z5\nG0 X25.4 Y0 Z5\nG20\nG91\nG0 X1\nM5\nM30\n";
        let r = run(src, profile(), false);
        let last = r["moves"].as_array().unwrap().last().unwrap().clone();
        near(&last["end"]["X"], 50.8);
        assert!(errors(&r)
            .iter()
            .any(|e| e == "L5 G20 changes units after motion; known pose converted to inch"));
        let c = run(src, profile(), true);
        let last = c["moves"].as_array().unwrap().last().unwrap().clone();
        near(&last["end"]["X"], 26.4 * 25.4);
    }

    // D-005: G91 words are steps, not coordinates.
    #[test]
    fn d005_incremental_extents() {
        let src = "G21 G90\nG0 X10 Y0 Z5\nG91\nG1 X5\nG1 X5\n";
        let r = run(src, json!({}), false);
        assert_eq!(r["insight"]["extents_mm"]["X"], json!([10.0, 20.0]));
        let c = run(src, json!({}), true);
        assert_eq!(c["insight"]["extents_mm"]["X"], json!([5.0, 10.0]));
        let r = run("G91\nG1 X5\n", json!({}), false);
        assert_eq!(r["insight"]["extents_mm"]["X"], Value::Null);
        assert!(r["insight"]["unparsed"][0]
            .as_str()
            .unwrap()
            .contains("G91 incremental move from unknown position"));
    }

    // D-006: G53 words are machine coordinates.
    #[test]
    fn d006_machine_frame_stays_out_of_extents() {
        let src = "G21 G90\nG0 X10 Y0 Z5\nG53 G0 Z-100\n";
        let r = run(src, json!({}), false);
        assert_eq!(r["insight"]["extents_mm"]["Z"], json!([5.0, 5.0]));
        assert_eq!(
            r["insight"]["unparsed"][0],
            "L3 G53 machine coordinates are not program coordinates; left out of extents"
        );
        let c = run(src, json!({}), true);
        assert_eq!(c["insight"]["extents_mm"]["Z"], json!([-100.0, 5.0]));
    }

    // D-007 and D-009: one arc that leaves the bounds is one finding per block.
    #[test]
    fn d007_same_finding_once_per_block() {
        let mut cfg = profile();
        cfg["g54_tool_center_bounds_mm"]["X"] = json!([-5, 5]);
        let src = format!("{HEAD}G3 X-10 Y0 I-10 J0 F300\nM5\nM30\n");
        let count = |r: &Value| {
            errors(r)
                .iter()
                .filter(|e| e.starts_with("L5 ") && e.contains("X outside tool-center bounds"))
                .count()
        };
        let r = run(&src, cfg.clone(), false);
        assert_eq!(count(&r), 1);
        assert!(count(&run(&src, cfg, true)) > 1);
    }

    // D-008: R and Z of a canned cycle share one frame, so the hole depth is R - Z.
    #[test]
    fn d008_cycle_depth_under_g92() {
        let src =
            "G21 G90 G17 G54\nS12000 M3\nG0 X0 Y0 Z10\nG92 Z0\nG81 X5 Y5 Z-3 R2 F100\nM5\nM30\n";
        let depth = |r: &Value| {
            let feed: Vec<&Value> = r["moves"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["rapid"] == json!(false))
                .collect();
            let bottom = feed[0]["end"]["Z"].as_f64().unwrap();
            let moves = r["moves"].as_array().unwrap();
            let at_r = moves
                .iter()
                .rev()
                .find(|m| m["rapid"] == json!(true) && m["end"]["Z"].as_f64() != Some(bottom))
                .unwrap();
            let _ = at_r;
            let before = moves
                .iter()
                .position(|m| m["rapid"] == json!(false))
                .unwrap();
            moves[before - 1]["end"]["Z"].as_f64().unwrap() - bottom
        };
        let r = run(src, profile(), false);
        assert!((depth(&r) - 5.0).abs() < 1e-9);
        let c = run(src, profile(), true);
        assert!((depth(&c) - 15.0).abs() < 1e-9);
    }

    fn last_feed_move(r: &Value) -> Value {
        r["moves"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|m| m["rapid"] == json!(false))
            .unwrap()
            .clone()
    }

    // D-010: G92 keeps the pose in the G54 frame; absolute words become value + offset.
    #[test]
    fn d010_g92_move_is_plus_five() {
        let src = format!("{HEAD}G92 X0\nG1 X5 F100\nM5\nM30\n");
        let r = run(&src, profile(), false);
        near(&last_feed_move(&r)["end"]["X"], 15.0);
        let c = run(&src, profile(), true);
        near(&last_feed_move(&c)["end"]["X"], -5.0);
        // A second G92 replaces the offset: the pose is X15, X0 again, then +5.
        let src = format!("{HEAD}G92 X0\nG1 X5 F100\nG92 X0\nG1 X5 F100\nM5\nM30\n");
        near(
            &last_feed_move(&run(&src, profile(), false))["end"]["X"],
            20.0,
        );
    }

    #[test]
    fn d010_g92_z_shift_finds_cut_below_lowest_tip() {
        // Pose Z5, G92 Z10 gives offset -5. Z-36 is machine Z-41, below -40.
        let deep = "G21 G90 G17 G54\nS12000 M3\nG0 Z5\nG0 X1 Y1 Z5\nG92 Z10\nG1 Z-36 F100\nG0 Z5\nM5\nM30\n";
        let r = run(deep, profile(), false);
        assert!(errors(&r)
            .iter()
            .any(|e| e == "L6 too deep (lowest_tip_z_mm)"));
        near(&last_feed_move(&r)["end"]["Z"], -41.0);
        let ok = deep.replace("Z-36", "Z-30");
        assert!(!errors(&run(&ok, profile(), false))
            .iter()
            .any(|e| e.contains("too deep")));
        // The reference put Z-36 at -31 and missed it.
        assert!(!errors(&run(deep, profile(), true))
            .iter()
            .any(|e| e.contains("too deep")));
    }

    #[test]
    fn d010_g92_bounds_and_clearance_use_the_g54_frame() {
        let mut cfg = profile();
        cfg["g54_tool_center_bounds_mm"]["X"] = json!([0, 20]);
        let src = format!("{HEAD}G92 X0\nG1 X11 F100\nM5\nM30\n");
        let r = run(&src, cfg, false);
        assert!(errors(&r)
            .iter()
            .any(|e| e.starts_with("L6 X outside tool-center bounds")));
        // Clearance: pose Z5 declared as Z0, a rapid to Z0 is machine Z5, above clearance 1.
        let src = format!("{HEAD}G92 Z0\nG0 Z0\nM5\nM30\n");
        let r = run(&src, profile(), false);
        assert!(!errors(&r)
            .iter()
            .any(|e| e.contains("rapid below clearance")));
    }

    #[test]
    fn d010_g92_unknown_axis_is_not_invented() {
        let src = "G21 G90 G17 G54\nS12000 M3\nG0 Y3\nG92 X0\nG1 X5 F100\nM5\nM30\n";
        let r = run(src, profile(), false);
        let e = errors(&r);
        assert!(e
            .iter()
            .any(|m| m.starts_with("L4 G92 X from unknown position")));
        assert!(e
            .iter()
            .any(|m| m.starts_with("L5 G92 offset of X unknown")));
        let m = last_feed_move(&r);
        assert!(m["end"].get("X").is_none());
    }

    #[test]
    fn d010_g92_survives_a_unit_change() {
        // Offset 25.4 mm, then G20: X1 inch is 25.4 + 25.4 mm.
        let src =
            "G21 G90 G17 G54\nS12000 M3\nG0 Z5\nG0 X25.4 Y0 Z5\nG92 X0\nG20\nG1 X1 F10\nM5\nM30\n";
        let r = run(src, profile(), false);
        near(&last_feed_move(&r)["end"]["X"], 50.8);
    }

    #[test]
    fn d010_g92_words_are_not_extents() {
        let src = "G21 G90\nG0 X10 Y0 Z5\nG92 X0\nG1 X5\n";
        let r = run(src, json!({}), false);
        assert_eq!(r["insight"]["extents_mm"]["X"], json!([10.0, 15.0]));
        assert_eq!(
            r["insight"]["unparsed"][0],
            "L3 G92 declares program coordinates; left out of extents"
        );
        let c = run(src, json!({}), true);
        assert_eq!(c["insight"]["extents_mm"]["X"], json!([0.0, 10.0]));
    }

    fn arcs(r: &Value) -> Vec<Value> {
        r["moves"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m.get("arc").is_some())
            .map(|m| m["arc"].clone())
            .collect()
    }

    // D-012: arc lengths are millimetres. 1 in radius is 25.4 mm.
    #[test]
    fn d012_arc_fields_in_mm() {
        let src = "G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y0\nS10000 M3\nG1 Z-0.05 F5\nG3 X0 Y1 I-1 J0 F10\nG0 Z0.2\nM30\n";
        let a = &arcs(&run(src, json!({}), false))[0];
        near(&a["radius"], 25.4);
        near(&a["i"], -25.4);
        near(&arcs(&run(src, json!({}), true))[0]["radius"], 1.0);
    }

    // D-013: G18 is the right-handed Z-then-X plane. Start X10 Z0, centre origin, end X0 Z10:
    // in (Z,X) the start is at 90 deg and the end at 0 deg, so G2 sweeps -90.
    #[test]
    fn d013_g18_direction() {
        let src = "G21 G90 G17 G54\nG0 Z0\nG0 X10 Y0\nG18\nG2 X0 Z10 I-10 K0 F300\nG17\nM30\n";
        near(&arcs(&run(src, json!({}), false))[0]["sweep_deg"], -90.0);
        near(&arcs(&run(src, json!({}), true))[0]["sweep_deg"], -270.0);
    }

    // D-015: a semicolon inside parentheses is part of the comment. D-016: only ASCII letters are words.
    #[test]
    fn d015_semicolon_and_d016_ascii_words() {
        let ok = format!("{HEAD}G0 X1 (rapid; to start)\nG0 X2\nM30\n");
        assert!(!run(&ok, json!({}), false)["trace"]["stopped"]
            .as_bool()
            .unwrap());
        assert!(run(&ok, json!({}), true)["trace"]["stopped"]
            .as_bool()
            .unwrap());
        let bad = format!("{HEAD}\u{17f}8000\nM30\n");
        assert!(run(&bad, json!({}), false)["trace"]["stopped"]
            .as_bool()
            .unwrap());
    }

    // D-017: MASSO does not document Z and R of a cycle under G91, so the trace stops.
    #[test]
    fn d017_g91_cycle_z_and_r_stop() {
        let src = format!(
            "{HEAD}G0 Z5\nG0 X0 Y0\nS8000 M3\nG91 G99 G81 X10 Z-5 R2 F100\nG80\nG90\nM30\n"
        );
        let r = run(&src, json!({}), false);
        assert!(errors(&r).iter().any(|e| e == "L8 G91 canned cycle Z and R reference is not documented by MASSO; hole depth unknown, trace stops"));
        assert!(r["trace"]["stopped"].as_bool().unwrap());
    }

    // D-018 withdrawn: K repeats at the same position, an incremental X is applied once.
    #[test]
    fn k_repeats_at_the_same_position() {
        let src =
            format!("{HEAD}G0 Z5\nG0 X0 Y0\nS8000 M3\nG99 G81 X10 Z-1 R1 K3 F100\nG80\nM30\n");
        let r = run(&src, json!({}), false);
        let xs: Vec<f64> = r["moves"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["rapid"] == json!(false))
            .map(|m| m["end"]["X"].as_f64().unwrap())
            .collect();
        assert_eq!(xs, vec![10.0, 10.0, 10.0]);
    }

    #[test]
    fn g92_1_g92_end_nested_parens_and_plane_notes() {
        let src = format!("{HEAD}G0 Z5\nG92 X5\nG92.1\nG1 X7 F10\nG92 X0\nM5\nM30\n");
        let r = run(&src, json!({}), false);
        let e = errors(&r);
        assert!(e
            .iter()
            .any(|m| m == "L7 G92.1 cancels the temporary offset"));
        assert!(
            e.iter()
                .any(|m| m
                    == "L11 G92 offset still active at program end; MASSO keeps it until G92.1")
        );
        near(&last_feed_move(&r)["end"]["X"], 7.0);
        let n = run(&format!("{HEAD}G0 X1 (a (b) c)\nM30\n"), json!({}), false);
        assert!(errors(&n)
            .iter()
            .any(|m| m == "L5 nested parentheses are not allowed by MASSO"));
        assert!(!n["trace"]["stopped"].as_bool().unwrap());
        let g = "G21 G90 G17 G54\nG0 Z0\nG0 X10 Y0\nG18\nG2 X0 Z10 I-10 K0 F300\nG19\nG2 Y0 Z0 J0 K-10 F300\nM30\n";
        let e = errors(&run(g, json!({}), false));
        assert!(e.iter().any(|m| m.ends_with(
            "G18 arc direction follows the Fusion MASSO post; MASSO does not document it"
        )));
        assert!(e
            .iter()
            .any(|m| m.ends_with("G19 arc direction is not documented by MASSO")));
    }

    #[test]
    fn d001_r_arc_exact_sixty_degrees_has_twelve_points() {
        let src =
            "G21G90G17G54\nG0Z5\nG0X0Y0\nS8000M3\nG1Z3X36.148Y.3F100\nG2X62.59R26.442F300\nM30\n";
        let r = run(src, json!({}), false);
        let m = r["moves"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m.get("arc").is_some())
            .unwrap();
        assert_eq!(m["path"].as_array().unwrap().len(), 12);
    }

    #[test]
    fn d002_equal_feeds_listed_once() {
        let r = run("G21\nG1 X1 F7620\nG20\nG1 X2 F300\nM30\n", json!({}), false);
        assert_eq!(r["insight"]["feeds_mm_min"], json!([7620.0]));
    }

    #[test]
    fn d005_arc_without_known_start_keeps_a_finding() {
        let r = run("Z4Y5G91X2\nG3X76R.7\n", json!({}), false);
        let u = r["insight"]["unparsed"].as_array().unwrap();
        assert!(u.iter().any(|m| m == "L2 arc extents not expanded"));
    }

    #[test]
    fn inch_arc_radius_mismatch_is_a_finding() {
        let src = "G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y0\nS10000 M3\nG1 Z-0.05 F5\nG3 X0 Y1.01 I-1 J0 F10\nM30\n";
        let r = run(src, json!({}), false);
        assert!(errors(&r)
            .iter()
            .any(|m| m.starts_with("L6 arc endpoint radii differ by 0.")));
        assert!(!r["trace"]["stopped"].as_bool().unwrap());
    }

    // D-011: text where a number belongs is reported once, without a TypeError.
    #[test]
    fn d011_text_profile_values_do_not_raise() {
        let mut cfg = profile();
        cfg["clearance_z_mm"] = json!("3");
        let r = run(&format!("{HEAD}M30\n"), cfg, false);
        assert!(errors(&r).iter().any(|e| e == "invalid clearance_z_mm"));
    }

    // Property: for programs that trace completely, the insight extents equal the extents of
    // the tracer's moves, whatever G92, G92.1, G90/G91 and G20/G21 do (D-010).
    #[test]
    fn insight_extents_equal_trace_extents() {
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut rnd = move |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut checked = 0;
        for case in 0..400 {
            let mut src = String::from("G21 G90 G17 G54\nS1000 M3\nG0 X0 Y0 Z0\n");
            let mut abs = true;
            for _ in 0..(3 + rnd(10)) {
                let v = |r: &mut dyn FnMut(u64) -> u64| (r(400) as f64 - 200.0) / 8.0;
                match rnd(12) {
                    0 | 1 => {
                        let g = if rnd(2) == 0 { "G0" } else { "G1 F100" };
                        let mut w = String::new();
                        for a in ["X", "Y", "Z"] {
                            if rnd(2) == 0 {
                                w += &format!(" {a}{}", v(&mut rnd));
                            }
                        }
                        src += &format!("{g}{w}\n");
                    }
                    2 => {
                        let mut w = String::new();
                        for a in ["X", "Y", "Z"] {
                            if rnd(2) == 0 {
                                w += &format!(" {a}{}", v(&mut rnd));
                            }
                        }
                        if !w.is_empty() {
                            src += &format!("G92{w}\n");
                        }
                    }
                    3 => src += "G92.1\n",
                    4 => {
                        abs = !abs;
                        src += if abs { "G90\n" } else { "G91\n" };
                    }
                    5 => src += if rnd(2) == 0 { "G20\n" } else { "G21\n" },
                    6 => {
                        // Half circle in G91, so its words do not depend on the frame.
                        let r = 1 + rnd(5);
                        src += &format!("G91\nG3 X0 Y{} J{r} F100\n", 2 * r);
                        src += if abs { "G90\n" } else { "G91\n" };
                    }
                    7 => {
                        // Quarter arc with an R word: the sweep is 90 degrees whatever the start.
                        let r = 1 + rnd(5);
                        let sign = |b: bool| if b { r as f64 } else { -(r as f64) };
                        let g = if rnd(2) == 0 { "G2" } else { "G3" };
                        src += &format!(
                            "G91\n{g} X{} Y{} R{r} F100\n",
                            sign(rnd(2) == 0),
                            sign(rnd(2) == 0)
                        );
                        src += if abs { "G90\n" } else { "G91\n" };
                    }
                    8 => src += &format!("G53 G0 Z{}\n", v(&mut rnd)),
                    9 => {
                        src += &format!("G28 {}{}\n", ["X", "Y", "Z"][rnd(3) as usize], v(&mut rnd))
                    }
                    10 => src += "G28\n",
                    _ => src += &format!("G1 F100 X{}\n", v(&mut rnd)),
                }
            }
            src += "M5\nM30\n";
            let r = run(&src, json!({}), false);
            if !r["trace"]["complete"].as_bool().unwrap() {
                continue;
            }
            let mut ext: [Option<(f64, f64)>; 3] = [None; 3];
            let mut add = |pt: &Value| {
                for (k, a) in ["X", "Y", "Z"].iter().enumerate() {
                    if let Some(x) = pt.get(*a).and_then(Value::as_f64) {
                        ext[k] = Some(match ext[k] {
                            None => (x, x),
                            Some((lo, hi)) => (lo.min(x), hi.max(x)),
                        });
                    }
                }
            };
            for m in r["moves"].as_array().unwrap() {
                add(&m["end"]);
                if let Some(p) = m.get("path").and_then(Value::as_array) {
                    p.iter().for_each(&mut add);
                }
            }
            for (k, a) in ["X", "Y", "Z"].iter().enumerate() {
                let got = &r["insight"]["extents_mm"][*a];
                match ext[k] {
                    None => assert!(got.is_null(), "case {case} {a}\n{src}"),
                    Some((lo, hi)) => {
                        let (glo, ghi) = (got[0].as_f64().unwrap(), got[1].as_f64().unwrap());
                        assert!(
                            (glo - lo).abs() < 1e-6 && (ghi - hi).abs() < 1e-6,
                            "case {case} {a}: insight {glo}..{ghi} vs trace {lo}..{hi}\n{src}"
                        );
                    }
                }
            }
            checked += 1;
        }
        assert!(checked > 150, "only {checked} programs traced completely");
    }

    #[test]
    fn d010_insight_extents_follow_the_shifted_frame() {
        let src =
            "G21 G90 G17 G54\nS8000 M3\nG0 X10 Y0 Z5\nG92 X0\nG1 X5 F100\nG92.1\nG1 X5\nM30\n";
        let r = run(src, json!({}), false);
        assert_eq!(r["insight"]["extents_mm"]["X"], json!([5.0, 15.0]));
    }

    #[test]
    fn d005_g91_r_arc_sweep_without_start_and_g53_clears_pose() {
        let r = run("Y.5Z5G91X7\nG2X27.Y14.R15.6\n", json!({}), false);
        let u = r["insight"]["unparsed"].as_array().unwrap();
        assert!(u.iter().any(|m| m == "L2 arc extents not expanded"));
        assert!(u
            .iter()
            .any(|m| m == "L2 R-word arc sweep exceeds MASSO 90 degree limit"));
        let r = run("X99.Y3Z3\nG53X2\nG2X104.R4.\n", json!({}), false);
        let u = r["insight"]["unparsed"].as_array().unwrap();
        assert!(u.iter().any(|m| m == "L3 arc extents not expanded"));
        // A later absolute word establishes the axis again.
        let r = run("X99.Y3Z3\nG53X2\nG1X50\nG91\nG1X1\n", json!({}), false);
        assert_eq!(r["insight"]["extents_mm"]["X"], json!([50.0, 99.0]));
        let r = run("X1Y2Z3\nG28 X5\nG91 G1 X1\nG90 G1 X9\n", json!({}), false);
        let u = r["insight"]["unparsed"].as_array().unwrap();
        assert!(u
            .iter()
            .any(|m| m == "L3 G91 incremental move from unknown position; left out of extents"));
        assert_eq!(r["insight"]["extents_mm"]["X"], json!([1.0, 9.0]));
    }

    #[test]
    fn d005_r_sweep_known_with_unknown_helix_axis_and_g30_clears_pose() {
        for (src, plane) in [
            ("G91Z5\nG90X44.6Y18.9\nG2X33.Y8.R10.\n", "G17"),
            ("G18\nG91Y5\nG90X44.6Z18.9\nG2X33.Z8.R10.\n", "G18"),
            ("G19\nG91X5\nG90Y44.6Z18.9\nG2Y33.Z8.R10.\n", "G19"),
        ] {
            let r = run(src, json!({}), false);
            let u = r["insight"]["unparsed"].as_array().unwrap();
            assert!(
                u.iter().any(|m| m
                    .as_str()
                    .unwrap()
                    .ends_with("R-word arc sweep exceeds MASSO 90 degree limit")),
                "{plane}: {u:?}"
            );
        }
        let r = run("Z3X46.Y2G30\nG91X7\nG90G2X48.R4.\n", json!({}), false);
        let u = r["insight"]["unparsed"].as_array().unwrap();
        assert!(u
            .iter()
            .any(|m| m == "L2 G91 incremental move from unknown position; left out of extents"));
        assert!(u.iter().any(|m| m == "L3 arc extents not expanded"));
        // G38.2 and a code the tracer stops on do the same; absolute words establish axes again.
        let r = run(
            "X1Y1Z1\nG38.2 Z-5 F10\nG91 G1 Z1\nG90 G1 Z7\nG91 G1 Z1\n",
            json!({}),
            false,
        );
        assert_eq!(r["insight"]["extents_mm"]["Z"], json!([-5.0, 8.0]));
        // A subprogram call leaves the pose unknown.
        let r = run("Z5X5Y3\nM98 P2\nG3X6.R15.\n", json!({}), false);
        assert!(r["insight"]["unparsed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "L3 arc extents not expanded"));
        // A code that moves nothing keeps the pose, and an arc in the same block keeps its finding.
        for src in [
            "Z5X5Y3\nG9\nG3X31.R15.\n",
            "Z5X5Y3\nG990G3X31.R15.\n",
            "Z5X5Y3\nG10G3X31.R15.\n",
            "Z5X5Y3\nM98 P2\nY3G90X5\nG3X31.R15.\n",
        ] {
            let r = run(src, json!({}), false);
            let u = r["insight"]["unparsed"].as_array().unwrap();
            assert!(
                u.iter().any(|m| m
                    .as_str()
                    .unwrap()
                    .ends_with("R-word arc sweep exceeds MASSO 90 degree limit")),
                "{src}: {u:?}"
            );
        }
    }

    #[test]
    fn d023_cycle_r_is_not_an_arc_radius() {
        let src = "Z5X0Y0\nG2X10Y10I10J0\nG83X63.Y5Z-3R1.4Q1\nG80\n";
        let r = run(src, json!({}), false);
        assert_eq!(r["insight"]["unparsed"], json!([]));
        // Negative R is always more than 180 degrees, even from an unknown start.
        let r = run("Z1X8Y1M98\nG3Y96.R-60\n", json!({}), false);
        assert_eq!(
            r["insight"]["unparsed"],
            json!([
                "L2 arc extents not expanded",
                "L2 R-word arc sweep exceeds MASSO 90 degree limit"
            ])
        );
    }

    #[test]
    fn a_has_a_feed_limit_of_its_own() {
        let found = |line: &str, a: Value| {
            let mut cfg = profile();
            cfg["max_feed_mm_min"] = 2500.into();
            cfg["max_a_feed_deg_min"] = a;
            let r = run(&format!("{HEAD}G0 A0\n{line}\nM5\nM30\n"), cfg, false);
            errors(&r).into_iter().filter(|e| e.contains("max_")).map(|e| e.split(' ').nth(1).unwrap().to_string()).collect::<Vec<_>>()
        };
        let (line, turn) = ("max_feed_mm_min", "max_a_feed_deg_min");
        assert_eq!(found("G1 A90 F4000", 4000.into()), [""; 0]);
        assert_eq!(found("G1 A90 F4001", 4000.into()), [turn]);
        assert_eq!(found("G1 X60 F4000", 4000.into()), [line]); // X and Y keep theirs
        // 30 mm and 40 degrees: 0.6 of F goes to X and 0.8 to A
        assert_eq!(found("G1 X40 A40 F4000", 4000.into()), [""; 0]);
        assert_eq!(found("G1 X40 A40 F4500", 4000.into()), [line]);
        assert_eq!(found("G1 X40 A40 F5100", 4000.into()), [line, turn]);
        // not stated: A counts like X and Y
        assert_eq!(found("G1 A90 F4000", Value::Null), [line]);
        assert_eq!(found("G1 A90 F100", json!(0)), ["max_a_feed_deg_min"]);
    }

    #[test]
    fn profile_blocked_shape() {
        let r = run("G0 X1\n", json!({"max_feed_mm_min": -1}), false);
        assert_eq!(r["status"], "BLOCKED");
        assert_eq!(r["errors"], json!(["invalid max_feed_mm_min"]));
        assert!(r.get("trace").is_none());
    }

    #[test]
    fn python_repr_of_leftover_in_messages() {
        let r = run("G21 G90 G17 G54\nit's $\n", profile(), false);
        assert!(errors(&r)
            .iter()
            .any(|e| e == "L2 unparsed syntax \"IT'S$\", trace stops"));
    }

    #[test]
    fn v6_codes_need_v6_in_the_profile() {
        let with = |firmware: &str| {
            let mut p = profile();
            p["firmware"] = firmware.into();
            p
        };
        let grid = "G210 P1 X250 Y150 Z-30 I20 J20 K5 D0 S1 V0 F100";
        let said = |code: &str, firmware: &str| {
            let r = run(&format!("G21 G90 G17 G54\n{code}\nG0 X1 Y1 Z20\n"), with(firmware), false);
            (errors(&r).join(" | "), r)
        };
        for old in ["5-Axis v5.09", "v5.110", "5-Axis"] {
            for code in ["G210", "G210 P1", "G38.3 Z-60 F100", "G38.4 Z-20 F50", "G38.5 Z-20 F50", "G54.1 P7"] {
                let text = said(code, old).0;
                assert!(text.contains("L2 unsupported G") && text.contains("trace stops"), "{old} {code}: {text}");
            }
            assert!(said(grid, old).0.contains("L2 unsupported D, trace stops"));
        }
        for (code, want) in [
            ("G38.3 Z-60 F100", "L2 G38.3 probe contact position unknown, trace stops"),
            (grid, "L2 G210 surface probing is not modeled, trace stops"),
            ("G210 P1", "L2 G210 turns surface map 1 on"),
            ("G54.1 P7", "L2 G54.1 P7 work offset recorded; G54 bounds are not applied"),
            ("G210 P1 X40", "L2 G210 needs P alone"),
            ("G210 P1000", "L2 G210 map number"),
            ("G54.1", "L2 G54.1 needs its own P1 to P100"),
            ("G54.1 P101", "L2 G54.1 needs its own P1 to P100"),
        ] {
            let text = said(code, "6.00.04b").0;
            assert!(text.contains(want) && !text.contains("unsupported"), "{code}: {text}");
        }
        for off in ["G210", "G210 P0"] {
            assert!(!said(off, "6.00.04b").0.contains("G210"), "{off}");
        }
        // The size of the grid is no place, and its S no spindle speed.
        let r = said(grid, "6.00.04b").1;
        assert_eq!((&r["insight"]["extents_mm"]["X"], &r["insight"]["spindle_s"]), (&json!([1.0, 1.0]), &json!([])));
        // G54.1 is another frame: a place outside the G54 bounds is not reported against them.
        let far = |code: &str| said(&format!("{code}\nG0 X99999"), "6.00.04b").0;
        assert!(far("G54") != far("G54.1 P2") && far("G55").replace("G55", "G54.1 P2") == far("G54.1 P2"));
    }

    #[test]
    fn a_on_v6_is_in_mm_and_within_its_travel() {
        let said = |firmware: &str, body: &str| {
            let mut p = profile();
            p["firmware"] = firmware.into();
            errors(&run(&format!("G90 G17 G54\n{body}"), p, false)).join(" | ")
        };
        let v6 = "5-Axis v6.00.04B";
        let far = said(v6, "G21\nG0 A36000\nG0 A-36000.5\nG0 A40000\n");
        assert!(far.contains("L4 A -36000.5 is outside") && far.matches("is outside").count() == 1, "{far}");
        assert_eq!(said(v6, "G20\nG0 X1\nG0 A10\nG0 A20\n").matches("L4 A in an inch program").count(), 1);
        assert!(!said(v6, "G20\nG0 X1\n").contains("inch program"));
        let old = said("5-Axis v5.09", "G20\nG0 A40000\n");
        assert!(!old.contains("outside") && !old.contains("inch program"), "{old}");
    }

    #[test]
    fn bad_requests_are_errors_not_panics() {
        assert!(review(&json!([])).is_err());
        assert!(review(&json!({"source": 5})).is_err());
        assert!(review(&json!({"source": "", "cfg": [1], "index": {}})).is_err());
        assert!(review(&json!({"source": "", "cfg": {}, "index": 5})).is_err());
        // G91 probe from an unknown pose raises in the reference; here it is an error too.
        assert!(review(&json!({"source": "G91 G38.2 X5\n", "cfg": {}, "index": {}})).is_err());
    }
}
