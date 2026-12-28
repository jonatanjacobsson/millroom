//! Holding a part in the rotary unit: the revolved bodies of `web/rotaryunit.mjs`, the room beside them, and the
//! check of the ends with the validate core.
use super::tools::{read_json, Cutter, Machine};
use crate::np::{self, P3};
use millroom_py::{clip, get, repr_float, round, value, Res};
use serde_json::{json, Value};
use std::path::Path;

pub const DIMENSIONS: &str = "research/rotary/dimensions.json";
/// Half of `visual.housing.diameter` in web/setup-geometry.json (estimated): the router above the collet nut.
const ROUTER_BODY_R: f64 = 35.0;
const NUT_H: f64 = 14.0;
const CENTRE_DEPTH: f64 = 3.0;

/// A body around the A axis from `a` to `b`, its radius going from `ra` to `rb`.
struct Body {
    a: f64,
    b: f64,
    ra: f64,
    rb: f64,
}

impl Body {
    fn radius(&self, x: f64) -> f64 {
        if self.b > self.a {
            self.ra + (self.rb - self.ra) * ((x - self.a) / (self.b - self.a)).clamp(0.0, 1.0)
        } else {
            self.ra.max(self.rb)
        }
    }
}

pub struct Layout {
    bodies: Vec<Body>,
    /// Farthest corner of the jaws from the axis.
    pub jaw_radius: f64,
    /// Length of the whole unit along X.
    pub span: f64,
    pub warnings: Vec<String>,
    pub quill_ok: bool,
}

/// JavaScript `v.toFixed(1)`: a tie, which can only end in .25 or .75, goes up.
fn to_fixed1(v: f64) -> String {
    let tie = (v * 4.0) % 2.0 == 1.0;
    format!("{:.1}", if tie { v + 0.01 } else { v })
}

/// JavaScript `"" + v`
fn js(v: f64) -> String {
    let text = repr_float(v);
    text.strip_suffix(".0").map_or(text.clone(), str::to_string)
}

/// The unit around a stock from `left`, `length` long. Boxes that are not on the axis (housings, tailstock body, motor)
/// lie beyond the zones the plan keeps clear and are left out.
pub fn layout(dims: &Value, left: f64, length: f64, radius: f64) -> Res<Layout> {
    let d = |key: &str| match dims[key]["v"].as_f64() {
        Some(v) => Ok(v),
        None => value(format!("{DIMENSIONS} has no {key}")),
    };
    let projection = d("chuckTotalLen")? - d("chuckBodyLen")?;
    // the first of the three steps of a jaw that keeps its outer end inside its reach
    let (step, long, reach) = (d("jawStep")?, d("jawLength")?, d("jawReach")?);
    let k = (0..2).find(|k| radius - *k as f64 * step + long <= reach + 1e-9).unwrap_or(2);
    let tip = radius - k as f64 * step;
    let face = left + d("gripLength")?.min(projection * (3 - k) as f64 / 3.0) - projection;
    let back = face - d("chuckBodyLen")?;
    let nose = back - d("noseLen")?;
    let housing = nose - d("housingL")?;
    let plate = housing - d("motorPlateT")?;
    let pulley = plate - d("pulleyGap")? - d("pulleyL")? / 2.0;
    let mut bodies = vec![];
    let mut cylinder = |x: f64, r: f64, len: f64, r1: f64| {
        bodies.push(Body { a: x - len / 2.0, b: x + len / 2.0, ra: r1, rb: r });
    };
    let mut add = |x: f64, r: f64, len: f64| cylinder(x, r, len, r);
    add(face - d("chuckBodyLen")? / 2.0, d("chuckDia")? / 2.0, d("chuckBodyLen")?);
    add(back - d("chuckRegDepth")? / 2.0, d("chuckRegDia")? / 2.0, d("chuckRegDepth")?);
    add((back + plate) / 2.0, d("spindleRadius")?, back - plate);
    add(back - d("flangeT")? / 2.0, d("noseRadius")?, d("flangeT")?);
    add(pulley, d("pulleyRadius")?, d("pulleyL")?);
    // The motor pulley and its shaft turn beside the axis, but Python takes them as if they were on it.
    add(pulley, d("motorPulleyRadius")?, d("pulleyL")?);
    add((housing + plate - d("pulleyL")?) / 2.0, d("motorShaft")? / 2.0, housing - plate + d("pulleyL")?);
    let live = left + length - d("centerDepth")?;
    let quill = live + d("liveConeL")? + d("liveBodyL")?;
    let tail = quill + d("quillExt")?;
    let tail_back = tail + d("tailBodyL")?;
    add(live + d("liveConeL")? + d("liveBodyL")? / 2.0, d("liveBodyRadius")?, d("liveBodyL")?);
    add((quill + tail) / 2.0, d("quillRadius")?, tail - quill + 10.0);
    add(tail_back + 10.0, d("collarRadius")?, 20.0);
    add(tail_back + 20.0 + d("wheelT")? / 2.0, d("wheelRadius")?, d("wheelT")?);
    cylinder(live + d("liveConeL")? / 2.0, d("liveTipDia")? / 2.0, d("liveConeL")?, 0.5);
    // The sweep of each step of the jaws is a ring out to its farthest corner.
    let mut jaw_radius = 0.0;
    for k in 0..3 {
        let to = if k < 2 { tip + (k + 1) as f64 * step } else { tip + long };
        jaw_radius = to.hypot(d("jawWidth")? / 2.0);
        bodies.push(Body { a: if k < 2 { face } else { face - d("jawRoot")? }, b: face + projection * (k + 1) as f64 / 3.0, ra: jaw_radius, rb: jaw_radius });
    }
    let mut warnings = vec![];
    let (least, most) = (d("jawMinDia")?, d("jawMaxDia")?);
    let across = 2.0 * radius;
    if !(across >= least - 1e-9 && across <= most + 1e-9) {
        let range = format!("{}–{}", js(least), js(most));
        warnings.push(format!("Stock Ø{} mm is outside the listed external jaw range {range} mm", to_fixed1(across)));
    }
    let quill_ok = d("quillExt")? <= d("quillStroke")?;
    if !quill_ok {
        warnings.push("Quill extension exceeds the listed stroke".into());
    }
    let head = plate - d("pulleyGap")? - d("pulleyL")?;
    Ok(Layout { bodies, jaw_radius, span: tail_back + 28.0 - head, warnings, quill_ok })
}

/// The tool with its tip at `x` and `h` above the axis stays `margin` clear of every body: flute, shank, nut, router.
fn clears(unit: &Layout, x: f64, h: f64, c: &Cutter, nut_r: f64, margin: f64) -> bool {
    let out = c.stickout.f();
    let parts = [
        (c.diameter / 2.0, h),
        (c.shank.unwrap_or(c.diameter) / 2.0, h + c.flute.unwrap_or(0.0)),
        (nut_r, h + out),
        (ROUTER_BODY_R, h + out + NUT_H),
    ];
    unit.bodies.iter().all(|body| {
        parts.iter().all(|(w, low)| {
            let (a, b) = (x - w - margin, x + w + margin);
            if b < body.a || a > body.b {
                return true;
            }
            let r = body.radius(a.max(body.a)).max(body.radius(b.min(body.b)));
            *low >= r + margin
        })
    })
}

/// Largest distance from the axis of the vertices between two places along it.
fn profile_radius(ps: &[P3], from: f64, to: f64) -> f64 {
    ps.iter().filter(|p| p[0] >= from && p[0] <= to).map(|p| p[1].hypot(p[2])).fold(0.0, f64::max)
}

fn ends(ps: &[P3]) -> (f64, f64) {
    (np::min(ps.iter().map(|p| p[0])), np::max(ps.iter().map(|p| p[0])))
}

pub struct Fit {
    pub x0: f64,
    pub x1: f64,
    pub start: f64,
    pub end: f64,
}

/// Stock to leave at both ends of a part so that cutter, shank and collet nut clear jaws, chuck and live centre.
/// `ps` is the part in the set-up frame.
pub fn fit(dims: &Value, ps: &[P3], radius: f64, cutters: &[&Cutter], m: &Machine, extra: f64) -> Res<Fit> {
    let (low, high) = ends(ps);
    let nut = m.collet_width / 2.0;
    let first: Vec<f64> = cutters.iter().map(|c| profile_radius(ps, low, low + 2.0 * (c.diameter / 2.0))).collect();
    let last: Vec<f64> = cutters.iter().map(|c| profile_radius(ps, high - 2.0 * (c.diameter / 2.0), high)).collect();
    let clear = |x0: f64, x1: f64, x: f64, h: &[f64]| -> Res<bool> {
        let unit = layout(dims, x0, x1 - x0, radius)?;
        Ok(cutters.iter().zip(h).all(|(c, h)| clears(&unit, x, *h, c, nut, extra)))
    };
    let mut start = m.grip + 1.0;
    while !clear(low - start, high + 6.0, low, &first)? && start < 120.0 {
        start += 0.5;
    }
    let mut end = CENTRE_DEPTH + 1.0;
    while !clear(low - start, high + end, high, &last)? && end < 120.0 {
        end += 0.5;
    }
    Ok(Fit { x0: round(low - start, 2), x1: round(high + end, 2), start, end })
}

/// The files `validate.request` sends with every program.
pub struct Core {
    request: Value,
}

impl Core {
    pub fn read(root: &Path, dims: &Value) -> Res<Core> {
        let index = read_json(&root.join("docs/gcodes.json"))
            .unwrap_or_else(|_| json!({"local_subset": [], "documented_but_blocked": []}));
        Ok(Core {
            request: json!({
                "nc": null, "job": null, "rotary": {"unit": dims},
                "geometry": read_json(&root.join("web/setup-geometry.json"))?,
                "machine": read_json(&root.join("machine.json"))?,
                "index": index, "limits": null, "options": {},
            }),
        })
    }

    /// A simple turning pass at each end of the part for every cutter: what the core finds against the unit (chuck,
    /// jaws, tailstock, rotary base, live centre).
    pub fn check_hold(&self, ps: &[P3], stock: [f64; 6], cutters: &[&Cutter]) -> Value {
        let (low, high) = ends(ps);
        let safe = stock[5] + 30.0;
        let mut found = vec![];
        for c in cutters {
            let wide = 2.0 * (c.diameter / 2.0);
            let mut nc = String::from("G21 G90 G17 G54\nT1 M6\nS8000 M3\n");
            for (x, h) in [(low, profile_radius(ps, low, low + wide)), (high, profile_radius(ps, high - wide, high))] {
                nc += &format!("G0 X{x:.3} Y0 Z{safe:.3} A0\nG1 Z{h:.3} F300\nG1 A360 F600\nG0 Z{safe:.3}\n");
            }
            nc += "M5\nM30\n";
            let mut request = self.request.clone();
            request["nc"] = nc.into();
            request["job"] = json!({
                "stock": stock,
                "tool": {
                    "diameter": c.json["diameter"], "flute": c.json["flute"], "stickout": c.json["stickout"],
                    "shank": c.shank.unwrap_or(c.diameter), "center_cut": true,
                },
                "start": [low, 0, safe],
            });
            let result = match millroom_validate::validate(&request) {
                Ok(r) => r,
                Err(e) => return json!({"error": clip(&format!("Rust core · {e}"), 200), "findings": []}),
            };
            for g in result["groups"].as_array().into_iter().flatten() {
                let serious = matches!(g["severity"].as_str(), Some("collision" | "margin"));
                if serious && get(g, "target").is_some_and(|t| t != "stock") {
                    found.push(json!({
                        "tool": c.number, "code": g["code"], "severity": g["severity"], "target": g["target"],
                        "estimated": g["estimated"], "depth_mm": g["worst"]["depth_mm"],
                    }));
                }
            }
        }
        json!({ "findings": found })
    }
}

/// Smallest circle around points in a plane, by steps towards the farthest corner. Centre and radius.
fn enclosing_circle(points: &[[f64; 2]]) -> ([f64; 2], f64) {
    let hull: Vec<[f64; 2]> = np::hull(points).into_iter().map(|i| points[i]).collect();
    let n = hull.len() as f64;
    let mut c = [0, 1].map(|k| hull.iter().fold(0.0, |s, p| s + p[k]) / n);
    let farthest = |c: [f64; 2]| {
        hull.iter().fold(([0.0; 2], f64::NEG_INFINITY), |far, p| {
            let (x, y) = (p[0] - c[0], p[1] - c[1]);
            let d = (x * x + y * y).sqrt();
            if d > far.1 { (*p, d) } else { far }
        })
    };
    let (mut far, mut r) = farthest(c);
    let mut step = r;
    for _ in 0..200 {
        c = std::array::from_fn(|k| c[k] + (far[k] - c[k]) * (step / (r + 1e-12)) * 0.5);
        step *= 0.93;
        (far, r) = farthest(c);
    }
    (c, r)
}

/// A way to turn the part: the model axis that becomes X.
pub struct Turned {
    pub axis: usize,
    pub order: [usize; 3],
    pub shift: P3,
    pub radius: f64,
}

impl Turned {
    pub fn new(axis: usize, p: &[P3]) -> Turned {
        let order = [axis, (axis + 1) % 3, (axis + 2) % 3];
        let across: Vec<[f64; 2]> = p.iter().map(|q| [q[order[1]], q[order[2]]]).collect();
        let (c, radius) = enclosing_circle(&across);
        Turned { axis, order, shift: [0.0, c[0], c[1]], radius }
    }

    pub fn apply(&self, p: &[P3]) -> Vec<P3> {
        p.iter().map(|q| std::array::from_fn(|k| q[self.order[k]] - self.shift[k])).collect()
    }

    pub fn turn(&self, n: &[P3]) -> Vec<P3> {
        n.iter().map(|q| self.order.map(|k| q[k])).collect()
    }
}
