//! What the user has read or measured with the measuring steps of the app, kept in out/measures.json. Some of it is
//! the machine's and stays; some holds only while the zero and the cutter are as they were, so it is tied to one
//! program and grows too old. It only fills what the machine profile leaves empty, and nothing is ever worked out for
//! a step that was left out.
use millroom_py::{loads, value, Res};
use serde_json::{json, Map, Value};
use std::path::Path;

/// In out/, which is kept when the program is updated.
pub const FILE: &str = "out/measures.json";
/// After this long the zero and the cutter may be others. The ticks of the guide (web/steps.mjs) last as long.
const LASTS_S: f64 = 12.0 * 3600.0;
const AXES: [&str; 3] = ["X", "Y", "Z"];

pub fn now() -> f64 {
    millroom_py::time::now().floor()
}

/// {machine: {..}, program: {..}}, either of them null.
pub fn read(root: &Path) -> Value {
    let kept = std::fs::read(root.join(FILE)).ok().and_then(|b| loads(&b).ok()).unwrap_or(Value::Null);
    json!({"machine": kept["machine"], "program": kept["program"]})
}

/// The measures that hold for these program bytes now.
pub fn for_program(root: &Path, sha: &str, now: f64) -> Option<Value> {
    let p = read(root)["program"].take();
    let age = now - p["at"].as_f64()?;
    (p["sha256"] == sha && (0.0..LASTS_S).contains(&age)).then_some(p)
}

fn number(v: &Value, name: &str, low: f64, high: f64) -> Res<Option<f64>> {
    match v {
        Value::Null => Ok(None),
        v => match v.as_f64() {
            Some(n) if (low..=high).contains(&n) => Ok(Some(n)),
            _ => value(format!("{name} must be a number from {low} to {high}")),
        },
    }
}

fn pair(v: &Value, name: &str, low: f64, high: f64) -> Res<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    match v.as_array().map(Vec::as_slice) {
        Some([a, b]) => match (number(a, name, low, high)?, number(b, name, low, high)?) {
            (Some(a), Some(b)) if a < b => Ok(json!([a, b])),
            _ => value(format!("{name} must be two numbers, the lowest first")),
        },
        _ => value(format!("{name} must be two numbers, the lowest first")),
    }
}

/// Checks the answers for the machine. Every one may be left out.
fn machine(d: &Value, now: f64) -> Res<Value> {
    if d.is_null() {
        return Ok(Value::Null);
    }
    let mut ends = Map::new();
    for a in AXES {
        let v = pair(&d["ends_mm"][a], &format!("ends_mm.{a}"), -20000.0, 20000.0)?;
        if !v.is_null() {
            ends.insert(a.into(), v);
        }
    }
    let out = json!({
        "ends_mm": ends, "max_feed_mm_min": number(&d["max_feed_mm_min"], "max_feed_mm_min", 1.0, 100000.0)?,
        "max_plunge_mm_min": number(&d["max_plunge_mm_min"], "max_plunge_mm_min", 1.0, 100000.0)?,
        "max_a_feed_deg_min": number(&d["max_a_feed_deg_min"], "max_a_feed_deg_min", 1.0, 100000.0)?,
        "rpm_range": pair(&d["rpm_range"], "rpm_range", 0.0, 100000.0)?,
        "nut_height_mm": number(&d["nut_height_mm"], "nut_height_mm", 1.0, 1000.0)?, "at": now,
    });
    let any = !ends_empty(&out) || ["max_feed_mm_min", "max_plunge_mm_min", "max_a_feed_deg_min", "rpm_range", "nut_height_mm"].iter().any(|k| !out[*k].is_null());
    Ok(if any { out } else { Value::Null })
}

fn ends_empty(m: &Value) -> bool {
    m["ends_mm"].as_object().is_none_or(Map::is_empty)
}

/// Checks the answers for one program. `travel` is the reach of the axes in the machine's own numbers.
fn program(d: &Value, travel: &Value, now: f64) -> Res<Value> {
    if d.is_null() {
        return Ok(Value::Null);
    }
    let Some(sha) = d["sha256"].as_str().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())) else {
        return value("sha256 of the program is needed");
    };
    let tool = match &d["installed_tool"] {
        Value::Null => None,
        Value::String(s) if !s.trim().is_empty() && s.chars().count() <= 200 => Some(s.clone()),
        _ => return value("installed_tool must be the name of the cutter in the job"),
    };
    let mut zero = Map::new();
    for a in AXES {
        let Some(n) = number(&d["zero_mm"][a], &format!("zero_mm.{a}"), -20000.0, 20000.0)? else { continue };
        if let (Some(lo), Some(hi)) = (travel[a][0].as_f64(), travel[a][1].as_f64()) {
            // The zero of X and Y is a place the cutter has been at. That of Z may lie below what it reaches.
            if a != "Z" && !(lo..=hi).contains(&n) {
                return value(format!("The zero of {a} is at {n} mm, outside the travel of the machine, {lo} to {hi} mm"));
            }
        }
        zero.insert(a.into(), n.into());
    }
    let clear = number(&d["clearance_z_mm"], "clearance_z_mm", 0.1, 1000.0)?;
    let lowest = number(&d["lowest_tip_z_mm"], "lowest_tip_z_mm", -1000.0, 1000.0)?;
    if clear.zip(lowest).is_some_and(|(c, l)| c <= l) {
        return value("The lowest place of the tip must be below the height where it may move fast");
    }
    Ok(json!({
        "sha256": sha, "installed_tool": tool, "zero_mm": zero, "clearance_z_mm": clear, "lowest_tip_z_mm": lowest, "at": now,
    }))
}

/// Takes `{machine: ..}` or `{program: ..}`, or both. The part that is not named is kept as it was.
pub fn changed(root: &Path, data: &Value, travel: &Value, now: f64) -> Res<Value> {
    let mut out = read(root);
    let Some(d) = data.as_object().filter(|d| d.keys().all(|k| k == "machine" || k == "program") && !d.is_empty()) else {
        return value("Give the measures as machine or program");
    };
    if d.values().any(|v| !v.is_null() && !v.is_object()) {
        return value("The measures must be an object");
    }
    if let Some(m) = d.get("machine") {
        out["machine"] = machine(m, now)?;
    }
    if let Some(p) = d.get("program") {
        let new = program(p, travel, now)?;
        // More answers for the same program do not make the first ones younger.
        let since = new["sha256"].as_str().and_then(|sha| for_program(root, sha, now)).map(|old| old["at"].clone());
        out["program"] = new;
        if let Some(at) = since {
            out["program"]["at"] = at;
        }
    }
    Ok(out)
}

fn fill(cfg: &mut Value, key: &str, v: Value) -> bool {
    let empty = cfg.get(key).is_none_or(Value::is_null);
    if empty && !v.is_null() {
        cfg[key] = v;
        return true;
    }
    false
}

fn source(cfg: &mut Value) {
    fill(cfg, "setup_source", "read or measured by the user with the steps of the app".into());
}

/// What is known of the machine, in the places of the profile that are empty.
pub fn fill_machine(cfg: &mut Value, root: &Path) {
    let mut m = read(root)["machine"].take();
    let mut any = false;
    for key in ["max_feed_mm_min", "max_plunge_mm_min", "max_a_feed_deg_min", "rpm_range"] {
        any |= fill(cfg, key, m[key].take());
    }
    if any {
        source(cfg);
    }
}

/// What holds for one program (see `for_program`). `place` is {travel, g54} in the frame the program is judged in.
pub fn fill_program(cfg: &mut Value, p: &Value, place: &Value) {
    for key in ["installed_tool", "clearance_z_mm", "lowest_tip_z_mm"] {
        fill(cfg, key, p[key].clone());
    }
    let mut bounds = Map::new();
    for a in AXES {
        if let (Some(lo), Some(hi), Some(zero)) = (place["travel"][a][0].as_f64(), place["travel"][a][1].as_f64(), place["g54"][a].as_f64()) {
            bounds.insert(a.into(), json!([lo - zero, hi - zero]));
        }
    }
    if bounds.len() == 3 {
        fill(cfg, "g54_tool_center_bounds_mm", bounds.into());
    }
    source(cfg);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn answers_may_be_left_out_but_not_be_wrong() {
        assert!(machine(&json!({}), 1.0).unwrap().is_null());
        let m = machine(&json!({"rpm_range": [10000, 30000]}), 1.0).unwrap();
        assert!(m["max_feed_mm_min"].is_null() && ends_empty(&m));
        for bad in [
            json!({"rpm_range": [30000, 10000]}), json!({"rpm_range": [1]}), json!({"max_feed_mm_min": 0}),
            json!({"max_plunge_mm_min": "900"}), json!({"ends_mm": {"X": [5, 5]}}), json!({"nut_height_mm": -1}),
        ] {
            assert!(machine(&bad, 1.0).is_err(), "{bad}");
        }
        let travel = json!({"X": [0, 800]});
        for bad in [
            json!({}), json!({"sha256": "x"}), json!({"sha256": SHA, "zero_mm": {"X": 801}}), json!({"sha256": SHA, "zero_mm": {"X": -1}}),
            json!({"sha256": SHA, "clearance_z_mm": 3, "lowest_tip_z_mm": 3}), json!({"sha256": SHA, "clearance_z_mm": 0}),
        ] {
            assert!(program(&bad, &travel, 1.0).is_err(), "{bad}");
        }
    }

    #[test]
    fn bounds_need_all_three_axes_and_nothing_measured_is_written_over() {
        let p = program(&json!({"sha256": SHA, "zero_mm": {"X": 100, "Y": 50, "Z": -90}, "clearance_z_mm": 15}), &json!({}), 1.0).unwrap();
        let mut place = json!({"travel": {"X": [0, 800], "Y": [0, 600]}, "g54": p["zero_mm"]});
        let mut cfg = json!({"g54_tool_center_bounds_mm": null, "clearance_z_mm": 7});
        fill_program(&mut cfg, &p, &place);
        assert!(cfg["g54_tool_center_bounds_mm"].is_null() && cfg["clearance_z_mm"] == 7);
        assert!(cfg.get("lowest_tip_z_mm").is_none() && cfg.get("installed_tool").is_none());
        place["travel"]["Z"] = json!([-133, 0]);
        fill_program(&mut cfg, &p, &place);
        assert_eq!(cfg["g54_tool_center_bounds_mm"], json!({"X": [-100.0, 700.0], "Y": [-50.0, 550.0], "Z": [-43.0, 90.0]}));
    }
}
