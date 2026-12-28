//! A board that is longer than the machine, cut in stages while it is moved along on pins.
use crate::moves::{read, Item, Writer, P};
use crate::pins::{along, Pin};
use crate::place::n;
use crate::{Cutters, Step};
use millroom_cam::flat::opt;
use serde_json::{json, Value};

/// The part of a straight move between two places along the machine, as shares of it.
fn between(a: f64, b: f64, lo: f64, hi: f64) -> Option<(f64, f64)> {
    if (b - a).abs() < 1e-12 {
        return (a >= lo - 1e-9 && a <= hi + 1e-9).then_some((0.0, 1.0));
    }
    let (s, t) = ((lo - a) / (b - a), (hi - a) / (b - a));
    let (s, t) = (s.min(t).max(0.0), s.max(t).min(1.0));
    (t - s > 1e-9).then_some((s, t))
}

fn mix(a: P, b: P, t: f64) -> P {
    if t <= 0.0 { a } else if t >= 1.0 { b } else { [0, 1, 2].map(|k| a[k] + t * (b[k] - a[k])) }
}

/// One stage of a program: what lies between `lo` and `hi` along axis `k`, moved back by `shift`. Also gives how
/// often the cutter goes straight down into wood that no earlier stage has opened.
pub fn stage(items: &[Item], k: usize, lo: f64, hi: f64, shift: f64, clear: f64, plunge: f64, notes: &[String], vacuum: bool) -> (Option<String>, usize) {
    let mut w = Writer::new(notes);
    let (mut at, mut fresh, mut cut): (Option<P>, usize, bool) = (None, 0, false);
    let mut say = None;
    let mut rpm = 0.0;
    let put = |p: P| {
        let mut q = p;
        q[k] -= shift;
        [Some(q[0]), Some(q[1]), Some(q[2]), None]
    };
    for item in items {
        match item {
            Item::Note(t) => say = Some(t),
            Item::Spindle(s) => rpm = *s,
            Item::Move(_, _, None) => {}
            Item::Move(a, b, Some(f)) => {
                let Some((s, t)) = between(a[k], b[k], lo, hi) else { continue };
                let (p, q) = (mix(*a, *b, s), mix(*a, *b, t));
                if let Some(t) = say.take() {
                    w.note(t);
                }
                if at.is_none_or(|c| (0..3).any(|i| (c[i] - p[i]).abs() > 1e-6)) {
                    let above = at.is_some_and(|c| (0..2).all(|i| (c[i] - p[i]).abs() <= 1e-6) && p[2] > c[2]);
                    if above {
                        w.go([None, None, Some(p[2]), None], None);
                    } else {
                        w.go([None, None, Some(clear.max(p[2])), None], None);
                        let mut over = put(p);
                        over[2] = None;
                        w.go(over, None);
                        w.spindle(rpm, vacuum);
                        if p[2] < clear {
                            // in from the stage before, the cutter comes down where it has been already
                            if p[2] < 0.0 && (p[k] - lo).abs() > 1e-6 && s > 0.0 {
                                fresh += 1;
                            }
                            w.go(put(p), Some(plunge));
                        }
                    }
                }
                w.go(put(q), Some(*f));
                at = Some(q);
                cut = true;
            }
        }
    }
    w.go([None, None, Some(clear), None], None);
    (cut.then(|| w.end(vacuum)), fresh)
}

pub fn tiles(job: &Value, plan: &Value, cutters: &Cutters, ops: &[Value]) -> Result<(Vec<Step>, Value), String> {
    let stock = millroom_cam::box_of(job.get("stock")).ok_or("stock required: the whole board")?;
    let need = |k: &str, why: &str| opt(plan, k, "plan")?.filter(|v| *v > 0.0).ok_or(format!("plan.{k} required: {why}"));
    let axis = match plan["axis"].as_str().unwrap_or("x") {
        "x" => 'x',
        "y" => 'y',
        _ => return Err("plan.axis must be x or y, the way the board is moved".into()),
    };
    let k = if axis == 'x' { 0 } else { 1 };
    let length = need("length", "how far the cutter may go along the machine in one stage. Measure it, it is never taken from a data sheet")?;
    let pin = Pin::read(plan)?;
    let vacuum = job.get("vacuum") != Some(&Value::Bool(false));

    let mut groups = vec![];
    for (tool, own) in cutters.groups(ops)? {
        let program = match job.get("source").and_then(Value::as_str) {
            Some(s) => s.to_string(),
            None => cutters.program(&own, &tool, &stock)?,
        };
        let items = read(&program)?;
        let low = |f: &dyn Fn(f64, f64) -> f64, i: usize, start: f64| {
            items.iter().filter_map(|m| if let Item::Move(a, b, Some(_)) = m { Some(f(a[i], b[i])) } else { None }).fold(start, f)
        };
        let deep = low(&f64::min, 2, 0.0);
        let allowed = opt(job, "breakthrough_allowance_mm", "job")?.unwrap_or(0.0);
        if deep < stock[2] - allowed - 1e-6 {
            return Err(format!("the program goes {} mm under the board. State breakthrough_allowance_mm if the spoilboard may be cut", n(stock[2] - deep)));
        }
        let clear = items.iter().filter_map(|m| if let Item::Move(_, b, None) = m { Some(b[2]) } else { None }).fold(1.0, f64::max);
        let plunge = own.iter().filter_map(|o| o["plunge"].as_f64()).fold(f64::INFINITY, f64::min);
        let plunge = if plunge.is_finite() { plunge } else { need("plunge", "the feed down into wood, for a posted program")? };
        let ends = [low(&f64::min, k, f64::INFINITY), low(&f64::max, k, f64::NEG_INFINITY)];
        groups.push((tool, items, ends, clear, plunge));
    }
    let lo = groups.iter().map(|g| g.2[0]).fold(f64::INFINITY, f64::min);
    let hi = groups.iter().map(|g| g.2[1]).fold(f64::NEG_INFINITY, f64::max);
    if hi - lo <= length + 1e-9 {
        return Err(format!("the program is {} mm along {axis} and fits in one go of {} mm. No stages are needed", n(hi - lo), n(length)));
    }
    let overlap = opt(plan, "overlap", "plan")?.unwrap_or(2.0).max(0.1);
    // room for a row of pins at both ends of a stage
    let row = 2.0 * (pin.diameter / 2.0 + pin.room);
    let step = opt(plan, "step", "plan")?.unwrap_or(((length - overlap - 2.0 * row) / 5.0).floor() * 5.0);
    if step < row || step + overlap > length {
        return Err(format!("plan.step must be between {} and {} mm", n(row), n(length - overlap)));
    }
    // the last stage takes everything that its length reaches
    let count = ((hi - lo - length) / step - 1e-9).ceil() as usize + 1;
    if count > 20 {
        return Err("more than 20 stages. Measure plan.length again".into());
    }
    let mut taken = cutters.taken(ops, Some(stock))?;
    if ops.is_empty() {
        let r = groups[0].0["diameter"].as_f64().unwrap_or(0.0) / 2.0;
        taken.r = r;
        for m in &groups[0].1 {
            if let Item::Move(a, b, Some(_)) = m {
                let steps = ((b[0] - a[0]).hypot(b[1] - a[1]).ceil() as usize).max(1);
                taken.dots.extend((0..=steps).map(|i| mix(*a, *b, i as f64 / steps as f64)).map(|p| [p[0], p[1]]));
            }
        }
    }
    let pins = along(&pin, &stock, axis, &taken, step, count, lo + length)?;
    let thick = stock[5] - stock[2];
    let mut out = vec![];
    let mut fresh = 0;
    let way = if axis == 'x' { "to the left" } else { "towards you" };
    for t in 0..count {
        let shift = step * t as f64;
        let mut own = stock;
        own[k] -= shift;
        own[k + 3] -= shift;
        let (from, to) = (if t == 0 { f64::NEG_INFINITY } else { lo + shift - overlap }, if t + 1 == count { f64::INFINITY } else { lo + shift + step });
        // the pins stand in the holes of the first stage all the time
        let mut doing = if t == 0 {
            format!("Put the board with its start in the machine. Hold up the end that hangs out, level with the table. Zero in X and Y stays where it is for all {count} stages.")
        } else {
            format!("Take the holding off, move the board {} mm {way} and put the two pins through the last holes into the table. Do not zero X or Y again.", n(step))
        };
        if t + 1 < count {
            let mut at = vec![];
            for p in pins {
                if t == 0 {
                    at.push(p);
                }
                let mut q = p;
                q[k] += step;
                at.push(q);
            }
            let holes = pin.holes(&at, thick, plan, &cutters.pin(plan))?;
            let mut j = cutters.job(job, &cutters.pin(plan), own);
            j["operations"] = holes.into();
            j["breakthrough_allowance_mm"] = n(pin.table);
            out.push(Step { job: j, name: format!("pins for stage {}", t + 2), doing: std::mem::take(&mut doing) + " This program makes the holes for the pins.", turned: None, board: 0 });
        }
        for (tool, items, _, clear, plunge) in &groups {
            let notes = [format!("STAGE {} OF {count}", t + 1), format!("BOARD MOVED {} MM ALONG {}", n(shift), axis.to_ascii_uppercase())];
            let (program, down) = stage(items, k, from, to, shift, *clear, *plunge, &notes, vacuum);
            fresh += down;
            let Some(program) = program else { continue };
            if down > 0 && tool["center_cut"] != true {
                return Err(format!(
                    "at the seams the cutter has to go straight down {down} times, and {} is not known to cut at its centre. State tool.center_cut true if it does, or choose another plan.step",
                    tool["name"].as_str().unwrap_or("this cutter")
                ));
            }
            let mut j = cutters.job(job, tool, own);
            j["source"] = program.into();
            let doing = if doing.is_empty() { "Leave the board where it is.".into() } else { std::mem::take(&mut doing) };
            out.push(Step { job: j, name: format!("stage {} of {count}", t + 1), doing, turned: None, board: 0 });
        }
    }
    let facts = json!({
        "stages": count, "move_mm": n(step), "overlap_mm": n(overlap), "seams": (1..count).map(|t| n(lo + step * t as f64)).collect::<Vec<_>>(),
        "pins": pins.map(|p| [n(p[0]), n(p[1])]), "straight_down_at_seams": fresh,
    });
    Ok((out, facts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stages_together_cut_every_move_once_and_meet_with_an_overlap() {
        let nc = "G21 G90 G17 G54\nG0 Z5\nG0 X10 Y10\nS18000 M3\nG1 Z-2 F200\nG1 X990 F1500\nG1 Y60\nG1 X10\nG1 Y10\nG0 Z5\nM5\nM30\n";
        let items = read(nc).unwrap();
        let run = |lo: f64, hi: f64, shift: f64| read(&stage(&items, 0, lo, hi, shift, 5.0, 200.0, &[], true).0.unwrap()).unwrap();
        let (a, b) = (run(f64::NEG_INFINITY, 500.0, 0.0), run(498.0, f64::INFINITY, 480.0));
        let cut = |m: &[Item], by: f64| -> Vec<(P, P)> {
            m.iter().filter_map(|m| if let Item::Move(p, q, Some(_)) = m { Some((*p, *q)) } else { None }).filter(|(p, q)| p[2] == -2.0 && q[2] == -2.0).map(|(p, q)| ([p[0] + by, p[1], -2.0], [q[0] + by, q[1], -2.0])).collect()
        };
        let (a, b) = (cut(&a, 0.0), cut(&b, 480.0));
        let long = |m: &[(P, P)]| m.iter().map(|(p, q)| (q[0] - p[0]).hypot(q[1] - p[1])).sum::<f64>();
        assert!((long(&a) + long(&b) - (2.0 * 980.0 + 100.0 + 4.0)).abs() < 1e-6, "{} {}", long(&a), long(&b));
        assert!(a.iter().flat_map(|m| [m.0, m.1]).all(|p| p[0] <= 500.0) && b.iter().flat_map(|m| [m.0, m.1]).all(|p| p[0] >= 498.0));
        // the way back in the first stage starts at the seam, in fresh wood
        assert_eq!(stage(&items, 0, f64::NEG_INFINITY, 500.0, 0.0, 5.0, 200.0, &[], true).1, 1);
        assert_eq!(stage(&items, 0, 498.0, f64::INFINITY, 480.0, 5.0, 200.0, &[], true).1, 0);
    }
}
