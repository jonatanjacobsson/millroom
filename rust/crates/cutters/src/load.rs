//! How hard each cut of a job works its cutter, beside the start rule of `speeds`. Only what follows from the
//! geometry: no forces, no power, no bending. It is advice: no status, finding or program depends on it.
use crate::speeds::{drills, rule, show, slower, teeth, Rule, EDGES, MAX_FEED, THIN};
use crate::{above, cutter, resolve};
use millroom_geom::{Cutter, Tip};
use serde_json::{json, Value};

// How far from the rule a cut has to be before a word is said. The rule is one of thumb, so these are too:
// they keep the advice quiet for the ordinary choices around it.
const THICK: f64 = 1.5;
const MUCH: f64 = 1.5;
/// A change that brings less than this is not worth trying.
const GAIN: f64 = 1.1;

/// The material of the start rule, from what the user calls the wood. None when it says nothing known, or two things.
pub fn material_of(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| text.contains(w));
    if has(&["alumin", "brass", "steel", "copper", "mässing", "stål", "koppar", "metal"]) {
        return None;
    }
    let boards = [("plywood", has(&["ply", "faner"])), ("mdf", has(&["mdf"])), ("acrylic", has(&["acryl", "akryl", "plexi"])), ("hdpe", has(&["hdpe", "polyeth"]))];
    let mut found = boards.iter().filter(|b| b.1);
    if let Some(b) = found.next() {
        return found.next().is_none().then_some(b.0);
    }
    // whole words, or the start of a longer one: "ek" is oak in Swedish, "week" is not
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).collect();
    let named = |whole: &[&str], start: &[&str]| words.iter().any(|w| whole.contains(w) || start.iter().any(|s| w.starts_with(s)));
    let hard = named(&["hard", "ash", "ek", "ask", "bok"], &["hardwood", "oak", "beech", "birch", "maple", "walnut", "cherry", "björk", "lönn", "valnöt"]);
    let soft = named(&["soft", "fir", "gran", "tall"], &["softwood", "pine", "spruce", "cedar", "furu", "ceder"]);
    match (hard, soft) {
        (true, false) => Some("hardwood"),
        (false, true) => Some("softwood"),
        _ => None,
    }
}

/// How the cutter meets the wood.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// As wide as the cutter all along.
    Slot,
    /// A first lap or row as wide as the cutter, then this much more each time.
    Clear(f64),
    /// Never wider than this, except where the cutter goes down.
    Narrow(f64),
    /// Rows over the whole board. The first one takes what the overlap leaves.
    Rows(f64),
    /// Another width at every place: V-carving, shaped edges, grooves that are wider at the bottom.
    Varies,
    /// Straight down.
    Down,
}

struct Cut {
    way: Way,
    /// Of the whole cut and of one pass, mm.
    depth: f64,
    pass: f64,
    /// A last lap at full depth that takes this much from the walls.
    finish: Option<f64>,
}

/// `finish: true`, mm, as the cam crate cuts it.
const FINISH: f64 = 0.25;

fn cut_of(kind: &str, op: &Value, c: &Cutter, stock: Option<f64>) -> Option<Cut> {
    let vee = matches!(c.tip, Tip::Vee { .. });
    let over = above(op, "stepover");
    let mut depth = above(op, "depth");
    let way = match kind {
        "rectangle" | "profile" | "contour" | "engrave" => Way::Slot,
        "sheet" => {
            depth = Some(above(op, "thickness")? + op.get("breakthrough").and_then(Value::as_f64).unwrap_or(0.4));
            Way::Slot
        }
        "circle" if above(op, "diameter")? <= c.diameter + 1e-9 => Way::Down,
        "pocket" | "circle" => Way::Clear(over?),
        "area" if op["strategy"] == "adaptive" => Way::Narrow(over?),
        "area" => Way::Clear(over?),
        "surface" => Way::Rows(over?),
        "vcarve" | "edge" | "groove" | "keyhole" => Way::Varies,
        "inlay" if vee => Way::Varies,
        "inlay" => {
            let (pocket, gap) = (depth?, op.get("glue_gap").and_then(Value::as_f64).unwrap_or(0.5));
            match (op["part"] == "plug", op.get("vee_angle").is_some_and(|a| !a.is_null())) {
                (false, _) => Way::Clear(over?),
                (true, true) => {
                    depth = Some(pocket - gap + op.get("proud").and_then(Value::as_f64).unwrap_or(1.5));
                    Way::Clear(over?)
                }
                // the plug is cut out through its board
                (true, false) => {
                    depth = Some(stock? + op.get("breakthrough").and_then(Value::as_f64).unwrap_or(0.0));
                    Way::Slot
                }
            }
        }
        "drill" => Way::Down,
        _ => return None,
    };
    // these two may leave the depth to the cutter
    let depth = if matches!(kind, "vcarve" | "edge") { depth.unwrap_or(c.flute) } else { depth.filter(|d| *d > 0.0)? };
    let flat_inlay = kind == "inlay" && !vee && op.get("vee_angle").is_none_or(Value::is_null);
    let finish = if op["finish"] == true { Some(FINISH) } else { above(op, "finish") }.filter(|_| flat_inlay || matches!(kind, "contour" | "area"));
    Some(Cut { way, depth, pass: above(op, "stepdown").unwrap_or(depth).min(depth), finish })
}

/// Largest cross-section of wood, mm2, that one pass of a cut as wide as the cutter takes.
fn slot(c: &Cutter, depth: f64, pass: f64) -> f64 {
    let between = |a: f64, b: f64| {
        const N: usize = 400;
        let h = (b - a) / N as f64;
        (0..N).map(|i| 2.0 * c.reach(a + (i as f64 + 0.5) * h) * h).sum::<f64>()
    };
    // the cutter gets no narrower upwards, so the deepest whole pass takes most, or the rest after it
    let whole = (depth / pass + 1e-9).floor() * pass;
    let last = between((whole - pass).max(0.0), whole);
    if depth - whole > 1e-6 { last.max(between(whole, depth)) } else { last }
}

/// The thickest place of a chip as a share of the feed of one edge: it gets thinner when less than half the cutter
/// is in the wood. Geometry of a circle that moves sideways.
fn thinned(width: f64, diameter: f64) -> f64 {
    let a = (width / diameter).clamp(0.0, 1.0);
    if a < 0.5 { 2.0 * (a - a * a).sqrt() } else { 1.0 }
}

struct Numbers {
    says: Vec<String>,
    load: Value,
}

fn round(v: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (v * k).round() / k
}

fn numbers(kind: &str, op: &Value, tool: &Value, c: &Cutter, stock: Option<f64>, rule: Option<&Rule>) -> Option<Numbers> {
    let cut = cut_of(kind, op, c, stock)?;
    let (rpm, feed) = (above(op, "rpm")?, above(op, "feed")?);
    let known = teeth(tool);
    let edges = known.unwrap_or(EDGES);
    let mut load = json!({});
    if known.is_none() {
        load["assumed_edges"] = edges.into();
    }
    let mut says = vec![];
    if cut.way == Way::Down {
        // straight down is not a cut sideways: the start rule has no chip for it
        load["chip_mm"] = round(above(op, "plunge")? / (rpm * edges), 4).into();
        return Some(Numbers { says, load });
    }
    let chip = feed / (rpm * edges);
    load["chip_mm"] = round(chip, 4).into();
    // a pointed or round cutter is narrower in a shallow cut, and cannot take the chip of a deep one
    let work = |r: &Rule| if matches!(c.tip, Tip::Profile(_)) { r.work } else { r.work.min(2.0 * c.reach(cut.depth)) };
    let wants = rule.map(|r| r.per_mm * work(r));
    if let Some(w) = wants {
        load["chip_rule_mm"] = round(w, 4).into();
    }

    let mut much = false;
    let mut thin = 1.0;
    if cut.way != Way::Varies {
        let d = 2.0 * c.reach(cut.pass);
        let full = slot(c, cut.depth, cut.pass);
        let part = |width: f64, pass: f64| (width.min(d) * pass).min(slot(c, cut.depth, pass));
        // where the cut goes on, and where it takes most
        let (width, area, most) = match cut.way {
            Way::Slot => (d, full, full),
            Way::Clear(o) => (o.min(d), part(o, cut.pass), full),
            Way::Narrow(o) => (o.min(d), part(o, cut.pass), part(o, cut.pass)),
            Way::Rows(o) => (o.min(d), part(o, cut.pass), part(o.max(d - o), cut.pass)),
            _ => unreachable!(),
        };
        let per_minute = |area: f64| round(area * feed / 1000.0, 1);
        load["depth_mm"] = round(cut.pass, 3).into();
        load["depth_in_diameters"] = round(cut.pass / c.diameter, 2).into();
        load["width_mm"] = round(width, 2).into();
        load["removed_cm3_min"] = per_minute(area).into();
        if matches!(cut.way, Way::Clear(_)) && most > area + 1e-6 {
            load["first_pass"] = json!({"width_mm": round(d, 2), "removed_cm3_min": per_minute(most)});
        }
        // for the other tips the side of the cutter is a slope, and the thickness is not this simple
        if matches!(c.tip, Tip::Flat | Tip::Bull(_)) {
            thin = thinned(width, d);
            if thin < 1.0 {
                load["chip_thickest_mm"] = round(chip * thin, 4).into();
            }
        }
        if let Some(r) = rule {
            let own = r.stepdown.min(cut.depth);
            // what the rule lets the same cutter take in a slot of this depth
            let allowed = slot(c, cut.depth, own);
            load["depth_rule_mm"] = round(r.stepdown, 2).into();
            load["removed_rule_cm3_min"] = round(allowed * r.feed / 1000.0, 1).into();
            let times = |t: f64| show(round(t, 1));
            let ratio = if matches!(cut.way, Way::Narrow(_) | Way::Rows(_)) { most / allowed } else { cut.pass / own };
            much = ratio > MUCH;
            if much && matches!(cut.way, Way::Narrow(_) | Way::Rows(_)) {
                says.push(format!(
                    "{} mm deep and {} mm wide is {} times the wood that the start rule takes in one pass of a slot, {} mm deep. Less depth or a smaller stepover loads the cutter less",
                    show(cut.pass), show(width), times(ratio), show(round(own, 2))
                ));
            } else if much {
                says.push(format!(
                    "{} mm in one pass as wide as the cutter is {} times the {} mm of the start rule. A smaller stepdown loads the cutter less",
                    show(cut.pass), times(ratio), show(round(own, 2))
                ));
            }
        }
        if let Some(f) = cut.finish {
            let f = f.min(d);
            let area = part(f, cut.depth);
            load["finish"] = json!({"depth_mm": round(cut.depth, 3), "width_mm": round(f, 3), "removed_cm3_min": per_minute(area)});
            if let Some(allowed) = rule.map(|r| slot(c, cut.depth, r.stepdown.min(cut.depth))).filter(|a| area > MUCH * a) {
                says.push(format!(
                    "The finishing lap takes {} mm at the full depth of {} mm at once, {} times the wood that the start rule takes in one pass of a slot. A smaller finish loads the cutter less",
                    show(f), show(cut.depth), show(round(area / allowed, 1))
                ));
            }
        }
    }

    // a few hundredths thinner is nothing to talk about
    let thin = if thin < 0.9 { thin } else { 1.0 };
    // With an unknown number of edges one thing is assumed. With a width that is not known either, nothing is said.
    let pointed = matches!(c.tip, Tip::Vee { .. });
    if let Some((wants, r)) = wants.zip(rule).filter(|_| known.is_some() || !(pointed || cut.way == Way::Varies)) {
        // even one edge would take too little: then the number does not matter
        let sure = known.is_none() && feed / rpm * thin < THIN * wants;
        let z = if sure { 1.0 } else { edges };
        let takes = feed / (rpm * z) * thin;
        let who = match (known, sure) {
            (Some(1.0), _) => "The cutting edge".to_string(),
            (Some(_), _) => "Each cutting edge".into(),
            (None, true) => "Even a cutter with one cutting edge (tool.teeth is not stated)".into(),
            (None, false) => "If the cutter has two cutting edges (tool.teeth is not stated), each".into(),
        };
        let narrow = if thin < 1.0 { format!(" with only {} mm of the cutter in the wood", show(load["width_mm"].as_f64().unwrap_or(0.0))) } else { String::new() };
        if takes < THIN * wants {
            // more feed only where the depth allows it, and never above the ceiling
            let target = wants / thin;
            let n = slower(feed, target, z, rpm).unwrap_or(rpm);
            let room = if much { feed } else { (target * z * n / 50.0 + 1e-9).floor() * 50.0 };
            let f = room.min(MAX_FEED).max(feed);
            let better = f / (n * z) * thin;
            if better >= GAIN * takes {
                let change = match (n < rpm, f > feed) {
                    (true, true) => format!("{} rpm with {} mm/min", show(n), show(f)),
                    (true, false) => format!("{} rpm at the same feed", show(n)),
                    _ => format!("{} mm/min at the same rpm", show(f)),
                };
                says.push(format!(
                    "{who} takes only {} mm at {} rpm and {} mm/min{narrow}, where the start rule wants {} mm. Chips that thin can rub, and heat the cutter and the wood. {change} would give {}{} mm: try it in scrap wood first",
                    show(takes), show(rpm), show(feed), show(wants), if sure { "one edge " } else { "" }, show(better)
                ));
            }
        } else {
            let takes = if matches!(cut.way, Way::Narrow(_) | Way::Rows(_)) { takes } else { feed / (rpm * z) };
            // compared with the cutter at its full width: near its point the rule knows too little
            if takes > THICK * r.chip() {
                let f = (r.chip() / (takes / feed) / 10.0).floor() * 10.0;
                let faster = if f >= 10.0 { format!(". About {} mm/min at this rpm would follow it", show(f)) } else { String::new() };
                says.push(format!(
                    "{who} takes {} mm at {} rpm and {} mm/min, where the start rule wants {} mm. A thin cutter breaks more easily with chips that thick{faster}",
                    show(takes), show(rpm), show(feed), show(r.chip())
                ));
            }
        }
    }
    Some(Numbers { says, load })
}

/// `{material, start_rule, note, cuts}` for a job that states its cuts. A cut that several operations have in common is
/// listed once, and `says` is there only when something is worth a word. None when there is nothing to compare with:
/// a program without its operations, made-up example values, or neither the material nor the cutting edges known.
pub fn advice(job: &Value) -> Option<Value> {
    let named = job.get("material").and_then(Value::as_str).unwrap_or("");
    if job["synthetic"] == true || named.to_lowercase().contains("synthetic") {
        return None;
    }
    let tool = resolve(job.get("tool")?).ok()?;
    let c = cutter(&tool).ok()?;
    let material = material_of(named);
    if material.is_none() && teeth(&tool).is_none() {
        return None;
    }
    let rule = material.and_then(|m| rule(&tool, &c, m).ok()).filter(|r| r.rpm > 0.0 && !drills(&tool));
    let stock = job["stock"].as_array().filter(|s| s.len() == 6).and_then(|s| Some(s[5].as_f64()? - s[2].as_f64()?));
    let given: Vec<(String, &Value)> = match job.get("operations").and_then(Value::as_array) {
        Some(ops) => ops.iter().enumerate().map(|(i, o)| (format!("operations[{i}]"), o)).collect(),
        None => ["shape", "rectangle"].iter().filter_map(|k| Some((k.to_string(), job.get(*k)?))).collect(),
    };
    let mut cuts: Vec<Value> = vec![];
    for (at, op) in given {
        let kind = op.get("kind").and_then(Value::as_str).filter(|k| !k.is_empty()).unwrap_or("rectangle");
        let Some(n) = numbers(kind, op, &tool, &c, stock, rule.as_ref()) else { continue };
        let name = op.get("name").cloned().unwrap_or_default();
        let same = |x: &&mut Value| x["kind"] == kind && x["load"] == n.load && x.get("says").map_or(n.says.is_empty(), |s| *s == json!(n.says));
        if let Some(row) = cuts.iter_mut().find(same) {
            row["at"].as_array_mut()?.push(at.into());
            continue;
        }
        let mut row = json!({"at": [at], "kind": kind, "load": n.load});
        if !name.is_null() {
            row["name"] = name;
        }
        if !n.says.is_empty() {
            row["says"] = json!(n.says);
        }
        cuts.push(row);
    }
    if cuts.is_empty() {
        return None;
    }
    let mut out = json!({
        "note": "Not a finding: the program is not wrong, and nothing has to be changed or run again for it. The numbers follow from \
                 rpm, feed, stepdown and stepover, and are compared with the start rule of list_cutters, a general rule for a hobby router and \
                 not from the maker of the cutter. Forces and bending are not calculated",
        "material": material,
        "cuts": cuts,
    });
    match &rule {
        Some(r) => out["start_rule"] = json!({"rpm": r.rpm, "feed": r.feed, "stepdown": round(r.stepdown, 2), "stepover": round(r.stepover, 2)}),
        None if material.is_none() => out["not_compared"] = format!("The start rule does not know the material {named}").into(),
        None => out["not_compared"] = "The start rule has no numbers for this cutter".into(),
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library;

    fn job(tool: Value, material: &str, op: Value) -> Value {
        let mut all = json!({"depth": 3, "stepdown": 3, "stepover": 2.4, "clearance": 5, "rpm": 18000, "feed": 2500, "plunge": 400});
        all.as_object_mut().unwrap().extend(op.as_object().unwrap().clone());
        json!({"material": material, "stock": [0, 0, -18, 300, 200, 0], "tool": tool, "operations": [all]})
    }

    fn six(teeth: Value) -> Value {
        json!({"name": "six", "shape": "upcut", "diameter": 6, "flute": 22, "teeth": teeth})
    }

    fn one(job: Value) -> (Value, String) {
        let mut a = advice(&job).unwrap();
        let says = a["cuts"][0].get("says").map_or(String::new(), Value::to_string);
        (a["cuts"][0]["load"].take(), says)
    }

    #[test]
    fn a_slot_by_hand() {
        // 1000 / (2 x 10000) = 0.05 of 0.15; 3 x 6 x 1000 = 18 cm3/min; the rule 3 x 6 x 2500 = 45
        let (l, says) = one(job(six(json!(2)), "Pine", json!({"kind": "contour", "rpm": 10000, "feed": 1000})));
        assert_eq!(l, json!({"chip_mm": 0.05, "chip_rule_mm": 0.15, "depth_mm": 3.0, "depth_in_diameters": 0.5, "width_mm": 6.0,
            "removed_cm3_min": 18.0, "depth_rule_mm": 3.0, "removed_rule_cm3_min": 45.0}));
        assert!(says.contains("0.05 mm") && says.contains("2500 mm/min at the same rpm would give 0.125 mm"), "{says}");
        // 0.0694: a slower router at the same feed
        let (_, says) = one(job(six(json!(2)), "Pine", json!({"kind": "contour"})));
        assert!(says.contains("0.069 mm") && says.contains("10000 rpm at the same feed would give 0.125 mm") && says.contains("scrap"), "{says}");
        // 0.125 of 0.15 is near enough
        assert_eq!(one(job(six(json!(2)), "Pine", json!({"kind": "contour", "rpm": 10000}))).1, "");
    }

    #[test]
    fn the_number_of_edges_is_assumed_aloud_or_does_not_matter() {
        let (l, says) = one(job(six(json!(null)), "Pine", json!({"kind": "contour", "rpm": 16000, "feed": 2000})));
        assert_eq!((&l["assumed_edges"], &l["chip_mm"]), (&json!(2.0), &json!(0.0625)));
        assert!(says.contains("If the cutter has two cutting edges"), "{says}");
        // 300 / 8000 = 0.0375 with one edge is too little as well. 8000 rpm is below the dial and stays
        let (_, says) = one(job(six(json!(null)), "Pine", json!({"kind": "contour", "rpm": 8000, "feed": 300})));
        assert!(says.contains("Even a cutter with one") && says.contains("0.037 mm") && says.contains("1200 mm/min at the same rpm would give one edge 0.15 mm"), "{says}");
        // one edge: 2500 / 18000 = 0.139 is fine
        let (l, says) = one(job(six(json!(1)), "Pine", json!({"kind": "contour"})));
        assert_eq!((&l["chip_mm"], says.as_str()), (&json!(0.1389), ""));
    }

    #[test]
    fn depth_is_compared_with_the_material() {
        // 3 mm is the rule in pine; 0.6 x 3 = 1.8 in oak, 1.7 times
        let own = json!({"kind": "contour", "rpm": 12000, "feed": 2500});
        assert_eq!(one(job(six(json!(2)), "Pine", own.clone())).1, "");
        let (l, says) = one(job(six(json!(2)), "Oak", own));
        assert_eq!(l["depth_rule_mm"], 1.8);
        assert!(says.contains("1.7 times the 1.8 mm") && !says.contains("rub"), "{says}");
        // too deep and too thin at once: never more feed
        let (_, says) = one(job(six(json!(2)), "Pine", json!({"kind": "contour", "depth": 9, "stepdown": 9, "feed": 800})));
        assert!(says.contains("3 times the 3 mm") && says.contains("10000 rpm at the same feed") && !says.contains("with 2500"), "{says}");
        // the whole depth when no stepdown is stated
        let mut whole = job(six(json!(2)), "Pine", json!({"kind": "contour", "depth": 12, "rpm": 10000}));
        whole["operations"][0].as_object_mut().unwrap().shift_remove("stepdown");
        assert!(one(whole).1.contains("12 mm in one pass"));
    }

    #[test]
    fn clearing_and_adaptive_clearing_differ() {
        // rings: the first pass is a slot of 3 x 6, then 3 x 2.4
        let (l, says) = one(job(six(json!(2)), "Pine", json!({"kind": "area", "rpm": 10000})));
        assert_eq!((&l["width_mm"], &l["removed_cm3_min"], &l["first_pass"]), (&json!(2.4), &json!(18.0), &json!({"width_mm": 6.0, "removed_cm3_min": 45.0})));
        assert_eq!(says, "");
        // 0.068 or 0.069 is the same thing: the sentence of a slot
        let fast = |kind: &str| one(job(six(json!(2)), "Pine", json!({"kind": kind}))).1;
        assert_eq!(fast("area"), fast("contour"));
        // rows of 0.6 mm take a chip of 0.6 x 0.0694
        let (_, thin) = one(job(six(json!(2)), "Pine", json!({"kind": "area", "stepover": 0.6})));
        assert!(thin.contains("takes only 0.042 mm") && thin.contains("with only 0.6 mm of the cutter in the wood"), "{thin}");
        // adaptive, 15 mm deep and 0.6 wide: 9 mm2 of the 18 of the slot. 2 x sqrt(0.1 x 0.9) = 0.6 of the feed of one edge
        let deep = json!({"kind": "area", "strategy": "adaptive", "depth": 15, "stepdown": 15, "stepover": 0.6, "rpm": 10000});
        let (l, says) = one(job(six(json!(2)), "Pine", deep.clone()));
        assert_eq!((&l["removed_cm3_min"], &l["chip_mm"], &l["chip_thickest_mm"]), (&json!(22.5), &json!(0.125), &json!(0.075)));
        assert!(l.get("first_pass").is_none() && says.is_empty(), "{l} {says}");
        // the same numbers in rings go down 15 mm as a slot
        let mut rings = deep.clone();
        rings["strategy"] = Value::Null;
        assert!(one(job(six(json!(2)), "Pine", rings)).1.contains("5 times the 3 mm"));
        // 15 x 2.4 = 36 mm2 is twice the 18
        let mut wide = deep;
        wide["stepover"] = json!(2.4);
        assert!(one(job(six(json!(2)), "Pine", wide)).1.contains("15 mm deep and 2.4 mm wide is 2 times the wood"));
    }

    #[test]
    fn a_finishing_lap_is_thin_on_purpose() {
        for kind in ["contour", "area"] {
            let (l, says) = one(job(six(json!(2)), "Pine", json!({"kind": kind, "depth": 18, "rpm": 10000, "finish": 0.3})));
            // 18 x 0.3 x 2500
            assert_eq!(l["finish"], json!({"depth_mm": 18.0, "width_mm": 0.3, "removed_cm3_min": 13.5}));
            assert_eq!(says, "");
            // 18 x 2 = 36 of 18
            assert!(one(job(six(json!(2)), "Pine", json!({"kind": kind, "depth": 18, "rpm": 10000, "finish": 2}))).1.contains("finishing lap takes 2 mm"));
        }
        for none in [json!(null), json!(0), json!(false)] {
            assert!(one(job(six(json!(2)), "Pine", json!({"kind": "contour", "finish": none}))).0.get("finish").is_none());
        }
        assert!(one(job(six(json!(2)), "Pine", json!({"kind": "engrave", "finish": 1}))).0.get("finish").is_none());
        // true is 0.25 mm, and a flat inlay has the lap too
        for op in [json!({"kind": "contour", "finish": true}), json!({"kind": "inlay", "stepover": 2, "finish": true})] {
            assert_eq!(one(job(six(json!(2)), "Pine", op)).0["finish"]["width_mm"], 0.25);
        }
        assert!(one(job(six(json!(2)), "Pine", json!({"kind": "contour", "finish": false}))).0.get("finish").is_none());
    }

    #[test]
    fn straight_down_is_no_slot() {
        for op in [json!({"kind": "drill"}), json!({"kind": "circle", "diameter": 6})] {
            assert_eq!(one(job(six(json!(2)), "Pine", op)), (json!({"chip_mm": 0.0111}), String::new()));
        }
        assert!(one(job(six(json!(2)), "Pine", json!({"kind": "circle", "diameter": 20}))).0["first_pass"].is_object());
    }

    #[test]
    fn a_v_cutter_says_what_it_can() {
        let v = |teeth: Value| json!({"name": "V", "shape": "vee", "diameter": 12.7, "flute": 12, "included_angle_deg": 90, "teeth": teeth});
        let (l, says) = one(job(v(json!(null)), "Pine", json!({"kind": "vcarve"})));
        assert_eq!((l.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>(), says.as_str()), (vec!["assumed_edges", "chip_mm", "chip_rule_mm"], ""));
        // 0.3 mm deep it is 0.6 mm wide: 0.025 x 0.6 = 0.015, so 0.069 is not thin. Its section is 0.3 x 0.3
        let (l, says) = one(job(v(json!(2)), "Pine", json!({"kind": "engrave", "depth": 0.3})));
        assert!((l["chip_rule_mm"].as_f64().unwrap() - 0.015).abs() < 1e-3 && l["removed_cm3_min"] == 0.2, "{l}");
        assert_eq!(says, "");
        assert!(one(job(v(json!(2)), "Pine", json!({"kind": "vcarve", "depth": 5}))).1.contains("where the start rule wants 0.15 mm"));
    }

    #[test]
    fn a_ball_takes_the_section_of_its_shape() {
        let ball = json!({"name": "ball", "shape": "ball", "diameter": 6, "flute": 22, "teeth": 2});
        // one pass of 3 mm is half a circle, the second one of 3 mm is a full rectangle
        let half = std::f64::consts::PI * 9.0 / 2.0 * 2.5;
        let l = one(job(ball.clone(), "Pine", json!({"kind": "engrave"}))).0;
        assert!((l["removed_cm3_min"].as_f64().unwrap() - half).abs() < 0.06, "{l}");
        assert_eq!(one(job(ball, "Pine", json!({"kind": "engrave", "depth": 6}))).0["removed_cm3_min"], 45.0);
    }

    #[test]
    fn thick_chips_are_said() {
        // 2500 / (2 x 10000) = 0.125 where 0.025 x 2 = 0.05 is wanted: 0.05 x 2 x 10000 = 1000
        let two = json!({"name": "two", "shape": "upcut", "diameter": 2, "flute": 8, "teeth": 2});
        let (_, says) = one(job(two, "Pine", json!({"kind": "contour", "depth": 1, "stepdown": 1, "rpm": 10000})));
        assert!(says.contains("0.125 mm") && says.contains("About 1000 mm/min"), "{says}");
    }

    #[test]
    fn silent_without_something_to_compare_with() {
        let op = json!({"kind": "contour"});
        for (teeth, material) in [(json!(2), "Synthetic plywood example"), (json!(null), "aluminium"), (json!(null), "Test stock")] {
            assert!(advice(&job(six(teeth), material, op.clone())).is_none(), "{material}");
        }
        let mut made_up = job(six(json!(2)), "Pine", op.clone());
        made_up["synthetic"] = true.into();
        assert!(advice(&made_up).is_none());
        assert!(advice(&json!({"material": "Pine", "tool": six(json!(2)), "source": "G21"})).is_none());
        // edges known, wood not: numbers without a comparison
        let a = advice(&job(six(json!(2)), "Poplar", op)).unwrap();
        assert!(a["not_compared"].as_str().unwrap().contains("Poplar") && a["cuts"][0]["load"].get("chip_rule_mm").is_none(), "{a}");
    }

    #[test]
    fn the_name_of_the_wood() {
        for (text, m) in [
            ("Pine", "softwood"), ("furuskiva 18 mm", "softwood"), ("Gran", "softwood"), ("Birch plywood", "plywood"), ("björkplywood", "plywood"), ("Björk", "hardwood"),
            ("oak", "hardwood"), ("ek", "hardwood"), ("MDF", "mdf"), ("oak veneered MDF", "mdf"), ("Plexiglas", "acrylic"), ("HDPE", "hdpe"),
        ] {
            assert_eq!(material_of(text), Some(m), "{text}");
        }
        for text in ["", "granite", "metall", "wash basin", "aluminium", "Ash and pine", "poplar", "first week", "plywood on MDF", "stål"] {
            assert_eq!(material_of(text), None, "{text}");
        }
    }

    /// The start values themselves, as a job, for every library cutter in every material: what is said about them is only
    /// what the note of the start values says too.
    #[test]
    fn the_start_values_of_every_library_cutter() {
        let all = library().unwrap();
        for row in all["cutters"].as_array().unwrap() {
            let t = resolve(&row["tool"]).unwrap();
            let c = cutter(&t).unwrap();
            for m in ["softwood", "hardwood", "plywood", "mdf", "hdpe", "acrylic"] {
                let s = crate::speeds(&t, &c, m).unwrap();
                let (rpm, feed) = (s["rpm"].as_f64().unwrap(), s["feed"].as_f64().unwrap());
                let kind = match row["group"].as_str().unwrap() {
                    "face" => "surface",
                    "vee" => "vcarve",
                    "edge" => "edge",
                    "undercut" => "groove",
                    "drill" => "drill",
                    _ => "area",
                };
                let mut j = job(t.clone(), m, json!({"kind": kind, "rpm": rpm, "feed": feed, "depth": s["stepdown"], "stepdown": s["stepdown"], "stepover": s["stepover"]}));
                j["tool"]["teeth"] = json!(2);
                let (l, says) = one(j);
                assert!(!says.contains("times the") && !says.contains("chips that thick"), "{m} {row} {says}");
                if kind != "drill" {
                    assert_eq!(l["chip_mm"].as_f64(), Some(round(feed / 2.0 / rpm, 4)));
                    if t["teeth"] == 2 {
                        assert_eq!(l["chip_mm"], s["chip_mm"]);
                        // both warn at the same place, where a slower router can help
                        let warned = s["note"].as_str().unwrap().contains("thin can rub") && rpm > 11000.0;
                        assert!(!warned || kind == "vcarve" || !says.is_empty(), "{m} {row} {s}");
                    }
                }
            }
        }
    }

    #[test]
    fn odd_numbers_give_no_panic() {
        for op in [json!({"rpm": 0}), json!({"feed": null}), json!({"stepover": "x"}), json!({"depth": -1}), json!({"rpm": 1}), json!({"feed": 1e6}),
            json!({"stepdown": 1e-4}), json!({"stepdown": 500, "depth": 400}), json!({"finish": 1e6}), json!({"strategy": 7}), json!({"finish": "x"})] {
            for kind in ["area", "contour", "surface", "pocket", "circle", "vcarve", "drill", "inlay", "sheet", "edge", "groove", "wobble"] {
                for tool in [six(json!(2)), six(json!(0)), json!({"diameter": 0.1, "flute": 0.2, "teeth": 1}), json!({"diameter": 6, "flute": 9, "rpm_limit": 100}), json!({}), json!(7)] {
                    let mut op = op.clone();
                    op["kind"] = kind.into();
                    let text = advice(&job(tool, "Pine", op)).unwrap_or_default().to_string();
                    assert!(!text.contains("inf") && !text.contains("NaN"), "{text}");
                }
            }
        }
    }
}
