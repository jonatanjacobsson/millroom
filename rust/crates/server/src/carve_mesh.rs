//! Meshes of the model loop: the design from its STL, and closed meshes of the remaining stock for the part check.
use crate::util::read;
use base64::Engine;
use millroom_model::mesh::{binary_stl, Mesh, Tri};
use millroom_model::np::{self, P3};
use millroom_py::{value, Res};
use serde_json::Value;
use std::path::Path;

/// Stage deviations use every 4th ring and every 4th ray of the radial surface.
const RING_STRIDE: usize = 4;
const RAY_STRIDE: usize = 4;
/// Nodes of the grid solid that a planar part check uses.
pub const CHECK_NODES: f64 = 50000.0;

/// Binary STL to a mesh with shared vertices.
pub fn read_stl(path: &Path) -> Res<Mesh> {
    let raw = read(path)?;
    if raw.len() < 84 {
        return value("Not a binary STL");
    }
    let Some(triangles) = binary_stl(&raw) else {
        return value("Not a binary STL (size does not match the triangle count)");
    };
    drop(raw);
    let corners: Vec<P3> = triangles.into_iter().flatten().collect();
    if !corners.iter().flatten().all(|v| v.is_finite()) {
        return value("STL has non-finite coordinates");
    }
    let unique = np::unique(&corners);
    Ok(Mesh {
        positions: unique.first.iter().map(|i| corners[*i]).collect(),
        faces: unique.inverse.as_chunks::<3>().0.to_vec(),
    })
}

fn edges(faces: &[Tri]) -> impl Iterator<Item = [usize; 2]> + '_ {
    (0..3).flat_map(move |k| faces.iter().map(move |f| [f[k], f[(k + 1) % 3]]))
}

pub fn check_closed(mesh: &Mesh) -> Res<()> {
    let mut all: Vec<[usize; 2]> = edges(&mesh.faces).map(|[a, b]| [a.min(b), a.max(b)]).collect();
    all.sort_unstable();
    if all.chunk_by(|a, b| a == b).any(|same| same.len() != 2) {
        return value("Model is not a closed mesh (an edge is not shared by exactly two triangles)");
    }
    if signed_volume(mesh) <= 0.0 {
        return value("Model winding is inward or the volume is zero");
    }
    Ok(())
}

/// Signed tetrahedra, summed in chunks.
pub fn signed_volume(mesh: &Mesh) -> f64 {
    let part = |faces: &[Tri]| {
        let parts: Vec<f64> = faces
            .iter()
            .map(|f| {
                let [a, b, c] = mesh.corners(*f);
                np::dot(a, np::cross(b, c))
            })
            .collect();
        np::sum(&parts) / 6.0
    };
    mesh.faces.chunks(65536).fold(0.0, |total, faces| total + part(faces))
}

/// Every edge is there once, and once in the other direction.
fn closed(faces: &[Tri]) -> bool {
    let mut all: Vec<[usize; 2]> = edges(faces).collect();
    all.sort_unstable();
    all.windows(2).all(|w| w[0] != w[1]) && all.iter().all(|[a, b]| all.binary_search(&[*b, *a]).is_ok())
}

/// The faces with the caps or walls turned one way or the other, whichever closes the mesh, looking outwards.
fn join(positions: Vec<P3>, fixed: Vec<Tri>, rest: Vec<Tri>, error: &str) -> Res<Mesh> {
    let turn = |f: &Tri| [f[2], f[1], f[0]];
    for flip in [false, true] {
        let mut faces = fixed.clone();
        faces.extend(rest.iter().map(|f| if flip { turn(f) } else { *f }));
        if closed(&faces) {
            let mut mesh = Mesh { positions, faces };
            if signed_volume(&mesh) < 0.0 {
                mesh.faces.iter_mut().for_each(|f| *f = turn(f));
            }
            return Ok(mesh);
        }
    }
    value(error)
}

fn decode<T>(data: &Value, item: impl Fn([u8; 4]) -> T) -> Res<Vec<T>> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(data.as_str().unwrap_or(""))
        .map_err(|e| format!("The radial animation cannot be read · {e}"))?;
    Ok(raw.as_chunks::<4>().0.iter().map(|b| item(*b)).collect())
}

/// The surface at each cutoff (segment count), replaying the sparse frames.
pub fn animation_meshes(animation: &Value, cutoffs: &[usize]) -> Res<Vec<Mesh>> {
    let reals = |v: &Value| decode(v, |b| f32::from_le_bytes(b) as f64);
    let whole = |v: &Value| decode(v, |b| u32::from_le_bytes(b) as usize);
    let mut positions: Vec<P3> = reals(&animation["positions"])?.as_chunks::<3>().0.to_vec();
    let faces: Vec<Tri> = whole(&animation["indices"])?.as_chunks::<3>().0.to_vec();
    let mut frames = crate::util::list(animation, "frames").iter().peekable();
    let mut out = Vec::new();
    for cut in cutoffs {
        while let Some(frame) = frames.next_if(|f| f["t"].as_u64().is_some_and(|t| t as usize <= *cut)) {
            for (id, yz) in whole(&frame["ids"])?.iter().zip(reals(&frame["yz"])?.as_chunks::<2>().0) {
                match positions.get_mut(*id) {
                    Some(p) => p[1..].copy_from_slice(yz),
                    None => return value("The radial animation moves a point it does not have"),
                }
            }
        }
        out.push(Mesh { positions: positions.clone(), faces: faces.clone() });
    }
    Ok(out)
}

/// A closed, outward mesh through every 4th ring and ray of the radial animation grid (ring by ring, then the two
/// cap centres). The full surface of a rough stage keeps hundreds of millimetres of far-away area that the part
/// check needs many minutes for. Its error is the sag of the grid, which the limits say.
pub fn coarse_rays(positions: &[P3], degrees: f64) -> Res<Mesh> {
    let rays = (360.0 / degrees).round_ties_even() as usize;
    if rays == 0
        || positions.len() < 2 + rays
        || !(positions.len() - 2).is_multiple_of(rays)
        || !rays.is_multiple_of(RAY_STRIDE)
    {
        return value("The radial animation grid has an unexpected layout");
    }
    let rings = (positions.len() - 2) / rays;
    let mut ring_ids: Vec<usize> = (0..rings).step_by(RING_STRIDE).collect();
    if !(rings - 1).is_multiple_of(RING_STRIDE) {
        ring_ids.push(rings - 1);
    }
    let k = rays / RAY_STRIDE;
    let kept = ring_ids.iter().flat_map(|r| (0..rays).step_by(RAY_STRIDE).map(move |j| r * rays + j));
    let points: Vec<P3> = kept.chain([rings * rays, rings * rays + 1]).map(|i| positions[i]).collect();
    let node = |ring: usize, ray: usize| ring * k + ray % k;
    let quads = || (0..ring_ids.len() - 1).flat_map(|r| (0..k).map(move |j| (r, j)));
    let mut side: Vec<Tri> = quads().map(|(r, j)| [node(r, j), node(r, j + 1), node(r + 1, j + 1)]).collect();
    side.extend(quads().map(|(r, j)| [node(r, j), node(r + 1, j + 1), node(r + 1, j)]));
    let (low, last) = (ring_ids.len() * k, ring_ids.len() - 1);
    let mut caps: Vec<Tri> = (0..k).map(|j| [low, node(0, j), node(0, j + 1)]).collect();
    caps.extend((0..k).map(|j| [low + 1, node(last, j + 1), node(last, j)]));
    join(points, side, caps, "The coarse radial surface is not closed")
}

/// Heights over the stock's XY area relative to its top: rows are Y, columns X.
pub struct Heights {
    pub rows: usize,
    pub cols: usize,
    pub z: Vec<f64>,
}

/// A closed, outward mesh of a height grid: the top surface, four walls and a bottom at the stock floor, on every
/// k-th node so that at most `nodes` remain, and its node spacing in mm. The stock engine's own planar mesh is not
/// manifold, so the part check cannot read it. Only the area of `footprint` (x0, y0, x1, y1) is used: stock around
/// the part that the program leaves standing is not an excess.
pub fn grid_solid(top: &Heights, stock: &[f64; 6], pitch: f64, nodes: f64, footprint: [f64; 4]) -> Res<(Mesh, f64)> {
    let [x0, y0, z0, _, _, z1] = *stock;
    let range = |from: f64, to: f64, start: f64, count: usize| {
        let low = ((from - start) / pitch - 1e-9).ceil() as i64;
        let high = ((to - start) / pitch + 1e-9).floor() as i64;
        (low.max(0), high.min(count as i64 - 1))
    };
    let (c0, c1) = range(footprint[0], footprint[2], x0, top.cols);
    let (r0, r1) = range(footprint[1], footprint[3], y0, top.rows);
    let k = (((c1 - c0 + 1) * (r1 - r0 + 1)) as f64 / nodes).sqrt().ceil().max(1.0) as usize;
    let places = |a: i64, b: i64| {
        let mut out: Vec<usize> = (a..=b).step_by(k).map(|i| i as usize).collect();
        if out.last().is_some_and(|l| (*l as i64) < b) {
            out.push(b as usize);
        }
        out
    };
    let (ci, ri) = (places(c0, c1), places(r0, r1));
    let (nx, ny) = (ci.len(), ri.len());
    if nx < 2 || ny < 2 {
        return value("The grid solid is not closed");
    }
    let node = |z: &dyn Fn(usize, usize) -> f64| -> Vec<P3> {
        let at = |r: usize, c: usize| [x0 + c as f64 * pitch, y0 + r as f64 * pitch, z(r, c)];
        ri.iter().flat_map(|r| ci.iter().map(move |c| at(*r, *c))).collect()
    };
    let mut positions = node(&|r, c| (top.z[r * top.cols + c] + z1).max(z0 + 0.002));
    positions.extend(node(&|_, _| z0));
    let n = nx * ny;
    let id = |r: usize, c: usize| r * nx + c;
    let quads = || (0..ny - 1).flat_map(|r| (0..nx - 1).map(move |c| (r, c)));
    let mut faces: Vec<Tri> = quads().map(|(r, c)| [id(r, c), id(r, c + 1), id(r + 1, c + 1)]).collect();
    faces.extend(quads().map(|(r, c)| [id(r, c), id(r + 1, c + 1), id(r + 1, c)]));
    let bottom: Vec<Tri> = faces.iter().map(|f| [f[2] + n, f[1] + n, f[0] + n]).collect();
    faces.extend(bottom);
    let borders: [Vec<usize>; 4] = [
        (0..nx).map(|c| id(0, c)).collect(),
        (0..ny).map(|r| id(r, nx - 1)).collect(),
        (0..nx).rev().map(|c| id(ny - 1, c)).collect(),
        (0..ny).rev().map(|r| id(r, 0)).collect(),
    ];
    let mut walls: Vec<Tri> = Vec::new();
    for border in &borders {
        walls.extend(border.windows(2).map(|u| [u[0], u[0] + n, u[1] + n]));
        walls.extend(border.windows(2).map(|u| [u[0], u[1] + n, u[1]]));
    }
    Ok((join(positions, faces, walls, "The grid solid is not closed")?, k as f64 * pitch))
}

/// Top surface of a closed mesh sampled at grid nodes. Triangles that cover less than `span` nodes per side are
/// tried at `span` nodes, as in Python: the tolerance at the edges can reach a node just outside a thin triangle.
pub fn heightmap(mesh: &Mesh, stock: &[f64; 6], pitch: f64, span: i64) -> Heights {
    let [x0, y0, z0, x1, y1, z1] = *stock;
    let nodes = |a: f64, b: f64| ((b - a) / pitch).round_ties_even() as i64 + 1;
    let (w, h) = (nodes(x0, x1), nodes(y0, y1));
    let mut top = vec![z0 - z1; (w * h) as usize];
    for f in &mesh.faces {
        let t = mesh.corners(*f);
        let [p0, p1, p2] = t;
        if np::cross(np::sub(p1, p0), np::sub(p2, p0))[2] <= 1e-12 {
            continue;
        }
        let low = |k: usize, start: f64| ((np::min(t.map(|p| p[k])) - start) / pitch).floor() as i64;
        let high = |k: usize, start: f64| ((np::max(t.map(|p| p[k])) - start) / pitch).ceil() as i64;
        let (li, lj) = (low(0, x0), low(1, y0));
        let (mut hi, mut hj) = (high(0, x0), high(1, y0));
        if hi - li < span && hj - lj < span {
            (hi, hj) = (li + span - 1, lj + span - 1);
        }
        let d = (p1[1] - p2[1]) * (p0[0] - p2[0]) + (p2[0] - p1[0]) * (p0[1] - p2[1]);
        if d.abs() <= 1e-18 {
            continue;
        }
        for i in li.max(0)..=hi.min(w - 1) {
            let gx = x0 + i as f64 * pitch;
            for j in lj.max(0)..=hj.min(h - 1) {
                let gy = y0 + j as f64 * pitch;
                let a = ((p1[1] - p2[1]) * (gx - p2[0]) + (p2[0] - p1[0]) * (gy - p2[1])) / d;
                let b = ((p2[1] - p0[1]) * (gx - p2[0]) + (p0[0] - p2[0]) * (gy - p2[1])) / d;
                let c = 1.0 - a - b;
                if a >= -1e-9 && b >= -1e-9 && c >= -1e-9 {
                    let z = a * p0[2] + b * p1[2] + c * p2[2] - z1;
                    let cell = &mut top[(j * w + i) as usize];
                    *cell = cell.max(z);
                }
            }
        }
    }
    Heights { rows: h as usize, cols: w as usize, z: top }
}
