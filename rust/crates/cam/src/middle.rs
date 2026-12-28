//! The middle line of a shape with its distance to the edge: where a V cutter runs, and how deep.
//! It is read from a Delaunay triangulation of the densely sampled outline: the centres of the circles
//! through the corners of neighbouring triangles follow the middle.
use crate::flat::{dist, inside, segment_distance, Shape, P2};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::collections::HashMap;

/// An end at the joint of two chords is kept when leaving it out would leave more wood than this, mm.
const LOST: f64 = 0.015;
const MAX_POINTS: usize = 60_000;

/// A line of the middle: points with their distance to the edge.
pub type Line = Vec<[f64; 3]>;

pub struct Net {
    nodes: Vec<[f64; 3]>,
    links: Vec<Vec<usize>>,
    /// Ends that point at a joint between two chords of a curve. They are not ends of the shape.
    soft: Vec<bool>,
}

fn sample(shapes: &[Shape]) -> (Vec<P2>, Vec<[usize; 2]>, Vec<[usize; 2]>, Vec<bool>) {
    let length: f64 = shapes.iter().flatten().map(|r| (0..r.len()).map(|i| dist(r[i], r[(i + 1) % r.len()])).sum::<f64>()).sum();
    let step = (length / MAX_POINTS as f64).max(0.15);
    let mut seen: HashMap<(i64, i64), usize> = HashMap::new();
    let (mut pts, mut edges, mut next, mut sharp): (Vec<P2>, Vec<[usize; 2]>, Vec<[usize; 2]>, Vec<bool>) = Default::default();
    for r in shapes.iter().flatten() {
        let n = r.len();
        let mut ids = vec![];
        for i in 0..n {
            let (o, a, b) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
            let turn = {
                let (u, v) = ([a[0] - o[0], a[1] - o[1]], [b[0] - a[0], b[1] - a[1]]);
                (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
            };
            let k = (dist(a, b) / step).ceil().max(1.0) as usize;
            for j in 0..k {
                let t = j as f64 / k as f64;
                let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                let id = *seen.entry(((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64)).or_insert_with(|| {
                    pts.push(p);
                    next.push([usize::MAX; 2]);
                    sharp.push(false);
                    pts.len() - 1
                });
                sharp[id] |= j == 0 && turn.abs() > 0.5;
                if ids.last() != Some(&id) {
                    ids.push(id);
                }
            }
        }
        for i in 0..ids.len() {
            let (a, b) = (ids[i], ids[(i + 1) % ids.len()]);
            if a != b {
                edges.push([a, b]);
                next[a][1] = b;
                next[b][0] = a;
            }
        }
    }
    (pts, edges, next, sharp)
}

impl Net {
    /// `corners` runs the lines out into sharp corners, up to the surface.
    pub fn new(shapes: &[Shape], corners: bool) -> Result<Net, String> {
        let (pts, edges, next, sharp) = sample(shapes);
        let failed = |e: String| format!("the outline cannot be divided: {e}");
        let mut t: ConstrainedDelaunayTriangulation<Point2<f64>> =
            ConstrainedDelaunayTriangulation::bulk_load_cdt(pts.iter().map(|p| Point2::new(p[0], p[1])).collect(), vec![]).map_err(|e| failed(format!("{e:?}")))?;
        // the loader sorts its points
        let ids: HashMap<(u64, u64), _> = t.vertices().map(|v| ((v.position().x.to_bits(), v.position().y.to_bits()), v.fix())).collect();
        let handles: Vec<_> = pts.iter().map(|p| ids.get(&(p[0].to_bits(), p[1].to_bits())).copied()).collect();
        let mut back = HashMap::new();
        for (i, h) in handles.iter().enumerate() {
            back.insert(h.ok_or(failed("a point is lost".into()))?, i);
        }
        for [a, b] in edges {
            if let (Some(a), Some(b)) = (handles[a], handles[b]) {
                if t.can_add_constraint(a, b) {
                    t.add_constraint(a, b);
                }
            }
        }
        let mut net = Net { nodes: vec![], links: vec![], soft: vec![] };
        // which triangles lie inside: one test per region between the outlines
        let count = t.num_all_faces();
        let mut own = vec![usize::MAX; count];
        let mut known = vec![false; count];
        for f in t.inner_faces() {
            if known[f.fix().index()] {
                continue;
            }
            let c = f.center();
            let within = inside([c.x, c.y], shapes);
            let mut todo = vec![f];
            known[f.fix().index()] = true;
            while let Some(f) = todo.pop() {
                if within {
                    let q = f.positions();
                    let longest = (0..3).map(|k| q[k].distance_2(q[(k + 1) % 3])).fold(0.0, f64::max);
                    if f.area() < 1e-6 * longest {
                        continue; // three points of one straight edge
                    }
                    let (c, _) = f.circumcircle();
                    let c = [c.x, c.y];
                    let mut d = f64::INFINITY;
                    for v in f.vertices() {
                        let i = back[&v.fix()];
                        for o in next[i] {
                            d = d.min(if o == usize::MAX { dist(c, pts[i]) } else { segment_distance(c, pts[i], pts[o]) });
                        }
                    }
                    own[f.fix().index()] = net.add([c[0], c[1], d]);
                }
                for e in f.adjacent_edges() {
                    if e.is_constraint_edge() {
                        continue;
                    }
                    if let Some(g) = e.rev().face().as_inner() {
                        if !known[g.fix().index()] {
                            known[g.fix().index()] = true;
                            todo.push(g);
                        }
                    }
                }
            }
        }
        for f in t.inner_faces() {
            let a = own[f.fix().index()];
            if a == usize::MAX {
                continue;
            }
            let edges = f.adjacent_edges();
            for e in edges {
                let Some(g) = e.rev().face().as_inner() else { continue };
                let b = own[g.fix().index()];
                if !e.is_constraint_edge() && b != usize::MAX && a < b {
                    net.link(a, b);
                }
            }
            {
                for k in 0..3 {
                    let (e, o) = (edges[k], edges[(k + 1) % 3]);
                    let i = back[&e.to().fix()];
                    if !(e.is_constraint_edge() && o.is_constraint_edge()) {
                        continue;
                    }
                    if !sharp[i] {
                        net.soft[a] = true;
                    } else if corners {
                        let v = net.add([pts[i][0], pts[i][1], 0.0]);
                        net.link(a, v);
                    }
                }
            }
        }
        net.merge();
        net.trim();
        Ok(net)
    }

    fn add(&mut self, p: [f64; 3]) -> usize {
        self.nodes.push(p);
        self.links.push(vec![]);
        self.soft.push(false);
        self.nodes.len() - 1
    }

    fn link(&mut self, a: usize, b: usize) {
        self.links[a].push(b);
        self.links[b].push(a);
    }

    /// Nodes at the same place become one.
    fn merge(&mut self) {
        let mut at: HashMap<(i64, i64), usize> = HashMap::new();
        let mut to = vec![0; self.nodes.len()];
        let mut out = Net { nodes: vec![], links: vec![], soft: vec![] };
        for (i, p) in self.nodes.iter().enumerate() {
            to[i] = *at.entry(((p[0] * 500.0).round() as i64, (p[1] * 500.0).round() as i64)).or_insert_with(|| out.add(*p));
            out.soft[to[i]] |= self.soft[i];
            let kept = &mut out.nodes[to[i]];
            kept[2] = kept[2].min(p[2]);
        }
        let mut pairs: Vec<(usize, usize)> = vec![];
        for (i, l) in self.links.iter().enumerate() {
            pairs.extend(l.iter().map(|j| (to[i].min(to[*j]), to[i].max(to[*j]))).filter(|(a, b)| a != b));
        }
        pairs.sort_unstable();
        pairs.dedup();
        for (a, b) in pairs {
            out.link(a, b);
        }
        *self = out;
    }

    /// The line from an end to the next branching.
    fn twig(&self, end: usize) -> (Vec<(usize, usize)>, f64, usize) {
        let (mut prev, mut at) = (end, self.links[end][0]);
        let mut l = dist2(self.nodes[prev], self.nodes[at]);
        let mut path = vec![(prev, at)];
        while self.links[at].len() == 2 && path.len() <= self.nodes.len() {
            let n = if self.links[at][0] == prev { self.links[at][1] } else { self.links[at][0] };
            l += dist2(self.nodes[at], self.nodes[n]);
            path.push((at, n));
            (prev, at) = (at, n);
        }
        (path, l, at)
    }

    fn cut(&mut self, paths: Vec<(usize, usize)>) {
        for (a, b) in paths {
            self.links[a].retain(|x| *x != b);
            self.links[b].retain(|x| *x != a);
        }
    }

    /// Takes away the ends at the joints of curves.
    fn trim(&mut self) {
        let alone: Vec<bool> = self.links.iter().map(Vec::is_empty).collect();
        let mut gone = vec![];
        for i in (0..self.nodes.len()).filter(|i| self.soft[*i] && self.links[*i].len() == 1) {
            let (path, _, at) = self.twig(i);
            // the circle at the end reaches this much further than the one at the branching: wood that stays
            let (e, b) = (self.nodes[i], self.nodes[at]);
            let lost = e[2] + dist([e[0], e[1]], [b[0], b[1]]) - b[2];
            if self.links[at].len() > 2 && lost < LOST {
                gone.extend(path);
            }
        }
        let ends: std::collections::HashSet<usize> = gone.iter().map(|p| p.0).collect();
        self.cut(gone);
        self.keep(|n, i| !n.links[i].is_empty() || alone[i] || !ends.contains(&i));
    }

    fn keep(&mut self, f: impl Fn(&Net, usize) -> bool) {
        let keep: Vec<usize> = (0..self.nodes.len()).filter(|i| f(self, *i)).collect();
        let to: HashMap<usize, usize> = keep.iter().enumerate().map(|(n, i)| (*i, n)).collect();
        *self = Net {
            nodes: keep.iter().map(|i| self.nodes[*i]).collect(),
            links: keep.iter().map(|i| self.links[*i].iter().filter_map(|j| to.get(j).copied()).collect()).collect(),
            soft: keep.iter().map(|i| self.soft[*i]).collect(),
        };
    }

    /// Lines between the branchings, in an order that needs few lifts. A shape whose middle is one point
    /// (a round dot) gives a line of one point.
    pub fn lines(&self) -> Vec<Line> {
        let mut out: Vec<Line> = vec![];
        let mut used: std::collections::HashSet<(usize, usize)> = Default::default();
        let key = |a: usize, b: usize| (a.min(b), a.max(b));
        // ends first, so that a line starts at a corner, at the surface
        let mut starts: Vec<usize> = (0..self.nodes.len()).collect();
        starts.sort_by_key(|i| match self.links[*i].len() {
            0 => 0,
            1 => 1,
            2 => 3,
            _ => 2,
        });
        for s in starts {
            if self.links[s].is_empty() {
                out.push(vec![self.nodes[s]]);
                continue;
            }
            let mut from = s;
            loop {
                let Some(mut to) = self.links[from].iter().copied().find(|b| !used.contains(&key(from, *b))) else { break };
                let mut line = vec![self.nodes[from]];
                let mut at = from;
                loop {
                    used.insert(key(at, to));
                    line.push(self.nodes[to]);
                    if self.links[to].len() != 2 {
                        break;
                    }
                    let Some(n) = self.links[to].iter().copied().find(|n| !used.contains(&key(to, *n))) else { break };
                    at = to;
                    to = n;
                }
                from = to;
                out.push(line);
            }
        }
        out
    }

    /// Removes short twigs, so that a letter becomes its single line.
    pub fn prune(&mut self) {
        for _ in 0..2 {
            let mut gone = vec![];
            for i in (0..self.nodes.len()).filter(|i| self.links[*i].len() == 1) {
                let (path, l, at) = self.twig(i);
                if self.links[at].len() > 2 && l < 1.5 * self.nodes[at][2] {
                    gone.extend(path);
                }
            }
            self.cut(gone);
        }
        self.keep(|n, i| !n.links[i].is_empty());
    }
}

fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    dist([a[0], a[1]], [b[0], b[1]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flat::{circle, shapes};
    use serde_json::json;

    #[test]
    fn a_rectangle_has_a_ridge_and_four_corners() {
        let s = shapes(&json!({"x": 0, "y": 0, "width": 40, "height": 10}), "op").unwrap();
        let lines = Net::new(&s, true).unwrap().lines();
        let points: Vec<_> = lines.iter().flatten().collect();
        for c in [[0.0, 0.0], [40.0, 0.0], [40.0, 10.0], [0.0, 10.0]] {
            assert!(points.iter().any(|p| dist([p[0], p[1]], c) < 1e-6 && p[2] == 0.0), "{c:?}");
        }
        for p in &points {
            let true_d = p[0].min(40.0 - p[0]).min(p[1]).min(10.0 - p[1]);
            assert!((p[2] - true_d).abs() < 0.01, "{p:?} {true_d}");
        }
        let length: f64 = lines.iter().map(|l| l.windows(2).map(|w| dist2(w[0], w[1])).sum::<f64>()).sum();
        assert!((length - (30.0 + 4.0 * 50f64.sqrt())).abs() < 0.5, "{length}");
    }

    #[test]
    fn a_dot_is_one_point_and_a_ring_is_a_circle() {
        let dot = Net::new(&[vec![circle([5.0, 5.0], 2.0)]], true).unwrap().lines();
        assert!(dot.iter().flatten().all(|p| dist([p[0], p[1]], [5.0, 5.0]) < 0.02 && (p[2] - 2.0).abs() < 0.02), "{dot:?}");
        assert!(!dot.is_empty());
        let mut hole = circle([0.0, 0.0], 8.0);
        hole.reverse();
        let ring = Net::new(&[vec![circle([0.0, 0.0], 10.0), hole]], true).unwrap().lines();
        assert!(ring.iter().flatten().all(|p| (p[0].hypot(p[1]) - 9.0).abs() < 0.02 && (p[2] - 1.0).abs() < 0.02));
    }
}
