//! Outlines that are worked out from a few numbers, and room in inside corners for a part that has square ones.
use crate::flat::*;
use serde_json::Value;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The room in a corner is cut this much larger than the cutter, so that a path into the corner is left.
const ROOM: f64 = 0.05;

fn whole(v: &Value, k: &str, at: &str, least: u64, most: u64) -> Result<usize, String> {
    v.get(k).and_then(Value::as_u64).filter(|n| (least..=most).contains(n)).map(|n| n as usize).ok_or(format!("{at}.{k} must be a whole number from {least} to {most}"))
}

/// A spur gear with involute teeth, around 0, 0. The first tooth points along X.
///
/// `teeth`, `module` (pitch diameter = teeth x module), optional `bore`, `pressure_angle` (20) and `backlash`
/// (0.1, the play between two such gears, half of it taken from each).
pub fn gear(v: &Value, at: &str) -> Result<Vec<Ring>, String> {
    let at = &format!("{at}.gear");
    let (z, m) = (whole(v, "teeth", at, 8, 400)?, above(v, "module", at)?);
    let angle = opt(v, "pressure_angle", at)?.unwrap_or(20.0);
    if !(14.0..=30.0).contains(&angle) {
        return Err(format!("{at}.pressure_angle must be between 14 and 30 degrees"));
    }
    let play = opt(v, "backlash", at)?.unwrap_or(0.1);
    if !(0.0..=0.5 * m).contains(&play) {
        return Err(format!("{at}.backlash must be between 0 and half the module"));
    }
    let n = z as f64;
    let (pitch, base) = (n * m / 2.0, n * m / 2.0 * angle.to_radians().cos());
    let (tip, root) = (pitch + m, pitch - 1.25 * m);
    let inv = |a: f64| a.tan() - a;
    let half = PI / (2.0 * n) - play / (4.0 * pitch);
    let at_radius = |r: f64| half + inv(angle.to_radians()) - inv((base / r).min(1.0).acos());
    if at_radius(tip) * tip < 0.02 * m {
        return Err(format!("{at}: the teeth come to a point. Take more teeth or a smaller pressure_angle"));
    }
    let steps = 14;
    // the lowest point that a gear or a rack still touches; below it the tooth goes in under the line of contact
    let touch = (pitch - m).max(base);
    let mut flank: Vec<P2> = (0..=steps).map(|i| touch + (tip - touch) * i as f64 / steps as f64).map(|r| [r, at_radius(r)]).collect();
    if root < touch {
        flank.insert(0, [root, at_radius(touch)]);
    }
    let mut ring = vec![];
    for k in 0..z {
        let mid = TAU * k as f64 / n;
        let on = |p: &P2, side: f64| [p[0] * (mid + side * p[1]).cos(), p[0] * (mid + side * p[1]).sin()];
        ring.extend(flank.iter().map(|p| on(p, -1.0)));
        // the tip is round about the middle of the gear
        ring.push([tip * mid.cos(), tip * mid.sin()]);
        ring.extend(flank.iter().rev().map(|p| on(p, 1.0)));
        let gap = mid + PI / n;
        ring.push([root * gap.cos(), root * gap.sin()]);
    }
    let mut out = vec![ring];
    if let Some(d) = opt(v, "bore", at)? {
        if d <= 0.0 || d / 2.0 > root - m {
            return Err(format!("{at}.bore must be above 0 and leave a ring of at least the module inside the teeth"));
        }
        out.push(hole([0.0, 0.0], d / 2.0));
    }
    Ok(out)
}

fn hole(c: P2, r: f64) -> Ring {
    let mut ring = circle(c, r);
    ring.reverse();
    ring
}

/// A round plate around 0, 0: `diameter`, optional `bore`, and `holes` of `hole_diameter` on `bolt_circle`,
/// the first one along X or at `first` degrees.
pub fn flange(v: &Value, at: &str) -> Result<Vec<Ring>, String> {
    let at = &format!("{at}.flange");
    let r = above(v, "diameter", at)? / 2.0;
    let mut out = vec![circle([0.0, 0.0], r)];
    let bore = opt(v, "bore", at)?.unwrap_or(0.0) / 2.0;
    if bore < 0.0 || bore >= r {
        return Err(format!("{at}.bore must be smaller than the plate"));
    }
    if bore > 0.0 {
        out.push(hole([0.0, 0.0], bore));
    }
    if v.get("holes").is_some_and(|h| !h.is_null()) {
        let n = whole(v, "holes", at, 1, 200)?;
        let (q, ring) = (above(v, "hole_diameter", at)? / 2.0, above(v, "bolt_circle", at)? / 2.0);
        if ring + q >= r || ring - q <= bore {
            return Err(format!("{at}: the holes do not fit between the bore and the edge"));
        }
        if n > 1 && 2.0 * ring * (PI / n as f64).sin() <= 2.0 * q {
            return Err(format!("{at}: the holes run into each other"));
        }
        let first = opt(v, "first", at)?.unwrap_or(0.0).to_radians();
        out.extend((0..n).map(|i| first + TAU * i as f64 / n as f64).map(|a| hole([ring * a.cos(), ring * a.sin()], q)));
    }
    Ok(out)
}

/// `corners`: `dogbone` cuts into both sides of an inside corner, `x` and `y` only in that direction, so that the
/// other side stays whole. `r` is the radius of the cutter, `cavity` that the inside of the outline is cut away.
pub fn corners(v: &Value, at: &str, own: Vec<Shape>, r: f64, cavity: bool) -> Result<Vec<Shape>, String> {
    let way = match v.get("corners") {
        None | Some(Value::Null) => return Ok(own),
        Some(Value::String(w)) if matches!(w.as_str(), "dogbone" | "x" | "y") => w.as_str(),
        _ => return Err(format!("{at}.corners must be dogbone, x or y")),
    };
    let mut room = vec![];
    for ring in own.iter().flatten() {
        for i in 0..ring.len() {
            let (a, b, c) = (ring[(i + ring.len() - 1) % ring.len()], ring[i], ring[(i + 1) % ring.len()]);
            let unit = |p: P2| [(p[0] - b[0]) / dist(p, b).max(1e-9), (p[1] - b[1]) / dist(p, b).max(1e-9)];
            let (u, w) = (unit(a), unit(c));
            // the material of a shape is on the left; the corner is cut from the side where it is narrow
            let left = w[0] * u[1] - w[1] * u[0] > 0.0;
            let open = (u[0] * w[0] + u[1] * w[1]).clamp(-1.0, 1.0).acos();
            // a round cutter reaches well into a wide corner, and no such room helps in a sharp one
            if left != cavity || !(1.05..=2.6).contains(&open) {
                continue;
            }
            let square = (open - FRAC_PI_2).abs() < 0.03 && (u[0] * u[1]).abs() < 0.03;
            let to = match way {
                "x" if square => if u[1].abs() > w[1].abs() { u } else { w },
                "y" if square => if u[0].abs() > w[0].abs() { u } else { w },
                _ => {
                    let d = [u[0] + w[0], u[1] + w[1]];
                    let l = d[0].hypot(d[1]);
                    [d[0] / l, d[1] / l]
                }
            };
            room.push(vec![circle([b[0] + r * to[0], b[1] + r * to[1]], r + ROOM)]);
        }
    }
    if room.is_empty() {
        return Err(format!("{at}.corners: the outline has no inside corner that a round cutter leaves wood in"));
    }
    Ok(if cavity { union(own.into_iter().chain(room).flatten().collect()) } else { without(&own, &room) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn turned(s: &[Shape], a: f64, by: P2) -> Vec<Shape> {
        let (sin, cos) = a.sin_cos();
        s.iter().map(|s| s.iter().map(|r| r.iter().map(|p| [by[0] + p[0] * cos - p[1] * sin, by[1] + p[0] * sin + p[1] * cos]).collect()).collect()).collect()
    }

    #[test]
    fn two_gears_turn_together_without_cutting_into_each_other() {
        for (za, zb, m) in [(24, 24, 3.0), (18, 40, 2.0), (17, 60, 4.0)] {
            let one = |z: u32| union(gear(&json!({"teeth": z, "module": m, "backlash": 0.1}), "op").unwrap());
            let (a, b) = (one(za), one(zb));
            let reach = (za + zb) as f64 * m / 2.0;
            let (mut worst, mut least): (f64, f64) = (0.0, 1e9);
            for k in 0..12 {
                let turn = k as f64 / 12.0 * TAU / za as f64;
                let other = PI + PI / zb as f64 - turn * za as f64 / zb as f64;
                let (p, q) = (turned(&a, turn, [0.0, 0.0]), turned(&b, other, [reach, 0.0]));
                worst = worst.max(size(&common(&p, &q)));
                // and they touch as soon as one is turned by the play
                least = least.min(size(&common(&p, &turned(&b, other + 0.25 / (zb as f64 * m / 2.0), [reach, 0.0]))));
            }
            assert!(worst < 0.02, "{za}/{zb}: {worst} mm2");
            assert!(least > 0.02, "{za}/{zb}: {least} mm2");
        }
        let g = gear(&json!({"teeth": 20, "module": 2, "bore": 8}), "op").unwrap();
        let b = bounds(&[g]);
        assert!((b[2] - 22.0).abs() < 1e-6);
        assert!(gear(&json!({"teeth": 20, "module": 2, "bore": 34}), "op").is_err());
        assert!(gear(&json!({"teeth": 5, "module": 2}), "op").unwrap_err().contains("8 to 400"));
    }

    #[test]
    fn a_flange_and_its_holes() {
        let s = union(flange(&json!({"diameter": 100, "bore": 30, "holes": 6, "hole_diameter": 8, "bolt_circle": 70}), "op").unwrap());
        assert_eq!((s.len(), s[0].len()), (1, 8));
        assert!((size(&s) - PI * (2500.0 - 225.0 - 6.0 * 16.0)).abs() < 2.0);
        for bad in [json!({"diameter": 100, "holes": 6, "hole_diameter": 8, "bolt_circle": 95}), json!({"diameter": 100, "holes": 40, "hole_diameter": 8, "bolt_circle": 70}), json!({"diameter": 20, "bore": 30})] {
            assert!(flange(&bad, "op").is_err(), "{bad}");
        }
    }

    #[test]
    fn a_square_part_goes_into_a_pocket_with_room_in_the_corners() {
        let r = 3.0;
        for way in ["dogbone", "x", "y"] {
            let own = vec![rect([0.0, 0.0, 40.0, 30.0])];
            let s = corners(&json!({"corners": way}), "op", own.clone(), r, true).unwrap();
            // what the cutter can reach has the whole square in it
            let cut = offset(&offset(&s, -r), r);
            assert_eq!(cut.len(), 1);
            assert!(size(&without(&own, &cut)) < 0.05, "{way}: {}", size(&without(&own, &cut)));
            let b = bounds(&cut);
            let wide = [-b[0], -b[1], b[2] - 40.0, b[3] - 30.0];
            let want = |on: bool, v: f64| if on { v > 2.0 } else { v < 0.12 };
            match way {
                "x" => assert!(want(true, wide[0]) && want(true, wide[2]) && want(false, wide[1]) && want(false, wide[3]), "{wide:?}"),
                "y" => assert!(want(false, wide[0]) && want(false, wide[2]) && want(true, wide[1]) && want(true, wide[3]), "{wide:?}"),
                _ => assert!(wide.iter().all(|w| *w > 0.5 && *w < 1.0), "{wide:?}"),
            }
        }
        // a notch in a part, cut from outside
        let notch = vec![vec![vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [40.0, 40.0], [40.0, 20.0], [20.0, 20.0], [20.0, 40.0], [0.0, 40.0]]]];
        let s = corners(&json!({"corners": "dogbone"}), "op", notch, r, false).unwrap();
        let left = offset(&offset(&s, r), -r);
        assert!(size(&common(&left, &[rect([20.0, 20.0, 40.0, 40.0])])) < 0.05);
        assert!(corners(&json!({"corners": "x"}), "op", vec![vec![circle([0.0, 0.0], 20.0)]], r, true).unwrap_err().contains("no inside corner"));
    }
}
