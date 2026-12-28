//! Sine and cosine to the last bit. The cell a sample falls in depends on it, and the C libraries differ: musl's is one
//! unit off in about one of ten angles where glibc's, which Python uses, is not.

/// A number as an unevaluated sum of two.
type Pair = (f64, f64);

/// Quarter turn.
const QUARTER: [f64; 3] = [std::f64::consts::FRAC_PI_2, 6.123233995736766e-17, -1.4973849048591833e-33];

fn sum(a: f64, b: f64) -> Pair {
    let s = a + b;
    let t = s - a;
    (s, (a - (s - t)) + (b - t))
}

fn add(a: Pair, b: Pair) -> Pair {
    let (s, e) = sum(a.0, b.0);
    sum(s, e + a.1 + b.1)
}

fn mul(a: Pair, b: Pair) -> Pair {
    let p = a.0 * b.0;
    sum(p, a.0.mul_add(b.0, -p) + a.0 * b.1 + a.1 * b.0)
}

fn div(a: Pair, k: f64) -> Pair {
    let q = a.0 / k;
    sum(q, (-q.mul_add(k, -a.0) + a.1) / k)
}

/// 1 - s/(n(n+1)) (1 - s/((n+2)(n+3)) (...))
fn series(s: Pair, n: usize) -> Pair {
    (0..14).rev().fold((1.0, 0.0), |rest, i| {
        let k = ((n + 2 * i) * (n + 2 * i + 1)) as f64;
        let (a, b) = div(mul(s, rest), k);
        add((1.0, 0.0), (-a, -b))
    })
}

/// `t.sin_cos()` of glibc, for angles of a few turns. Rounded correctly elsewhere, which differs once in 400 angles.
pub fn sin_cos(t: f64) -> (f64, f64) {
    if cfg!(target_env = "gnu") { t.sin_cos() } else { exact(t) }
}

fn exact(t: f64) -> (f64, f64) {
    let k = (t / QUARTER[0]).round();
    let r = QUARTER.into_iter().fold((t, 0.0), |r, q| {
        let p = -k * q;
        add(r, (p, (-k).mul_add(q, -p)))
    });
    let square = mul(r, r);
    let (sin, cos) = (mul(r, series(square, 2)).0, series(square, 1).0);
    match (k as i64).rem_euclid(4) {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_to_the_library() {
        for t in (0..3600).map(|i| (i as f64 / 10.0).to_radians()) {
            let ((s, c), (sin, cos)) = (exact(t), t.sin_cos());
            assert!((s - sin).abs() < 2.3e-16 && (c - cos).abs() < 2.3e-16, "{t} {s} {sin} {c} {cos}");
        }
    }
}
