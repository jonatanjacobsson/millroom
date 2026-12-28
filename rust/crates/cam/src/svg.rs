//! Path data of an SVG drawing (the `d` of a path), or a drawing whose paths have no transform.
use crate::flat::{bounds, opt, Ring, P2};
use crate::font::Pen;
use serde_json::Value;

fn tokens(d: &str) -> Result<Vec<Result<f64, char>>, String> {
    let b = d.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() || c == b',' {
            i += 1;
        } else if c.is_ascii_alphabetic() {
            out.push(Err(c as char));
            i += 1;
        } else {
            // a flag of an arc may stand without a separator, so "10" inside flags is read by the caller
            let from = i;
            if b[i] == b'-' || b[i] == b'+' {
                i += 1;
            }
            let (mut dot, mut any) = (false, false);
            while i < b.len() {
                match b[i] {
                    b'0'..=b'9' => any = true,
                    b'.' if !dot => dot = true,
                    b'e' | b'E' if any => {
                        if i + 1 < b.len() && (b[i + 1] == b'-' || b[i + 1] == b'+') {
                            i += 1;
                        }
                    }
                    _ => break,
                }
                i += 1;
            }
            let n = d.get(from..i).and_then(|t| t.parse::<f64>().ok()).filter(|n| n.is_finite());
            out.push(Ok(n.ok_or("the svg path has something that is not a number")?));
        }
    }
    Ok(out)
}

fn arc(pen: &mut Pen, from: P2, r: P2, turn: f64, large: bool, sweep: bool, to: P2) {
    let (mut rx, mut ry) = (r[0].abs(), r[1].abs());
    if rx < 1e-9 || ry < 1e-9 || from == to {
        return pen.push(to);
    }
    let (s, c) = turn.to_radians().sin_cos();
    let h = [(from[0] - to[0]) / 2.0, (from[1] - to[1]) / 2.0];
    let p = [c * h[0] + s * h[1], -s * h[0] + c * h[1]];
    let grow = (p[0] / rx).powi(2) + (p[1] / ry).powi(2);
    if grow > 1.0 {
        rx *= grow.sqrt();
        ry *= grow.sqrt();
    }
    let below = (rx * p[1]).powi(2) + (ry * p[0]).powi(2);
    let k = (((rx * ry).powi(2) - below) / below).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let q = [k * rx * p[1] / ry, -k * ry * p[0] / rx];
    let m = [c * q[0] - s * q[1] + (from[0] + to[0]) / 2.0, s * q[0] + c * q[1] + (from[1] + to[1]) / 2.0];
    let a0 = ((p[1] - q[1]) / ry).atan2((p[0] - q[0]) / rx);
    let mut da = ((-p[1] - q[1]) / ry).atan2((-p[0] - q[0]) / rx) - a0;
    if sweep && da < 0.0 {
        da += std::f64::consts::TAU;
    } else if !sweep && da > 0.0 {
        da -= std::f64::consts::TAU;
    }
    let n = (da.abs() / 0.05).ceil().max(1.0) as usize;
    for i in 1..n {
        let (sa, ca) = (a0 + da * i as f64 / n as f64).sin_cos();
        pen.push([m[0] + c * rx * ca - s * ry * sa, m[1] + s * rx * ca + c * ry * sa]);
    }
    pen.push(to);
}

fn path(d: &str, pen: &mut Pen) -> Result<(), String> {
    let t = tokens(d)?;
    let mut i = 0;
    let (mut at, mut first, mut last) = ([0.0, 0.0], [0.0, 0.0], [0.0, 0.0]);
    let mut cmd = ' ';
    let mut before = ' ';
    while i < t.len() {
        if let Err(c) = t[i] {
            cmd = c;
            i += 1;
        } else if matches!(cmd, 'z' | 'Z' | ' ') {
            return Err("the svg path must start with a command".into());
        }
        let count = match cmd.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            'Z' => 0,
            c => return Err(format!("the svg path has an unknown command {c}")),
        };
        let mut n = [0.0; 7];
        for v in n.iter_mut().take(count) {
            *v = t.get(i).and_then(|x| x.as_ref().ok()).copied().ok_or("the svg path ends too early")?;
            i += 1;
        }
        let rel = cmd.is_ascii_lowercase();
        let o = if rel { at } else { [0.0, 0.0] };
        let p = |k: usize| [n[k] + o[0], n[k + 1] + o[1]];
        let mirror = |yes: bool| if yes { [2.0 * at[0] - last[0], 2.0 * at[1] - last[1]] } else { at };
        let up = cmd.to_ascii_uppercase();
        let to;
        let mut handle = at;
        match up {
            'M' => {
                to = p(0);
                first = to;
                pen.start(to);
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => to = p(0),
            'H' => to = [n[0] + o[0], at[1]],
            'V' => to = [at[0], n[0] + o[1]],
            'C' => {
                (handle, to) = (p(2), p(4));
                pen.cubic(p(0), handle, to);
            }
            'S' => {
                (handle, to) = (p(0), p(2));
                pen.cubic(mirror(matches!(before, 'C' | 'S')), handle, to);
            }
            'Q' => {
                (handle, to) = (p(0), p(2));
                pen.quad(handle, to);
            }
            'T' => {
                handle = mirror(matches!(before, 'Q' | 'T'));
                to = p(0);
                pen.quad(handle, to);
            }
            'A' => {
                to = p(5);
                arc(pen, at, [n[0], n[1]], n[2], n[3] != 0.0, n[4] != 0.0, to);
            }
            _ => to = first,
        }
        if matches!(up, 'L' | 'H' | 'V') {
            pen.push(to);
        }
        if up == 'Z' && i < t.len() && !matches!(t[i], Err('m' | 'M')) {
            pen.start(first);
        }
        last = if matches!(up, 'C' | 'S' | 'Q' | 'T') { handle } else { to };
        at = to;
        before = up;
    }
    Ok(())
}

/// The drawing with its lower left corner at `x`, `y`, as wide as `width` (or as high as `height`), or
/// scaled by `scale`; one unit is one mm otherwise.
pub fn contours(v: &Value, at: &str) -> Result<Vec<Ring>, String> {
    let text = v["svg"].as_str().ok_or(format!("{at}.svg must be text"))?;
    if text.len() > 2_000_000 {
        return Err(format!("{at}.svg is too large"));
    }
    let mut pen = Pen::new(1.0, 0.0, 0.0);
    if text.contains('<') {
        if text.contains("transform=") {
            return Err(format!("{at}.svg has transforms: save it with plain paths first"));
        }
        let mut found = 0;
        for part in text.split("<path").skip(1) {
            let tag = part.split('>').next().unwrap_or("");
            let Some(d) = tag.split(" d=\"").nth(1).and_then(|d| d.split('"').next()) else { continue };
            path(d, &mut pen).map_err(|e| format!("{at}: {e}"))?;
            found += 1;
        }
        if found == 0 {
            return Err(format!("{at}.svg has no path: turn shapes and text into paths first"));
        }
    } else {
        path(text, &mut pen).map_err(|e| format!("{at}: {e}"))?;
    }
    let mut rings = pen.done();
    if rings.is_empty() {
        return Err(format!("{at}.svg encloses no area"));
    }
    let b = bounds(&[rings.clone()]);
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let k = match (opt(v, "scale", at)?, opt(v, "width", at)?, opt(v, "height", at)?) {
        (Some(k), _, _) => k,
        (_, Some(x), Some(y)) => (x / w).min(y / h),
        (_, Some(x), _) => x / w,
        (_, _, Some(y)) => y / h,
        _ => 1.0,
    };
    if !(k.is_finite() && k > 0.0) {
        return Err(format!("{at}: the size of the drawing must be above 0"));
    }
    let (x, y) = (opt(v, "x", at)?.unwrap_or(0.0), opt(v, "y", at)?.unwrap_or(0.0));
    // an SVG counts Y downwards
    rings.iter_mut().flatten().for_each(|p| *p = [x + (p[0] - b[0]) * k, y + (b[3] - p[1]) * k]);
    Ok(rings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flat::{area, union};
    use serde_json::json;

    #[test]
    fn arcs_and_curves() {
        let two = "M0,5 A5,5 0 1 0 10,5 A5 5 0 1 0 0 5 Z";
        let r = contours(&json!({"svg": two, "width": 20, "x": 3, "y": 4}), "op").unwrap();
        let a: f64 = union(r.clone()).iter().flatten().map(|r| area(r)).sum();
        assert!((a - std::f64::consts::PI * 100.0).abs() < 1.0, "{a}");
        let b = bounds(&[r]);
        assert!((b[0] - 3.0).abs() < 1e-9 && (b[1] - 4.0).abs() < 1e-9 && (b[2] - 23.0).abs() < 1e-9);
        let c = contours(&json!({"svg": "<svg><path fill=\"red\" d=\"m0 0h10v5h-10z\"/></svg>"}), "op").unwrap();
        assert!((area(&c[0]).abs() - 50.0).abs() < 1e-9);
        for bad in ["M0 0 L", "5 5", "M0 0 X", "<svg><g transform=\"scale(2)\"/></svg>", ""] {
            assert!(contours(&json!({"svg": bad}), "op").is_err(), "{bad}");
        }
    }
}
