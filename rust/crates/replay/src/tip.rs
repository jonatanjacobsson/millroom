//! First entry of a stock ray into the volume swept by a shaped cutter tip.
//!
//! Same frame and conventions as [`crate::sweep`]. At a fixed rotary angle the cutter is
//! the convex set `K = {(r, s): r <= R_K(s)}`, `r` the distance from its axis and `s` the
//! height above its tip, where `R_K` is the inverse of the tip height `h(r)` below `h(R)`
//! and the full radius above it (the column above is unlimited, as for the flat cutter).
//! A stock ray at `x` with `tau = |tan phi|` and `c = cos phi` meets the pose at the
//! height `s` above the tip (`rho c = cz + s`) where
//!
//! ```text
//! q(t, s) = u(t)^2 + (tau s + tau cz(t) - cy(t))^2 - R_K(s)^2 <= 0 ,   u = x - cx(t),
//! ```
//!
//! so the first entry into the swept volume minimises the linear `s + dz t` over the
//! region `q <= 0` in the `(t, s)` rectangle `[0, 1] x [s_a, s_b]` of each profile piece.
//! On a sphere or a cone piece `R_K^2` is a quadratic polynomial in `s`, so `q` is a
//! quadratic form and the region is bounded by a conic: the minimum of a linear function
//! over it is at a corner of the rectangle, where the conic crosses a rectangle side, or
//! where the conic's normal is parallel to the objective (a point on one straight line,
//! found by a quadratic). All candidates are roots of quadratics: no iteration and no
//! pose domain to search. The corner torus of a bull-nose end has no polynomial `R_K^2`;
//! it is solved on a one-dimensional convex problem (see [`torus`]).
//!
//! No candidate is needed on the upper side `s_b` of a piece: the next piece starts at the
//! same `s` with the same radius, so its lower side holds the same points.

use crate::sweep::{Ray, Sweep};
use millroom_geom::{Cutter, Tip};

/// Slack on the range tests, in `t` (unitless) and `s` (mm).
const RANGE_SLACK: f64 = 1e-9;

#[derive(Clone, Copy, Debug)]
enum Kind {
    /// `R_K(s)^2 = a s^2 + b s + g`.
    Quad { a: f64, b: f64, g: f64 },
    /// `R_K(s) = f + sqrt(2 c s - s^2)`: the corner torus of a bull-nose end.
    Torus { f: f64, c: f64 },
}

#[derive(Clone, Copy, Debug)]
struct Piece {
    sa: f64,
    /// Infinity for the column above the tip.
    sb: f64,
    kind: Kind,
}

/// Shape of one cutter tip as pieces of its profile, in increasing height.
#[derive(Clone, Debug)]
pub struct Profile {
    pieces: [Piece; 3],
    n: usize,
    radius: f64,
    /// Height of the rim of the tip above its lowest point, `h(R)`.
    top: f64,
}

fn finite_pos(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

impl Profile {
    /// The pieces of a cutter, `None` for a flat tip (which the flat closed form handles).
    pub fn new(cutter: &Cutter) -> Result<Option<Profile>, String> {
        let r = cutter.radius();
        if !finite_pos(cutter.diameter) {
            return Err(format!(
                "cutter diameter {} is not positive",
                cutter.diameter
            ));
        }
        let col = |sa: f64| Piece {
            sa,
            sb: f64::INFINITY,
            kind: Kind::Quad {
                a: 0.0,
                b: 0.0,
                g: r * r,
            },
        };
        let sphere = |radius: f64, sb: f64| Piece {
            sa: 0.0,
            sb,
            kind: Kind::Quad {
                a: -1.0,
                b: 2.0 * radius,
                g: 0.0,
            },
        };
        let cone = |m0: f64, m1: f64, sa: f64, sb: f64| Piece {
            sa,
            sb,
            kind: Kind::Quad {
                a: m1 * m1,
                b: 2.0 * m0 * m1,
                g: m0 * m0,
            },
        };
        let bad = |what: &str| Err(format!("cutter tip {what}"));
        let (pieces, n, top) = match cutter.tip {
            Tip::Flat => return Ok(None),
            Tip::Profile(_) => return bad("with its own profile is for flat boards, not for a turning blank"),
            Tip::Ball => ([sphere(r, r), col(r), col(r)], 2, r),
            Tip::Bull(c) => {
                if !(finite_pos(c) && c <= r * (1.0 + 1e-12)) {
                    return bad("corner radius must be in (0, diameter / 2]");
                }
                let f = r - c;
                let first = if f <= 1e-12 * r {
                    sphere(c, c)
                } else {
                    Piece {
                        sa: 0.0,
                        sb: c,
                        kind: Kind::Torus { f, c },
                    }
                };
                ([first, col(c), col(c)], 2, c)
            }
            Tip::TaperedBall { tip_radius, angle } => {
                if !(finite_pos(tip_radius) && tip_radius < r && angle > 0.0 && angle < 90.0) {
                    return bad("taper needs 0 < tip_radius < diameter / 2 and 0 < angle < 90");
                }
                let (s, c) = angle.to_radians().sin_cos();
                let t = s / c;
                let join = tip_radius * c;
                let s0 = tip_radius * (1.0 - s);
                let sr = s0 + (r - join) / t;
                (
                    [
                        sphere(tip_radius, s0),
                        cone(join - s0 * t, t, s0, sr),
                        col(sr),
                    ],
                    3,
                    sr,
                )
            }
            Tip::Vee { tip_radius, angle } => {
                if !(tip_radius.is_finite()
                    && tip_radius >= 0.0
                    && tip_radius < r
                    && angle > 0.0
                    && angle < 90.0)
                {
                    return bad("vee needs 0 <= tip_radius < diameter / 2 and 0 < angle < 90");
                }
                let t = angle.to_radians().tan();
                let sr = (r - tip_radius) / t;
                ([cone(tip_radius, t, 0.0, sr), col(sr), col(sr)], 2, sr)
            }
        };
        Ok(Some(Profile {
            pieces,
            n,
            radius: r,
            top,
        }))
    }

    /// Largest cutting radius.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// Height of the rim of the tip above its lowest point.
    pub fn top(&self) -> f64 {
        self.top
    }
}

/// Roots of `a x^2 + b x + c = 0`, stable, tangency tolerated.
fn quad_roots(a: f64, b: f64, c: f64) -> ([f64; 2], usize) {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 || !scale.is_finite() {
        return ([0.0; 2], 0);
    }
    if a.abs() <= 1e-15 * scale {
        return if b == 0.0 {
            ([0.0; 2], 0)
        } else {
            ([-c / b, 0.0], 1)
        };
    }
    let mut d = b * b - 4.0 * a * c;
    if d < 0.0 {
        if d < -1e-12 * (b * b).max((4.0 * a * c).abs()) {
            return ([0.0; 2], 0);
        }
        d = 0.0;
    }
    let q = -0.5 * (b + if b < 0.0 { -d.sqrt() } else { d.sqrt() });
    if q == 0.0 {
        return ([0.0, 0.0], 1);
    }
    ([q / a, c / q], 2)
}

/// A move at fixed A, in the form the solvers use.
#[derive(Clone, Copy)]
struct Pose {
    u0: f64,
    du: f64,
    h0: f64,
    hd: f64,
    dz: f64,
    tau: f64,
    /// True for a move that does not move: `t` is irrelevant.
    point: bool,
    /// Tolerance on `q` (mm^2).
    tol: f64,
}

/// Smallest radius at which the ray at `x` and `ray` is inside the swept cutter, or
/// `f64::INFINITY`. Values at or above `bound` are not of interest and may be returned as
/// `f64::INFINITY`. `sw.radius` is ignored: the cutter is `profile`.
pub fn first_entry_tip(sw: &Sweep, profile: &Profile, x: f64, ray: &Ray, bound: f64) -> f64 {
    let (z0, z1) = (sw.from[2], sw.to[2]);
    if z0.min(z1) >= bound * ray.c {
        return f64::INFINITY;
    }
    let sign = if ray.flip { -1.0 } else { 1.0 };
    let y0 = sign * sw.from[1];
    let dy = sign * (sw.to[1] - sw.from[1]);
    let dz = z1 - z0;
    let tau = ray.tau;
    let pose = Pose {
        u0: x - sw.from[0],
        du: sw.from[0] - sw.to[0],
        h0: tau * z0 - y0,
        hd: tau * dz - dy,
        dz,
        tau,
        point: false,
        tol: 1e-10 * profile.radius * profile.radius,
    };
    let pose = Pose {
        point: pose.du == 0.0 && pose.hd == 0.0 && dz == 0.0,
        ..pose
    };
    // The objective is `s + dz t`; the entry radius is `(z0 + objective) / c`.
    let mut best = if bound.is_finite() {
        bound * ray.c - z0
    } else {
        f64::INFINITY
    };
    let floor = best;
    for piece in &profile.pieces[..profile.n] {
        if piece.sa + dz.min(0.0) >= best {
            break;
        }
        match piece.kind {
            Kind::Quad { a, b, g } => quad_piece(&pose, piece, a, b, g, &mut best),
            Kind::Torus { f, c } => torus(&pose, piece, f, c, &mut best),
        }
    }
    if best < floor || (floor.is_infinite() && best.is_finite()) {
        (z0 + best) / ray.c
    } else {
        f64::INFINITY
    }
}

/// Candidates of one piece with `R_K^2 = a s^2 + b s + g`.
fn quad_piece(p: &Pose, piece: &Piece, a: f64, b: f64, g: f64, best: &mut f64) {
    let Pose {
        u0,
        du,
        h0,
        hd,
        dz,
        tau,
        ..
    } = *p;
    let (qtt, qts, qss) = (du * du + hd * hd, 2.0 * tau * hd, tau * tau - a);
    let (qt, qs, q0) = (
        2.0 * (u0 * du + h0 * hd),
        2.0 * tau * h0 - b,
        u0 * u0 + h0 * h0 - g,
    );
    let q = |t: f64, s: f64| ((qtt * t + qts * s + qt) * t + (qss * s + qs) * s) + q0;
    let (sa, sb) = (piece.sa, piece.sb);
    let mut take = |t: f64, s: f64| {
        let phi = s + dz * t;
        if phi < *best {
            *best = phi;
        }
    };
    let s_ok = |s: f64| s >= sa - RANGE_SLACK && s <= sb + RANGE_SLACK;
    let t_ok = |t: f64| (-RANGE_SLACK..=1.0 + RANGE_SLACK).contains(&t);
    let ts: &[f64] = if p.point { &[0.0] } else { &[0.0, 1.0] };
    for &t in ts {
        // The side t = const: roots in s, and the lower corner.
        let (r, n) = quad_roots(qss, qts * t + qs, (qtt * t + qt) * t + q0);
        for &s in &r[..n] {
            if s_ok(s) {
                take(t, s.clamp(sa, sb));
            }
        }
        if q(t, sa) <= p.tol {
            take(t, sa);
        }
    }
    if p.point {
        return;
    }
    // The side s = sa: roots in t.
    let (r, n) = quad_roots(qtt, qts * sa + qt, (qss * sa + qs) * sa + q0);
    for &t in &r[..n] {
        if t_ok(t) {
            take(t.clamp(0.0, 1.0), sa);
        }
    }
    // Interior: grad q parallel to (dz, 1), the straight line l1 t + l2 s + l0 = 0.
    let l1 = 2.0 * qtt - dz * qts;
    let l2 = qts - 2.0 * dz * qss;
    let l0 = qt - dz * qs;
    if l1.abs() >= l2.abs() {
        if l1 != 0.0 {
            // t = m s + k.
            let (m, k) = (-l2 / l1, -l0 / l1);
            let (r, n) = quad_roots(
                qtt * m * m + qts * m + qss,
                2.0 * qtt * m * k + qts * k + qt * m + qs,
                (qtt * k + qt) * k + q0,
            );
            for &s in &r[..n] {
                let t = m * s + k;
                if s_ok(s) && t_ok(t) {
                    take(t.clamp(0.0, 1.0), s.clamp(sa, sb));
                }
            }
        }
    } else {
        // s = m t + k.
        let (m, k) = (-l1 / l2, -l0 / l2);
        let (r, n) = quad_roots(
            qtt + qts * m + qss * m * m,
            qts * k + qt + 2.0 * qss * m * k + qs * m,
            (qss * k + qs) * k + q0,
        );
        for &t in &r[..n] {
            let s = m * t + k;
            if s_ok(s) && t_ok(t) {
                take(t.clamp(0.0, 1.0), s.clamp(sa, sb));
            }
        }
    }
}

/// Golden section minimum of a convex function on `[lo, hi]`.
fn golden(mut lo: f64, mut hi: f64, iters: usize, f: impl Fn(f64) -> f64) -> f64 {
    const G: f64 = 0.618_033_988_749_894_9;
    let (mut a, mut b) = (hi - G * (hi - lo), lo + G * (hi - lo));
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..iters {
        if fa <= fb {
            hi = b;
            (b, fb) = (a, fa);
            a = hi - G * (hi - lo);
            fa = f(a);
        } else {
            lo = a;
            (a, fa) = (b, fb);
            b = lo + G * (hi - lo);
            fb = f(b);
        }
    }
    if fa <= fb {
        a
    } else {
        b
    }
}

/// The corner torus of a bull-nose end, `R_K(s) = f + sqrt(2 c s - s^2)` on `[0, c]`.
///
/// For a fixed `s` the poses that contain the ray point form an interval of `t` in closed
/// form, so the problem is one-dimensional in `s`: `chi(s)`, the distance of the point to
/// the path minus `R_K(s)`, is convex and the point is inside where `chi <= 0`; the
/// objective `psi(s) = s + dz t(s)` with the end of that interval is convex on the interval
/// of `s`. Bisection and golden section reach 1e-10 mm. Rays that miss, or enter later than
/// `best`, are dropped first by the tangent cone at the middle of the torus, which holds
/// the whole profile (`R_K` is concave) and is solved in closed form.
fn torus(p: &Pose, piece: &Piece, f: f64, c: f64, best: &mut f64) {
    let Pose {
        u0,
        du,
        h0,
        hd,
        dz,
        tau,
        ..
    } = *p;
    let (lo, hi) = (piece.sa, piece.sb.min(c));
    // Tangent cone at s = c / 2: R_K <= m0 + m1 s on the piece.
    {
        let sm = 0.5 * c;
        let w = (2.0 * c * sm - sm * sm).sqrt();
        let m1 = (c - sm) / w;
        let m0 = f + w - m1 * sm;
        // Open above: the cone also holds the cylinder above the torus (its line is at
        // least R there), and an open top needs no candidates on an upper side.
        let outer = Piece {
            sa: lo,
            sb: f64::INFINITY,
            kind: Kind::Quad {
                a: m1 * m1,
                b: 2.0 * m0 * m1,
                g: m0 * m0,
            },
        };
        let mut lb = *best;
        if let Kind::Quad { a, b, g } = outer.kind {
            quad_piece(p, &outer, a, b, g, &mut lb);
        }
        if lb >= *best {
            return;
        }
    }
    let rk = |s: f64| f + (2.0 * c * s - s * s).max(0.0).sqrt();
    let aa = du * du + hd * hd;
    let chi = |s: f64| {
        let v0 = tau * s + h0;
        let t = if aa > 0.0 {
            (-(u0 * du + v0 * hd) / aa).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (a, b) = (u0 + du * t, v0 + hd * t);
        (a * a + b * b).sqrt() - rk(s)
    };
    let tol = 1e-11 * (1.0 + c);
    // A point inside, else the minimum of chi: a miss.
    let mut inside = None;
    for s in [lo, hi] {
        if chi(s) <= tol {
            inside = Some(s);
            break;
        }
    }
    let smin = match inside {
        Some(s) => s,
        None => {
            let s = golden(lo, hi, 42, chi);
            if chi(s) > tol {
                return;
            }
            s
        }
    };
    let mut sl = lo;
    if chi(lo) > tol {
        let (mut a, mut b) = (lo, smin);
        for _ in 0..38 {
            let m = 0.5 * (a + b);
            if chi(m) > tol {
                a = m;
            } else {
                b = m;
            }
        }
        sl = b;
    }
    let psi = |s: f64| {
        let v0 = tau * s + h0;
        let r = rk(s);
        let (b2, c2) = (u0 * du + v0 * hd, u0 * u0 + v0 * v0 - r * r);
        let (tlo, thi) = if aa > 0.0 {
            let d = (b2 * b2 - aa * c2).max(0.0).sqrt();
            let (t1, t2) = ((-b2 - d) / aa, (-b2 + d) / aa);
            let (l, h) = (t1.max(0.0), t2.min(1.0));
            if l > h {
                let m = (-b2 / aa).clamp(0.0, 1.0);
                (m, m)
            } else {
                (l, h)
            }
        } else {
            (0.0, 1.0)
        };
        s + dz * if dz >= 0.0 { tlo } else { thi }
    };
    // psi is convex: when it does not fall just above the lower end of the domain, that end
    // is the minimum.
    let v = psi(sl);
    let probe = (sl + 1e-6 * c).min(hi);
    if psi(probe) >= v - 1e-13 || probe <= sl {
        if v < *best {
            *best = v;
        }
        return;
    }
    let mut sr = hi;
    if chi(hi) > tol {
        let (mut a, mut b) = (smin, hi);
        for _ in 0..38 {
            let m = 0.5 * (a + b);
            if chi(m) > tol {
                b = m;
            } else {
                a = m;
            }
        }
        sr = a;
    }
    let s = golden(sl, sr.max(sl), 42, psi);
    let v = psi(s).min(v).min(psi(sr));
    if v < *best {
        *best = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Membership slack of the ray point at `rho` in the cutter posed at `t`: at most zero
    /// when inside. Convex in `t` and in `rho` jointly, from `Cutter::height` alone.
    fn slack(sw: &Sweep, cutter: &Cutter, x: f64, phi: f64, rho: f64, t: f64) -> f64 {
        let p = |k: usize| sw.from[k] + (sw.to[k] - sw.from[k]) * t;
        let (y, z) = (rho * phi.sin(), rho * phi.cos());
        let r = (x - p(0)).hypot(y - p(1));
        let rad = cutter.radius();
        // Convex extension of the tip height beyond the rim; the rim term keeps it outside.
        let h = cutter.height(r.min(rad)).unwrap_or(0.0) + 1e4 * (r - rad).max(0.0);
        (h - (z - p(2))).max(r - rad)
    }

    fn min_slack(sw: &Sweep, cutter: &Cutter, x: f64, phi: f64, rho: f64) -> f64 {
        let f = |t: f64| slack(sw, cutter, x, phi, rho, t);
        let t = golden(0.0, 1.0, 90, f);
        f(t).min(f(0.0)).min(f(1.0))
    }

    /// Independent reference: convex in rho, so find its minimum, then bisect below it.
    pub(crate) fn reference(sw: &Sweep, cutter: &Cutter, x: f64, phi: f64, cap: f64) -> f64 {
        let g = |rho: f64| min_slack(sw, cutter, x, phi, rho);
        let rstar = golden(0.0, cap, 90, g);
        if g(rstar) > 1e-10 {
            return f64::INFINITY;
        }
        if g(0.0) <= 1e-10 {
            return 0.0;
        }
        let (mut a, mut b) = (0.0, rstar);
        for _ in 0..80 {
            let m = 0.5 * (a + b);
            if g(m) > 1e-10 {
                a = m;
            } else {
                b = m;
            }
        }
        b
    }

    fn tips(r: &mut Rng) -> Vec<Cutter> {
        let d = r.range(1.0, 6.0);
        let rad = d / 2.0;
        let flute = 20.0;
        vec![
            Cutter {
                tip: Tip::Ball,
                diameter: d,
                flute,
            },
            Cutter {
                tip: Tip::Bull(r.range(0.2, 1.0) * rad),
                diameter: d,
                flute,
            },
            Cutter {
                tip: Tip::TaperedBall {
                    tip_radius: r.range(0.1, 0.9) * rad,
                    angle: r.range(2.0, 30.0),
                },
                diameter: d,
                flute,
            },
            Cutter {
                tip: Tip::Vee {
                    tip_radius: r.range(0.0, 0.8) * rad,
                    angle: r.range(15.0, 80.0),
                },
                diameter: d,
                flute,
            },
        ]
    }

    #[test]
    fn matches_the_independent_reference_on_random_sweeps() {
        let mut rng = Rng(0x1234_5678_9abc_def1);
        let mut hits = [0usize; 4];
        let mut worst = 0.0f64;
        for case in 0..1000 {
            let cutters = tips(&mut rng);
            let from = [
                rng.range(-2.0, 2.0),
                rng.range(-4.0, 4.0),
                rng.range(3.0, 9.0),
            ];
            let long = case % 2 == 0;
            let reach = if long { 5.0 } else { 0.4 };
            let sw = Sweep {
                from,
                to: [
                    from[0] + rng.range(-reach, reach),
                    from[1] + rng.range(-reach, reach),
                    (from[2] + rng.range(-reach, reach)).max(0.5),
                ],
                radius: 0.0,
            };
            let x = rng.range(-3.0, 3.0);
            let phi = rng.range(-1.1, 1.1);
            let ray = Ray::new(phi).unwrap();
            for (k, cutter) in cutters.iter().enumerate() {
                let prof = Profile::new(cutter).unwrap().unwrap();
                let got = first_entry_tip(&sw, &prof, x, &ray, f64::INFINITY);
                let want = reference(&sw, cutter, x, phi, 30.0);
                if want.is_finite() && want < 29.0 {
                    hits[k] += 1;
                    assert!(
                        (got - want).abs() < 2e-6,
                        "{cutter:?} {sw:?} x={x} phi={phi}: {got} vs {want}"
                    );
                    worst = worst.max((got - want).abs());
                } else {
                    assert!(
                        got.is_infinite() || got > 29.0,
                        "{cutter:?} {sw:?} x={x} phi={phi}: {got} vs none"
                    );
                }
            }
        }
        println!("hits {hits:?} worst {worst:e}");
        assert!(hits.iter().all(|&h| h > 100), "{hits:?}");
        assert!(worst < 2e-6);
    }

    #[test]
    fn bull_torus_on_short_moves_near_the_cutter() {
        // Short sweeps with the ray close to the tip, so the entry is on the torus or on the
        // flat bottom: the numeric solver of the corner against the independent reference.
        let mut rng = Rng(0x0bad_cafe_f00d_1234);
        let (mut hits, mut worst) = (0, 0.0f64);
        for _ in 0..600 {
            let rad = rng.range(1.0, 3.0);
            let cutter = Cutter {
                tip: Tip::Bull(rng.range(0.1, 1.0) * rad),
                diameter: 2.0 * rad,
                flute: 20.0,
            };
            let prof = Profile::new(&cutter).unwrap().unwrap();
            let from = [
                rng.range(-0.5, 0.5),
                rng.range(-1.0, 1.0),
                rng.range(5.0, 8.0),
            ];
            let sw = Sweep {
                from,
                to: [
                    from[0] + rng.range(-0.5, 0.5),
                    from[1] + rng.range(-0.5, 0.5),
                    from[2] + rng.range(-0.3, 0.3),
                ],
                radius: 0.0,
            };
            let x = rng.range(-rad, rad);
            let phi = rng.range(-0.25, 0.25);
            let ray = Ray::new(phi).unwrap();
            let got = first_entry_tip(&sw, &prof, x, &ray, f64::INFINITY);
            let want = reference(&sw, &cutter, x, phi, 30.0);
            if want < 29.0 {
                hits += 1;
                worst = worst.max((got - want).abs());
                assert!(
                    (got - want).abs() < 2e-6,
                    "{cutter:?} {sw:?} x={x} phi={phi}: {got} {want}"
                );
            } else {
                assert!(got > 29.0, "{cutter:?} {sw:?} x={x} phi={phi}: {got}");
            }
        }
        println!("bull torus: {hits} hits, worst {worst:e}");
        assert!(hits > 300);
    }

    #[test]
    fn bound_gives_the_same_answer_or_infinity() {
        let mut rng = Rng(0xdead_beef_1234_5678);
        for _ in 0..300 {
            let cutters = tips(&mut rng);
            let from = [
                rng.range(-1.0, 1.0),
                rng.range(-3.0, 3.0),
                rng.range(3.0, 9.0),
            ];
            let sw = Sweep {
                from,
                to: [
                    from[0] + rng.range(-1.0, 1.0),
                    from[1] + rng.range(-1.0, 1.0),
                    from[2] + rng.range(-1.0, 1.0),
                ],
                radius: 0.0,
            };
            let ray = Ray::new(rng.range(-0.9, 0.9)).unwrap();
            let x = rng.range(-2.0, 2.0);
            for cutter in &cutters {
                let prof = Profile::new(cutter).unwrap().unwrap();
                let free = first_entry_tip(&sw, &prof, x, &ray, f64::INFINITY);
                let cap = rng.range(5.0, 14.0);
                let capped = first_entry_tip(&sw, &prof, x, &ray, cap);
                if free < cap - 1e-9 {
                    assert!((capped - free).abs() < 1e-9, "{capped} {free} {cap}");
                } else if free > cap + 1e-9 {
                    assert!(capped.is_infinite(), "{capped} {free} {cap}");
                }
            }
        }
    }

    #[test]
    fn ball_plunge_on_the_axis_is_the_sphere() {
        // A ball of radius 3 at rest, tip at 8: the ray straight down the axis enters at
        // the tip, a ray at 0.3 rad meets the sphere around the centre (0, 0, 11).
        let cutter = Cutter {
            tip: Tip::Ball,
            diameter: 6.0,
            flute: 20.0,
        };
        let prof = Profile::new(&cutter).unwrap().unwrap();
        let sw = Sweep {
            from: [5.0, 0.0, 8.0],
            to: [5.0, 0.0, 8.0],
            radius: 3.0,
        };
        let up = Ray::new(0.0).unwrap();
        assert!((first_entry_tip(&sw, &prof, 5.0, &up, 20.0) - 8.0).abs() < 1e-12);
        let phi = 0.3f64;
        let ray = Ray::new(phi).unwrap();
        // Sphere centre at (y, z) = (0, 11); the ray (sin, cos) meets it at
        // rho = 11 cos phi - sqrt(9 - 121 sin^2 phi) when the discriminant allows.
        let d = 9.0 - 121.0 * phi.sin().powi(2);
        assert!(d < 0.0);
        assert!(first_entry_tip(&sw, &prof, 5.0, &ray, 20.0).is_infinite());
        let phi = 0.2f64;
        let ray = Ray::new(phi).unwrap();
        let want = 11.0 * phi.cos() - (9.0 - 121.0 * phi.sin().powi(2)).sqrt();
        let got = first_entry_tip(&sw, &prof, 5.0, &ray, 20.0);
        assert!((got - want).abs() < 1e-12, "{got} {want}");
    }
}
