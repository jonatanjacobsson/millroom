//! Cavities, thin walls and corners smaller than a tip, from a solid grid.
use crate::mesh::Mesh;
use crate::np::grid::{label, maximum3, Grid};
use crate::np::{self, P3};
use millroom_py::{format_g, round};
use serde_json::{json, Map, Value};

/// Exact parity voxelization: rays along +X through every (y, z) column, the columns shifted by a tiny irrational
/// offset so that no ray runs along an edge. Needs a closed mesh that looks outwards.
fn voxelize(m: &Mesh, axes: &[Vec<f64>; 3]) -> Grid<bool> {
    let pitch = axes[0][1] - axes[0][0];
    let (ox, oy, oz) = (axes[0][0], axes[1][0] + 0.01731 * pitch, axes[2][0] + 0.02917 * pitch);
    let shape = [axes[0].len(), axes[1].len(), axes[2].len()];
    let [nx, ny, nz] = shape;
    let normal = |t: &[P3; 3]| np::cross(np::sub(t[1], t[0]), np::sub(t[2], t[0]));
    let triangles: Vec<([P3; 3], P3)> = m.faces.iter().map(|f| m.corners(*f)).map(|t| (t, normal(&t))).collect();
    let least = 1e-12 * np::max(triangles.iter().flat_map(|t| t.1).map(f64::abs)).max(1e-300);
    let mut delta = Grid::new([nx + 1, ny, nz], 0i32);
    for (t, n) in triangles.iter().filter(|t| t.1[0].abs() > least) {
        let (y, z) = (t.map(|p| p[1]), t.map(|p| p[2]));
        let span = |v: [f64; 3], o: f64, n: usize| {
            let first = ((np::min(v) - o) / pitch).ceil() as i64;
            (first.max(0), (((np::max(v) - o) / pitch).floor() as i64).min(n as i64 - 1))
        };
        let ((j0, j1), (k0, k1)) = (span(y, oy, ny), span(z, oz, nz));
        let sign = if n[0] < 0.0 { 1 } else { -1 };
        let det = (y[1] - y[0]) * (z[2] - z[0]) - (y[2] - y[0]) * (z[1] - z[0]);
        for j in j0..=j1 {
            let py = oy + j as f64 * pitch;
            for k in k0..=k1 {
                let pz = oz + k as f64 * pitch;
                let w0 = ((y[1] - py) * (z[2] - pz) - (y[2] - py) * (z[1] - pz)) / det;
                let w1 = ((y[2] - py) * (z[0] - pz) - (y[0] - py) * (z[2] - pz)) / det;
                let w2 = 1.0 - w0 - w1;
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let x = t[0][0] * w0 + t[1][0] * w1 + t[2][0] * w2;
                    let i = (((x - ox) / pitch).ceil() as i64).clamp(0, nx as i64) as usize;
                    let at = delta.at(i, j as usize, k as usize);
                    delta.data[at] += sign;
                }
            }
        }
    }
    let layer = ny * nz;
    for at in layer..delta.data.len() {
        delta.data[at] += delta.data[at - layer];
    }
    delta.data.truncate(nx * layer);
    Grid { shape, data: delta.data.iter().map(|v| *v > 0).collect() }
}

/// `distance_transform_edt(mask, sampling=pitch)` to the last bit: `np::grid::distance` is as near, but the search for
/// ridges compares neighbours for equality. Follows scipy's feature transform, with its choice between equal
/// distances and its answer for a mask without any false cell (the place -1, 0, 0).
pub fn distance(mask: &Grid<bool>, pitch: f64) -> Grid<f64> {
    let [nx, ny, nz] = mask.shape;
    let mut near: Vec<[i32; 3]> = (0..mask.data.len())
        .map(|n| if mask.data[n] { [-1, 0, 0] } else { mask.place(n).map(|v| v as i32) })
        .collect();
    let mut line: Vec<[i32; 3]> = vec![];
    let mut keep: Vec<usize> = vec![];
    for (axis, stride) in [ny * nz, nz, 1].into_iter().enumerate() {
        let others = [[1, 2], [0, 2], [0, 1]][axis];
        for start in 0..near.len() {
            let mut at = mask.place(start).map(|v| v as i32);
            if at[axis] != 0 {
                continue;
            }
            let len = mask.shape[axis];
            line.clear();
            line.extend((0..len).map(|i| near[start + i * stride]));
            let off = |f: [i32; 3]| {
                others.iter().fold(0.0, |s, k| {
                    let t = (f[*k] - at[*k]) as f64 * pitch;
                    s + t * t
                })
            };
            keep.clear();
            for i in 0..len {
                if line[i][0] < 0 {
                    continue;
                }
                let w = off(line[i]);
                while let [.., g, h] = keep[..] {
                    let a = (line[h][axis] - line[g][axis]) as f64 * pitch;
                    let b = (line[i][axis] - line[h][axis]) as f64 * pitch;
                    let c = a + b;
                    if c * off(line[h]) - b * off(line[g]) - a * w - a * b * c <= 0.0 {
                        break;
                    }
                    keep.pop();
                }
                keep.push(i);
            }
            if keep.is_empty() {
                continue;
            }
            let mut n = 0;
            for i in 0..len {
                at[axis] = i as i32;
                let to = |f: [i32; 3]| {
                    (0..3).fold(0.0, |s, k| {
                        let t = (f[k] - at[k]) as f64 * pitch;
                        s + t * t
                    })
                };
                let mut d = to(line[keep[n]]);
                while n + 1 < keep.len() {
                    let next = to(line[keep[n + 1]]);
                    if d <= next {
                        break;
                    }
                    d = next;
                    n += 1;
                }
                near[start + i * stride] = line[keep[n]];
            }
        }
    }
    let far = |n: usize| {
        let at = mask.place(n);
        let d: P3 = std::array::from_fn(|k| (near[n][k] - at[k] as i32) as f64 * pitch);
        np::norm(d)
    };
    Grid { shape: [nx, ny, nz], data: (0..near.len()).map(far).collect() }
}

/// The cells of each part 1..=count.
fn parts(labels: &Grid<u32>, count: u32) -> Vec<Vec<usize>> {
    let mut out = vec![vec![]; count as usize];
    for (n, l) in labels.data.iter().enumerate().filter(|(_, l)| **l > 0) {
        out[*l as usize - 1].push(n);
    }
    out
}

pub fn checks(m: &Mesh, (lo, hi): (P3, P3), voxels: f64, tips: &[f64], min_wall: f64) -> Value {
    let ext = np::sub(hi, lo);
    let room = ext.iter().map(|v| v + 2.0).product::<f64>();
    let pitch = (np::min(ext) / 6.0).min(0.5).max((room / voxels).powf(1.0 / 3.0)).max(0.15);
    let axes: [Vec<f64>; 3] = std::array::from_fn(|i| np::arange(lo[i] - pitch, hi[i] + pitch * 1.5, pitch));
    let solid = voxelize(m, &axes);
    let cell = pitch.powf(3.0);
    let centre = |cells: &[usize]| -> Vec<f64> {
        (0..3)
            .map(|a| {
                let total: usize = cells.iter().map(|n| solid.place(*n)[a]).sum();
                round(axes[a][(total as f64 / cells.len() as f64) as usize], 1)
            })
            .collect()
    };
    let filled = solid.data.iter().filter(|v| **v).count() as f64;
    let mesh_volume = m.volume();
    let mut out = json!({
        "pitch_mm": round(pitch, 3), "solid_volume_mm3": round(filled * cell, 1),
        "mesh_volume_mm3": round(mesh_volume, 1),
        "voxel_vs_mesh_volume_error_percent":
            round(100.0 * (filled * cell - mesh_volume).abs() / mesh_volume.max(1.0), 2),
    });
    let air = solid.map(|v| !v);
    let (labels, count) = label(&air, false);
    let on_border = |n: usize| {
        let at = solid.place(n);
        (0..3).any(|k| at[k] == 0 || at[k] + 1 == solid.shape[k])
    };
    let (mut cavities, mut small) = (vec![], 0);
    for cells in parts(&labels, count) {
        if cells.iter().any(|n| on_border(*n)) {
            continue;
        }
        if cells.len() < 10 {
            // Grid noise, or a pinhole no tool could use anyway.
            small += 1;
            continue;
        }
        let volume = round(cells.len() as f64 * cell, 1);
        cavities.push(json!({"volume_mm3": volume, "centre_mm": centre(&cells)}));
    }
    out["closed_cavities"] = cavities.into();
    out["closed_cavities_ignored_under_10_voxels"] = small.into();
    let depth = distance(&solid, pitch);
    let top = maximum3(&depth);
    let on_ridge = |(d, t): (&f64, &f64)| d == t && *d >= 0.9 * pitch && *d < min_wall / 2.0;
    let ridge = Grid { shape: solid.shape, data: depth.data.iter().zip(&top.data).map(on_ridge).collect() };
    let (labels, count) = label(&ridge, true);
    let mut regions = parts(&labels, count);
    // numpy does not promise the order of regions of the same size; here the first cell decides.
    regions.sort_by_key(|cells| std::cmp::Reverse(cells.len()));
    let least = 12.max((2.0 / (pitch * pitch)) as usize);
    let walls: Vec<Value> = regions
        .iter()
        .take(8)
        .filter(|cells| cells.len() >= least)
        .map(|cells| {
            let thin = np::min(cells.iter().map(|n| depth.data[*n]));
            json!({
                "thickness_mm": round(2.0 * thin, 2),
                "area_mm2": round(cells.len() as f64 * (pitch * pitch), 1),
                "centre_mm": centre(cells),
            })
        })
        .collect();
    out["thin_walls"] = json!({"limit_mm": min_wall, "regions": walls});
    let mut tips = tips.to_vec();
    tips.sort_unstable_by(f64::total_cmp);
    tips.dedup();
    let mut corners = Map::new();
    // Closing: grow the solid by the radius and shrink it again. What is added is material a ball cannot remove.
    for r in tips.into_iter().filter(|r| *r >= pitch * 1.5) {
        let grown = distance(&air, pitch).map(|d| d <= r);
        let shrunk = distance(&grown, pitch);
        let added = shrunk.data.iter().zip(&air.data).filter(|(d, air)| **d > r && **air).count();
        corners.insert(format_g(r), round(added as f64 * cell, 1).into());
    }
    out["material_left_in_concave_corners_mm3_by_ball_radius"] = corners.into();
    out
}
