//! Nearest neighbours in space, for scipy's `cKDTree`. The order of points at the same distance is by index, which
//! scipy does not promise.
use super::P3;
use std::collections::BinaryHeap;

const LEAF: usize = 12;

struct Node {
    lo: P3,
    hi: P3,
    /// Points of a leaf, or the two children.
    span: std::ops::Range<usize>,
    kids: Option<[usize; 2]>,
}

pub struct KdTree {
    points: Vec<P3>,
    ids: Vec<usize>,
    nodes: Vec<Node>,
}

#[derive(PartialEq)]
struct Found(f64, usize);
impl Eq for Found {}
impl PartialOrd for Found {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Found {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0).then(self.1.cmp(&o.1))
    }
}

fn d2(a: P3, b: P3) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

impl KdTree {
    pub fn new(points: &[P3]) -> Self {
        let mut tree = KdTree { points: points.to_vec(), ids: (0..points.len()).collect(), nodes: vec![] };
        if !points.is_empty() {
            tree.build(0..points.len());
        }
        tree
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    fn build(&mut self, span: std::ops::Range<usize>) -> usize {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for i in &self.ids[span.clone()] {
            for k in 0..3 {
                lo[k] = lo[k].min(self.points[*i][k]);
                hi[k] = hi[k].max(self.points[*i][k]);
            }
        }
        let at = self.nodes.len();
        self.nodes.push(Node { lo, hi, span: span.clone(), kids: None });
        if span.len() > LEAF {
            let axis = (0..3).max_by(|a, b| (hi[*a] - lo[*a]).total_cmp(&(hi[*b] - lo[*b]))).unwrap_or(0);
            let mid = span.len() / 2;
            let points = &self.points;
            self.ids[span.clone()].select_nth_unstable_by(mid, |a, b| points[*a][axis].total_cmp(&points[*b][axis]));
            let a = self.build(span.start..span.start + mid);
            let b = self.build(span.start + mid..span.end);
            self.nodes[at].kids = Some([a, b]);
        }
        at
    }

    fn gap(&self, node: usize, q: P3) -> f64 {
        let n = &self.nodes[node];
        let mut s = 0.0;
        for (k, v) in q.iter().enumerate() {
            let d = (n.lo[k] - v).max(v - n.hi[k]).max(0.0);
            s += d * d;
        }
        s
    }

    /// Up to `k` nearest points as (distance, index), nearest first.
    pub fn nearest(&self, q: P3, k: usize) -> Vec<(f64, usize)> {
        let mut heap: BinaryHeap<Found> = BinaryHeap::with_capacity(k + 1);
        if k > 0 && !self.is_empty() {
            self.visit(0, q, k, &mut heap);
        }
        heap.into_sorted_vec().into_iter().map(|f| (f.0.sqrt(), f.1)).collect()
    }

    fn visit(&self, node: usize, q: P3, k: usize, heap: &mut BinaryHeap<Found>) {
        if heap.len() == k && heap.peek().is_some_and(|w| self.gap(node, q) > w.0) {
            return;
        }
        match self.nodes[node].kids {
            Some([a, b]) => {
                let (a, b) = if self.gap(a, q) <= self.gap(b, q) { (a, b) } else { (b, a) };
                self.visit(a, q, k, heap);
                self.visit(b, q, k, heap);
            }
            None => {
                for i in &self.ids[self.nodes[node].span.clone()] {
                    let f = Found(d2(self.points[*i], q), *i);
                    if heap.len() < k {
                        heap.push(f);
                    } else if heap.peek().is_some_and(|w| f < *w) {
                        heap.pop();
                        heap.push(f);
                    }
                }
            }
        }
    }

    /// Indices of the points with a distance of at most `r`, ascending.
    pub fn within(&self, q: P3, r: f64) -> Vec<usize> {
        let (mut out, mut stack) = (vec![], vec![]);
        if !self.is_empty() && r >= 0.0 {
            stack.push(0);
        }
        while let Some(n) = stack.pop() {
            if self.gap(n, q) > r * r {
                continue;
            }
            match self.nodes[n].kids {
                Some(kids) => stack.extend(kids),
                None => {
                    let ids = &self.ids[self.nodes[n].span.clone()];
                    out.extend(ids.iter().copied().filter(|i| d2(self.points[*i], q) <= r * r));
                }
            }
        }
        out.sort_unstable();
        out
    }
}
