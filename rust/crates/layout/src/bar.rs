//! Work on the rotary axis that is drawn flat: a pattern wound around a bar, and the sides of a bar one by one.
use crate::moves::{read, Item, Writer};
use crate::place::{expand, n};
use crate::{Cutters, Step};
use millroom_cam::flat::{bounds, opt};
use millroom_geom::Section;
use serde_json::{json, Value};
use std::f64::consts::PI;

/// The controller turns the A axis at most this fast, degrees a minute.
const TURN: f64 = 6000.0; // docs/axis-limits.json

/// `plan.bar`: `diameter`, or `width` and `height`, from `from` (0, at the chuck) to `to`, and `wall` of a pipe.
/// Gives the stock box around it and its section.
pub fn bar(plan: &Value) -> Result<([f64; 6], Value), String> {
    let at = "plan.bar";
    let b = plan.get("bar").filter(|b| b.is_object()).ok_or("plan.bar required: diameter, or width and height, and to (its length from the chuck end)")?;
    let need = |k: &str| opt(b, k, at)?.filter(|v| *v > 0.0).ok_or(format!("{at}.{k} required"));
    let (from, to) = (opt(b, "from", at)?.unwrap_or(0.0), need("to")?);
    let round = b.get("diameter").is_some_and(|d| !d.is_null());
    let r = if round { need("diameter")? / 2.0 } else { need("width")?.hypot(need("height")?) / 2.0 };
    let r = (r * 1000.0).ceil() / 1000.0;
    if to <= from {
        return Err(format!("{at}.to must be past from"));
    }
    let mut section = json!({});
    if !round {
        (section["width"], section["height"]) = (n(need("width")?), n(need("height")?));
    }
    if b.get("wall").is_some_and(|w| !w.is_null()) {
        section["wall"] = n(need("wall")?);
    }
    Section::read(Some(&section), r)?;
    Ok(([from, -r, -r, to, r, r], section))
}

fn finish(cutters: &Cutters, job: &Value, tool: &Value, stock: [f64; 6], section: &Value, source: String) -> Value {
    let mut j = cutters.job(job, tool, stock);
    j["source"] = source.into();
    if section.as_object().is_some_and(|s| !s.is_empty()) {
        j["section"] = section.clone();
    }
    j
}

/// F counts a degree as a millimetre beside X and Z, so it is set anew for every move that turns the bar.
fn feed(d: [f64; 4], real: f64, f: f64) -> f64 {
    let turn = d[3].abs();
    let time = (real / f).max(turn / (0.999 * TURN));
    if time <= 0.0 { f } else { (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + d[3] * d[3]).sqrt() / time }
}

/// Y of the drawing becomes the way around the bar. The middle of the drawing, Y 0, lies on top at A 0.
pub fn wrap(job: &Value, plan: &Value, cutters: &Cutters, ops: &[Value]) -> Result<(Vec<Step>, Value), String> {
    let (stock, section) = bar(plan)?;
    if section.get("width").is_some() {
        return Err("a pattern is wound around a round bar. Use kind sides for a square one".into());
    }
    let r = stock[4];
    let wide = PI * r;
    let flat = [stock[0], -wide, -r, stock[3], wide, 0.0];
    let taken = cutters.taken(ops, None)?;
    let mut span = bounds(&taken.area);
    for d in &taken.dots {
        span = [span[0].min(d[0] - taken.r), span[1].min(d[1] - taken.r), span[2].max(d[0] + taken.r), span[3].max(d[1] + taken.r)];
    }
    if span[1] < -wide - 0.01 || span[3] > wide + 0.01 {
        return Err(format!("the drawing goes from Y {} to Y {}, and once around the bar is from {} to {}", n(span[1]), n(span[3]), n(-wide), n(wide)));
    }
    let deg = |y: f64| y / r * 180.0 / PI;
    let mut out = vec![];
    let mut notes = vec![];
    for (tool, own) in cutters.groups(ops)? {
        let deepest = own.iter().filter_map(|o| o["depth"].as_f64()).fold(0.0, f64::max);
        let most = section["wall"].as_f64().unwrap_or(r);
        if deepest >= most {
            return Err(format!("depth must be less than {} mm on this bar", n(most)));
        }
        // the bottom of a flat cutter is straight across, the bar is round
        let half = tool["diameter"].as_f64().unwrap_or(0.0) / 2.0;
        let sag = r - (r * r - half.min(r).powi(2)).sqrt();
        if tool.get("included_angle_deg").is_none() && sag > 0.2 {
            notes.push(format!("A {} mm cutter on this bar cuts {} mm less deep at its sides than in the middle.", n(2.0 * half), n((sag * 100.0).round() / 100.0)));
        }
        let mut w = Writer::new(&[format!("AROUND A BAR OF {} MM - Y0 AND Z0 AT ITS MIDDLE", n(2.0 * r))]);
        let mut landed = false;
        for item in read(&cutters.program(&own, &tool, &flat)?)? {
            match item {
                Item::Note(t) => w.note(&t),
                Item::Spindle(s) => w.spindle(s, cutters.vacuum(job)),
                Item::Move(a, b, f) => {
                    let over = |p: [f64; 3]| [Some(p[0]), Some(0.0), None, Some(deg(p[1]))];
                    let high = |p: [f64; 3]| [None, None, Some(p[2] + r), None];
                    // straight up before anything is known about X and A
                    if !landed && f.is_none() && a[0] == b[0] && a[1] == b[1] {
                        w.go(high(b), None);
                        continue;
                    }
                    if !landed {
                        w.go(over(if f.is_some() { a } else { b }), None);
                        landed = true;
                    }
                    let to = [Some(b[0]), None, Some(b[2] + r), Some(deg(b[1]))];
                    // as it is written: short moves are changed a good deal by the three decimals
                    let w3 = |v: f64| (v * 1000.0).round() / 1000.0;
                    let d = [w3(b[0]) - w3(a[0]), 0.0, w3(b[2] + r) - w3(a[2] + r), w3(deg(b[1])) - w3(deg(a[1]))];
                    let real = (0..3).map(|k| (b[k] - a[k]).powi(2)).sum::<f64>().sqrt();
                    w.go(to, f.map(|f| if d[3].abs() < 1e-9 { f } else { feed(d, real, f) }));
                }
            }
        }
        out.push(Step { job: finish(cutters, job, &tool, stock, &section, w.end(cutters.vacuum(job))), name: "around the bar".into(), doing: "Put the bar in the chuck, zero Y and Z at its middle and A where the middle of the pattern shall be.".into(), turned: None, board: 0 });
    }
    let facts = json!({"around_mm": n((2.0 * wide * 100.0).round() / 100.0), "pattern": span.map(|v| n((v * 100.0).round() / 100.0)), "degrees": [n(deg(span[1]).round()), n(deg(span[3]).round())], "notes": notes});
    Ok((out, facts))
}

/// Every side is drawn flat, with Y 0 along its middle and Z 0 on its surface.
pub fn sides(job: &Value, plan: &Value, cutters: &Cutters) -> Result<(Vec<Step>, Value), String> {
    let (stock, section) = bar(plan)?;
    let r = stock[4];
    let shape = Section::read(Some(&section), r)?;
    let given = plan["sides"].as_array().filter(|s| !s.is_empty() && s.len() <= 72).ok_or("plan.sides must be a list of sides, each with angle and operations")?;
    let mut all = vec![];
    for (i, s) in given.iter().enumerate() {
        let at = format!("plan.sides[{i}]");
        let a = opt(s, "angle", &at)?.ok_or(format!("{at}.angle required: 0 is the side that is up at A 0"))?;
        let ops = expand(s["operations"].as_array().filter(|o| !o.is_empty()).ok_or(format!("{at}.operations required"))?, &format!("{at}.operations"))?;
        let (half, wide) = match shape.flat {
            Some([w, h]) => match a.rem_euclid(180.0) {
                0.0 => (h, w),
                90.0 => (w, h),
                _ => return Err(format!("{at}.angle must be 0, 90, 180 or 270 on a square bar")),
            },
            None => (r, r),
        };
        all.push((a, half, wide, ops));
    }
    let every: Vec<Value> = all.iter().flat_map(|s| s.3.clone()).collect();
    let mut out = vec![];
    for (tool, _) in cutters.groups(&every)? {
        let mut w = Writer::new(&[format!("SIDE BY SIDE ON A BAR - Y0 AND Z0 AT ITS MIDDLE - CORNERS AT {} MM", n(r))]);
        // over the corners when the bar turns, whatever the operations say
        let clear = every.iter().filter_map(|o| o["clearance"].as_f64()).fold(5.0, f64::max);
        let top = r + clear;
        for (a, half, wide, ops) in &all {
            let own: Vec<Value> = cutters.groups(ops)?.into_iter().filter(|g| g.0 == tool).flat_map(|g| g.1).collect();
            if own.is_empty() {
                continue;
            }
            let flat = [stock[0], -wide, -2.0 * half, stock[3], *wide, 0.0];
            w.go([None, None, Some(top), None], None);
            w.note(&format!("SIDE AT A{}", n(*a)));
            w.go([None, None, None, Some(*a)], None);
            let mut landed = false;
            for item in read(&cutters.program(&own, &tool, &flat)?)? {
                match item {
                    Item::Note(t) => w.note(&t),
                    Item::Spindle(s) => w.spindle(s, cutters.vacuum(job)),
                    Item::Move(a, b, f) => {
                        if !landed && f.is_none() && a[0] == b[0] && a[1] == b[1] {
                            continue; // the cutter is still above the corners
                        }
                        if !landed {
                            let p = if f.is_some() { a } else { b };
                            w.go([Some(p[0]), Some(p[1]), None, None], None);
                            w.go([None, None, Some(half + clear), None], None);
                            landed = true;
                        }
                        w.go([Some(b[0]), Some(b[1]), Some(b[2] + half), None], f);
                    }
                }
            }
        }
        w.go([None, None, Some(top), None], None);
        out.push(Step { job: finish(cutters, job, &tool, stock, &section, w.end(cutters.vacuum(job))), name: "the sides".into(), doing: "Put the bar in the chuck with the side for A 0 up and level, and zero Y and Z at its middle.".into(), turned: None, board: 0 });
    }
    Ok((out, json!({"sides": all.len(), "corner_radius_mm": n(r), "turns_at_z": n(r)})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(kind: &str) -> Value {
        json!({"kind": kind, "depth": 2, "stepdown": 2, "clearance": 5, "rpm": 18000, "feed": 600, "plunge": 200})
    }
    fn with(mut v: Value, more: Value) -> Value {
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    }
    fn job(plan: Value) -> Value {
        json!({"brief": "x", "material": "pine", "fixtures": [], "plan": plan, "tool": {"name": "3 mm", "shape": "upcut", "diameter": 3, "flute": 20, "stickout": 30, "shank": 6, "center_cut": true}})
    }

    #[test]
    fn a_square_around_a_bar_keeps_its_size_and_its_speed() {
        let mut j = job(json!({"kind": "around", "bar": {"diameter": 50, "to": 200}}));
        // the controller does not turn faster than 6000 degrees a minute, far above what this needs
        j["operations"] = json!([with(cut("contour"), json!({"feed": 400, "x": 80, "y": -20, "width": 40, "height": 40, "side": "on"}))]);
        let p = crate::plan(&j).unwrap();
        assert_eq!(p.steps[0].job["stock"], json!([0, -25, -25, 200, 25, 25]));
        let nc = p.steps[0].job["source"].as_str().unwrap();
        let word = |l: &str, w: char| l.split(' ').find(|t| t.starts_with(w)).and_then(|t| t[1..].parse::<f64>().ok());
        let (mut a, mut x, mut f) = (0.0, 0.0, 0.0);
        let (mut low, mut high) = (f64::MAX, f64::MIN);
        for l in nc.lines().filter(|l| l.starts_with('G')) {
            let (na, nx) = (word(l, 'A').unwrap_or(a), word(l, 'X').unwrap_or(x));
            f = word(l, 'F').unwrap_or(f);
            (low, high) = (low.min(na), high.max(na));
            if l.starts_with("G1") && na != a && nx == x && word(l, 'Z').is_none() {
                // 400 mm a minute at the surface, as the controller counts degrees
                assert!((f / 360.0 * PI * 50.0 - 400.0).abs() < 2.0, "{l} F{f}");
            }
            (a, x) = (na, nx);
        }
        assert!((high - 20.0 / 25.0 * 180.0 / PI).abs() < 1e-3 && (low + high).abs() < 1e-3);
        assert!(nc.contains("Z23") && nc.contains("Y0") && !nc.contains("G2 ") && !nc.contains("G3 "));
        j["operations"][0]["height"] = json!(160);
        j["operations"][0]["y"] = json!(-80);
        assert!(crate::plan(&j).err().unwrap().contains("once around"));
    }

    #[test]
    fn a_square_pipe_turns_only_above_its_corners() {
        let hole = with(cut("circle"), json!({"x": 60, "y": 0, "diameter": 8, "depth": 5, "stepover": 1}));
        let sides: Vec<Value> = [0, 90, 180, 270].iter().map(|a| json!({"angle": a, "operations": [hole]})).collect();
        let p = crate::plan(&job(json!({"kind": "sides", "bar": {"width": 40, "height": 30, "wall": 3, "to": 200}, "sides": sides}))).unwrap();
        let j = &p.steps[0].job;
        assert_eq!(j["section"], json!({"width": 40, "height": 30, "wall": 3}));
        let (mut z, mut deep) = (0.0, vec![]);
        for l in j["source"].as_str().unwrap().lines().filter(|l| l.starts_with('G')) {
            for t in l.split(' ').skip(1) {
                if let Some(v) = t.strip_prefix('Z') {
                    z = v.parse().unwrap();
                }
                if t.starts_with('A') {
                    assert!(z >= 25.0 + 5.0, "{l} at Z{z}");
                    deep.push(f64::MAX);
                }
            }
            if let Some(d) = deep.last_mut() {
                *d = d.min(z);
            }
        }
        assert_eq!(deep, [10.0, 15.0, 10.0, 15.0]);
        assert!(crate::plan(&job(json!({"kind": "sides", "bar": {"width": 40, "height": 30, "to": 200}, "sides": [{"angle": 45, "operations": [hole]}]}))).is_err());
    }
}
