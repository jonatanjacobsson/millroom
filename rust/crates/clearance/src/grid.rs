//! Occupancy of the stock: a conservative voxel set with a count pyramid.
//! A cell is occupied when any of the real stock can be inside it, so the set is a superset.
//! Cutting removes only cells that lie entirely inside the cutter, so it stays a superset.
use crate::part::Part;
use millroom_geom::Mesh;

pub type V3 = [f64; 3];

/// Tool pose in the material frame: tip point and unit axis (pointing up the tool).
#[derive(Clone, Copy)]
pub struct Pose3 {
    pub p: V3,
    pub u: V3,
}

pub struct PartPose<'a> {
    pub part: &'a Part,
    pub pose: Pose3,
    lo: V3,
    hi: V3,
}

impl<'a> PartPose<'a> {
    pub fn new(part: &'a Part, pose: Pose3) -> PartPose<'a> {
        // Axis-aligned box around the part, with the sag of its arcs.
        let (r, z) = (part.rmax() + part.sag, part.zmax());
        let mut lo = [0.0; 3];
        let mut hi = [0.0; 3];
        for k in 0..3 {
            let perp = r * (1.0 - pose.u[k] * pose.u[k]).max(0.0).sqrt();
            let (a, b) = (pose.p[k], pose.p[k] + z * pose.u[k]);
            lo[k] = a.min(b) - perp;
            hi[k] = a.max(b) + perp;
        }
        PartPose { part, pose, lo, hi }
    }

    /// Distance from the part's bounding box to a box. A lower bound of the distance.
    pub fn box_gap(&self, lo: V3, hi: V3) -> f64 {
        let mut s = 0.0;
        for k in 0..3 {
            let d = (self.lo[k] - hi[k]).max(lo[k] - self.hi[k]).max(0.0);
            s += d * d;
        }
        s.sqrt()
    }

    fn local(&self, q: V3) -> (f64, f64) {
        let v = [
            q[0] - self.pose.p[0],
            q[1] - self.pose.p[1],
            q[2] - self.pose.p[2],
        ];
        let z = v[0] * self.pose.u[0] + v[1] * self.pose.u[1] + v[2] * self.pose.u[2];
        let w = [
            v[0] - z * self.pose.u[0],
            v[1] - z * self.pose.u[1],
            v[2] - z * self.pose.u[2],
        ];
        ((w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt(), z)
    }
    pub fn sd(&self, q: V3) -> f64 {
        let (r, z) = self.local(q);
        self.part.sd(r, z)
    }
    pub fn sd_lb(&self, q: V3) -> f64 {
        let (r, z) = self.local(q);
        self.part.sd_lb(r, z)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// Lower bound of the gap to the real material, all errors of the cell and arcs subtracted.
    pub lb: f64,
    /// Gap from the part to the centre of the occupied cell. Negative is overlap.
    pub est: f64,
    pub centre: V3,
    /// Half diagonal of the cell that was hit.
    pub half: f64,
}

pub struct Search {
    pub best: Option<Hit>,
    pub prune: f64,
    pub budget: u32,
    pub truncated: bool,
}

impl Search {
    pub fn new(prune: f64, budget: u32) -> Search {
        Search {
            best: None,
            prune,
            budget,
            truncated: false,
        }
    }
    pub fn limit(&self) -> f64 {
        self.best.map_or(self.prune, |b| b.lb.min(self.prune))
    }
}

struct Level {
    dims: [usize; 3],
    cnt: Vec<u32>,
}

pub struct Grid {
    pub origin: V3,
    pub cell: f64,
    pub dims: [usize; 3],
    occ: Vec<u8>,
    lv: Vec<Level>,
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Separating axis test of a triangle against a box (centre, half sizes).
pub fn tri_box(c: V3, h: V3, v: [V3; 3]) -> bool {
    let h = [h[0] + 1e-9, h[1] + 1e-9, h[2] + 1e-9];
    let t = [sub(v[0], c), sub(v[1], c), sub(v[2], c)];
    let e = [sub(t[1], t[0]), sub(t[2], t[1]), sub(t[0], t[2])];
    for ed in e {
        for ax in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            let a = cross(ax, ed);
            let p = [dot(a, t[0]), dot(a, t[1]), dot(a, t[2])];
            let r = h[0] * a[0].abs() + h[1] * a[1].abs() + h[2] * a[2].abs();
            let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            if lo > r || hi < -r {
                return false;
            }
        }
    }
    for k in 0..3 {
        let lo = t[0][k].min(t[1][k]).min(t[2][k]);
        let hi = t[0][k].max(t[1][k]).max(t[2][k]);
        if lo > h[k] || hi < -h[k] {
            return false;
        }
    }
    let n = cross(e[0], e[1]);
    let r = h[0] * n[0].abs() + h[1] * n[1].abs() + h[2] * n[2].abs();
    dot(n, t[0]).abs() <= r
}

impl Grid {
    fn empty(origin: V3, cell: f64, dims: [usize; 3]) -> Grid {
        Grid {
            origin,
            cell,
            dims,
            occ: vec![0; dims[0] * dims[1] * dims[2]],
            lv: Vec::new(),
        }
    }

    pub fn cells(&self) -> usize {
        self.dims[0] * self.dims[1] * self.dims[2]
    }

    fn at(&self, i: usize, j: usize, k: usize) -> usize {
        (i * self.dims[1] + j) * self.dims[2] + k
    }

    /// Cells for a region at this cell size, or None when it would exceed `max_cells`.
    pub fn dims_for(lo: V3, hi: V3, cell: f64) -> [usize; 3] {
        let n = |a: usize| (((hi[a] - lo[a]) / cell).ceil() as usize).max(1);
        [n(0), n(1), n(2)]
    }

    fn build_levels(&mut self) {
        self.lv.clear();
        let mut prev_dims = self.dims;
        let mut first = true;
        while prev_dims != [1, 1, 1] {
            let dims = [
                prev_dims[0].div_ceil(2),
                prev_dims[1].div_ceil(2),
                prev_dims[2].div_ceil(2),
            ];
            let mut cnt = vec![0u32; dims[0] * dims[1] * dims[2]];
            for i in 0..prev_dims[0] {
                for j in 0..prev_dims[1] {
                    for k in 0..prev_dims[2] {
                        let c = if first {
                            u32::from(self.occ[self.at(i, j, k)])
                        } else {
                            self.lv
                                .last()
                                .map_or(0, |l| l.cnt[(i * prev_dims[1] + j) * prev_dims[2] + k])
                        };
                        if c != 0 {
                            cnt[((i / 2) * dims[1] + j / 2) * dims[2] + k / 2] += c;
                        }
                    }
                }
            }
            self.lv.push(Level { dims, cnt });
            prev_dims = dims;
            first = false;
        }
    }

    pub fn from_fn(origin: V3, cell: f64, dims: [usize; 3], f: impl Fn(V3, V3) -> bool) -> Grid {
        let mut g = Grid::empty(origin, cell, dims);
        for i in 0..dims[0] {
            for j in 0..dims[1] {
                for k in 0..dims[2] {
                    let lo = [
                        origin[0] + i as f64 * cell,
                        origin[1] + j as f64 * cell,
                        origin[2] + k as f64 * cell,
                    ];
                    let hi = [lo[0] + cell, lo[1] + cell, lo[2] + cell];
                    if f(lo, hi) {
                        let ix = g.at(i, j, k);
                        g.occ[ix] = 1;
                    }
                }
            }
        }
        g.build_levels();
        g
    }

    /// Voxelise a closed mesh. Cells that the surface touches, and cells whose column is inside
    /// by even-odd parity, are occupied.
    pub fn from_mesh(mesh: &Mesh, origin: V3, cell: f64, dims: [usize; 3]) -> Result<Grid, String> {
        let mut g = Grid::empty(origin, cell, dims);
        let pt = |i: u32| {
            let i = i as usize * 3;
            [
                mesh.positions[i],
                mesh.positions[i + 1],
                mesh.positions[i + 2],
            ]
        };
        let mut columns: Vec<Vec<f64>> = vec![Vec::new(); dims[0] * dims[1]];
        let (jx, jy) = (1.234567e-7 * cell, 2.718281e-7 * cell);
        for t in mesh.indices.as_chunks::<3>().0 {
            let v = [pt(t[0]), pt(t[1]), pt(t[2])];
            let lo = [
                v[0][0].min(v[1][0]).min(v[2][0]),
                v[0][1].min(v[1][1]).min(v[2][1]),
                v[0][2].min(v[1][2]).min(v[2][2]),
            ];
            let hi = [
                v[0][0].max(v[1][0]).max(v[2][0]),
                v[0][1].max(v[1][1]).max(v[2][1]),
                v[0][2].max(v[1][2]).max(v[2][2]),
            ];
            let range = |a: usize| {
                let f = |x: f64| ((x - origin[a]) / cell).floor();
                (
                    f(lo[a]).max(0.0) as usize,
                    (f(hi[a]).max(-1.0) + 1.0).min(dims[a] as f64) as usize,
                )
            };
            let (r0, r1, r2) = (range(0), range(1), range(2));
            for i in r0.0..r0.1 {
                for j in r1.0..r1.1 {
                    for k in r2.0..r2.1 {
                        let c = [
                            origin[0] + (i as f64 + 0.5) * cell,
                            origin[1] + (j as f64 + 0.5) * cell,
                            origin[2] + (k as f64 + 0.5) * cell,
                        ];
                        if tri_box(c, [cell / 2.0; 3], v) {
                            let ix = g.at(i, j, k);
                            g.occ[ix] = 1;
                        }
                    }
                }
            }
            // Vertical ray crossings for the parity fill.
            let (a, b, c) = (v[0], v[1], v[2]);
            let det = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
            if det.abs() < 1e-18 {
                continue;
            }
            for i in r0.0..r0.1 {
                for j in r1.0..r1.1 {
                    let x = origin[0] + (i as f64 + 0.5) * cell + jx;
                    let y = origin[1] + (j as f64 + 0.5) * cell + jy;
                    let l1 = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / det;
                    let l2 = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / det;
                    let l3 = 1.0 - l1 - l2;
                    if l1 >= 0.0 && l2 >= 0.0 && l3 >= 0.0 {
                        columns[i * dims[1] + j].push(l1 * a[2] + l2 * b[2] + l3 * c[2]);
                    }
                }
            }
        }
        for i in 0..dims[0] {
            for j in 0..dims[1] {
                let col = &mut columns[i * dims[1] + j];
                if col.len() % 2 == 1 {
                    return Err(
                        "mesh is not closed: a vertical ray crosses it an odd number of times"
                            .into(),
                    );
                }
                col.sort_by(|p, q| p.total_cmp(q));
                for pair in col.as_chunks::<2>().0 {
                    let k0 = (((pair[0] - origin[2]) / cell).floor().max(0.0)) as usize;
                    let k1 = ((((pair[1] - origin[2]) / cell).floor()) as i64 + 1)
                        .clamp(0, dims[2] as i64) as usize;
                    for k in k0..k1 {
                        let ix = g.at(i, j, k);
                        g.occ[ix] = 1;
                    }
                }
            }
        }
        g.build_levels();
        Ok(g)
    }

    pub fn occupied(&self) -> u64 {
        match self.lv.last() {
            Some(l) => u64::from(l.cnt[0]),
            None => u64::from(self.occ[0]),
        }
    }

    fn top(&self) -> usize {
        self.lv.len()
    }

    fn level_dims(&self, l: usize) -> [usize; 3] {
        if l == 0 {
            self.dims
        } else {
            self.lv[l - 1].dims
        }
    }

    fn count(&self, l: usize, i: usize, j: usize, k: usize) -> u32 {
        if l == 0 {
            u32::from(self.occ[self.at(i, j, k)])
        } else {
            let d = self.lv[l - 1].dims;
            self.lv[l - 1].cnt[(i * d[1] + j) * d[2] + k]
        }
    }

    fn node_box(&self, l: usize, i: usize, j: usize, k: usize) -> (V3, V3) {
        let s = (1usize << l) as f64 * self.cell;
        let lo = [
            self.origin[0] + i as f64 * s,
            self.origin[1] + j as f64 * s,
            self.origin[2] + k as f64 * s,
        ];
        let hi = [
            (lo[0] + s).min(self.origin[0] + self.dims[0] as f64 * self.cell),
            (lo[1] + s).min(self.origin[1] + self.dims[1] as f64 * self.cell),
            (lo[2] + s).min(self.origin[2] + self.dims[2] as f64 * self.cell),
        ];
        (lo, hi)
    }

    fn children(&self, l: usize, i: usize, j: usize, k: usize) -> Vec<(usize, usize, usize)> {
        let d = self.level_dims(l - 1);
        let mut out = Vec::with_capacity(8);
        for a in 0..2 {
            for b in 0..2 {
                for c in 0..2 {
                    let (ci, cj, ck) = (2 * i + a, 2 * j + b, 2 * k + c);
                    if ci < d[0] && cj < d[1] && ck < d[2] && self.count(l - 1, ci, cj, ck) > 0 {
                        out.push((ci, cj, ck));
                    }
                }
            }
        }
        out
    }

    /// Nearest occupied cell to a part by lower bound of the gap.
    pub fn nearest(&self, pp: &PartPose, s: &mut Search) {
        let t = self.top();
        self.visit(t, 0, 0, 0, pp, s, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn visit(
        &self,
        l: usize,
        i: usize,
        j: usize,
        k: usize,
        pp: &PartPose,
        s: &mut Search,
        known: Option<f64>,
    ) {
        if self.count(l, i, j, k) == 0 {
            return;
        }
        let (lo, hi) = self.node_box(l, i, j, k);
        let c = [
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            (lo[2] + hi[2]) / 2.0,
        ];
        let r = 0.5
            * ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt();
        let sag = pp.part.sag;
        if pp.box_gap(lo, hi) >= s.limit() {
            return;
        }
        if known.is_none() && pp.sd_lb(c) - r - sag >= s.limit() {
            return;
        }
        let d = known.unwrap_or_else(|| pp.sd(c));
        let lb = d - r - sag;
        if lb >= s.limit() {
            return;
        }
        if l == 0 {
            s.best = Some(Hit {
                lb,
                est: d,
                centre: c,
                half: r,
            });
            return;
        }
        if s.budget == 0 {
            s.truncated = true;
            return;
        }
        s.budget -= 1;
        let mut kids: Vec<(f64, usize, usize, usize)> = self
            .children(l, i, j, k)
            .into_iter()
            .map(|(a, b, cc)| {
                let (clo, chi) = self.node_box(l - 1, a, b, cc);
                let m = [
                    (clo[0] + chi[0]) / 2.0,
                    (clo[1] + chi[1]) / 2.0,
                    (clo[2] + chi[2]) / 2.0,
                ];
                (pp.sd(m), a, b, cc)
            })
            .collect();
        kids.sort_by(|p, q| p.0.total_cmp(&q.0));
        for (dk, a, b, cc) in kids {
            self.visit(l - 1, a, b, cc, pp, s, Some(dk));
        }
    }

    /// Remove the cells that lie entirely inside the part. Returns the number removed.
    pub fn cut(&mut self, pp: &PartPose) -> u32 {
        let t = self.top();
        self.cut_node(t, 0, 0, 0, pp)
    }

    fn cut_node(&mut self, l: usize, i: usize, j: usize, k: usize, pp: &PartPose) -> u32 {
        let cnt = self.count(l, i, j, k);
        if cnt == 0 {
            return 0;
        }
        let (lo, hi) = self.node_box(l, i, j, k);
        let c = [
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            (lo[2] + hi[2]) / 2.0,
        ];
        let r = 0.5
            * ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt();
        if pp.box_gap(lo, hi) > 0.0 || pp.sd_lb(c) - r >= 0.0 {
            return 0;
        }
        let d = pp.sd(c);
        if d - r >= 0.0 {
            return 0;
        }
        if d + r <= 0.0 {
            return self.clear(l, i, j, k);
        }
        if l == 0 {
            return 0;
        }
        let mut removed = 0;
        for (a, b, cc) in self.children(l, i, j, k) {
            removed += self.cut_node(l - 1, a, b, cc, pp);
        }
        if removed > 0 {
            let d = self.lv[l - 1].dims;
            self.lv[l - 1].cnt[(i * d[1] + j) * d[2] + k] -= removed;
        }
        removed
    }

    fn clear(&mut self, l: usize, i: usize, j: usize, k: usize) -> u32 {
        let cnt = self.count(l, i, j, k);
        if cnt == 0 {
            return 0;
        }
        if l == 0 {
            let ix = self.at(i, j, k);
            self.occ[ix] = 0;
            return 1;
        }
        let mut removed = 0;
        for (a, b, c) in self.children(l, i, j, k) {
            removed += self.clear(l - 1, a, b, c);
        }
        let d = self.lv[l - 1].dims;
        self.lv[l - 1].cnt[(i * d[1] + j) * d[2] + k] = 0;
        removed
    }

    /// Axis-aligned bounds of the grid.
    pub fn bounds(&self) -> (V3, V3) {
        (
            self.origin,
            [
                self.origin[0] + self.dims[0] as f64 * self.cell,
                self.origin[1] + self.dims[1] as f64 * self.cell,
                self.origin[2] + self.dims[2] as f64 * self.cell,
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangle_box() {
        let tri = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        assert!(tri_box([0.5, 0.5, 0.0], [0.25; 3], tri));
        assert!(!tri_box([1.5, 1.5, 0.0], [0.25; 3], tri));
        assert!(!tri_box([0.5, 0.5, 0.6], [0.25; 3], tri));
    }
}
