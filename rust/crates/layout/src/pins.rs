//! Pins that hold a board in the same place after it is turned over or moved along the machine.
use crate::place::n;
use millroom_cam::check::Taken;
use millroom_cam::flat::{dist, opt, P2};
use serde_json::{json, Value};

pub struct Pin {
    pub diameter: f64,
    /// How far the hole goes into the table under the board.
    pub table: f64,
    /// Wood that stays between a pin and everything else.
    pub room: f64,
}

impl Pin {
    pub fn read(plan: &Value) -> Result<Pin, String> {
        let need = |k: &str, why: &str| opt(plan, k, "plan")?.filter(|v| *v > 0.0).ok_or(format!("plan.{k} required: {why}"));
        Ok(Pin {
            diameter: need("pin_diameter", "the pins you have")?,
            table: need("table_depth", "how deep the pin holes may go into the spoilboard. It is never assumed")?,
            room: opt(plan, "pin_room", "plan")?.unwrap_or(4.0).max(1.0),
        })
    }

    /// Whole holes, down through the board into the table.
    pub fn holes(&self, at: &[P2], thick: f64, plan: &Value, tool: &Value) -> Result<Vec<Value>, String> {
        let d = opt(tool, "diameter", "tool")?.ok_or("tool.diameter required")?;
        if d > self.diameter + 1e-9 {
            return Err(format!("the {} mm cutter is wider than the {} mm pins. State a narrower cutter in plan.pin_cutter", n(d), n(self.diameter)));
        }
        let cut = plan.get("pin_cut").filter(|c| c.is_object()).ok_or("plan.pin_cut required: stepdown, clearance, rpm, feed and plunge for the pin holes")?;
        at.iter()
            .enumerate()
            .map(|(i, p)| {
                let mut op = json!({"kind": "circle", "name": format!("pin {}", i + 1), "x": n(p[0]), "y": n(p[1]), "diameter": n(self.diameter), "depth": n(thick + self.table)});
                for k in ["stepdown", "clearance", "rpm", "feed", "plunge"] {
                    op[k] = cut.get(k).filter(|v| v.is_number()).cloned().ok_or(format!("plan.pin_cut.{k} required"))?;
                }
                op["stepover"] = cut.get("stepover").cloned().unwrap_or_else(|| n(d * 0.4));
                Ok(op)
            })
            .collect()
    }

    fn reach(&self) -> f64 {
        self.diameter / 2.0 + self.room
    }
}

fn steps(a: f64, b: f64, step: f64) -> Vec<f64> {
    if b < a {
        return vec![];
    }
    let k = ((b - a) / step).ceil().max(1.0) as usize;
    (0..=k).map(|i| a + (b - a) * i as f64 / k as f64).collect()
}

/// Two places that come back on themselves when the board is turned around its middle line along `axis`, and on
/// nothing when it is turned the wrong way.
pub fn turned_over(pin: &Pin, stock: &[f64; 6], axis: char, front: &Taken, back: &Taken) -> Result<[P2; 2], String> {
    let m = pin.reach();
    // along the axis, and across it
    let (a, c) = if axis == 'x' { (0, 1) } else { (1, 0) };
    let (a0, a1, c0, c1) = (stock[a], stock[a + 3], stock[c], stock[c + 3]);
    let flip = |p: P2| if axis == 'x' { [p[0], c0 + c1 - p[1]] } else { [c0 + c1 - p[0], p[1]] };
    let put = |u: f64, v: f64| if axis == 'x' { [u, v] } else { [v, u] };
    let free = |p: P2| front.free(p, m) && back.free(flip(p), m);
    // so far from the mirrored place that the board does not go down on the pins
    let wrong = pin.diameter.max(6.0);
    let along = steps(a0 + m, a1 - m, 2.0);
    let middle = (c0 + c1) / 2.0;
    let line: Vec<f64> = along.iter().copied().filter(|u| free(put(*u, middle))).collect();
    let mut best: Option<(f64, [P2; 2])> = None;
    let mut keep = |p: P2, q: P2| {
        if best.is_none_or(|(d, _)| dist(p, q) > d + 1e-9) {
            best = Some((dist(p, q), [p, q]));
        }
    };
    for (i, u) in line.iter().enumerate() {
        for w in line[..i].iter().filter(|w| (*w + u - a0 - a1).abs() >= wrong) {
            keep(put(*w, middle), put(*u, middle));
        }
    }
    // beside the middle line both holes are at the same place along the axis
    let across = steps(c0 + m, middle - m, 2.0);
    for u in along.iter().filter(|u| (2.0 * *u - a0 - a1).abs() >= wrong) {
        for v in &across {
            let (p, q) = (put(*u, *v), put(*u, c0 + c1 - v));
            if free(p) && free(q) {
                keep(p, q);
                break;
            }
        }
    }
    best.filter(|(d, _)| *d >= 4.0 * pin.diameter).map(|(_, p)| p).ok_or(format!(
        "no room for two {} mm pins: they need {} mm of untouched wood around them on both sides, on the middle line or opposite each other. Take a larger board, thinner pins or a smaller plan.pin_room",
        n(pin.diameter), n(pin.room)
    ))
}

/// One place along the machine and two across it, free at every step of the way.
pub fn along(pin: &Pin, stock: &[f64; 6], axis: char, taken: &Taken, step: f64, count: usize, reach: f64) -> Result<[P2; 2], String> {
    let m = pin.reach();
    let (a, c) = if axis == 'x' { (0, 1) } else { (1, 0) };
    let put = |u: f64, v: f64| if axis == 'x' { [u, v] } else { [v, u] };
    let ok = |u: f64, v: f64| (0..count).all(|k| taken.free(put(u + step * k as f64, v), m));
    let last = (stock[a + 3] - m - step * (count - 1) as f64).min(reach - step);
    let mut best: Option<(f64, [P2; 2])> = None;
    for u in steps(stock[a] + m, last, 2.0) {
        let low = steps(stock[c] + m, stock[c + 3] - m, 2.0).into_iter().find(|v| ok(u, *v));
        let high = steps(stock[c] + m, stock[c + 3] - m, 2.0).into_iter().rev().find(|v| ok(u, *v));
        if let (Some(l), Some(h)) = (low, high) {
            if best.is_none_or(|(d, _)| h - l > d + 1e-9) {
                best = Some((h - l, [put(u, l), put(u, h)]));
            }
        }
    }
    best.filter(|(d, _)| *d >= 4.0 * pin.diameter).map(|(_, p)| p).ok_or(format!(
        "no room for the {} mm pins: two rows of untouched wood are needed, {} mm wide, at the same places on every length of {} mm. Leave more wood beside the part, or change plan.step",
        n(pin.diameter), n(2.0 * m), n(step)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_fit_after_a_turn_and_not_the_wrong_way() {
        let tool = json!({"name": "6 mm", "shape": "upcut", "diameter": 6, "flute": 25, "stickout": 35});
        let stock = [0.0, 0.0, -18.0, 300.0, 200.0, 0.0];
        let of = |w: f64| Taken::of(&[json!({"kind": "contour", "x": (300.0 - w) / 2.0, "y": 30, "width": w, "height": 140, "depth": 9})], &tool, Some(stock)).unwrap();
        let pin = Pin { diameter: 6.0, table: 8.0, room: 4.0 };
        for (w, axis) in [(200.0, 'x'), (200.0, 'y'), (270.0, 'x'), (270.0, 'y')] {
            let [p, q] = turned_over(&pin, &stock, axis, &of(w), &of(w)).unwrap_or_else(|e| panic!("{w} {axis}: {e}"));
            let turn = |p: P2, x: bool| if x { [p[0], 200.0 - p[1]] } else { [300.0 - p[0], p[1]] };
            let hits = |f: &dyn Fn(P2) -> P2| [f(p), f(q)].iter().all(|a| dist(*a, p) < 3.0 || dist(*a, q) < 3.0);
            assert!(hits(&|p| turn(p, axis == 'x')), "{w} {axis} {p:?} {q:?}");
            assert!(!hits(&|p| turn(p, axis != 'x')), "{w} {axis}: goes on the wrong way too {p:?} {q:?}");
            assert!(!hits(&|p| turn(turn(p, true), false)), "{w} {axis}: goes on half a turn around too");
            assert!(of(w).free(p, 7.0) && of(w).free(q, 7.0));
        }
        let full = Taken::of(&[json!({"kind": "contour", "x": 8, "y": 8, "width": 284, "height": 184, "depth": 9})], &tool, Some(stock)).unwrap();
        assert!(turned_over(&pin, &stock, 'x', &full, &of(200.0)).unwrap_err().contains("no room"));
    }
}
