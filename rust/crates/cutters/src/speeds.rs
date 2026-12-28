//! Start values for wood on a hobby router. A general rule, not the maker's data.
use millroom_geom::{Cutter, Tip};
use serde_json::{json, Value};

/// Above this the operator saw clearly worse edges on this machine (test in pine).
const MAX_FEED: f64 = 2500.0;
/// The router's dial: Makita RT0700 family.
const RPM: [f64; 2] = [10000.0, 18000.0];
const EDGE_M_S: f64 = 35.0;

/// Material, share of the chip, share of the depth.
const MATERIALS: [(&str, f64, f64); 6] = [
    ("softwood", 1.0, 1.0),
    ("hardwood", 0.7, 0.6),
    ("plywood", 0.85, 0.8),
    ("mdf", 1.0, 0.8),
    ("hdpe", 1.0, 0.8),
    ("acrylic", 0.7, 0.4),
];

pub fn speeds(tool: &Value, c: &Cutter, material: &str) -> Result<Value, String> {
    let Some((_, chip, deep)) = MATERIALS.iter().find(|m| m.0 == material) else {
        return Err(format!("material must be one of {}", MATERIALS.map(|m| m.0).join(", ")));
    };
    let d = c.diameter;
    let teeth = tool.get("teeth").and_then(Value::as_f64).filter(|t| *t >= 1.0);
    let limit = tool.get("rpm_limit").and_then(Value::as_f64).unwrap_or(f64::INFINITY);
    let rpm = (EDGE_M_S * 60000.0 / (std::f64::consts::PI * d)).min(RPM[1]).min(limit);
    let rpm = (rpm / 500.0).floor() * 500.0;
    // the width that does the work: a pointed or tapered cutter is weak at its tip
    let (work, down, over) = match c.tip {
        Tip::Flat if tool["shape"] == "face" => (d.min(12.0), 1.0, 0.7 * d),
        Tip::Flat | Tip::Bull(_) => (d.min(12.0), (0.5 * d).min(5.0), 0.4 * d),
        Tip::Ball => (d.min(12.0), (0.4 * d).min(4.0), 0.1 * d),
        Tip::TaperedBall { tip_radius, .. } => (2.0 * tip_radius, 2.0 * tip_radius, 0.2 * tip_radius),
        Tip::Vee { .. } => ((0.5 * d).clamp(1.0, 6.0), 2.0, 0.3),
        Tip::Profile(_) if c.undercut() => (0.6 * d.min(12.0), c.flute, 0.0),
        Tip::Profile(_) => (6.0, c.flute, 2.0),
    };
    let feed = 0.025 * work * chip * teeth.unwrap_or(2.0) * rpm;
    let feed = ((feed / 50.0).floor() * 50.0).clamp(200.0, MAX_FEED);
    let whole = matches!(c.tip, Tip::Profile(_));
    let r2 = |v: f64| (v * 100.0).round() / 100.0;
    let mut note = String::from("Start values from a general rule for a hobby router, not from the maker of the cutter");
    if teeth.is_none() {
        note.push_str(". The number of cutting edges is not known, two are assumed");
    }
    if rpm < RPM[0] {
        note.push_str(". This cutter is too wide for the lowest speed of the router's dial");
    }
    Ok(json!({
        "material": material, "rpm": rpm, "feed": feed,
        "plunge": ((feed * 0.3 / 10.0).floor() * 10.0).min(800.0),
        // the outline of a profile cutter is cut at its full depth, in steps from the side
        "stepdown": r2(if whole { down } else { (down * deep).min(c.flute) }),
        "stepover": r2(over * if whole { *deep } else { 1.0 }), "note": note,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_above_the_operators_ceiling() {
        for d in [1.0, 3.5, 6.0, 12.7, 35.0] {
            let c = Cutter { tip: Tip::Flat, diameter: d, flute: 20.0 };
            for m in MATERIALS {
                let s = speeds(&json!({"teeth": 2}), &c, m.0).unwrap();
                assert!(s["feed"].as_f64().unwrap() <= MAX_FEED && s["rpm"].as_f64().unwrap() <= RPM[1], "{s}");
                assert!(s["plunge"].as_f64().unwrap() < s["feed"].as_f64().unwrap());
            }
        }
        assert!(speeds(&json!({}), &Cutter { tip: Tip::Flat, diameter: 6.0, flute: 9.0 }, "steel").is_err());
    }
}
