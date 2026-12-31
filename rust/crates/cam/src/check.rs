//! What several cuts on one board do to each other, and what a cutter is too wide for.
use crate::figures::corners;
use crate::flat::*;
use crate::post::show;
use millroom_cutters::{cutter, resolve};
use millroom_geom::Cutter;
use serde_json::{Map, Value};

/// Less than this is rounding, mm.
const SLACK: f64 = 0.03;
/// What says where an outline is; the rest of an operation says how it is cut.
const OUTLINE: [&str; 21] = ["x", "y", "width", "height", "radius", "diameter", "text", "svg", "dxf", "layer", "points", "angle", "font", "align", "spacing", "scale", "closed", "name", "flip", "gear", "flange"];

#[derive(Default)]
struct Cuts {
    /// Where wood goes away.
    wood: Vec<Shape>,
    /// The same for thin lines and holes.
    dots: Vec<P2>,
    /// The parts it cuts out.
    parts: Vec<Shape>,
    through: bool,
    old: bool,
}

pub(crate) fn kind(v: &Value) -> &str {
    v.get("kind").and_then(Value::as_str).filter(|k| !k.is_empty()).unwrap_or("rectangle")
}

fn band(path: &[Shape], r: f64) -> Vec<Shape> {
    without(&offset(path, r), &offset(path, -r))
}

/// The finished outline of a `profile` or a part of a sheet.
fn plate(v: &Value, at: &str) -> Result<Vec<Shape>, String> {
    let (x, y, w, h) = (need(v, "x", at)?, need(v, "y", at)?, above(v, "width", at)?, above(v, "height", at)?);
    if v["profile"] == "gable" {
        let c = [x + w / 2.0, y + h - w / 2.0];
        return Ok(union(vec![circle(c, w / 2.0), rect([x, y, x + w, c[1].max(y + 1e-3)]).remove(0)]));
    }
    let r = opt(v, "radius", at)?.unwrap_or(0.0).clamp(0.0, w.min(h) / 2.0 - 1e-6);
    Ok(offset(&[rect([x + r, y + r, x + w - r, y + h - r])], r))
}

fn cuts(v: &Value, c: &Cutter, stock: Option<[f64; 6]>) -> Result<Cuts, String> {
    let at = "operation";
    let mut o = Cuts::default();
    let r = c.radius();
    let deep = |d: f64| stock.is_some_and(|s| d >= s[5] - s[2] - 1e-6);
    match kind(v) {
        "sheet" => {
            o.old = true;
            o.through = true;
            for p in v["parts"].as_array().into_iter().flatten() {
                let own = plate(p, at)?;
                o.wood.extend(band(&offset(&own, r), r));
                o.parts.extend(own);
            }
        }
        "profile" => {
            o.old = true;
            o.through = deep(need(v, "depth", at)?);
            o.parts = plate(v, at)?;
            o.wood = band(&offset(&o.parts, r), r);
        }
        "contour" => {
            let depth = above(v, "depth", at)?;
            let r = c.reach(depth);
            let inner = v["side"] == "inside";
            let own = if v["side"] == "on" { shapes(v, at)? } else { corners(v, at, shapes(v, at)?, r, inner)? };
            // with a finishing pass the kerf is wider by what roughing leaves
            let k = r + crate::finish(v, at)?.unwrap_or(0.0) / 2.0;
            match v["side"].as_str().unwrap_or("outside") {
                "inside" => o.wood = band(&offset(&own, -k), k),
                "on" => {
                    o.wood = band(&own, r);
                    o.parts = offset(&own, -r);
                }
                _ => {
                    o.wood = band(&offset(&own, k), k);
                    o.parts = own;
                }
            }
            o.through = deep(depth);
        }
        "area" => o.wood = corners(v, at, shapes(v, at)?, c.reach(above(v, "depth", at)?), true)?,
        "vcarve" => o.wood = shapes(v, at)?,
        "inlay" if v["part"] != "plug" => o.wood = shapes(v, at)?,
        "surface" => o.wood = stock.map(|s| rect([s[0], s[1], s[3], s[4]])).into_iter().collect(),
        "engrave" | "groove" | "drill" if v.get("points").is_some_and(|p| !p.is_null()) => {
            let p = points(v, at)?;
            for w in p.windows(2).filter(|_| kind(v) != "drill") {
                let n = dist(w[0], w[1]).ceil().clamp(1.0, 10_000.0);
                o.dots.extend((0..n as usize).map(|i| i as f64 / n).map(|t| [w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])]));
            }
            o.dots.extend(p);
        }
        "engrave" if v.get("dxf").is_some() => {
            o.dots = crate::dxf::lines(v, at)?.concat();
            turn(v, at, &mut o.dots)?;
        }
        "engrave" => o.dots = along(&shapes(v, at)?, 1.0),
        "keyhole" | "drill" => o.dots = vec![[need(v, "x", at)?, need(v, "y", at)?]],
        "pocket" | "rectangle" => {
            o.old = true;
            let own = plate(v, at)?;
            if kind(v) == "pocket" { o.wood = own } else { o.dots = along(&own, 1.0) }
        }
        "circle" => {
            o.old = true;
            o.wood = vec![vec![circle([need(v, "x", at)?, need(v, "y", at)?], above(v, "diameter", at)? / 2.0)]];
        }
        // a shaped edge is cut on a part that is free already
        _ => {}
    }
    Ok(o)
}

fn apart(a: &[Shape], b: &[Shape]) -> bool {
    let (a, b) = (bounds(a), bounds(b));
    !(a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3])
}

/// The parts that the other operations cut out: a lead must stay off them.
pub fn parts_of_others(ops: &[Value], own: usize, tool: &Value) -> Vec<Shape> {
    let Some(c) = resolve(tool).ok().and_then(|t| cutter(&t).ok()) else { return vec![] };
    ops.iter().enumerate().filter(|(i, _)| *i != own).filter_map(|(_, v)| cuts(v, &c, None).ok()).flat_map(|o| o.parts).collect()
}

/// Everything that some operations cut or cut out, seen from above.
#[derive(Clone, Default)]
pub struct Taken {
    pub area: Vec<Shape>,
    /// Middle of the cutter in lines and holes.
    pub dots: Vec<P2>,
    /// Radius of the cutter.
    pub r: f64,
}

impl Taken {
    pub fn of(ops: &[Value], tool: &Value, stock: Option<[f64; 6]>) -> Result<Taken, String> {
        let c = cutter(&resolve(tool)?)?;
        let mut out = Taken { r: c.radius(), ..Taken::default() };
        for (i, v) in ops.iter().enumerate() {
            let own = cuts(v, &c, stock).map_err(|e| e.replacen("operation", &format!("operations[{i}]"), 1))?;
            out.area.extend(own.wood.into_iter().chain(own.parts));
            out.dots.extend(own.dots);
            if kind(v) == "edge" {
                out.area.extend(offset(&shapes(v, "edge")?, 2.0 * out.r));
            }
        }
        Ok(out)
    }

    /// Nothing is taken within `d` of this place.
    pub fn free(&self, p: P2, d: f64) -> bool {
        !inside(p, &self.area) && self.area.iter().all(|s| to_edge(p, std::slice::from_ref(s)) >= d) && self.dots.iter().all(|q| dist(p, *q) >= d + self.r)
    }
}

/// Where the outline is too narrow for the cutter: a point, and whether anything is.
fn narrow(own: &[Shape], d: f64, r: f64) -> Option<P2> {
    let path = offset(own, d);
    let count = |s: &[Shape]| (s.len(), s.iter().map(|s| s.len() - 1).sum::<usize>());
    let long: f64 = own.iter().flatten().map(|r| (0..r.len()).map(|i| dist(r[i], r[(i + 1) % r.len()])).sum::<f64>()).sum();
    if path.is_empty() {
        return None; // refused when it is posted
    }
    let (far, p) = along(own, (long / 3000.0).max(0.5)).into_iter().map(|p| (to_edge(p, &path) - r, p)).max_by(|a, b| a.0.total_cmp(&b.0))?;
    // wood in a corner is what every round cutter leaves
    (count(own) != count(&path) || far > 1.5 * r).then_some(p)
}

fn plain(v: &Value, how_only: bool) -> Value {
    let mut out = Map::new();
    for (k, v) in v.as_object().into_iter().flatten() {
        if !v.is_null() && k != "name" && !(how_only && OUTLINE.contains(&k.as_str())) {
            out.insert(k.clone(), v.as_f64().map_or_else(|| v.clone(), Value::from));
        }
    }
    out.insert("kind".into(), kind(v).into());
    out.into()
}

fn twice(a: &Value, b: &Value) -> bool {
    if plain(a, false) == plain(b, false) {
        return true;
    }
    if !matches!(kind(a), "contour" | "area" | "vcarve" | "edge" | "engrave") || plain(a, true) != plain(b, true) {
        return false;
    }
    let (Ok(a), Ok(b)) = (shapes(a, ""), shapes(b, "")) else { return false };
    !apart(&a, &b) && size(&without(&a, &b)) + size(&without(&b, &a)) < 1e-3 * size(&a)
}

pub(crate) fn label(at: &str, v: &Value) -> String {
    match v.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) {
        Some(n) => format!("{at} {} \"{n}\"", kind(v)),
        None => format!("{at} {}", kind(v)),
    }
}

/// One sentence for each thing that would spoil the board. What cannot be read is refused when it is posted.
pub fn findings(ops: &[(String, &Value)], tool: &Value, stock: Option<[f64; 6]>) -> Vec<String> {
    let Some(c) = resolve(tool).ok().and_then(|t| cutter(&t).ok()) else { return vec![] };
    let mut out = vec![];
    for (at, v) in ops {
        let flat = kind(v) == "inlay" && !c.pointed() && v.get("vee_angle").is_none();
        if !(matches!(kind(v), "contour" | "area") || flat) || v["leave_narrow"] == true || v["side"] == "on" {
            continue;
        }
        let Ok(depth) = above(v, "depth", at) else { continue };
        let r = c.reach(depth);
        let outside = kind(v) == "contour" && v["side"] != "inside";
        let Ok(own) = shapes(v, at).and_then(|own| corners(v, at, own, r, !outside)) else { continue };
        if let Some(p) = narrow(&own, if outside { r } else { -r }, r) {
            out.push(format!(
                "{} leaves wood where the outline is narrower than the cutter ({} mm), near X{} Y{} · take a thinner cutter, or state leave_narrow true if that wood may stay",
                label(at, v),
                show(2.0 * r),
                show(p[0]),
                show(p[1])
            ));
        }
    }
    let all: Vec<Cuts> = ops.iter().map(|(_, v)| cuts(v, &c, stock).unwrap_or_default()).collect();
    for j in 0..ops.len() {
        for i in 0..j {
            if twice(ops[i].1, ops[j].1) {
                out.push(format!("{} is the same as {}: the cut would be made twice · take one of them away", label(&ops[j].0, ops[j].1), ops[i].0));
                break;
            }
        }
    }
    for (i, a) in all.iter().enumerate().filter(|(_, a)| !a.parts.is_empty()) {
        let core = offset(&a.parts, -SLACK);
        for (j, b) in all.iter().enumerate() {
            // two of the older kinds are compared by their own rules
            if i == j || a.old && b.old || core.is_empty() {
                continue;
            }
            let hit = !b.wood.is_empty() && !apart(&core, &b.wood) && size(&common(&b.wood, &core)) > 0.01;
            let (one, other) = (label(&ops[j].0, ops[j].1), label(&ops[i].0, ops[i].1));
            if hit && !b.parts.is_empty() && size(&without(&b.wood, &offset(&a.parts, SLACK))) > 0.01 {
                // found from both sides when both cut into each other
                let back = !apart(&a.wood, &b.parts) && size(&common(&a.wood, &offset(&b.parts, -SLACK))) > 0.01;
                if i < j || !back {
                    let left = crate::finish(ops[j].1, "").ok().flatten().unwrap_or(0.0);
                    let gap = along(&b.parts, 1.0).into_iter().map(|p| if inside(p, &a.parts) { 0.0 } else { to_edge(p, &a.parts) }).fold(f64::INFINITY, f64::min);
                    out.push(format!("{one} cuts into the part of {other}: {} mm between them, the cutter needs {} mm · move them apart", show(gap), show(2.0 * c.radius() + left)));
                }
            } else if j > i && a.through && (hit || b.dots.iter().any(|p| inside(*p, &core))) {
                out.push(format!("{one} comes after {other} but cuts inside that part, which is loose or held only by tabs then · list {} before {}", ops[j].0, ops[i].0));
            }
        }
    }
    out
}
