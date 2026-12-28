//! The comparison of a cut part with its design (`scripts/part_check.py`, as `carve_job.part_check` calls it).
//!
//! Deviation is signed: positive is material left outside the design, negative is overcut. It is measured both ways, at
//! the vertices and the middle of every edge, as the exact distance to the nearest triangle. The sign comes from the
//! angle-weighted normal of the nearest face, edge or corner, which is right for a closed mesh with one winding; any
//! other mesh is refused. Nothing here authorizes machining.
use crate::mesh::{Mesh, Tri};
use crate::np::{self, add, cross, dot, norm, scale, sub, P3};
use millroom_py::{format_g, value, Res};
use serde_json::{json, Value};
use std::collections::HashMap;

const WELD: f64 = 1e-7;
const THREADS: usize = 4;
const LEAF: usize = 4;

pub struct Checked {
    pub rms: f64,
    pub p95: f64,
    pub excess: f64,
    pub gouge: f64,
    /// The plain values of the report's summary (`partCheck` of a bench case).
    pub raw: Value,
}

struct Edge {
    ends: [usize; 2],
    faces: [usize; 2],
}

struct Box3 {
    lo: P3,
    hi: P3,
}

struct Node {
    space: Box3,
    span: std::ops::Range<usize>,
    kids: Option<[usize; 2]>,
}

/// Where on a triangle the nearest point lies.
#[derive(Clone, Copy)]
enum Part {
    Face,
    Corner(usize),
    /// The edge that starts at this corner.
    Edge(usize),
}

struct Surface {
    points: Vec<P3>,
    faces: Vec<Tri>,
    area: Vec<f64>,
    normal: Vec<P3>,
    edge_normal: Vec<[P3; 3]>,
    corner_normal: Vec<P3>,
    edges: Vec<Edge>,
    order: Vec<usize>,
    nodes: Vec<Node>,
}

/// Nearest point of a triangle (Ericson).
fn closest(p: P3, [a, b, c]: [P3; 3]) -> (P3, Part) {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, Part::Corner(0));
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, Part::Corner(1));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (add(a, scale(ab, d1 / (d1 - d3))), Part::Edge(0));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, Part::Corner(2));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (add(a, scale(ac, d2 / (d2 - d6))), Part::Edge(2));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let t = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(add(a, scale(ab, 1.0 - t)), scale(ac, t)), Part::Edge(1));
    }
    let all = va + vb + vc;
    (add(add(a, scale(ab, vb / all)), scale(ac, vc / all)), Part::Face)
}

impl Box3 {
    fn gap(&self, p: P3) -> f64 {
        let d: P3 = std::array::from_fn(|k| (self.lo[k] - p[k]).max(p[k] - self.hi[k]).max(0.0));
        dot(d, d)
    }
}

impl Surface {
    fn new(mesh: &Mesh, name: &str) -> Res<Self> {
        if mesh.faces.is_empty() || mesh.positions.is_empty() {
            return value(format!("{name}: empty mesh"));
        }
        if !mesh.positions.iter().flatten().all(|v| v.is_finite()) {
            return value(format!("{name}: non-finite coordinates"));
        }
        if mesh.faces.iter().flatten().any(|i| *i >= mesh.positions.len()) {
            return value(format!("{name}: face index out of range"));
        }
        let keys: Vec<[i64; 3]> =
            mesh.positions.iter().map(|p| p.map(|v| (v / WELD).round_ties_even() as i64)).collect();
        let welded = np::unique(&keys);
        let points: Vec<P3> = welded.first.iter().map(|i| mesh.positions[*i]).collect();
        let (lo, hi) = np::bounds(&points);
        let size = np::max(sub(hi, lo));
        let size = if size == 0.0 { 1.0 } else { size };
        let mut s = Surface {
            points,
            faces: vec![],
            area: vec![],
            normal: vec![],
            edge_normal: vec![],
            corner_normal: vec![],
            edges: vec![],
            order: vec![],
            nodes: vec![],
        };
        for f in &mesh.faces {
            let f = f.map(|i| welded.inverse[i]);
            let [a, b, c] = f.map(|i| s.points[i]);
            let n = cross(sub(b, a), sub(c, a));
            let area = 0.5 * norm(n);
            if f[0] != f[1] && f[1] != f[2] && f[0] != f[2] && area > 1e-14 * size * size {
                s.faces.push(f);
                s.area.push(area);
                s.normal.push(n.map(|v| v / (2.0 * area)));
            }
        }
        s.join(name)?;
        let volume = s.volume();
        if volume.is_nan() || volume <= 0.0 {
            return value(format!(
                "{name}: the mesh is inside out (signed volume {} mm3). Winding must be counter-clockwise seen from outside.",
                format_g(volume)
            ));
        }
        s.order = (0..s.faces.len()).collect();
        s.build(0..s.faces.len());
        Ok(s)
    }

    fn corners(&self, f: usize) -> [P3; 3] {
        self.faces[f].map(|i| self.points[i])
    }

    /// Edges, and the normals of edges and corners.
    fn join(&mut self, name: &str) -> Res<()> {
        let mut at = HashMap::with_capacity(self.faces.len() * 3);
        for (f, t) in self.faces.iter().enumerate() {
            for k in 0..3 {
                if at.insert((t[k], t[(k + 1) % 3]), f).is_some() {
                    return value(format!(
                        "{name}: an edge is used twice in the same direction (non-manifold or inconsistent winding)"
                    ));
                }
            }
        }
        let open = at.keys().filter(|(a, b)| !at.contains_key(&(*b, *a))).count();
        if open > 0 {
            return value(format!("{name}: the mesh is open ({open} boundary edges)"));
        }
        self.corner_normal = vec![[0.0; 3]; self.points.len()];
        // In the order of Python's samples: the first edge of every face, then the second, then the third.
        for k in 0..3 {
            for (f, t) in self.faces.iter().enumerate() {
                let ends = [t[k], t[(k + 1) % 3]];
                if ends[0] < ends[1] {
                    self.edges.push(Edge { ends, faces: [f, at[&(ends[1], ends[0])]] });
                }
            }
        }
        for (f, t) in self.faces.iter().enumerate() {
            let n = self.normal[f];
            self.edge_normal.push(std::array::from_fn(|k| add(n, self.normal[at[&(t[(k + 1) % 3], t[k])]])));
            for k in 0..3 {
                let p = t.map(|i| self.points[i]);
                let (u, v) = (sub(p[(k + 1) % 3], p[k]), sub(p[(k + 2) % 3], p[k]));
                let angle = norm(cross(u, v)).atan2(dot(u, v));
                self.corner_normal[t[k]] = add(self.corner_normal[t[k]], scale(n, angle));
            }
        }
        Ok(())
    }

    fn volume(&self) -> f64 {
        let total = self.points.iter().fold([0.0; 3], |s, p| add(s, *p));
        let middle = total.map(|v| v / self.points.len() as f64);
        let parts: Vec<f64> = (0..self.faces.len())
            .map(|f| {
                let [a, b, c] = self.corners(f).map(|p| sub(p, middle));
                dot(a, cross(b, c))
            })
            .collect();
        np::sum(&parts) / 6.0
    }

    fn build(&mut self, span: std::ops::Range<usize>) -> usize {
        let corners: Vec<P3> = self.order[span.clone()].iter().flat_map(|f| self.corners(*f)).collect();
        let (lo, hi) = np::bounds(&corners);
        let at = self.nodes.len();
        self.nodes.push(Node { space: Box3 { lo, hi }, span: span.clone(), kids: None });
        if span.len() > LEAF {
            let size = sub(hi, lo);
            let axis = (0..3).max_by(|a, b| size[*a].total_cmp(&size[*b])).unwrap_or(0);
            let half = span.len() / 2;
            let middle = |f: usize| self.faces[f].iter().map(|i| self.points[*i][axis]).sum::<f64>();
            self.order[span.clone()].select_nth_unstable_by(half, |a, b| middle(*a).total_cmp(&middle(*b)));
            let kids = [self.build(span.start..span.start + half), self.build(span.start + half..span.end)];
            self.nodes[at].kids = Some(kids);
        }
        at
    }

    /// Distance to the surface, positive outside.
    fn distance(&self, p: P3, stack: &mut Vec<(f64, usize)>) -> f64 {
        let (mut best, mut near) = (f64::INFINITY, None);
        stack.clear();
        stack.push((0.0, 0));
        while let Some((gap, n)) = stack.pop() {
            if gap >= best {
                continue;
            }
            let node = &self.nodes[n];
            if let Some(kids) = node.kids {
                let mut kids = kids.map(|k| (self.nodes[k].space.gap(p), k));
                if kids[0].0 < kids[1].0 {
                    kids.swap(0, 1);
                }
                stack.extend(kids);
                continue;
            }
            for f in &self.order[node.span.clone()] {
                let (q, part) = closest(p, self.corners(*f));
                let d = sub(p, q);
                let d2 = dot(d, d);
                if d2 < best {
                    best = d2;
                    near = Some((*f, part, d));
                }
            }
        }
        let Some((f, part, d)) = near else { return f64::NAN };
        let n = match part {
            Part::Face => self.normal[f],
            Part::Corner(k) => self.corner_normal[self.faces[f][k]],
            Part::Edge(k) => self.edge_normal[f][k],
        };
        if dot(d, n) < 0.0 { -best.sqrt() } else { best.sqrt() }
    }

    fn distances(&self, points: &[P3]) -> Vec<f64> {
        np::parallel(points.len(), THREADS, |part| {
            let mut stack = vec![];
            points[part].iter().map(|p| self.distance(*p, &mut stack)).collect::<Vec<_>>()
        })
        .concat()
    }
}

#[derive(Default)]
struct Stats {
    rms: f64,
    p95: f64,
    outside: f64,
    outside_percent: f64,
    excess_volume: f64,
    gouge_volume: f64,
    excess: f64,
    gouge: f64,
}

/// Python's `max`: the first of equal values.
fn larger(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

fn stats(dev: &[f64], w: &[f64], tol: f64) -> Stats {
    let area = np::sum(w);
    let mut s = Stats::default();
    if !dev.is_empty() {
        s.excess = larger(np::max(dev.iter().copied()), 0.0);
        s.gouge = larger(-np::min(dev.iter().copied()), 0.0);
    }
    if area <= 0.0 {
        return s;
    }
    let each = |f: &dyn Fn(f64, f64) -> f64| np::sum(&dev.iter().zip(w).map(|(d, w)| f(*d, *w)).collect::<Vec<_>>());
    s.rms = (each(&|d, w| w * d * d) / area).sqrt();
    let outside: Vec<f64> = dev.iter().zip(w).filter(|(d, _)| d.abs() > tol).map(|(_, w)| *w).collect();
    s.outside = np::sum(&outside);
    s.outside_percent = 100.0 * s.outside / area;
    s.excess_volume = each(&|d, w| w * d.max(0.0));
    s.gouge_volume = each(&|d, w| w * (-d).max(0.0));
    let size: Vec<f64> = dev.iter().map(|d| d.abs()).collect();
    let order = np::argsort(&size);
    let mut total = 0.0;
    let sums: Vec<f64> = order
        .iter()
        .map(|i| {
            total += w[*i];
            total
        })
        .collect();
    let at = sums.partition_point(|c| *c < 0.95 * total).min(order.len() - 1);
    s.p95 = size[order[at]];
    s
}

/// Samples of `from` against `to`. `sign` 1 for the remaining part against the design, -1 the other way.
fn direction(from: &Surface, to: &Surface, sign: f64, tol: f64, x: Option<(f64, f64)>) -> Stats {
    let mut points = from.points.clone();
    let mut weight = vec![0.0; points.len()];
    for e in &from.edges {
        let [a, b] = e.ends.map(|i| from.points[i]);
        points.push(scale(add(a, b), 0.5));
        weight.push((from.area[e.faces[0]] + from.area[e.faces[1]]) / 3.0);
    }
    if let Some((lo, hi)) = x {
        let inside: Vec<bool> = points.iter().map(|p| p[0] >= lo && p[0] <= hi).collect();
        let mut keep = inside.iter();
        points.retain(|_| *keep.next().unwrap_or(&true));
        let mut keep = inside.iter();
        weight.retain(|_| *keep.next().unwrap_or(&true));
    }
    let dev: Vec<f64> = to.distances(&points).into_iter().map(|d| sign * d).collect();
    stats(&dev, &weight, tol)
}

/// `carve_job.part_check(design, remaining, tolerance, x_limits)`
pub fn check(design: &Mesh, remaining: &Mesh, tolerance: f64, x: Option<(f64, f64)>) -> Res<Checked> {
    if tolerance.is_nan() || tolerance <= 0.0 {
        return value("tolerance must be positive");
    }
    let design = Surface::new(design, "design")?;
    let remaining = Surface::new(remaining, "remaining")?;
    let a = direction(&remaining, &design, 1.0, tolerance, x);
    let b = direction(&design, &remaining, -1.0, tolerance, x);
    let (rms, p95) = (larger(a.rms, b.rms), larger(a.p95, b.p95));
    let (excess, gouge) = (larger(a.excess, b.excess), larger(a.gouge, b.gouge));
    Ok(Checked {
        rms,
        p95,
        excess,
        gouge: gouge.abs(),
        raw: json!({
            "rms_mm": rms,
            "p95_abs_mm": p95,
            "max_excess_mm": excess,
            "max_gouge_mm": gouge,
            "area_outside_tolerance_mm2": a.outside,
            "area_outside_tolerance_percent": a.outside_percent,
            "excess_volume_mm3": a.excess_volume,
            "gouge_volume_mm3": a.gouge_volume,
            "basis": "worst of the two directions; areas and volumes from remaining->design",
            "rms": rms,
            "p95": p95,
            "max_excess": excess,
            "max_gouge": gouge,
        }),
    })
}
