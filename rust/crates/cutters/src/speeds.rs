//! Start values for wood on a hobby router. A general rule, not the maker's data.
use millroom_geom::{Cutter, Tip};
use serde_json::{json, Value};

/// Above this the operator saw clearly worse edges on this machine (test in pine).
pub(crate) const MAX_FEED: f64 = 2500.0;
const MIN_FEED: f64 = 200.0;
/// The router's dial: Makita RT0700 family. It goes higher; the rule stops at 18000.
pub(crate) const RPM: [f64; 2] = [10000.0, 18000.0];
const EDGE_M_S: f64 = 35.0;
/// The chip of one cutting edge as a share of the width that does the work. A rule of thumb.
const CHIP: f64 = 0.025;
/// Below this share of the rule's chip there is a word of warning. A rule of thumb too.
pub(crate) const THIN: f64 = 0.6;
/// Cutting edges of a cutter that does not state them.
pub(crate) const EDGES: f64 = 2.0;

/// Material, share of the chip, share of the depth.
const MATERIALS: [(&str, f64, f64); 6] = [
    ("softwood", 1.0, 1.0),
    ("hardwood", 0.7, 0.6),
    ("plywood", 0.85, 0.8),
    ("mdf", 1.0, 0.8),
    ("hdpe", 1.0, 0.8),
    ("acrylic", 0.7, 0.4),
];

/// What the general rule gives for one cutter in one material.
pub(crate) struct Rule {
    pub teeth: Option<f64>,
    pub rpm: f64,
    /// Within the limits of the feed, and as the rule alone wants it.
    pub feed: f64,
    pub wanted: f64,
    /// Width of the cutter that does the work, and the chip of one edge per mm of it.
    pub work: f64,
    pub per_mm: f64,
    pub stepdown: f64,
    pub stepover: f64,
}

impl Rule {
    /// The chip that one cutting edge takes in one turn, mm, by the rule.
    pub fn chip(&self) -> f64 {
        self.per_mm * self.work
    }
}

pub(crate) fn rule(tool: &Value, c: &Cutter, material: &str) -> Result<Rule, String> {
    let Some((_, chip, deep)) = MATERIALS.iter().find(|m| m.0 == material) else {
        return Err(format!("material must be one of {}", MATERIALS.map(|m| m.0).join(", ")));
    };
    let d = c.diameter;
    let teeth = teeth(tool);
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
    let feed = CHIP * work * chip * teeth.unwrap_or(EDGES) * rpm;
    let wanted = (feed / 50.0).floor() * 50.0;
    let whole = matches!(c.tip, Tip::Profile(_));
    Ok(Rule {
        teeth,
        rpm,
        feed: wanted.clamp(MIN_FEED, MAX_FEED),
        wanted: feed,
        work,
        per_mm: CHIP * chip,
        // the outline of a profile cutter is cut at its full depth, in steps from the side
        stepdown: if whole { down } else { (down * deep).min(c.flute) },
        stepover: over * if whole { *deep } else { 1.0 },
    })
}

pub(crate) fn teeth(tool: &Value) -> Option<f64> {
    tool.get("teeth").and_then(Value::as_f64).filter(|t| *t >= 1.0)
}

/// A drill only goes down: what one edge takes on the way sideways says nothing about it.
pub(crate) fn drills(tool: &Value) -> bool {
    tool["shape"] == "drill"
}

/// The router speed below `rpm`, on its dial, that brings the chip closest to `chip` at this feed without making it thicker.
pub(crate) fn slower(feed: f64, chip: f64, teeth: f64, rpm: f64) -> Option<f64> {
    let to = ((feed / (chip * teeth) / 500.0 - 1e-9).ceil() * 500.0).max(RPM[0]);
    (to < rpm).then_some(to)
}

/// Thousandths of a mm are what a chip is told in.
pub(crate) fn show(v: f64) -> String {
    let t = format!("{v:.3}");
    t.trim_end_matches('0').trim_end_matches('.').into()
}

pub fn speeds(tool: &Value, c: &Cutter, material: &str) -> Result<Value, String> {
    let r = rule(tool, c, material)?;
    let (rpm, feed, teeth) = (r.rpm, r.feed, r.teeth.unwrap_or(EDGES));
    let r2 = |v: f64| (v * 100.0).round() / 100.0;
    let mut note = String::from("Start values from a general rule for a hobby router, not from the maker of the cutter");
    if r.teeth.is_none() {
        note.push_str(". The number of cutting edges is not known, two are assumed");
    }
    if rpm < RPM[0] {
        let limited = tool.get("rpm_limit").and_then(Value::as_f64).is_some_and(|l| l < RPM[0]);
        note.push_str(if limited {
            ". The speed limit of this cutter is below the lowest speed of the router's dial"
        } else {
            ". This cutter is too wide for the lowest speed of the router's dial"
        });
    }
    // a speed limit below 500 leaves no speed at all
    let chip = (rpm > 0.0 && !drills(tool)).then(|| feed / (teeth * rpm));
    if let Some(chip) = chip {
        let (gives, wants) = (show(chip), show(r.chip()));
        // a tenth more or less is within what a rule of thumb can say
        if feed == MAX_FEED && chip < 0.9 * r.chip() {
            note.push_str(&format!(
                ". The feed stops at {MAX_FEED} mm/min, because faster gave worse edges in a test in pine. So each cutting edge \
                 takes only {gives} mm of wood, where the rule wants {wants} mm"
            ));
            if chip < THIN * r.chip() {
                note.push_str(". Chips that thin can rub, and heat the cutter and the wood");
            }
            if let Some(n) = slower(feed, r.chip(), teeth, rpm) {
                note.push_str(&format!(
                    ". {n} rpm would come closer, with {} mm. The router speed of that test was not noted, \
                     so a lower speed is something to try in scrap wood first",
                    show(feed / (teeth * n))
                ));
            }
        } else if feed == MIN_FEED && chip > 1.1 * r.chip() {
            note.push_str(&format!(
                ". {MIN_FEED} mm/min is the lowest feed given here. So each cutting edge takes {gives} mm of wood, where the rule \
                 wants only {wants} mm, and a thin cutter breaks more easily. About {} mm/min would follow the rule",
                (r.wanted / 10.0).floor().max(1.0) * 10.0
            ));
        }
    }
    let r4 = |v: f64| (v * 1e4).round() / 1e4;
    Ok(json!({
        "material": material, "rpm": rpm, "feed": feed,
        "plunge": ((feed * 0.3 / 10.0).floor() * 10.0).min(800.0),
        "stepdown": r2(r.stepdown), "stepover": r2(r.stepover),
        // of one cutting edge in one turn: what these values give, and what the rule wants
        "chip_mm": chip.map(r4), "chip_rule_mm": chip.map(|_| r4(r.chip())), "note": note,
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

    fn flat(d: f64) -> Cutter {
        Cutter { tip: Tip::Flat, diameter: d, flute: 20.0 }
    }

    #[test]
    fn a_chip_that_the_cap_makes_thin_is_said() {
        // 2500 / (2 x 18000) = 0.0694, wanted 0.025 x 6 = 0.15; 2500 / (2 x 10000) = 0.125
        let s = speeds(&json!({"teeth": 2}), &flat(6.0), "softwood").unwrap();
        assert_eq!((&s["rpm"], &s["feed"], &s["chip_mm"], &s["chip_rule_mm"]), (&json!(18000.0), &json!(2500.0), &json!(0.0694), &json!(0.15)));
        let note = s["note"].as_str().unwrap();
        assert!(["0.069 mm", "0.15 mm", "10000 rpm", "0.125 mm", "scrap"].iter().all(|w| note.contains(w)), "{note}");
        // hardwood wants 0.7 x 0.025 x 6 = 0.105: 2500 / (2 x 0.105) = 11905, so 12000
        let note = speeds(&json!({"teeth": 2}), &flat(6.0), "hardwood").unwrap()["note"].to_string();
        assert!(note.contains("12000 rpm") && note.contains("0.104 mm"), "{note}");
        // one edge: 0.025 x 6 x 18000 = 2700, a cap that hardly matters
        for (tool, d) in [(json!({"teeth": 1}), 6.0), (json!({"teeth": 2}), 3.0)] {
            let s = speeds(&tool, &flat(d), "softwood").unwrap();
            assert!(!s["note"].as_str().unwrap().contains("cutting edge takes"), "{s}");
        }
        // 0.0694 of 0.0794: said, but no warning
        let note = speeds(&json!({"teeth": 2}), &flat(3.175), "softwood").unwrap()["note"].to_string();
        assert!(note.contains("16000 rpm") && !note.contains("rub"), "{note}");
    }

    #[test]
    fn a_chip_that_the_lowest_feed_makes_thick_is_said() {
        // 0.025 x 0.4 x 0.7 x 1 x 18000 = 126 mm/min wanted
        let s = speeds(&json!({"teeth": 1}), &flat(0.4), "hardwood").unwrap();
        assert_eq!((&s["feed"], &s["chip_mm"], &s["chip_rule_mm"]), (&json!(200.0), &json!(0.0111), &json!(0.007)));
        assert!(s["note"].as_str().unwrap().contains("About 120 mm/min"), "{s}");
        // no speed left, and a drill
        assert_eq!(speeds(&json!({"rpm_limit": 400}), &flat(6.0), "mdf").unwrap()["chip_mm"], Value::Null);
        let drill = Cutter { tip: Tip::Vee { tip_radius: 0.0, angle: 59.0 }, diameter: 8.0, flute: 40.0 };
        assert_eq!(speeds(&json!({"shape": "drill", "teeth": 2}), &drill, "mdf").unwrap()["chip_mm"], Value::Null);
    }
}
