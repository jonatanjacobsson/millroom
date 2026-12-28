//! First entry of a stock ray into the volume swept by a flat endmill, in closed form.
//!
//! Machine frame at a fixed rotary angle: the cutter axis is parallel to Z, its bottom
//! plane is at `z` and its footprint is the disc of radius `r` about `(x, y)`. It is taken
//! as a column that extends upward from the bottom plane. The stock ray leaves the X axis
//! at the angle `phi` measured from +Z toward +Y, at the fixed position `x`.
//!
//! The first point of a union is the minimum of the first points of its members, so the
//! first entry into the swept volume is the minimum over the pose parameter `t` in
//! `[0, 1]` of the entry into the pose at `t`. With `s = |sin phi|`, `c = cos phi > 0`,
//! mirroring `y` when `sin phi < 0`, and `w(t) = sqrt(r^2 - u(t)^2)`, `u = x - cx(t)`:
//!
//! * the ray meets the pose when `|u| <= r` and `cz * tan(phi) <= cy + w`;
//! * the entry radius is `E(t) = max(cz / c, (cy - w) / s)`: bottom plane or flank.
//!
//! `cz / c` is linear in `t` and `(cy - w) / s` is convex, so `E` is convex on the interval
//! where the ray meets the pose. Its minimum is at an end of that interval, at the kink
//! where both terms are equal, or at the stationary point of `(cy - w) / s`. All of these
//! are roots of linear or quadratic equations, so the minimum is exact up to rounding.
//! A stock ray along the cutter axis (`s` below `AXIAL`) is treated as `s = 0`.

use millroom_geom::V3;

/// Rays closer than this to the Z direction use the axial branch. Entry error below 1e-6 mm
/// at 10 mm radius.
pub const AXIAL: f64 = 1e-7;
/// Slack on the feasibility tests, in mm.
const SLACK: f64 = 1e-9;

/// A cutter moving in a straight line at a fixed rotary angle.
#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub from: V3,
    pub to: V3,
    pub radius: f64,
}

/// A stock ray as seen from the machine frame.
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    /// `|sin phi|`.
    pub s: f64,
    /// `cos phi`, strictly positive.
    pub c: f64,
    /// `tan phi` with the sign removed, `s / c`.
    pub tau: f64,
    /// `1 / c`.
    pub ic: f64,
    /// True when `sin phi < 0`. The machine Y axis is mirrored for these rays.
    pub flip: bool,
}

impl Ray {
    /// None when the ray points at or below the horizontal plane, where a cutter with
    /// `z > 0` cannot reach it.
    pub fn new(phi: f64) -> Option<Ray> {
        let (s, c) = phi.sin_cos();
        Ray::from_sin_cos(s, c).filter(|_| phi.is_finite())
    }

    /// From `sin phi` and `cos phi`.
    pub fn from_sin_cos(s: f64, c: f64) -> Option<Ray> {
        (c > 1e-9).then_some(Ray {
            s: s.abs(),
            c,
            tau: s.abs() / c,
            ic: 1.0 / c,
            flip: s < 0.0,
        })
    }
}

/// Roots of `a t^2 + 2 b t + c = 0`, ascending. None when there is no real root.
fn roots(a: f64, b: f64, c: f64) -> Option<(f64, f64)> {
    if a.abs() < 1e-18 {
        return None;
    }
    let d = b * b - a * c;
    if d < 0.0 {
        return None;
    }
    let q = d.sqrt();
    Some(((-b - q) / a, (-b + q) / a))
}

/// Smallest radius at which the ray at `x` and `ray` is inside the swept cutter, or
/// `f64::INFINITY`. Values at or above `bound` are not of interest and may return early
/// as `f64::INFINITY`.
pub fn first_entry(sw: &Sweep, x: f64, ray: &Ray, bound: f64) -> f64 {
    let (z0, z1) = (sw.from[2], sw.to[2]);
    if z0.min(z1) >= bound * ray.c {
        return f64::INFINITY;
    }
    let r = sw.radius;
    let u0 = x - sw.from[0];
    let du = sw.from[0] - sw.to[0];
    let sign = if ray.flip { -1.0 } else { 1.0 };
    let y0 = sign * sw.from[1];
    let dy = sign * (sw.to[1] - sw.from[1]);
    let dz = z1 - z0;
    if ray.s < AXIAL {
        return axial(u0, du, y0, dy, z0, dz, r, ray.c);
    }
    let tau = ray.tau;
    // Fast path. When the ray meets the cutter at both ends of the move it meets it
    // throughout, E is convex there, and a nonnegative slope at the start or a nonpositive
    // slope at the end puts the minimum at that end. Short moves almost always end here.
    {
        let (u1, y1) = (u0 + du, y0 + dy);
        let (a0, a1) = (r * r - u0 * u0, r * r - u1 * u1);
        let eps = 1e-9 * r * r;
        // Contact at an end, tau z <= y + w - margin, without the square root.
        let touches = |a: f64, y: f64, z: f64| {
            let need = tau * z - y + 1e-9;
            a > eps && (need <= 0.0 || a > need * need)
        };
        if touches(a0, y0, z0) && touches(a1, y1, z1) {
            let ic = ray.ic;
            // Bottom plane active at an end (its entry is not below the flank's), found
            // without a square root: p >= (y - w) / s  <=>  w >= y - p s.
            let (p0, p1) = (z0 * ic, z1 * ic);
            let (m0, m1) = (y0 - p0 * ray.s, y1 - p1 * ray.s);
            if dz >= 0.0 && (m0 <= 0.0 || a0 >= m0 * m0) {
                return p0;
            }
            if dz <= 0.0 && (m1 <= 0.0 || a1 >= m1 * m1) {
                return p1;
            }
            let is = 1.0 / ray.s;
            let w0 = a0.sqrt();
            let (p0, q0) = (z0 * ic, (y0 - w0) * is);
            if (p0 - q0).abs() > 1e-9 {
                let at0 = if p0 > q0 {
                    dz * ic
                } else {
                    (dy + u0 * du / w0) * is
                };
                if at0 >= 0.0 {
                    return p0.max(q0);
                }
                let w1 = a1.sqrt();
                let (p1, q1) = (z1 * ic, (y1 - w1) * is);
                if (p1 - q1).abs() > 1e-9 {
                    let at1 = if p1 > q1 {
                        dz * ic
                    } else {
                        (dy + u1 * du / w1) * is
                    };
                    if at1 <= 0.0 {
                        return p1.max(q1);
                    }
                }
            }
        }
    }
    let (h0, hd) = (tau * z0 - y0, tau * dz - dy);
    let mut cand = [0.0f64; 8];
    let mut n = 2;
    cand[1] = 1.0;
    if du != 0.0 {
        cand[n] = (-r - u0) / du;
        cand[n + 1] = (r - u0) / du;
        n += 2;
        // Stationary point of cy - w: w = -u * du / dy, so u = -sign(du dy) r |dy| / hypot.
        let norm = dy.hypot(du);
        if norm > 0.0 {
            let u = -(du * dy).signum() * r * dy.abs() / norm;
            cand[n] = (u - u0) / du;
            n += 1;
        }
    }
    // Both the lower limit of the contact interval and the kink satisfy w^2 = h^2.
    if let Some((t1, t2)) = roots(
        du * du + hd * hd,
        u0 * du + h0 * hd,
        u0 * u0 + h0 * h0 - r * r,
    ) {
        cand[n] = t1;
        cand[n + 1] = t2;
        n += 2;
    }
    let r2 = r * r;
    let mut best = f64::INFINITY;
    for &t in &cand[..n] {
        if !t.is_finite() {
            continue;
        }
        let t = t.clamp(0.0, 1.0);
        let u = u0 + du * t;
        let w2 = r2 - u * u;
        if w2 < -SLACK * r {
            continue;
        }
        let w = w2.max(0.0).sqrt();
        let (cy, cz) = (y0 + dy * t, z0 + dz * t);
        if tau * cz > cy + w + SLACK {
            continue;
        }
        best = best.min((cz / ray.c).max((cy - w) / ray.s));
    }
    best
}

/// Ray along the cutter axis direction: it meets the pose when the point `(u, cy)` is in
/// the disc, always entering at the bottom plane.
#[allow(clippy::too_many_arguments)]
fn axial(u0: f64, du: f64, y0: f64, dy: f64, z0: f64, dz: f64, r: f64, c: f64) -> f64 {
    let (lo, hi) = match roots(
        du * du + dy * dy,
        u0 * du + y0 * dy,
        u0 * u0 + y0 * y0 - r * r,
    ) {
        Some((a, b)) => (a.max(0.0), b.min(1.0)),
        None if du == 0.0 && dy == 0.0 && u0 * u0 + y0 * y0 <= r * r => (0.0, 1.0),
        None => return f64::INFINITY,
    };
    if lo > hi + 1e-12 {
        return f64::INFINITY;
    }
    let t = if dz >= 0.0 { lo } else { hi.max(lo) };
    (z0 + dz * t) / c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Independent check: sample the pose parameter densely and test the point
    /// membership directly.
    fn inside(sw: &Sweep, t: f64, x: f64, rho: f64, phi: f64) -> bool {
        let p = [
            sw.from[0] + (sw.to[0] - sw.from[0]) * t,
            sw.from[1] + (sw.to[1] - sw.from[1]) * t,
            sw.from[2] + (sw.to[2] - sw.from[2]) * t,
        ];
        let (y, z) = (rho * phi.sin(), rho * phi.cos());
        (x - p[0]).powi(2) + (y - p[1]).powi(2) <= sw.radius.powi(2) && z >= p[2]
    }

    /// Smallest radius found by scanning `rho` in `step` and the pose in `poses` samples.
    fn scan(sw: &Sweep, x: f64, phi: f64, from: f64, to: f64, step: f64, poses: usize) -> f64 {
        let mut rho = from;
        while rho <= to {
            if (0..=poses).any(|k| inside(sw, k as f64 / poses as f64, x, rho, phi)) {
                return rho;
            }
            rho += step;
        }
        f64::INFINITY
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn range(&mut self, a: f64, b: f64) -> f64 {
            a + (b - a) * self.next()
        }
    }

    #[test]
    fn matches_brute_force_on_random_sweeps() {
        let mut rng = Rng(0x9e3779b97f4a7c15);
        let mut hits = 0;
        for _ in 0..250 {
            let sw = Sweep {
                from: [
                    rng.range(-4.0, 4.0),
                    rng.range(-6.0, 6.0),
                    rng.range(2.0, 9.0),
                ],
                to: [
                    rng.range(-4.0, 4.0),
                    rng.range(-6.0, 6.0),
                    rng.range(2.0, 9.0),
                ],
                radius: rng.range(0.3, 3.0),
            };
            let x = rng.range(-5.0, 5.0);
            let phi = rng.range(-1.2, 1.2);
            let ray = Ray::new(phi).unwrap();
            let got = first_entry(&sw, x, &ray, f64::INFINITY);
            let coarse = scan(&sw, x, phi, 0.0, 14.0, 0.02, 300);
            if coarse.is_finite() {
                // Sampling can only find a point the exact sweep also covers.
                assert!(
                    got <= coarse + 1e-9,
                    "{got} > {coarse}: {sw:?} x={x} phi={phi}"
                );
            }
            if got.is_finite() && got < 14.0 {
                hits += 1;
                // Nothing is inside below the entry, and something is just above it.
                let below = scan(&sw, x, phi, 0.0, (got - 0.02).max(0.0), 0.01, 400);
                assert!(
                    below.is_infinite(),
                    "{below} < {got}: {sw:?} x={x} phi={phi}"
                );
                let above = scan(&sw, x, phi, got, got + 0.1, 0.002, 4000);
                assert!(
                    above.is_finite(),
                    "no point near {got}: {sw:?} x={x} phi={phi}"
                );
            }
        }
        assert!(hits > 40, "too few intersecting cases: {hits}");
    }

    #[test]
    fn short_sweeps_match_brute_force() {
        // The fast path of short moves, against the same independent scan.
        let mut rng = Rng(0x2545f4914f6cdd1d);
        let mut hits = 0;
        for _ in 0..800 {
            let from = [
                rng.range(-1.0, 1.0),
                rng.range(-3.0, 3.0),
                rng.range(3.0, 9.0),
            ];
            let sw = Sweep {
                from,
                to: [
                    from[0] + rng.range(-0.3, 0.3),
                    from[1] + rng.range(-0.3, 0.3),
                    from[2] + rng.range(-0.3, 0.3),
                ],
                radius: rng.range(0.4, 2.0),
            };
            let x = rng.range(-1.5, 1.5);
            let phi = rng.range(-0.8, 0.8);
            let ray = Ray::new(phi).unwrap();
            let got = first_entry(&sw, x, &ray, f64::INFINITY);
            let coarse = scan(&sw, x, phi, 0.0, 14.0, 0.02, 30);
            if coarse.is_finite() {
                assert!(
                    got <= coarse + 1e-9,
                    "{got} > {coarse}: {sw:?} x={x} phi={phi}"
                );
            }
            if got.is_finite() && got < 14.0 {
                hits += 1;
                let below = scan(&sw, x, phi, 0.0, (got - 0.02).max(0.0), 0.01, 100);
                assert!(
                    below.is_infinite(),
                    "{below} < {got}: {sw:?} x={x} phi={phi}"
                );
                let above = scan(&sw, x, phi, got, got + 0.1, 0.002, 800);
                assert!(
                    above.is_finite(),
                    "no point near {got}: {sw:?} x={x} phi={phi}"
                );
            }
        }
        assert!(hits > 100, "{hits}");
    }

    #[test]
    fn exact_cases() {
        // Pure plunge: bottom plane at 8, ray straight down the axis of the cutter.
        let sw = Sweep {
            from: [18.0, 0.0, 16.0],
            to: [18.0, 0.0, 8.0],
            radius: 3.0,
        };
        let up = Ray::new(0.0).unwrap();
        assert_eq!(first_entry(&sw, 18.0, &up, 10.0), 8.0);
        // Ray at 0.2 rad meets the plane at 8 / cos(0.2).
        let tilted = Ray::new(0.2).unwrap();
        let want = 8.0 / 0.2f64.cos();
        assert!((first_entry(&sw, 18.0, &tilted, 10.0) - want).abs() < 1e-12);
        // A node beyond the cutter edge does not meet it.
        assert!(first_entry(&sw, 21.0001, &up, 10.0).is_infinite());
        // A ray at 60 degrees reaches y = 8 tan(60) = 13.9 > 3 at the plane: no contact.
        assert!(first_entry(
            &sw,
            18.0,
            &Ray::new(std::f64::consts::FRAC_PI_3).unwrap(),
            10.0
        )
        .is_infinite());
        // Rays at or below the horizontal never meet a cutter with z > 0.
        assert!(Ray::new(std::f64::consts::FRAC_PI_2).is_none());
        // A sideways pass: entry at the flank of a cutter at y = 5 (edge at y = 2).
        let side = Sweep {
            from: [0.0, 5.0, 8.0],
            to: [0.0, 5.0, 8.0],
            radius: 3.0,
        };
        let phi = 0.4f64;
        let ray = Ray::new(phi).unwrap();
        let e = first_entry(&side, 0.0, &ray, 20.0);
        assert!((e - 2.0 / phi.sin()).abs() < 1e-12 || (e - 8.0 / phi.cos()).abs() < 1e-12);
        // Mirrored ray gives the mirror result.
        let mirror = Ray::new(-phi).unwrap();
        let m = Sweep {
            from: [0.0, -5.0, 8.0],
            to: [0.0, -5.0, 8.0],
            radius: 3.0,
        };
        assert!((first_entry(&m, 0.0, &mirror, 20.0) - e).abs() < 1e-12);
    }

    #[test]
    fn narrow_cutter_between_pose_samples() {
        // A 0.1 mm radius cutter crossing the ray at y = 0 during a 6 mm move along Y.
        // Posing every 0.45 mm misses it for most offsets; the sweep never does.
        let ray = Ray::new(0.0).unwrap();
        for k in 0..40 {
            let x = 0.013 * k as f64;
            let sw = Sweep {
                from: [x, -3.0, 8.0],
                to: [x, 3.0, 8.0],
                radius: 0.1,
            };
            assert_eq!(first_entry(&sw, x + 0.05, &ray, 10.0), 8.0);
        }
    }
}
