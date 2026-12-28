//! The number functions of Python and numpy whose last bit can decide a printed digit or a number of steps.
pub use std::f64::consts::PI;

pub type Point = (f64, f64);

/// `math.dist`: the root corrected with the exact rounding errors of the squares.
pub fn dist_n<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    let (mut sum, mut error) = (0.0, 0.0);
    for (p, q) in a.into_iter().zip(b) {
        let d = p - q;
        let square = d * d;
        let next = sum + square;
        let back = next - sum;
        error += (sum - (next - back)) + (square - back) + d.mul_add(d, -square);
        sum = next;
    }
    let root = (sum + error).sqrt();
    if root == 0.0 {
        return 0.0;
    }
    let square = root * root;
    let rest = (sum - square) - root.mul_add(root, -square) + error;
    root + rest / (2.0 * root)
}

pub fn dist(a: Point, b: Point) -> f64 {
    dist_n([a.0, a.1], [b.0, b.1])
}

/// Length of an open path with the compensated `sum` that Python has had since 3.12.
pub fn length(path: &[Point]) -> f64 {
    let (mut sum, mut error) = (0.0f64, 0.0);
    for pair in path.windows(2) {
        let d = dist(pair[0], pair[1]);
        let next = sum + d;
        error += if sum.abs() >= d.abs() { (sum - next) + d } else { (d - next) + sum };
        sum = next;
    }
    sum + error
}

/// `numpy.linspace`.
pub fn linspace(start: f64, stop: f64, count: usize) -> Vec<f64> {
    let step = (stop - start) / (count - 1) as f64;
    let mut out: Vec<f64> = (0..count).map(|i| i as f64 * step + start).collect();
    out[count - 1] = stop;
    out
}

/// `numpy.arange`.
pub fn arange(start: f64, stop: f64, step: f64) -> Vec<f64> {
    let count = ((stop - start) / step).ceil() as usize;
    let delta = (start + step) - start;
    (0..count).map(|i| start + i as f64 * delta).collect()
}

/// `numpy.interp` for an x within the table.
pub fn interp(x: f64, table: &[Point]) -> f64 {
    let j = table.iter().rposition(|p| p.0 <= x).unwrap_or(0);
    let (x0, y0) = table[j];
    match table.get(j + 1) {
        Some(&(x1, y1)) if x != x0 => (y1 - y0) / (x1 - x0) * (x - x0) + y0,
        _ => y0,
    }
}

/// Points on a circle from angle `from` to `to`, both included.
pub fn arc(centre: Point, r: f64, from: f64, to: f64, count: usize) -> Vec<Point> {
    linspace(from, to, count).into_iter().map(|w| (centre.0 + r * w.cos(), centre.1 + r * w.sin())).collect()
}

pub fn reversed(path: &[Point]) -> Vec<Point> {
    path.iter().rev().copied().collect()
}
