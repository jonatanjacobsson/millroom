//! STL extents, and the plate solid of generate_model.
use crate::util::write;
use millroom_py::{repr_str, round, value, Num, Res};
use serde_json::{json, Value};
use std::path::Path;

pub fn parse(raw: &[u8]) -> Res<Value> {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    let mut count = 0usize;
    let mut add = |p: [f64; 3]| {
        for i in 0..3 {
            low[i] = low[i].min(p[i]);
            high[i] = high[i].max(p[i]);
        }
        count += 1;
    };
    let head = raw[..raw.len().min(2048)].to_ascii_lowercase();
    if head.starts_with(b"solid") && head.windows(5).any(|w| w == b"facet") {
        for line in String::from_utf8_lossy(raw).lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() == 4 && parts[0].eq_ignore_ascii_case("vertex") {
                let mut p = [0.0; 3];
                for (v, text) in p.iter_mut().zip(&parts[1..]) {
                    match text.parse::<f64>() {
                        Ok(n) if n.is_finite() => *v = n,
                        _ => return value(format!("could not convert string to float: {}", repr_str(text))),
                    }
                }
                add(p);
            }
        }
    } else {
        if raw.len() < 84 {
            return value("STL is too short");
        }
        let n = u32::from_le_bytes([raw[80], raw[81], raw[82], raw[83]]) as usize;
        if n > 2_000_000 || 84 + n * 50 > raw.len() {
            return value("Binary STL triangle count is invalid");
        }
        for facet in raw[84..84 + n * 50].as_chunks::<50>().0 {
            for corner in facet[12..48].as_chunks::<12>().0 {
                let at = |i: usize| f32::from_le_bytes([corner[i], corner[i + 1], corner[i + 2], corner[i + 3]]) as f64;
                let p = [at(0), at(4), at(8)];
                if !p.iter().all(|v| v.is_finite()) {
                    return value("Binary STL has a coordinate that is not a number");
                }
                add(p);
            }
        }
    }
    if count == 0 {
        return value("STL has no vertices");
    }
    let r = |v: f64| round(v, 4);
    Ok(json!({
        "triangles": count / 3,
        "vertices": count,
        "bounds_mm": [r(low[0]), r(low[1]), r(low[2]), r(high[0]), r(high[1]), r(high[2])],
        "extents_mm": [r(high[0] - low[0]), r(high[1] - low[1]), r(high[2] - low[2])],
    }))
}

pub fn write_plate(path: &Path, s: &[Num; 6], name: &str) -> Res<()> {
    // Corner numbers: bit 0 is X, bit 1 is Y, bit 2 is Z.
    let faces = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
    let mut lines = vec![format!("solid {name}")];
    for [a, b, c, d] in faces {
        for triangle in [[a, b, c], [a, c, d]] {
            lines.push("  facet normal 0 0 0".into());
            lines.push("    outer loop".into());
            for v in triangle {
                let at = |axis: usize| s[if v >> axis & 1 == 1 { axis + 3 } else { axis }];
                lines.push(format!("      vertex {} {} {}", at(0), at(1), at(2)));
            }
            lines.push("    endloop".into());
            lines.push("  endfacet".into());
        }
    }
    lines.push(format!("endsolid {name}\n"));
    write(path, lines.join("\n"))
}
