//! Meshes of the untouched blank, for the first frame of the stock animation.
use millroom_geom::Section;
use serde_json::{json, Value};
use std::f64::consts::TAU;

const SIDES: usize = 48;

pub fn box_mesh(s: &[f64; 6]) -> Value {
    let [x0, y0, z0, x1, y1, z1] = *s;
    let corners = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    let faces = [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]];
    let positions: Vec<f64> = faces.iter().flatten().flat_map(|i| corners[*i]).collect();
    let indices: Vec<usize> = (0..faces.len()).flat_map(|f| [0, 1, 2, 0, 2, 3].map(|i| 4 * f + i)).collect();
    json!({"positions": positions, "indices": indices})
}

/// The bar on the A axis: its outside, without the hole of a pipe.
pub fn bar_mesh(s: &[f64; 6], section: &Section) -> Value {
    let mut own = *s;
    own[0] += section.tenon.map_or(0.0, |t| t[2].min(s[3] - s[0]));
    let mut mesh = match section.flat {
        Some([w, h]) => box_mesh(&[own[0], -w, -h, s[3], w, h]),
        None => cylinder_mesh(&own),
    };
    if let Some([w, h, _]) = section.tenon {
        let end = box_mesh(&[s[0], -w, -h, own[0], w, h]);
        let list = |m: &Value, k: &str| m[k].as_array().cloned().unwrap_or_default();
        let from = (list(&mesh, "positions").len() / 3) as u64;
        let (mut positions, mut indices) = (list(&mesh, "positions"), list(&mesh, "indices"));
        positions.extend(list(&end, "positions"));
        indices.extend(list(&end, "indices").iter().filter_map(Value::as_u64).map(|i| (i + from).into()));
        mesh = json!({"positions": positions, "indices": indices});
    }
    mesh
}

pub fn cylinder_mesh(s: &[f64; 6]) -> Value {
    let (x0, x1, radius) = (s[0], s[3], s[4]);
    let mut positions = Vec::with_capacity(6 * SIDES + 6);
    for i in 0..SIDES {
        let a = TAU * i as f64 / SIDES as f64;
        let (y, z) = (radius * a.cos(), radius * a.sin());
        positions.extend([x0, y, z, x1, y, z]);
    }
    positions.extend([x0, 0.0, 0.0, x1, 0.0, 0.0]);
    let (c0, c1) = (2 * SIDES, 2 * SIDES + 1);
    let mut indices = Vec::with_capacity(12 * SIDES);
    for i in 0..SIDES {
        let (a0, a1) = (2 * i, 2 * i + 1);
        let (b0, b1) = (2 * ((i + 1) % SIDES), 2 * ((i + 1) % SIDES) + 1);
        indices.extend([a0, b1, a1, a0, b0, b1, c0, b0, a0, c1, a1, b1]);
    }
    json!({"positions": positions, "indices": indices})
}

pub fn volume(s: &[f64; 6]) -> f64 {
    (s[3] - s[0]) * (s[4] - s[1]) * (s[5] - s[2])
}
