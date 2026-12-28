//! The numpy and scipy operations of the model scripts.
pub mod grid;
mod kdtree;
mod rng;

pub use kdtree::KdTree;
pub use rng::Rng;
use std::cmp::Ordering;

pub type P3 = [f64; 3];

pub fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn scale(a: P3, k: f64) -> P3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}

/// `np.sum` of a contiguous array: pairwise, so that the last bits agree too.
pub fn sum(v: &[f64]) -> f64 {
    let n = v.len();
    if n < 8 {
        return v.iter().fold(-0.0, |s, x| s + x);
    }
    if n <= 128 {
        let mut r: [f64; 8] = v[..8].try_into().expect("eight values");
        let whole = n - n % 8;
        for c in v[8..whole].as_chunks::<8>().0 {
            r.iter_mut().zip(c).for_each(|(r, x)| *r += x);
        }
        let s = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        return v[whole..].iter().fold(s, |s, x| s + x);
    }
    let half = n / 2 - (n / 2) % 8;
    sum(&v[..half]) + sum(&v[half..])
}

pub fn mean(v: &[f64]) -> f64 {
    sum(v) / v.len() as f64
}

pub fn min(v: impl IntoIterator<Item = f64>) -> f64 {
    v.into_iter().fold(f64::INFINITY, f64::min)
}

pub fn max(v: impl IntoIterator<Item = f64>) -> f64 {
    v.into_iter().fold(f64::NEG_INFINITY, f64::max)
}

/// Lowest and highest corner.
pub fn bounds(p: &[P3]) -> (P3, P3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for q in p {
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    (lo, hi)
}

/// `np.round(v, digits)`. Python's own `round` of a float is `millroom_py::round`.
pub fn round(v: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits.abs());
    if digits >= 0 { (v * k).round_ties_even() / k } else { (v / k).round_ties_even() * k }
}

/// `np.percentile(v, q)` with the linear method. `q` in percent.
pub fn percentile(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_unstable_by(f64::total_cmp);
    let at = q / 100.0 * (s.len() - 1) as f64;
    let i = at.floor() as usize;
    let (a, b) = (s[i], s[(i + 1).min(s.len() - 1)]);
    let t = at - i as f64;
    if t >= 0.5 { b - (b - a) * (1.0 - t) } else { a + (b - a) * t }
}

/// `np.linspace(a, b, n)`
pub fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    if n < 2 {
        return vec![a; n];
    }
    let step = (b - a) / (n - 1) as f64;
    let mut v: Vec<f64> = (0..n).map(|i| i as f64 * step + a).collect();
    v[n - 1] = b;
    v
}

/// `np.arange(a, b, step)` of floats.
pub fn arange(a: f64, b: f64, step: f64) -> Vec<f64> {
    let n = ((b - a) / step).ceil().max(0.0) as usize;
    let delta = (a + step) - a;
    (0..n).map(|i| if i == 1 { a + step } else { a + i as f64 * delta }).collect()
}

/// `np.interp(x, xs, ys)`
pub fn interp(x: f64, xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len();
    if x.is_nan() {
        return x;
    }
    if x >= xs[n - 1] {
        return ys[n - 1];
    }
    if x < xs[0] {
        return ys[0];
    }
    let j = xs.partition_point(|v| *v <= x) - 1;
    if xs[j] == x {
        return ys[j];
    }
    (ys[j + 1] - ys[j]) / (xs[j + 1] - xs[j]) * (x - xs[j]) + ys[j]
}

/// `np.argsort(kind="stable")` of floats.
pub fn argsort(v: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..v.len()).collect();
    order.sort_by(|a, b| v[*a].partial_cmp(&v[*b]).unwrap_or(Ordering::Equal));
    order
}

/// `np.unique(rows, axis=0, return_index, return_inverse, return_counts)`: rows in ascending order.
pub struct Unique {
    /// For each distinct row, its first place in the input.
    pub first: Vec<usize>,
    /// For each input row, its place among the distinct ones.
    pub inverse: Vec<usize>,
    pub counts: Vec<usize>,
}

pub fn unique<T: PartialOrd>(rows: &[T]) -> Unique {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|a, b| rows[*a].partial_cmp(&rows[*b]).unwrap_or(Ordering::Equal));
    let mut out = Unique { first: vec![], inverse: vec![0; rows.len()], counts: vec![] };
    for (n, &i) in order.iter().enumerate() {
        if n == 0 || rows[order[n - 1]] != rows[i] {
            out.first.push(i);
            out.counts.push(0);
        }
        let at = out.first.len() - 1;
        out.inverse[i] = at;
        out.counts[at] += 1;
    }
    out
}

/// Corners of the convex hull of points in a plane, counter-clockwise from the lowest (x, y). No collinear points.
pub fn hull(points: &[[f64; 2]]) -> Vec<usize> {
    let u = unique(points);
    let ids = u.first;
    if ids.len() < 3 {
        return ids;
    }
    let turn = |a: usize, b: usize, c: usize| {
        let (a, b, c) = (points[a], points[b], points[c]);
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let chain = |ids: &mut dyn Iterator<Item = usize>| {
        let mut out: Vec<usize> = vec![];
        for i in ids {
            while out.len() > 1 && turn(out[out.len() - 2], out[out.len() - 1], i) <= 0.0 {
                out.pop();
            }
            out.push(i);
        }
        out.pop();
        out
    };
    let mut lower = chain(&mut ids.iter().copied());
    lower.extend(chain(&mut ids.iter().rev().copied()));
    lower
}

/// Runs `work` on equal parts of 0..n, one per thread, and returns the answers in order.
pub fn parallel<T: Send>(n: usize, threads: usize, work: impl Fn(std::ops::Range<usize>) -> T + Sync) -> Vec<T> {
    let threads = threads.clamp(1, n.max(1));
    let part = n.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let work = &work;
        let running: Vec<_> =
            (0..threads).map(|t| scope.spawn(move || work((t * part).min(n)..((t + 1) * part).min(n)))).collect();
        running.into_iter().map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    })
}
