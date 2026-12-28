//! Facts read from the reviewed program, and the job words added to the field guide.
use crate::describe::entries;
use crate::{dict, list, missing_text, sub};
use millroom_py::{eq, get, get_true, split_lines, strip, type_error, type_name, Res};
use serde_json::{json, Value};
use std::cmp::Ordering;

/// Python `a < b` for JSON values that can be ordered.
fn compare(a: &Value, b: &Value) -> Res<Ordering> {
    let num = |v: &Value| v.as_f64().or(v.as_bool().map(|x| f64::from(u8::from(x))));
    match (num(a), num(b), a, b) {
        (Some(x), Some(y), ..) => Ok(x.partial_cmp(&y).unwrap_or(Ordering::Equal)),
        (_, _, Value::String(x), Value::String(y)) => Ok(x.cmp(y)),
        _ => type_error(format!(
            "'<' not supported between instances of '{}' and '{}'",
            type_name(b),
            type_name(a)
        )),
    }
}

/// `sorted({m["feed"], ...})`.
fn feeds(moves: &[&Value]) -> Res<Vec<Value>> {
    let mut out: Vec<Value> = Vec::new();
    for feed in moves.iter().filter_map(|m| get(m, "feed")) {
        if feed.is_array() || feed.is_object() {
            return type_error(format!("unhashable type: '{}'", type_name(feed)));
        }
        if !out.iter().any(|x| eq(x, feed)) {
            out.push(feed.clone());
        }
    }
    for pair in out.windows(2) {
        compare(&pair[0], &pair[1])?;
    }
    out.sort_by(|a, b| compare(a, b).unwrap_or(Ordering::Equal));
    Ok(out)
}

pub fn program_facts(source: &str, report: &Value, digest: &str) -> Res<Value> {
    let insight = sub(report, "insight")?;
    let trace = sub(report, "trace")?;
    let all = list(report, "moves")?;
    let moves: Vec<&Value> = all.iter().filter(|m| m.is_object()).collect();
    let mut xyz: Vec<Value> = Vec::new();
    for m in &moves {
        let end = match get_true(m, "end") {
            // `"X" in end` also works for a text or a list; only reading the value fails.
            Some(Value::String(s)) if !"XYZ".chars().all(|c| s.contains(c)) => continue,
            Some(Value::Array(a)) if !["X", "Y", "Z"].iter().all(|k| a.iter().any(|x| x == k)) => continue,
            Some(x) if !x.is_object() => return type_error(format!("invalid end position '{}'", type_name(x))),
            Some(x) => x,
            None => continue,
        };
        if let (Some(x), Some(y), Some(z)) = (end.get("X"), end.get("Y"), end.get("Z")) {
            xyz.push(json!([x, y, z]));
        }
    }
    let mut deepest = xyz.first().map(|p| &p[2]);
    for p in xyz.iter().skip(1) {
        if let Some(low) = deepest {
            if compare(&p[2], low)? == Ordering::Less {
                deepest = Some(&p[2]);
            }
        }
    }
    let feeds = match get_true(insight, "feeds_mm_min") {
        Some(v) => Some(v.clone()),
        None => Some(feeds(&moves)?).filter(|f| !f.is_empty()).map(Value::Array),
    };
    let lines = split_lines(source);
    let complete = get_true(trace, "complete").is_some();
    let stopped = match get_true(trace, "stopped") {
        Some(_) => trace.get("stopped_at").cloned(),
        None => complete.then(|| json!("none")),
    };
    Ok(json!({
        "line_count": lines.len(),
        "first_line": lines.first(),
        "last_line": lines.iter().rev().find(|l| !strip(l).is_empty()),
        "sha256": get_true(report, "sha256").cloned().unwrap_or_else(|| json!(digest)),
        "units": get_true(trace, "units").or(insight.get("units")),
        "extents_mm": get_true(insight, "extents_mm"),
        "feeds_mm_min": feeds,
        "tools": get_true(insight, "tools").cloned().unwrap_or_else(|| json!("none in program")),
        "first_xyz": xyz.first(),
        "last_xyz": xyz.last(),
        "deepest_z_mm": deepest,
        "move_count": Some(moves.len()).filter(|n| *n > 0),
        "trace_complete": trace.get("complete"),
        "stopped_at": stopped,
        "last_position_mm": trace.get("last_position_mm"),
        "rapid_note": insight.get("rapid_note"),
        "unsupported": list(insight, "unsupported")?,
    }))
}

/// The guide text with what this job says about it.
pub fn fill_guide_detail(
    action: &str,
    detail: &str,
    job: &Value,
    profile: &Value,
    report: &Value,
    facts: &Value,
) -> Res<String> {
    let of = |v: &Value, key: &str| missing_text(v.get(key));
    let tool = sub(job, "tool")?;
    let extra = match action {
        "Match drawing, stock and program" => format!(
            "This job · brief {} · material {} · stock {} · digest {} · tool {} · \
             G54 stock top is the recorded Z datum when stock Z max is 0.",
            of(job, "brief"),
            of(job, "material"),
            of(job, "stock"),
            of(facts, "sha256"),
            of(tool, "name")
        ),
        "Confirm homing, offset and tooling" => format!(
            "Selected tool {} · diameter {} mm · flute {} mm · stickout {} mm · center-cut {}. \
             Installed tool in machine.json: {}. RPM range: {}.",
            of(tool, "name"),
            of(tool, "diameter"),
            of(tool, "flute"),
            of(tool, "stickout"),
            of(tool, "center_cut"),
            of(profile, "installed_tool"),
            of(profile, "rpm_range")
        ),
        "Inspect clamps and the full path" => {
            format!("Recorded fixture boxes: {}. Stock: {}.", of(job, "fixtures"), of(job, "stock"))
        }
        "Review the posted file" => format!(
            "Review {}. First XYZ {}. Deepest Z {}. Last XYZ {}. Missing setup: {}. Findings: {}.",
            of(report, "status"),
            of(facts, "first_xyz"),
            of(facts, "deepest_z_mm"),
            of(facts, "last_xyz"),
            missing_text(get_true(report, "missing")),
            get_true(report, "errors").map_or_else(|| "none recorded".into(), |e| missing_text(Some(e)))
        ),
        "Prove a changed setup locally" => "Keep Cycle Start under local control. This playbook cannot authorize \
             machining, Cycle Start, or USB load."
            .into(),
        "Record machine and work XYZ" => format!(
            "G54 tool-center bounds: {}. Nominal cut area is not usable travel.",
            of(profile, "g54_tool_center_bounds_mm")
        ),
        "Compare the full path to limits" => format!(
            "Commanded extents: {}. Clearance Z: {}. Lowest tip Z: {}.",
            of(facts, "extents_mm"),
            of(profile, "clearance_z_mm"),
            of(profile, "lowest_tip_z_mm")
        ),
        "Describe how the work is held" => format!("Fixtures recorded for this job: {}.", of(job, "fixtures")),
        "Measure fixtures in the program frame" => {
            format!("Enter only measured boxes. This job lists: {}.", of(job, "fixtures"))
        }
        "Plan retention before break-through" => format!(
            "Deepest commanded Z {}. Stock {}. Breakthrough allowance mm {}. Confirm whether this cut breaks through.",
            of(facts, "deepest_z_mm"),
            of(job, "stock"),
            of(job, "breakthrough_allowance_mm")
        ),
        "Run mill-review" => format!(
            "Status {}. Digest {}. Trace complete: {}.",
            of(report, "status"),
            of(facts, "sha256"),
            of(facts, "trace_complete")
        ),
        "Audit the posted program" => {
            let mut codes = Vec::new();
            for c in facts["unsupported"].as_array().into_iter().flatten() {
                codes.push(dict(c)?.get("code").cloned().unwrap_or_default());
            }
            let codes = if codes.is_empty() { json!("none listed") } else { Value::Array(codes) };
            format!(
                "First line: {}. Last line: {}. Unsupported codes: {}.",
                of(facts, "first_line"),
                of(facts, "last_line"),
                missing_text(Some(&codes))
            )
        }
        "Record the full cutting recipe" => {
            let mut entries = entries(job);
            if entries.is_empty() {
                entries.push((json!({}), Value::Null));
            }
            let numbered = job.get("operations").is_some_and(Value::is_array);
            let words: Vec<String> = entries
                .iter()
                .enumerate()
                .map(|(i, (e, _))| {
                    let head = if numbered { format!("operation {} ", i + 1) } else { String::new() };
                    format!("{head}feed {} · plunge {} · S{}", of(e, "feed"), of(e, "plunge"), of(e, "rpm"))
                })
                .collect();
            format!(
                "Job words only · {} · max feed {} · max plunge {} · RPM range {}. \
                 Synthetic example rates are not a cutting recipe.",
                words.join("; "),
                of(profile, "max_feed_mm_min"),
                of(profile, "max_plunge_mm_min"),
                of(profile, "rpm_range")
            )
        }
        "Match manufacturer data to this job" => format!(
            "Material {}. Tool {}. Manufacturer cutting data: Missing.",
            of(job, "material"),
            of(tool, "name")
        ),
        _ => return Ok(detail.to_string()),
    };
    Ok(strip(&format!("{detail} {extra}")).to_string())
}
