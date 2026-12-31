//! Outlines in the plane of the board: reading them from a job, offsetting, simplifying.
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};
use serde_json::Value;

pub type P2 = [f64; 2];
/// Closed, the first point is not repeated.
pub type Ring = Vec<P2>;
/// Outer ring first, then its holes.
pub type Shape = Vec<Ring>;

pub const CHORD: f64 = 0.005;

pub fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn area(r: &[P2]) -> f64 {
    (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.0
}

pub fn bounds(shapes: &[Shape]) -> [f64; 4] {
    shapes.iter().flatten().flatten().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    })
}

pub fn segment_distance(p: P2, a: P2, b: P2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0] * d[0] + d[1] * d[1];
    let t = if l > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, [a[0] + t * d[0], a[1] + t * d[1]])
}

pub fn inside(p: P2, shapes: &[Shape]) -> bool {
    let mut odd = false;
    for r in shapes.iter().flatten() {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                odd = !odd;
            }
        }
    }
    odd
}

/// Overlapping contours as one set of simple shapes.
pub fn union(contours: Vec<Ring>) -> Vec<Shape> {
    contours.simplify_shape(FillRule::NonZero)
}

/// What `a` has and `b` has not.
pub fn without(a: &[Shape], b: &[Shape]) -> Vec<Shape> {
    a.to_vec().overlay(&b.to_vec(), OverlayRule::Difference, FillRule::NonZero)
}

pub fn common(a: &[Shape], b: &[Shape]) -> Vec<Shape> {
    a.to_vec().overlay(&b.to_vec(), OverlayRule::Intersect, FillRule::NonZero)
}

pub fn size(shapes: &[Shape]) -> f64 {
    shapes.iter().flatten().map(|r| area(r)).sum::<f64>().abs()
}

/// Distance from `p` to the nearest edge.
pub fn to_edge(p: P2, shapes: &[Shape]) -> f64 {
    shapes.iter().flatten().flat_map(|r| (0..r.len()).map(move |i| segment_distance(p, r[i], r[(i + 1) % r.len()]))).fold(f64::INFINITY, f64::min)
}

/// Points along the edges, at most `step` apart.
pub fn along(shapes: &[Shape], step: f64) -> Vec<P2> {
    let mut out = vec![];
    for r in shapes.iter().flatten() {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            let n = (dist(a, b) / step).ceil().max(1.0) as usize;
            out.extend((0..n).map(|k| k as f64 / n as f64).map(|t| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]));
        }
    }
    out
}

pub fn rect(b: [f64; 4]) -> Shape {
    vec![vec![[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]]
}

/// Grows (d > 0) or shrinks the shapes. Outward corners become arcs.
pub fn offset(shapes: &[Shape], d: f64) -> Vec<Shape> {
    if d.abs() < 1e-9 {
        return shapes.to_vec();
    }
    let step = 2.0 * (1.0 - (CHORD / d.abs()).min(0.5)).acos();
    let style = OutlineStyle::new(d).line_join(LineJoin::Round(step.clamp(0.02, 0.8)));
    let mut out = shapes.to_vec().outline(&style);
    for s in &mut out {
        for r in s.iter_mut() {
            *r = thin(r, CHORD);
        }
        s.retain(|r| r.len() > 2 && area(r).abs() > 1e-4);
    }
    out.retain(|s| !s.is_empty());
    out
}

/// Douglas-Peucker on an open line of points with any number of coordinates.
pub fn simplify<const N: usize>(pts: &[[f64; N]], tol: f64) -> Vec<[f64; N]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let gap = |p: &[f64; N], a: &[f64; N], b: &[f64; N]| {
        let l: f64 = (0..N).map(|k| (b[k] - a[k]).powi(2)).sum();
        let t = if l > 0.0 { ((0..N).map(|k| (p[k] - a[k]) * (b[k] - a[k])).sum::<f64>() / l).clamp(0.0, 1.0) } else { 0.0 };
        (0..N).map(|k| (p[k] - a[k] - t * (b[k] - a[k])).powi(2)).sum::<f64>().sqrt()
    };
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut todo = vec![(0, pts.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let far = (a + 1..b).map(|i| (gap(&pts[i], &pts[a], &pts[b]), i)).max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((d, i)) = far {
            if d > tol {
                keep[i] = true;
                todo.push((a, i));
                todo.push((i, b));
            }
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

pub fn thin(r: &[P2], tol: f64) -> Ring {
    if r.len() < 4 {
        return r.to_vec();
    }
    // split at the point farthest from the first one, so that both halves are open lines
    let far = (0..r.len()).max_by(|a, b| dist(r[0], r[*a]).total_cmp(&dist(r[0], r[*b]))).unwrap_or(0);
    let mut back = r[far..].to_vec();
    back.push(r[0]);
    let mut out = simplify(&r[..=far], tol);
    out.pop();
    out.extend(simplify(&back, tol));
    out.pop();
    out
}

pub fn circle(c: P2, r: f64) -> Ring {
    let n = ((std::f64::consts::PI / (1.0 - (CHORD / r).min(0.5)).acos()).ceil() as usize).clamp(12, 2000);
    (0..n).map(|i| (i as f64 / n as f64 * std::f64::consts::TAU).sin_cos()).map(|(s, k)| [c[0] + r * k, c[1] + r * s]).collect()
}

pub fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite() && x.abs() <= 1e6)
}

/// A stated number: absent is None, anything else than a number is an error.
pub fn opt(v: &Value, k: &str, at: &str) -> Result<Option<f64>, String> {
    match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => num(v, k).map(Some).ok_or(format!("{at}.{k} must be a number")),
    }
}

pub fn need(v: &Value, k: &str, at: &str) -> Result<f64, String> {
    opt(v, k, at)?.ok_or(format!("Missing {at}.{k}"))
}

pub fn above(v: &Value, k: &str, at: &str) -> Result<f64, String> {
    need(v, k, at).and_then(|x| if x > 0.0 { Ok(x) } else { Err(format!("{at}.{k} must be above 0")) })
}

pub fn points(v: &Value, at: &str) -> Result<Vec<P2>, String> {
    let bad = format!("{at}.points must be a list of [x, y] in mm");
    let list = v.get("points").and_then(Value::as_array).ok_or(&bad)?;
    if list.is_empty() || list.len() > 100_000 {
        return Err(bad);
    }
    list.iter()
        .map(|p| {
            let p = p.as_array().filter(|p| p.len() == 2)?;
            Some([p[0].as_f64()?, p[1].as_f64()?])
        })
        .collect::<Option<Vec<_>>>()
        .filter(|l| l.iter().flatten().all(|c| c.is_finite() && c.abs() < 1e6))
        .ok_or(bad)
}

/// Turns points about `x`, `y` as `flip` and `angle` of the operation say. First over, then around.
pub fn turn(v: &Value, at: &str, pts: &mut [P2]) -> Result<(), String> {
    let (x, y) = (opt(v, "x", at)?.unwrap_or(0.0), opt(v, "y", at)?.unwrap_or(0.0));
    let flip = match v.get("flip") {
        None | Some(Value::Null) => [1.0, 1.0],
        Some(Value::String(f)) if f == "x" => [-1.0, 1.0],
        Some(Value::String(f)) if f == "y" => [1.0, -1.0],
        _ => return Err(format!("{at}.flip must be x or y, the direction that is turned over")),
    };
    let (s, c) = opt(v, "angle", at)?.unwrap_or(0.0).to_radians().sin_cos();
    if flip != [1.0, 1.0] || s != 0.0 || c != 1.0 {
        for p in pts {
            let d = [(p[0] - x) * flip[0], (p[1] - y) * flip[1]];
            *p = [x + d[0] * c - d[1] * s, y + d[0] * s + d[1] * c];
        }
    }
    Ok(())
}

/// What an operation cuts: `text`, `svg`, `dxf`, `points`, `gear`, `flange`, `diameter`, or `width` and `height`.
pub fn shapes(v: &Value, at: &str) -> Result<Vec<Shape>, String> {
    let given = |k: &str| v.get(k).is_some_and(|x| !x.is_null());
    let (x, y) = (opt(v, "x", at)?.unwrap_or(0.0), opt(v, "y", at)?.unwrap_or(0.0));
    let mut contours: Vec<Ring> = if given("text") {
        crate::font::text(v, at)?
    } else if given("svg") {
        crate::svg::contours(v, at)?
    } else if given("dxf") {
        crate::dxf::contours(v, at)?
    } else if given("points") {
        vec![points(v, at)?]
    } else if given("gear") || given("flange") {
        let (x, y) = (need(v, "x", at)?, need(v, "y", at)?);
        let mut rings = if given("gear") { crate::figures::gear(&v["gear"], at)? } else { crate::figures::flange(&v["flange"], at)? };
        rings.iter_mut().flatten().for_each(|p| *p = [p[0] + x, p[1] + y]);
        rings
    } else if given("diameter") {
        vec![circle([need(v, "x", at)?, need(v, "y", at)?], above(v, "diameter", at)? / 2.0)]
    } else if given("width") || given("height") {
        need(v, "x", at)?;
        need(v, "y", at)?;
        let (w, h) = (above(v, "width", at)?, above(v, "height", at)?);
        let r = opt(v, "radius", at)?.unwrap_or(0.0);
        if r < 0.0 || r > w.min(h) / 2.0 + 1e-9 {
            return Err(format!("{at}.radius must be between 0 and half the shorter side"));
        }
        let core = [[x + r, y + r], [x + w - r, y + r], [x + w - r, y + h - r], [x + r, y + h - r]];
        if r < 1e-6 {
            vec![core.to_vec()]
        } else {
            let quarter = circle([0.0, 0.0], r);
            let n = quarter.len().div_ceil(4);
            let mut out = vec![];
            for (i, c) in core.iter().enumerate() {
                for k in 0..=n {
                    let a = (i as f64 + 2.0 + k as f64 / n as f64) * std::f64::consts::FRAC_PI_2;
                    out.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
                }
            }
            vec![out]
        }
    } else {
        return Err(format!("{at} needs what to cut: text, svg, dxf, points, gear, flange, diameter, or width and height"));
    };
    for r in &mut contours {
        turn(v, at, r)?;
    }
    if v.get("flip").is_some_and(|f| !f.is_null()) {
        contours.iter_mut().for_each(|r| r.reverse());
    }
    // a contour drawn the other way round is still a contour; only text and svg have holes
    if contours.len() == 1 && area(&contours[0]) < 0.0 {
        contours[0].reverse();
    }
    let out = union(contours);
    if out.is_empty() {
        return Err(format!("{at} encloses no area"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn total(s: &[Shape]) -> f64 {
        s.iter().flatten().map(|r| area(r)).sum()
    }

    #[test]
    fn offsets_of_a_board_with_a_hole() {
        let s = vec![vec![vec![[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [0.0, 60.0]], vec![[40.0, 20.0], [40.0, 40.0], [60.0, 40.0], [60.0, 20.0]]]];
        assert!((total(&s) - 5600.0).abs() < 1e-6);
        let smaller = offset(&s, -5.0);
        // the outside shrinks to 90 x 50, the hole grows to 30 x 30 with round corners
        let hole = 900.0 - (4.0 - std::f64::consts::PI) * 25.0;
        assert!((total(&smaller) - (4500.0 - hole)).abs() < 0.3, "{}", total(&smaller));
        let bigger = offset(&s, 5.0);
        assert!((total(&bigger) - (110.0 * 70.0 - (4.0 - std::f64::consts::PI) * 25.0 - 100.0)).abs() < 0.3);
    }

    #[test]
    fn shapes_of_a_job() {
        let r = shapes(&json!({"x": 10, "y": 5, "width": 40, "height": 20, "radius": 4}), "op").unwrap();
        assert!((total(&r) - (800.0 - (4.0 - std::f64::consts::PI) * 16.0)).abs() < 0.1);
        let c = shapes(&json!({"x": 0, "y": 0, "diameter": 20}), "op").unwrap();
        assert!((total(&c) - std::f64::consts::PI * 100.0).abs() < 0.3);
        let turned = shapes(&json!({"x": 0, "y": 0, "width": 10, "height": 2, "angle": 90}), "op").unwrap();
        let b = bounds(&turned);
        assert!((b[0] + 2.0).abs() < 1e-6 && (b[3] - 10.0).abs() < 1e-6, "{b:?}");
        assert!(shapes(&json!({"x": 1}), "op").unwrap_err().contains("needs what to cut"));
    }
}
