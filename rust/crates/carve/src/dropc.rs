//! Exact drop-cutter. The tip height of a cutter placed at (x, y) that touches the mesh without
//! penetrating it, found against facets, edges and vertices (never a sampled grid).
//!
//! For one triangle the contact height is the maximum of `q.z - h(|q.xy - c|)` over the part of
//! the triangle inside the cutter radius. `h` is convex for every supported tip, so the function is
//! concave and its maximum is at a facet critical point, on an edge (golden section), or at a
//! vertex (an edge end). The shank above the flute is a cylinder: it needs the highest mesh point
//! inside its radius, minus the flute length.
use crate::tool::Prof;
use millroom_geom::V3;

pub type Tri = [V3; 3];
const NEG: f64 = f64::NEG_INFINITY;

#[derive(Clone, Debug)]
struct Node {
    min: V3,
    max: V3,
    /// Inner node: left child; leaf: first triangle.
    a: u32,
    /// Inner node: right child; leaf: unused.
    b: u32,
    /// Leaf triangle count, 0 for an inner node.
    n: u32,
}

#[derive(Clone, Debug)]
pub struct Index {
    pub tris: Vec<Tri>,
    nodes: Vec<Node>,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// Tip height of the cutter before the allowance shift, NEG when nothing is in reach.
    pub zd: f64,
    /// Tip height of the original cutter.
    pub z: f64,
    /// The shank, not the cutting part, sets the height.
    pub shank: bool,
}

pub fn rot(p: V3, s: f64, c: f64) -> V3 {
    [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c]
}

impl Index {
    pub fn build(positions: &[f64], indices: &[u32]) -> Index {
        let mut items: Vec<(Tri, V3)> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let p = |i: u32| {
                    let i = i as usize * 3;
                    [positions[i], positions[i + 1], positions[i + 2]]
                };
                let tri = [p(t[0]), p(t[1]), p(t[2])];
                let c = [
                    (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
                    (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
                    (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
                ];
                (tri, c)
            })
            .collect();
        let mut nodes = Vec::with_capacity(items.len() / 3 + 1);
        build(&mut items, 0, &mut nodes);
        Index {
            tris: items.into_iter().map(|i| i.0).collect(),
            nodes,
        }
    }

    /// Tip height at machine position (cx, cy) with the part rotated by `a_deg` about X.
    pub fn drop(&self, p: &Prof, cx: f64, cy: f64, a_deg: f64) -> Hit {
        let (s, c) = if a_deg == 0.0 {
            (0.0, 1.0)
        } else {
            a_deg.to_radians().sin_cos()
        };
        let mut best_c = NEG;
        let mut best_s = NEG;
        let mut stack = [0u32; 128];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            let best = best_c.max(best_s);
            if node.n == 0 {
                let l = &self.nodes[node.a as usize];
                let r = &self.nodes[node.b as usize];
                let bl = node_bound(l, p, cx, cy, s, c);
                let br = node_bound(r, p, cx, cy, s, c);
                // Visit the higher bound first: it is pushed last.
                let (first, second, bf, bs) = if bl >= br {
                    (node.a, node.b, bl, br)
                } else {
                    (node.b, node.a, br, bl)
                };
                if bs > best {
                    stack[sp] = second;
                    sp += 1;
                }
                if bf > best {
                    stack[sp] = first;
                    sp += 1;
                }
                continue;
            }
            for t in &self.tris[node.a as usize..(node.a + node.n) as usize] {
                let m = if a_deg == 0.0 {
                    *t
                } else {
                    [rot(t[0], s, c), rot(t[1], s, c), rot(t[2], s, c)]
                };
                let cross_z = (m[1][0] - m[0][0]) * (m[2][1] - m[0][1])
                    - (m[1][1] - m[0][1]) * (m[2][0] - m[0][0]);
                if cross_z <= 0.0 {
                    continue; // vertical or facing down: always below something that faces up
                }
                let zmax = m[0][2].max(m[1][2]).max(m[2][2]);
                let best = best_c.max(best_s);
                if zmax - p.flute > best_s.max(best_c) && p.shr > 0.0 {
                    let z = flat_max(p.shr, cx, cy, &m, cross_z) - p.flute;
                    if z > best_s {
                        best_s = z;
                    }
                }
                let z = cut_max(p, cx, cy, &m, cross_z, best.max(best_c));
                if z > best_c {
                    best_c = z;
                }
            }
        }
        let zd = best_c.max(best_s);
        Hit {
            zd,
            z: zd + p.shift,
            shank: best_s > best_c,
        }
    }
}

fn build(items: &mut [(Tri, V3)], offset: usize, nodes: &mut Vec<Node>) -> u32 {
    let mut min = [f64::INFINITY; 3];
    let mut max = [NEG; 3];
    let mut cmin = [f64::INFINITY; 3];
    let mut cmax = [NEG; 3];
    for (t, c) in items.iter() {
        for v in t {
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }
        for k in 0..3 {
            cmin[k] = cmin[k].min(c[k]);
            cmax[k] = cmax[k].max(c[k]);
        }
    }
    let id = nodes.len() as u32;
    nodes.push(Node { min, max, a: offset as u32, b: 0, n: items.len() as u32 });
    if items.len() <= 6 {
        return id;
    }
    let axis = (0..3)
        .max_by(|&i, &j| (cmax[i] - cmin[i]).total_cmp(&(cmax[j] - cmin[j])))
        .unwrap_or(0);
    let mid = items.len() / 2;
    items.select_nth_unstable_by(mid, |a, b| a.1[axis].total_cmp(&b.1[axis]));
    let (lo, hi) = items.split_at_mut(mid);
    let l = build(lo, offset, nodes);
    let r = build(hi, offset + mid, nodes);
    let n = &mut nodes[id as usize];
    n.a = l;
    n.b = r;
    n.n = 0;
    id
}

/// Highest height any triangle inside this box can force, in the machine frame.
fn node_bound(n: &Node, p: &Prof, cx: f64, cy: f64, s: f64, c: f64) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [NEG; 3]);
    if s == 0.0 {
        lo = n.min;
        hi = n.max;
    } else {
        for i in 0..8 {
            let v = [
                if i & 1 == 0 { n.min[0] } else { n.max[0] },
                if i & 2 == 0 { n.min[1] } else { n.max[1] },
                if i & 4 == 0 { n.min[2] } else { n.max[2] },
            ];
            let m = rot(v, s, c);
            for k in 0..3 {
                lo[k] = lo[k].min(m[k]);
                hi[k] = hi[k].max(m[k]);
            }
        }
    }
    let dx = (lo[0] - cx).max(0.0).max(cx - hi[0]);
    let dy = (lo[1] - cy).max(0.0).max(cy - hi[1]);
    let d = dx.hypot(dy);
    let mut b = NEG;
    if d <= p.rcut {
        b = hi[2] - p.h(d);
    }
    if d <= p.shr {
        b = b.max(hi[2] - p.flute);
    }
    b
}

fn inside(q: [f64; 2], t: &Tri, cross_z: f64) -> bool {
    let e = |a: V3, b: V3| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
    let eps = -1e-12 * cross_z;
    e(t[0], t[1]) >= eps && e(t[1], t[2]) >= eps && e(t[2], t[0]) >= eps
}

/// Parameter interval of the segment inside the disk, or None.
fn clip(a: V3, b: V3, cx: f64, cy: f64, r: f64) -> Option<(f64, f64)> {
    let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
    let (fx, fy) = (a[0] - cx, a[1] - cy);
    let aa = ex * ex + ey * ey;
    let cc = fx * fx + fy * fy - r * r;
    if aa < 1e-24 {
        return (cc <= 0.0).then_some((0.0, 1.0));
    }
    let bb = 2.0 * (fx * ex + fy * ey);
    let disc = bb * bb - 4.0 * aa * cc;
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    let t0 = ((-bb - sq) / (2.0 * aa)).max(0.0);
    let t1 = ((-bb + sq) / (2.0 * aa)).min(1.0);
    (t0 <= t1).then_some((t0, t1))
}

fn at(a: V3, b: V3, t: f64) -> V3 {
    [
        a[0] + t * (b[0] - a[0]),
        a[1] + t * (b[1] - a[1]),
        a[2] + t * (b[2] - a[2]),
    ]
}

fn gradient(t: &Tri) -> (f64, f64, f64) {
    let (u, v) = ([t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]], [
        t[2][0] - t[0][0],
        t[2][1] - t[0][1],
        t[2][2] - t[0][2],
    ]);
    let nx = u[1] * v[2] - u[2] * v[1];
    let ny = u[2] * v[0] - u[0] * v[2];
    let nz = u[0] * v[1] - u[1] * v[0];
    (-nx / nz, -ny / nz, nz)
}

fn cut_max(p: &Prof, cx: f64, cy: f64, t: &Tri, cross_z: f64, best: f64) -> f64 {
    let rc = p.rcut;
    let minx = t[0][0].min(t[1][0]).min(t[2][0]);
    let maxx = t[0][0].max(t[1][0]).max(t[2][0]);
    let miny = t[0][1].min(t[1][1]).min(t[2][1]);
    let maxy = t[0][1].max(t[1][1]).max(t[2][1]);
    let d = (minx - cx).max(0.0).max(cx - maxx).hypot((miny - cy).max(0.0).max(cy - maxy));
    if d > rc {
        return NEG;
    }
    let zmax = t[0][2].max(t[1][2]).max(t[2][2]);
    if zmax - p.h(d) <= best {
        return NEG;
    }
    let mut m = NEG;
    let (gx, gy, _) = gradient(t);
    let z0 = t[0][2] + gx * (cx - t[0][0]) + gy * (cy - t[0][1]);
    let g = gx.hypot(gy);
    let r = p.rstar(g);
    let q = if g > 1e-300 {
        [cx + r * gx / g, cy + r * gy / g]
    } else {
        [cx, cy]
    };
    if inside(q, t, cross_z) {
        m = z0 + g * r - p.h(r);
    }
    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
        let Some((t0, t1)) = clip(a, b, cx, cy, rc) else {
            continue;
        };
        let f = |s: f64| {
            let q = at(a, b, s);
            q[2] - p.h((q[0] - cx).hypot(q[1] - cy).min(rc))
        };
        m = m.max(f(t0)).max(f(t1));
        if p.flat || t1 - t0 < 1e-12 {
            continue;
        }
        // The edge cannot beat what is known when its highest end minus the profile at its
        // nearest point is not above it.
        {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = (dx * dx + dy * dy).max(1e-300);
            let sn = (((cx - a[0]) * dx + (cy - a[1]) * dy) / l2).clamp(t0, t1);
            let qn = at(a, b, sn);
            let dmin = (qn[0] - cx).hypot(qn[1] - cy).min(rc);
            let top = at(a, b, t0)[2].max(at(a, b, t1)[2]);
            if top - p.h(dmin) <= m.max(best) {
                continue;
            }
        }
        // Golden section on a concave function.
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-12);
        let phi = 0.618_033_988_749_894_9;
        let (mut lo, mut hi) = (t0, t1);
        let mut x1 = hi - phi * (hi - lo);
        let mut x2 = lo + phi * (hi - lo);
        let (mut f1, mut f2) = (f(x1), f(x2));
        while (hi - lo) * len > 2e-5 {
            if f1 < f2 {
                lo = x1;
                x1 = x2;
                f1 = f2;
                x2 = lo + phi * (hi - lo);
                f2 = f(x2);
            } else {
                hi = x2;
                x2 = x1;
                f2 = f1;
                x1 = hi - phi * (hi - lo);
                f1 = f(x1);
            }
        }
        m = m.max(f1).max(f2);
    }
    m
}

/// Highest point of the triangle inside the disk of radius `rad`.
fn flat_max(rad: f64, cx: f64, cy: f64, t: &Tri, cross_z: f64) -> f64 {
    let mut m = NEG;
    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
        if let Some((t0, t1)) = clip(a, b, cx, cy, rad) {
            m = m.max(at(a, b, t0)[2]).max(at(a, b, t1)[2]);
        }
    }
    let (gx, gy, _) = gradient(t);
    let g = gx.hypot(gy);
    let z0 = t[0][2] + gx * (cx - t[0][0]) + gy * (cy - t[0][1]);
    if g > 1e-300 {
        let q = [cx + rad * gx / g, cy + rad * gy / g];
        if inside(q, t, cross_z) {
            m = m.max(z0 + g * rad);
        }
    } else if inside([cx, cy], t, cross_z) {
        m = m.max(z0);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{parse_tool, Prof};
    use serde_json::json;

    pub fn sphere(radius: f64, n: usize, m: usize) -> (Vec<f64>, Vec<u32>) {
        let mut pos = vec![0.0, 0.0, radius, 0.0, 0.0, -radius];
        for i in 1..n {
            let th = std::f64::consts::PI * i as f64 / n as f64;
            for j in 0..m {
                let ph = std::f64::consts::TAU * j as f64 / m as f64;
                pos.extend([
                    radius * th.sin() * ph.cos(),
                    radius * th.sin() * ph.sin(),
                    radius * th.cos(),
                ]);
            }
        }
        let ring = |i: usize, j: usize| (2 + (i - 1) * m + j % m) as u32;
        let mut idx = Vec::new();
        for j in 0..m {
            idx.extend([0, ring(1, j), ring(1, j + 1)]);
            idx.extend([1, ring(n - 1, j + 1), ring(n - 1, j)]);
        }
        for i in 1..n - 1 {
            for j in 0..m {
                let (a, b, c, d) = (ring(i, j), ring(i, j + 1), ring(i + 1, j + 1), ring(i + 1, j));
                idx.extend([a, d, c, a, c, b]);
            }
        }
        (pos, idx)
    }

    fn prof(tip: &str, d: f64) -> Prof {
        let t = parse_tool(
            &json!({"tip": tip, "diameter": d, "flute": 20.0, "tip_radius": 0.8, "angle_deg": 4.5, "shank": 6.0}),
            0,
        )
        .unwrap();
        Prof::new(&t, 0.0).unwrap()
    }

    #[test]
    fn ball_on_sphere() {
        // Vertices lie on the sphere, so the mesh sits slightly inside it: a loose bound.
        let (pos, idx) = sphere(10.0, 120, 240);
        let ix = Index::build(&pos, &idx);
        let p = prof("ball", 4.0);
        for x in [0.0, 1.0, 3.5, 7.0] {
            let want = ((10.0f64 + 2.0).powi(2) - x * x).sqrt() - 2.0;
            let got = ix.drop(&p, x, 0.3, 0.0).z;
            let want = ((10.0f64 + 2.0).powi(2) - x * x - 0.09).sqrt() - 2.0 + 0.0 * want;
            assert!((got - want).abs() < 0.01, "{x}: {got} {want}");
        }
    }

    #[test]
    fn flat_on_sphere_and_edge_cases() {
        let (pos, idx) = sphere(10.0, 120, 240);
        let ix = Index::build(&pos, &idx);
        let p = prof("flat", 4.0);
        // The flat touches the highest point of the sphere inside its disk.
        let got = ix.drop(&p, 3.0, 0.0, 0.0).z;
        let want = (100.0f64 - 1.0).sqrt();
        assert!((got - want).abs() < 0.01, "{got} {want}");
        assert_eq!(ix.drop(&p, 40.0, 0.0, 0.0).zd, f64::NEG_INFINITY);
    }
}

