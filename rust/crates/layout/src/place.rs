//! Operations moved, turned, repeated and mirrored. Every copy is an ordinary operation again.
use millroom_cam::flat::{dist, opt, P2};
use serde_json::{json, Map, Value};

pub const MOST: usize = 2000;
/// These know no angle: their sides follow X and Y.
const STRAIGHT: [&str; 3] = ["rectangle", "pocket", "profile"];

/// A number the way a person writes it, to a tenth of a thousandth.
pub fn n(v: f64) -> Value {
    let v = (v * 1e4).round() / 1e4;
    if v.fract() == 0.0 && v.abs() < 1e12 { json!(v as i64) } else { json!(v) }
}

pub fn kind(op: &Value) -> &str {
    op.get("kind").and_then(Value::as_str).filter(|k| !k.is_empty()).unwrap_or("rectangle")
}

fn given(op: &Value, k: &str) -> bool {
    op.get(k).is_some_and(|v| !v.is_null())
}

fn angle(op: &Value) -> f64 {
    op.get("angle").and_then(Value::as_f64).unwrap_or(if kind(op) == "keyhole" { 90.0 } else { 0.0 })
}

/// Every place of the operation through `f`, the angles are left to the caller.
fn places(op: &mut Value, at: &str, f: &dyn Fn(P2) -> P2) -> Result<(), String> {
    if kind(op) == "sheet" {
        return Err(format!("{at}: a sheet cannot be moved or repeated. State its parts as contour operations"));
    }
    if kind(op) == "surface" {
        return Err(format!("{at}: surface covers the whole board and cannot be moved or repeated"));
    }
    if given(op, "points") {
        for p in op["points"].as_array_mut().into_iter().flatten() {
            let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) else { return Err(format!("{at}.points must be pairs of numbers")) };
            let q = f([x, y]);
            *p = json!([n(q[0]), n(q[1])]);
        }
        // angle and flip turn the points about x, y
        if !given(op, "x") && !given(op, "y") && !given(op, "angle") && !given(op, "flip") {
            return Ok(());
        }
    }
    let q = f([opt(op, "x", at)?.unwrap_or(0.0), opt(op, "y", at)?.unwrap_or(0.0)]);
    (op["x"], op["y"]) = (n(q[0]), n(q[1]));
    Ok(())
}

pub fn moved(op: &Value, by: P2, at: &str) -> Result<Value, String> {
    let mut out = op.clone();
    places(&mut out, at, &|p| [p[0] + by[0], p[1] + by[1]])?;
    Ok(out)
}

/// Turned about a point, `deg` against the clock.
pub fn turned(op: &Value, deg: f64, c: P2, at: &str) -> Result<Value, String> {
    let deg = deg.rem_euclid(360.0);
    if deg == 0.0 {
        return Ok(op.clone());
    }
    let (s, co) = match deg {
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        _ => deg.to_radians().sin_cos(),
    };
    let f = move |p: P2| [c[0] + (p[0] - c[0]) * co - (p[1] - c[1]) * s, c[1] + (p[0] - c[0]) * s + (p[1] - c[1]) * co];
    let mut out = op.clone();
    if STRAIGHT.contains(&kind(op)) {
        if deg % 90.0 != 0.0 {
            return Err(format!("{at}: {} can only be turned by 90, 180 or 270 degrees. Use area or contour", kind(op)));
        }
        if op["profile"] == "gable" {
            return Err(format!("{at}: a gable cannot be turned"));
        }
        let get = |k: &str| opt(op, k, at)?.ok_or(format!("{at}.{k} required"));
        let (x, y, w, h) = (get("x")?, get("y")?, get("width")?, get("height")?);
        let (a, b) = (f([x, y]), f([x + w, y + h]));
        (out["x"], out["y"]) = (n(a[0].min(b[0])), n(a[1].min(b[1])));
        (out["width"], out["height"]) = (n((a[0] - b[0]).abs()), n((a[1] - b[1]).abs()));
        return Ok(out);
    }
    // the turn of the points themselves is in their places
    let own = given(op, "points") && !given(op, "angle") && !given(op, "flip") && !given(op, "x");
    if given(op, "points") && !own {
        return Err(format!("{at}: points with x, angle or flip cannot be turned further. State the finished points"));
    }
    places(&mut out, at, &f)?;
    if !own && !matches!(kind(op), "circle" | "drill") {
        out["angle"] = n((angle(op) + deg).rem_euclid(360.0));
    }
    Ok(out)
}

/// As in a mirror that stands at `at_line`: `axis` x swaps left and right.
pub fn mirrored(op: &Value, axis: &str, line: f64, at: &str) -> Result<Value, String> {
    let x = axis == "x";
    let f = move |p: P2| if x { [2.0 * line - p[0], p[1]] } else { [p[0], 2.0 * line - p[1]] };
    let mut out = op.clone();
    if STRAIGHT.contains(&kind(op)) {
        if op["profile"] == "gable" && !x {
            return Err(format!("{at}: a gable cannot be turned upside down"));
        }
        let (k, size) = if x { ("x", "width") } else { ("y", "height") };
        let (p, s) = (opt(op, k, at)?.unwrap_or(0.0), opt(op, size, at)?.ok_or(format!("{at}.{size} required"))?);
        out[k] = n(2.0 * line - p - s);
        return Ok(out);
    }
    places(&mut out, at, &f)?;
    match kind(op) {
        "circle" | "drill" => {}
        "keyhole" => out["angle"] = n((if x { 180.0 - angle(op) } else { -angle(op) }).rem_euclid(360.0)),
        _ if given(op, "points") && !given(op, "angle") && !given(op, "flip") => {}
        _ => {
            let (flip, more) = match op["flip"].as_str() {
                None => (Some(axis), 0.0),
                Some(f) if f == axis => (None, 0.0),
                Some(_) => (None, 180.0),
            };
            let a = (more - angle(op)).rem_euclid(360.0);
            let o = out.as_object_mut().expect("object");
            o.remove("flip");
            o.remove("angle");
            if let Some(f) = flip {
                o.insert("flip".into(), f.into());
            }
            if a != 0.0 {
                o.insert("angle".into(), n(a));
            }
        }
    }
    Ok(out)
}

fn whole(v: &Value, k: &str, at: &str) -> Result<usize, String> {
    match v.get(k) {
        None => Ok(1),
        Some(c) => c.as_u64().filter(|c| (1..=1000).contains(c)).map(|c| c as usize).ok_or(format!("{at}.{k} must be a whole number from 1 to 1000")),
    }
}

/// `repeat` and `mirror` of every operation written out. Copies come right after the first one.
pub fn expand(ops: &[Value], at: &str) -> Result<Vec<Value>, String> {
    let mut out = vec![];
    for (i, op) in ops.iter().enumerate() {
        let at = &format!("{at}[{i}]");
        let Some(all) = op.as_object() else { return Err(format!("{at} must be an object")) };
        let plain: Value = all.iter().filter(|(k, _)| *k != "repeat" && *k != "mirror").map(|(k, v)| (k.clone(), v.clone())).collect::<Map<_, _>>().into();
        let mut own = vec![plain];
        if let Some(m) = op.get("mirror").filter(|m| !m.is_null()) {
            let at = &format!("{at}.mirror");
            let axis = m["axis"].as_str().filter(|a| ["x", "y"].contains(a)).ok_or(format!("{at}.axis must be x (left and right change places) or y"))?;
            let line = opt(m, "at", at)?.ok_or(format!("{at}.at required: where the mirror stands"))?;
            let copy = mirrored(&own[0], axis, line, at)?;
            if m["keep"] == false {
                own.clear();
            }
            own.push(copy);
        }
        if let Some(r) = op.get("repeat").filter(|r| !r.is_null()) {
            own = repeated(&own, r, &format!("{at}.repeat"))?;
        }
        out.extend(own);
        if out.len() > MOST {
            return Err(format!("{at}: more than {MOST} operations in all"));
        }
    }
    Ok(out)
}

fn repeated(ops: &[Value], r: &Value, at: &str) -> Result<Vec<Value>, String> {
    let mut out = vec![];
    if r.get("count").is_some() {
        let count = whole(r, "count", at)?;
        let need = |k: &str| opt(r, k, at)?.ok_or(format!("{at}.{k} required: the middle of the circle"));
        let c = [need("cx")?, need("cy")?];
        let step = opt(r, "angle", at)?.unwrap_or(360.0 / count as f64);
        let turn = r.get("turn").is_none_or(|t| *t != false);
        for k in 0..count {
            for op in ops {
                let a = step * k as f64;
                if turn && !matches!(kind(op), "circle" | "drill") {
                    out.push(turned(op, a, c, at)?);
                } else {
                    let p = first(op, at)?;
                    let (s, co) = a.to_radians().sin_cos();
                    let q = [c[0] + (p[0] - c[0]) * co - (p[1] - c[1]) * s, c[1] + (p[0] - c[0]) * s + (p[1] - c[1]) * co];
                    out.push(moved(op, [q[0] - p[0], q[1] - p[1]], at)?);
                }
            }
        }
    } else {
        let (columns, rows) = (whole(r, "columns", at)?, whole(r, "rows", at)?);
        let step = |k: &str, many: usize| match opt(r, k, at)? {
            Some(d) if d != 0.0 => Ok(d),
            _ if many == 1 => Ok(0.0),
            _ => Err(format!("{at}.{k} required: the distance from one to the next")),
        };
        let (dx, dy) = (step("dx", columns)?, step("dy", rows)?);
        for row in 0..rows {
            for column in 0..columns {
                for op in ops {
                    out.push(moved(op, [dx * column as f64, dy * row as f64], at)?);
                }
            }
        }
    }
    if out.len() > MOST {
        return Err(format!("{at} gives more than {MOST} operations"));
    }
    for (a, b) in out.iter().zip(out.iter().skip(ops.len())) {
        if a == b || first(a, at).ok().zip(first(b, at).ok()).is_some_and(|(p, q)| dist(p, q) < 1e-9 && a["angle"] == b["angle"]) {
            return Err(format!("{at} puts two copies on the same place"));
        }
    }
    Ok(out)
}

fn first(op: &Value, at: &str) -> Result<P2, String> {
    if let Some(p) = op.get("points").and_then(|p| p.get(0)) {
        if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
            return Ok([x, y]);
        }
    }
    Ok([opt(op, "x", at)?.unwrap_or(0.0), opt(op, "y", at)?.unwrap_or(0.0)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use millroom_cam::flat::{shapes, size, without, Shape};

    fn same(a: &[Shape], b: &[Shape]) -> bool {
        size(&without(a, b)) + size(&without(b, a)) < 0.02
    }
    fn through(s: &[Shape], f: impl Fn(P2) -> P2, flip: bool) -> Vec<Shape> {
        s.iter().map(|s| s.iter().map(|r| { let mut r: Vec<P2> = r.iter().map(|p| f(*p)).collect(); if flip { r.reverse() }; r }).collect()).collect()
    }

    #[test]
    fn every_outline_is_mirrored_and_turned_as_a_whole() {
        let ops = [
            json!({"kind": "contour", "x": 10, "y": 5, "width": 30, "height": 12, "radius": 3, "angle": 20}),
            json!({"kind": "area", "x": 10, "y": 5, "text": "Rg", "height": 20}),
            json!({"kind": "area", "x": 10, "y": 5, "text": "Rg", "height": 20, "flip": "x", "angle": 30}),
            json!({"kind": "contour", "points": [[0, 0], [30, 0], [10, 20]]}),
            json!({"kind": "contour", "x": 40, "y": 5, "gear": {"teeth": 11, "module": 2}, "angle": 7}),
        ];
        for op in &ops {
            let own = shapes(op, "op").unwrap();
            for axis in ["x", "y"] {
                let m = shapes(&mirrored(op, axis, 50.0, "op").unwrap(), "op").unwrap();
                let x = axis == "x";
                assert!(same(&m, &through(&own, |p| if x { [100.0 - p[0], p[1]] } else { [p[0], 100.0 - p[1]] }, true)), "{op} {axis}");
            }
            let t = shapes(&turned(op, 90.0, [3.0, 4.0], "op").unwrap(), "op").unwrap();
            assert!(same(&t, &through(&own, |p| [3.0 - (p[1] - 4.0), 4.0 + p[0] - 3.0], false)), "{op}");
        }
        let p = json!({"kind": "pocket", "x": 10, "y": 5, "width": 30, "height": 12});
        assert_eq!(turned(&p, 90.0, [0.0, 0.0], "op").unwrap(), json!({"kind": "pocket", "x": -17, "y": 10, "width": 12, "height": 30}));
        assert_eq!(mirrored(&p, "x", 50.0, "op").unwrap()["x"], 60);
        assert!(turned(&p, 45.0, [0.0, 0.0], "op").is_err());
        assert_eq!(mirrored(&json!({"kind": "keyhole", "x": 1, "y": 0, "angle": 30}), "x", 0.0, "op").unwrap()["angle"], 150);
    }

    #[test]
    fn rows_circles_and_a_mirror() {
        let grid = expand(&[json!({"kind": "circle", "x": 5, "y": 5, "diameter": 6, "repeat": {"columns": 3, "rows": 2, "dx": 10, "dy": 20}})], "operations").unwrap();
        assert_eq!(grid.len(), 6);
        assert_eq!((&grid[5]["x"], &grid[5]["y"], grid[5].get("repeat")), (&json!(25), &json!(25), None));
        let ring = expand(&[json!({"kind": "circle", "x": 40, "y": 0, "diameter": 6, "repeat": {"count": 4, "cx": 0, "cy": 0}})], "operations").unwrap();
        assert_eq!((&ring[1]["x"], &ring[1]["y"], &ring[2]["x"]), (&json!(0), &json!(40), &json!(-40)));
        let both = expand(&[json!({"kind": "circle", "x": 40, "y": 0, "diameter": 6, "mirror": {"axis": "x", "at": 50}})], "operations").unwrap();
        assert_eq!((both.len(), &both[1]["x"]), (2, &json!(60)));
        for bad in [json!({"columns": 3}), json!({"count": 3}), json!({"columns": 0, "dx": 1}), json!({"count": 3, "cx": 40, "cy": 0})] {
            assert!(expand(&[json!({"kind": "circle", "x": 40, "y": 0, "diameter": 6, "repeat": bad})], "operations").is_err(), "{bad}");
        }
    }
}
