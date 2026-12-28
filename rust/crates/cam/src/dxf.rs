//! Outlines of a DXF drawing saved as text: lines, arcs, circles, polylines, ellipses and splines.
use crate::flat::{area, bounds, dist, inside, opt, simplify, Ring, P2};
use serde_json::Value;
use std::f64::consts::{PI, TAU};

/// Ends closer than this belong together, mm.
const MEET: f64 = 0.02;
const CHORD: f64 = 0.004;
/// Notes on a drawing. They cut nothing.
const NOTES: [&str; 13] = ["TEXT", "MTEXT", "DIMENSION", "LEADER", "MULTILEADER", "HATCH", "POINT", "VIEWPORT", "ATTDEF", "ATTRIB", "TOLERANCE", "ARC_DIMENSION", "SEQEND"];

struct Entity<'a> {
    kind: &'a str,
    codes: Vec<(i32, &'a str)>,
}

impl Entity<'_> {
    fn text(&self, code: i32) -> Option<&str> {
        self.codes.iter().find(|c| c.0 == code).map(|c| c.1)
    }
    fn num(&self, code: i32) -> Option<f64> {
        self.text(code).and_then(|t| t.parse().ok()).filter(|n: &f64| n.is_finite())
    }
    fn need(&self, code: i32) -> Result<f64, String> {
        self.num(code).ok_or(format!("a {} without a number for code {code}", self.kind))
    }
    fn all(&self, code: i32) -> Vec<f64> {
        self.codes.iter().filter(|c| c.0 == code).filter_map(|c| c.1.parse().ok()).filter(|n: &f64| n.is_finite()).collect()
    }
    fn points(&self, x: i32, y: i32) -> Vec<P2> {
        self.all(x).into_iter().zip(self.all(y)).map(|(x, y)| [x, y]).collect()
    }
}

fn steps(r: f64, turn: f64) -> usize {
    let each = 2.0 * (1.0 - (CHORD / r.abs().max(1e-9)).min(0.5)).acos();
    ((turn.abs() / each).ceil() as usize).clamp(2, 4000)
}

fn round(c: P2, r: f64, from: f64, turn: f64, unit: f64) -> Vec<P2> {
    let n = steps(r * unit, turn);
    (0..=n).map(|i| (from + turn * i as f64 / n as f64).sin_cos()).map(|(s, k)| [c[0] + r * k, c[1] + r * s]).collect()
}

/// Polyline corners with their bulge, the tangent of a quarter of the turn.
fn polyline(p: &[(P2, f64)], closed: bool, unit: f64) -> Vec<P2> {
    let mut out: Vec<P2> = p.first().map(|f| f.0).into_iter().collect();
    for i in 0..p.len() - usize::from(!closed) {
        let ((a, bulge), (b, _)) = (p[i], p[(i + 1) % p.len()]);
        let l = dist(a, b);
        if bulge.abs() > 1e-9 && l > 1e-12 {
            let turn = 4.0 * bulge.atan();
            let h = l / 2.0 / (turn / 2.0).tan();
            let c = [(a[0] + b[0]) / 2.0 - h * (b[1] - a[1]) / l, (a[1] + b[1]) / 2.0 + h * (b[0] - a[0]) / l];
            let arc = round(c, dist(c, a), (a[1] - c[1]).atan2(a[0] - c[0]), turn, unit);
            out.extend(&arc[1..arc.len() - 1]);
        }
        out.push(b);
    }
    out
}

/// A rational spline by de Boor's rule.
fn spline(e: &Entity, unit: f64) -> Result<Vec<P2>, String> {
    let control = e.points(10, 20);
    if control.is_empty() {
        return Err("a SPLINE has only fit points: explode it to a polyline first".into());
    }
    let k = e.need(71)? as usize;
    let knots = e.all(40);
    let mut w = e.all(41);
    if w.len() != control.len() {
        w = vec![1.0; control.len()];
    }
    if k == 0 || k > 12 || control.len() <= k || knots.len() != control.len() + k + 1 || knots.windows(2).any(|w| w[1] < w[0]) {
        return Err("a SPLINE whose knots do not match its points".into());
    }
    let at = |t: f64, s: usize| -> P2 {
        let mut d: Vec<[f64; 3]> = (0..=k).map(|j| j + s - k).map(|i| [control[i][0] * w[i], control[i][1] * w[i], w[i]]).collect();
        for r in 1..=k {
            for j in (r..=k).rev() {
                let i = j + s - k;
                let span = knots[i + k + 1 - r] - knots[i];
                let a = if span > 0.0 { (t - knots[i]) / span } else { 0.0 };
                d[j] = [0, 1, 2].map(|c| (1.0 - a) * d[j - 1][c] + a * d[j][c]);
            }
        }
        [d[k][0] / d[k][2], d[k][1] / d[k][2]]
    };
    let mut out = vec![];
    for s in k..control.len() {
        let (a, b) = (knots[s], knots[s + 1]);
        if b > a {
            let long: f64 = control[s - k..=s].windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() * unit;
            let n = (long * 4.0).ceil().clamp(16.0, 2000.0) as usize;
            out.extend((usize::from(!out.is_empty())..=n).map(|i| at(a + (b - a) * i as f64 / n as f64, s)));
        }
    }
    Ok(simplify(&out, CHORD / unit))
}

fn ellipse(e: &Entity, unit: f64) -> Result<Vec<P2>, String> {
    let (c, a) = ([e.need(10)?, e.need(20)?], [e.need(11)?, e.need(21)?]);
    let ratio = e.need(40)? * if e.num(230).unwrap_or(1.0) < 0.0 { -1.0 } else { 1.0 };
    let (from, mut to) = (e.num(41).unwrap_or(0.0), e.num(42).unwrap_or(TAU));
    if to <= from {
        to += TAU;
    }
    let n = steps(a[0].hypot(a[1]) * unit, to - from);
    Ok((0..=n)
        .map(|i| (from + (to - from) * i as f64 / n as f64).sin_cos())
        .map(|(s, k)| [c[0] + a[0] * k - a[1] * ratio * s, c[1] + a[1] * k + a[0] * ratio * s])
        .collect())
}

fn pairs(text: &str) -> Result<Vec<(i32, &str)>, String> {
    if text.starts_with("AutoCAD Binary DXF") {
        return Err("is a binary DXF: save it as text (ASCII)".into());
    }
    let lines: Vec<&str> = text.lines().collect();
    lines.chunks_exact(2).map(|p| p[0].trim().parse().map(|c| (c, p[1].trim()))).collect::<Result<_, _>>().map_err(|_| "is not a DXF file: pass the text of the file".into())
}

fn unit_of(codes: &[(i32, &str)]) -> Result<f64, String> {
    let Some(i) = codes.iter().position(|c| *c == (9, "$INSUNITS")) else { return Ok(1.0) };
    match codes.get(i + 1).map_or("0", |c| c.1) {
        "0" | "4" => Ok(1.0),
        "1" => Ok(25.4),
        "2" => Ok(304.8),
        "5" => Ok(10.0),
        "6" => Ok(1000.0),
        n => Err(format!("has unit number {n}: save it in mm")),
    }
}

/// Every line of the drawing in its own units, with one unit in mm.
fn read(v: &Value) -> Result<(Vec<Vec<P2>>, f64), String> {
    let text = v["dxf"].as_str().ok_or(" must be the text of the file")?;
    if text.len() > 8_000_000 {
        return Err(" is too large".into());
    }
    let codes = pairs(text.trim_start_matches('\u{feff}')).map_err(|e| format!(" {e}"))?;
    let unit = unit_of(&codes).map_err(|e| format!(" {e}"))?;
    let layers: Option<Vec<&str>> = match v.get("layer") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(vec![s]),
        Some(Value::Array(a)) => Some(a.iter().filter_map(Value::as_str).collect()),
        Some(_) => return Err(": layer must be a name or a list of names".into()),
    };
    let start = codes.windows(2).position(|w| w[0] == (0, "SECTION") && w[1] == (2, "ENTITIES")).ok_or(" has no drawing in it (no ENTITIES)")?;
    let mut entities: Vec<Entity> = vec![];
    for (code, text) in &codes[start + 2..] {
        if *code == 0 {
            if *text == "ENDSEC" {
                break;
            }
            entities.push(Entity { kind: text, codes: vec![] });
        } else if let Some(e) = entities.last_mut() {
            e.codes.push((*code, text));
        }
    }
    let mut names: Vec<&str> = vec![];
    let mut out: Vec<Vec<P2>> = vec![];
    let mut open: Option<(Vec<(P2, f64)>, bool, bool)> = None;
    for e in &entities {
        if let Some((p, closed, flip)) = open.as_mut() {
            if e.kind == "VERTEX" {
                // 16 marks the frame of a curve-fitted line, which is not on it
                if e.num(70).unwrap_or(0.0) as i32 & 16 == 0 {
                    p.push(([e.need(10).map_err(|e| format!(": {e}"))?, e.need(20).map_err(|e| format!(": {e}"))?], e.num(42).unwrap_or(0.0)));
                }
                continue;
            }
            let mut line = polyline(p, *closed, unit);
            if *flip {
                line.iter_mut().for_each(|p| p[0] = -p[0]);
            }
            out.push(line);
            open = None;
        }
        let layer = e.text(8).unwrap_or("0");
        if e.num(67) == Some(1.0) || NOTES.contains(&e.kind) {
            continue;
        }
        if !names.contains(&layer) {
            names.push(layer);
        }
        if layers.as_ref().is_some_and(|l| !l.iter().any(|n| n.eq_ignore_ascii_case(layer))) {
            continue;
        }
        // drawn from below: X counts the other way for these kinds
        let flip = e.num(230).unwrap_or(1.0) < 0.0 && matches!(e.kind, "ARC" | "CIRCLE" | "LWPOLYLINE" | "POLYLINE");
        let mut line = match e.kind {
            "LINE" => (|| Ok(vec![[e.need(10)?, e.need(20)?], [e.need(11)?, e.need(21)?]]))(),
            "CIRCLE" => (|| Ok(round([e.need(10)?, e.need(20)?], e.need(40)?, 0.0, TAU, unit)))(),
            "ARC" => (|| {
                let (a, mut b) = (e.need(50)?, e.need(51)?);
                while b <= a {
                    b += 360.0;
                }
                Ok(round([e.need(10)?, e.need(20)?], e.need(40)?, a * PI / 180.0, (b - a) * PI / 180.0, unit))
            })(),
            "LWPOLYLINE" => {
                let mut p: Vec<(P2, f64)> = vec![];
                for (code, t) in &e.codes {
                    let n = t.parse::<f64>().ok().filter(|n| n.is_finite());
                    match (code, n, p.last_mut()) {
                        (10, Some(n), _) => p.push(([n, 0.0], 0.0)),
                        (20, Some(n), Some(q)) => q.0[1] = n,
                        (42, Some(n), Some(q)) => q.1 = n,
                        _ => {}
                    }
                }
                Ok(polyline(&p, e.num(70).unwrap_or(0.0) as i32 & 1 == 1, unit))
            }
            "POLYLINE" => {
                open = Some((vec![], e.num(70).unwrap_or(0.0) as i32 & 1 == 1, flip));
                continue;
            }
            "ELLIPSE" => ellipse(e, unit),
            "SPLINE" => spline(e, unit),
            "INSERT" => Err("has blocks: explode them first".to_string()),
            k => Err(format!("has a {k}, which cannot be cut. Take it away, or name the layers to cut in layer")),
        }
        .map_err(|e| format!(": the drawing {e}"))?;
        if flip {
            line.iter_mut().for_each(|p| p[0] = -p[0]);
        }
        out.push(line);
    }
    if let Some((p, closed, _)) = open {
        out.push(polyline(&p, closed, unit));
    }
    out.retain(|l| l.len() > 1);
    if out.is_empty() {
        return Err(format!(" has nothing to cut{}", if layers.is_some() { format!(" on that layer. Its layers are {}", names.join(", ")) } else { String::new() }));
    }
    Ok((out, unit))
}

/// Joins lines whose ends meet. The same line drawn twice counts once.
fn join(mut lines: Vec<Vec<P2>>, meet: f64) -> Vec<Vec<P2>> {
    let same = |a: &Vec<P2>, b: &Vec<P2>| {
        let half = |l: &Vec<P2>| l[l.len() / 2];
        a.len() == b.len()
            && dist(half(a), half(b)) < meet
            && (dist(a[0], b[0]) < meet && dist(a[a.len() - 1], b[b.len() - 1]) < meet || a.len() == 2 && dist(a[0], b[1]) < meet && dist(a[1], b[0]) < meet)
    };
    let mut one: Vec<Vec<P2>> = vec![];
    for l in lines.drain(..) {
        // two points have no middle one: their ends say it all
        if !one.iter().any(|o| if l.len() == 2 && o.len() == 2 { (dist(o[0], l[0]) < meet && dist(o[1], l[1]) < meet) || (dist(o[0], l[1]) < meet && dist(o[1], l[0]) < meet) } else { same(o, &l) }) {
            one.push(l);
        }
    }
    let ends = |l: &Vec<P2>| (l[0], l[l.len() - 1]);
    let mut out = vec![];
    while let Some(mut l) = one.pop() {
        loop {
            let (a, b) = ends(&l);
            if l.len() > 2 && dist(a, b) < meet {
                break;
            }
            let next = |p: P2| one.iter().enumerate().filter(|(_, o)| !(o.len() > 2 && dist(o[0], o[o.len() - 1]) < meet)).map(|(i, o)| (dist(p, o[0]).min(dist(p, o[o.len() - 1])), i)).min_by(|x, y| x.0.total_cmp(&y.0)).filter(|x| x.0 < meet).map(|x| x.1);
            let i = match next(b) {
                Some(i) => i,
                None => {
                    l.reverse();
                    match next(a) {
                        Some(i) => i,
                        None => break,
                    }
                }
            };
            let mut o = one.swap_remove(i);
            let end = l[l.len() - 1];
            if dist(end, o[0]) > dist(end, o[o.len() - 1]) {
                o.reverse();
            }
            l.extend(o.into_iter().skip(1));
        }
        out.push(l);
    }
    out.reverse();
    out
}

/// Every line, placed on the board: closed ones end where they start.
pub fn lines(v: &Value, at: &str) -> Result<Vec<Vec<P2>>, String> {
    let (raw, unit) = read(v).map_err(|e| format!("{at}.dxf{e}"))?;
    let mut all = join(raw, MEET / unit);
    let b = bounds(std::slice::from_ref(&all));
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let k = match (opt(v, "scale", at)?, opt(v, "width", at)?, opt(v, "height", at)?) {
        (Some(k), _, _) => k * unit,
        (_, Some(x), Some(y)) => (x / w).min(y / h),
        (_, Some(x), _) => x / w,
        (_, _, Some(y)) => y / h,
        _ => unit,
    };
    if !(k.is_finite() && k > 0.0) {
        return Err(format!("{at}: the size of the drawing must be above 0"));
    }
    let (x, y) = (opt(v, "x", at)?.unwrap_or(0.0), opt(v, "y", at)?.unwrap_or(0.0));
    all.iter_mut().flatten().for_each(|p| *p = [x + (p[0] - b[0]) * k, y + (p[1] - b[1]) * k]);
    Ok(all)
}

/// The closed outlines. One inside another is a hole in it, whichever way it was drawn.
pub fn contours(v: &Value, at: &str) -> Result<Vec<Ring>, String> {
    let mut rings: Vec<Ring> = vec![];
    for mut l in lines(v, at)? {
        let (a, b) = (l[0], l[l.len() - 1]);
        let gap = dist(a, b);
        if l.len() < 4 || gap > 0.1 {
            return Err(format!(
                "{at}.dxf has a line that does not close: from X{:.2} Y{:.2} to X{:.2} Y{:.2}. Close it in the drawing, name the layer to cut in layer, or use engrave to follow it",
                a[0], a[1], b[0], b[1]
            ));
        }
        l.pop();
        rings.push(l);
    }
    let deep: Vec<bool> = (0..rings.len())
        .map(|i| (0..rings.len()).filter(|j| *j != i && area(&rings[*j]).abs() > area(&rings[i]).abs() && inside(rings[i][0], &[vec![rings[*j].clone()]])).count() % 2 == 1)
        .collect();
    for (r, hole) in rings.iter_mut().zip(deep) {
        if (area(r) < 0.0) != hole {
            r.reverse();
        }
    }
    Ok(rings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flat::{size, union};
    use serde_json::json;

    fn file(units: u8, body: &str) -> String {
        format!("0 SECTION 2 HEADER 9 $INSUNITS 70 {units} 0 ENDSEC 0 SECTION 2 ENTITIES {body} 0 ENDSEC 0 EOF").replace(' ', "\n")
    }
    fn cut(body: &str) -> Result<(f64, [f64; 4]), String> {
        let c = contours(&json!({"dxf": file(4, body)}), "op")?;
        let b = bounds(std::slice::from_ref(&c));
        Ok((size(&union(c)), b))
    }

    #[test]
    fn every_kind_of_line() {
        // a square of loose lines, one of them drawn backwards and one twice, with a round hole
        let square = "0 LINE 8 a 10 0 20 0 11 40 21 0 0 LINE 8 a 10 40 20 40 11 40 21 0 0 LINE 8 a 10 40 20 40 11 0 21 40 0 LINE 8 a 10 0 20 40 11 0 21 0 0 LINE 8 a 10 0 20 0 11 0 21 40";
        let (a, b) = cut(&format!("{square} 0 CIRCLE 8 a 10 20 20 20 40 5 0 TEXT 8 t 10 0 20 0 1 hej")).unwrap();
        assert!((a - 1600.0 + PI * 25.0).abs() < 0.3 && b == [0.0, 0.0, 40.0, 40.0], "{a} {b:?}");
        // a slot with bulges, as both kinds of polyline
        for body in [
            "0 LWPOLYLINE 8 a 90 4 70 1 10 0 20 0 10 20 20 0 42 1 10 20 20 10 10 0 20 10 42 1",
            "0 POLYLINE 8 a 70 1 0 VERTEX 10 0 20 0 0 VERTEX 10 20 20 0 42 1 0 VERTEX 10 20 20 10 0 VERTEX 10 0 20 10 42 1 0 SEQEND",
        ] {
            let (a, b) = cut(body).unwrap();
            assert!((a - 200.0 - PI * 25.0).abs() < 0.2 && (b[2] - b[0] - 30.0).abs() < 0.01, "{a} {b:?}");
        }
        // two arcs over 0 degrees, an ellipse, and a circle as a rational spline
        let (a, _) = cut("0 ARC 8 a 10 0 20 0 40 10 50 270 51 90 0 ARC 8 a 10 0 20 0 40 10 50 90 51 270").unwrap();
        assert!((a - PI * 100.0).abs() < 0.3, "{a}");
        let (a, _) = cut("0 ELLIPSE 8 a 10 0 20 0 11 20 21 0 40 0.5 41 0 42 6.283185307179586").unwrap();
        assert!((a - PI * 200.0).abs() < 0.4, "{a}");
        let (r, w) = ("0.7071067811865476", 10);
        let knots: String = [0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 4].map(|k| format!("40 {k} ")).concat();
        let weights: String = (0..9).map(|i| format!("41 {} ", if i % 2 == 1 { r } else { "1" })).collect();
        let p: String = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0)].map(|(x, y)| format!("10 {} 20 {} ", x * w, y * w)).concat();
        let (a, _) = cut(format!("0 SPLINE 8 a 71 2 {knots}{weights}{p}").trim()).unwrap();
        assert!((a - PI * 100.0).abs() < 0.4, "{a}");
    }

    #[test]
    fn size_layers_and_words() {
        let two = "0 CIRCLE 8 cut 10 5 20 5 40 1 0 LINE 8 fold 10 0 20 0 11 9 21 0";
        let c = contours(&json!({"dxf": file(1, two), "layer": "CUT", "x": 3}), "op").unwrap();
        let b = bounds(&[c]);
        assert!((b[2] - b[0] - 50.8).abs() < 0.02 && (b[0] - 3.0).abs() < 1e-9, "{b:?}");
        assert_eq!(lines(&json!({"dxf": file(4, two)}), "op").unwrap().len(), 2);
        let refuse = |v: Value| contours(&v, "op").unwrap_err();
        assert!(refuse(json!({"dxf": file(4, two)})).contains("does not close"));
        assert!(refuse(json!({"dxf": file(4, two), "layer": "x"})).contains("cut, fold"));
        assert!(refuse(json!({"dxf": file(4, "0 INSERT 8 a 2 b")})).contains("explode"));
        assert!(refuse(json!({"dxf": "del.dxf"})).contains("no drawing"));
        assert!(refuse(json!({"dxf": "a\nb\n"})).contains("not a DXF"));
        assert!(refuse(json!({"dxf": file(4, "0 SPLINE 8 a 71 3 40 0 10 1 20 1")})).contains("knots"));
        assert!(refuse(json!({"dxf": file(4, "0 3DSOLID 8 a")})).contains("3DSOLID"));
    }
}
