//! Numbers as Python, numpy and glibc give them.
//!
//! `hypot` and `dist` are written out: a cell of the grid lies inside a circle or not by their last bit, and musl's
//! `hypot` differs from glibc's in one of seven lengths. Sine, cosine, tangent, arc tangent and power come from the C
//! library, and there musl, glibc and numpy differ in the last bit. The test `last_bits_do_not_matter` shows that the
//! programs do not depend on it.
pub type P2 = [f64; 2];

pub fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn scale(k: f64, a: P2) -> P2 {
    [k * a[0], k * a[1]]
}

/// `((a - b) ** 2).sum()`
pub fn square_dist(a: P2, b: P2) -> f64 {
    let d = sub(a, b);
    d[0] * d[0] + d[1] * d[1]
}

/// In tests, moves a result by one unit in the last place, up or down or not at all, and the same result always the
/// same way, as another library would.
#[cfg(not(test))]
fn last_bit(v: f64) -> f64 {
    v
}

#[cfg(test)]
pub use wobble::last_bit;

#[cfg(test)]
pub mod wobble {
    use std::cell::Cell;
    thread_local!(static STATE: Cell<u64> = const { Cell::new(0) });

    /// 0 turns it off.
    pub fn seed(v: u64) {
        STATE.set(v);
    }

    pub fn last_bit(v: f64) -> f64 {
        let seed = STATE.get();
        if seed == 0 || v == 0.0 {
            return v;
        }
        let mix = (v.to_bits() ^ seed).wrapping_mul(0xbf58476d1ce4e5b9);
        match (mix ^ mix >> 31).wrapping_mul(0x94d049bb133111eb) >> 62 {
            0 => v.next_up(),
            1 => v.next_down(),
            _ => v,
        }
    }
}

pub fn sin(v: f64) -> f64 {
    last_bit(v.sin())
}

pub fn cos(v: f64) -> f64 {
    last_bit(v.cos())
}

pub fn tan(v: f64) -> f64 {
    last_bit(v.tan())
}

pub fn atan2(y: f64, x: f64) -> f64 {
    last_bit(y.atan2(x))
}

pub fn pow(v: f64, k: f64) -> f64 {
    last_bit(v.powf(k))
}

/// `a @ b`. OpenBLAS may round once where this rounds twice.
pub fn dot(a: P2, b: P2) -> f64 {
    last_bit(a[0] * b[0] + a[1] * b[1])
}

/// `hypot` of glibc, for lengths far from the limits of the number range.
pub fn hypot(x: f64, y: f64) -> f64 {
    let (x, y) = (x.abs(), y.abs());
    let (a, b) = if x < y { (y, x) } else { (x, y) };
    if b <= a * f64::EPSILON / 4.0 {
        return a + b;
    }
    let h = (a * a + b * b).sqrt();
    let (t1, t2) = if h <= 2.0 * b {
        let d = h - b;
        (a * (2.0 * d - a), (d - 2.0 * (a - b)) * d)
    } else {
        let d = h - a;
        (2.0 * d * (a - 2.0 * b), (4.0 * d - b) * b + d * d)
    };
    h - (t1 + t2) / (2.0 * h)
}

/// `math.dist(a, b)` of Python 3.12: a sum in two parts and one correction of the root.
pub fn dist<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    let d: [f64; N] = std::array::from_fn(|i| (a[i] - b[i]).abs());
    let max = d.iter().copied().fold(0.0, f64::max);
    if max < f64::MIN_POSITIVE {
        return max;
    }
    // 2^-e with max = m * 2^e and m from 0.5 to 1
    let e = (max.to_bits() >> 52) as i32 - 1022;
    let unit = 2f64.powi(-e);
    let (mut sum, mut low1, mut low2) = (1.0, 0.0, 0.0);
    let mut put = |a: f64, b: f64| {
        let p = a * b;
        let s = sum + p;
        low1 += a.mul_add(b, -p);
        low2 += p - (s - sum);
        sum = s;
        sum - 1.0 + (low1 + low2)
    };
    let mut rest = 0.0;
    for v in d {
        rest = put(v * unit, v * unit);
    }
    let h = rest.sqrt();
    (h + put(-h, h) / (2.0 * h)) / unit
}

/// `a % b` for a positive `b`.
pub fn modulo(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r < 0.0 { r + b } else { r.abs() }
}

/// `sum()` of floats since Python 3.12, which carries the lost part along.
pub fn py_sum(v: impl IntoIterator<Item = f64>) -> f64 {
    let (mut s, mut lost) = (0.0f64, 0.0);
    for x in v {
        let t = s + x;
        lost += if s.abs() >= x.abs() { (s - t) + x } else { (x - t) + s };
        s = t;
    }
    s + lost
}

/// `np.unwrap(angles)`: no step between two angles larger than half a turn.
pub fn unwrap(angles: &[f64]) -> Vec<f64> {
    use std::f64::consts::PI;
    let mut out = angles.to_vec();
    let mut correct = 0.0;
    for i in 1..angles.len() {
        let d = angles[i] - angles[i - 1];
        if d.abs() >= PI {
            let mut m = modulo(d + PI, 2.0 * PI) - PI;
            if m == -PI && d > 0.0 {
                m = PI;
            }
            correct += m - d;
        }
        out[i] = angles[i] + correct;
    }
    out
}

/// Place of the first lowest value. `NaN` is never the lowest.
pub fn argmin(v: impl IntoIterator<Item = f64>) -> usize {
    let mut best = (0, f64::INFINITY);
    for (i, x) in v.into_iter().enumerate() {
        if x < best.1 {
            best = (i, x);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lengths where a plain root is off by a bit, and where numpy and Python differ.
    #[test]
    fn lengths_like_numpy_and_python() {
        for (x, y, numpy, python) in [
            (32.658921477481115, -10.811433701518965, 34.40192219563636, 34.40192219563635),
            (-71.22371950021865, -79.08722122081112, 106.43123028451443, 106.43123028451444),
            (19.70273089762854, 74.9461419029883, 77.49272089020508, 77.49272089020506),
            (31.0, -30.5, 43.488504228129074, 43.48850422812907),
            (-26.9, 74.7, 79.39584371993286, 79.39584371993284),
            (78.0, -29.5, 83.3921459131494, 83.39214591314939),
        ] {
            assert_eq!(hypot(x, y), numpy);
            assert_eq!(dist([0.0, 0.0], [x, y]), python);
        }
    }
}
