//! Many heights of one move at once. Each lane does what `Prep::shaped_height` and `Prep::height`
//! do for one point, in the same order, so the heights have the same bits.
use super::{Prep, Shape, LEAVES, MAX_SLOPE, SUB};
use millroom_geom::Tip;

/// Height of a point that the move does not reach. It cuts nothing.
pub const MISS: f64 = f64::INFINITY;

/// `v.clamp(lo, hi)` without its check, which would keep the loops from running in lanes.
#[inline(always)]
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    let v = if v < lo { lo } else { v };
    if v > hi {
        hi
    } else {
        v
    }
}

#[inline(always)]
fn sphere(radius: f64, r: f64) -> f64 {
    radius - (radius * radius - r * r).max(0.0).sqrt()
}

#[inline(always)]
fn sphere_slope(radius: f64, r: f64) -> f64 {
    let s = (radius * radius - r * r).max(0.0).sqrt();
    let v = (r / s).min(MAX_SLOPE);
    if s <= 0.0 {
        MAX_SLOPE
    } else {
        v
    }
}

/// Runs `$body` with `$h` and `$dh` as the profile of the tip: one loop for each kind of tip.
macro_rules! with_tip {
    ($sh:expr, $h:ident, $dh:ident, $body:expr) => {{
        let sh: &Shape = $sh;
        let (edge, sin, cos, tan) = (sh.radius(), sh.sin, sh.cos, sh.tan);
        match sh.cutter.tip {
            Tip::Flat => {
                let ($h, $dh) = (|_: f64| 0.0, |_: f64| 0.0);
                $body
            }
            Tip::Ball => {
                let $h = |r: f64| sphere(edge, clamp(r, 0.0, edge));
                let $dh = |r: f64| sphere_slope(edge, clamp(r, 0.0, edge));
                $body
            }
            Tip::Bull(corner) => {
                let flat = edge - corner;
                let $h = |r: f64| {
                    let r = clamp(r, 0.0, edge);
                    let v = sphere(corner, r - flat);
                    if r <= flat {
                        0.0
                    } else {
                        v
                    }
                };
                let $dh = |r: f64| {
                    let r = clamp(r, 0.0, edge);
                    let v = sphere_slope(corner, r - flat);
                    if r <= flat {
                        0.0
                    } else {
                        v
                    }
                };
                $body
            }
            Tip::TaperedBall { tip_radius, .. } => {
                let join = tip_radius * cos;
                let $h = |r: f64| {
                    let r = clamp(r, 0.0, edge);
                    let ball = sphere(tip_radius, r);
                    let cone = tip_radius * (1.0 - sin) + (r - join) * cos / sin;
                    if r <= join {
                        ball
                    } else {
                        cone
                    }
                };
                let $dh = |r: f64| {
                    let r = clamp(r, 0.0, edge);
                    let ball = sphere_slope(tip_radius, r);
                    if r <= join {
                        ball
                    } else {
                        cos / sin
                    }
                };
                $body
            }
            Tip::Vee { tip_radius, .. } => {
                let $h = |r: f64| (clamp(r, 0.0, edge) - tip_radius).max(0.0) / tan;
                let $dh = |r: f64| {
                    if clamp(r, 0.0, edge) <= tip_radius {
                        0.0
                    } else {
                        1.0 / tan
                    }
                };
                $body
            }
            Tip::Profile(_) => {
                let ($h, $dh) = (|_: f64| 0.0, |_: f64| 0.0);
                $body
            }
        }
    }};
}

/// Distance of the points `(qx, qy)` from the path of the tool centre, as `Prep::dist`.
#[inline(always)]
pub fn dist(p: &Prep, qx: &[f64], qy: f64, out: &mut [f64]) {
    let ry = p.y0 - qy;
    if p.plunge {
        for (o, qx) in out.iter_mut().zip(qx) {
            let rx = p.x0 - qx;
            *o = (rx * rx + ry * ry).sqrt();
        }
        return;
    }
    for (o, qx) in out.iter_mut().zip(qx) {
        let rx = p.x0 - qx;
        let t = clamp(-(rx * p.dx + ry * p.dy) / p.l2, 0.0, 1.0);
        let (ex, ey) = (rx + t * p.dx, ry + t * p.dy);
        *o = (ex * ex + ey * ey).sqrt();
    }
}

/// Height of the tip profile at the distances `r`.
#[inline(always)]
pub fn profile(sh: &Shape, r: &[f64], out: &mut [f64]) {
    with_tip!(sh, h, _dh, {
        for (o, r) in out.iter_mut().zip(r) {
            *o = h(*r);
        }
    })
}

/// Lowest surface and highest tip height at the points `(qx, qy)`, as `Prep::shaped_height`.
/// The surface is `MISS` where the move does not reach.
#[inline(always)]
pub fn shaped(p: &Prep, sh: &Shape, qx: &[f64], qy: f64, zl: &mut [f64], zh: &mut [f64]) {
    let n = qx.len();
    let (zl, zh) = (&mut zl[..n], &mut zh[..n]);
    let ry = p.y0 - qy;
    if p.plunge {
        let (lo, hi) = (p.z0.min(p.z1), p.z0.max(p.z1));
        with_tip!(sh, h, _dh, {
            for i in 0..n {
                let rx = p.x0 - qx[i];
                let d2 = rx * rx + ry * ry;
                let v = lo + h(d2.sqrt());
                zl[i] = if d2 > p.r2 { MISS } else { v };
                zh[i] = hi;
            }
        });
        return;
    }
    let dz = p.z1 - p.z0;
    let span = |rx: f64| {
        let rv = rx * p.dx + ry * p.dy;
        let b = 2.0 * rv;
        let c = rx * rx + ry * ry - p.r2;
        let disc = b * b - 4.0 * p.l2 * c;
        let sq = disc.sqrt();
        let t1 = ((-b - sq) / (2.0 * p.l2)).max(0.0);
        let t2 = ((-b + sq) / (2.0 * p.l2)).min(1.0);
        (rv, t1, t2, (disc < 0.0) | (t1 > t2))
    };
    let high = |t1: f64, t2: f64| (p.z0 + dz * t1).max(p.z0 + dz * t2);
    let away = |rx: f64, t: f64| {
        let (ex, ey) = (rx + t * p.dx, ry + t * p.dy);
        (ex * ex + ey * ey).sqrt().min(p.r)
    };
    if dz == 0.0 {
        with_tip!(sh, h, _dh, {
            for i in 0..n {
                let rx = p.x0 - qx[i];
                let (rv, t1, t2, miss) = span(rx);
                let v = p.z0 + h(away(rx, clamp(-rv / p.l2, t1, t2)));
                zl[i] = if miss { MISS } else { v };
                zh[i] = high(t1, t2);
            }
        });
        return;
    }
    if sh.is_ball() {
        let k = dz / p.len;
        with_tip!(sh, h, _dh, {
            for i in 0..n {
                let rx = p.x0 - qx[i];
                let (rv, t1, t2, miss) = span(rx);
                let tp = -rv / p.l2;
                let w2 = (rx * rx + ry * ry - tp * tp * p.l2).max(0.0);
                let a = (p.r2 - w2).max(0.0);
                let u = -k * a.sqrt() / (1.0 + k * k).sqrt();
                let t = clamp(tp + u / p.len, t1, t2);
                let v = p.z0 + dz * t + h(away(rx, t));
                zl[i] = if miss { MISS } else { v };
                zh[i] = high(t1, t2);
            }
        });
        return;
    }
    const LANES: usize = 8;
    with_tip!(sh, h, dh, {
        let mut i = 0;
        while i < n {
            let m = (n - i).min(LANES);
            let (mut rx, mut t1, mut t2) = ([0.0; LANES], [0.0; LANES], [0.0; LANES]);
            // Lanes without a point search the empty interval from 0 to 0.
            for k in 0..m {
                rx[k] = p.x0 - qx[i + k];
                let (_, a, b, miss) = span(rx[k]);
                zh[i + k] = high(a, b);
                zl[i + k] = if miss { MISS } else { 0.0 };
                (t1[k], t2[k]) = if miss { (0.0, 0.0) } else { (a, b) };
            }
            let slope = |t: &[f64; LANES]| {
                let mut out = [0.0; LANES];
                for k in 0..LANES {
                    let (ex, ey) = (rx[k] + t[k] * p.dx, ry + t[k] * p.dy);
                    let d = (ex * ex + ey * ey).sqrt();
                    let dd = (ex * p.dx + ey * p.dy) / d;
                    let dd = if d < 1e-12 { p.len } else { dd };
                    out[k] = dz + dh(d) * dd;
                }
                out
            };
            let (s1, s2) = (slope(&t1), slope(&t2));
            let (mut lo, mut hi) = (t1, t2);
            for k in 0..LANES {
                // At an end the answer is that end: both sides of the search are set to it.
                if s1[k] >= 0.0 {
                    hi[k] = t1[k];
                } else if s2[k] <= 0.0 {
                    lo[k] = t2[k];
                }
            }
            for _ in 0..48 {
                let mut mid = [0.0; LANES];
                let mut open = false;
                for k in 0..LANES {
                    mid[k] = 0.5 * (lo[k] + hi[k]);
                    open |= hi[k] - lo[k] >= 1e-11;
                }
                if !open {
                    break;
                }
                let s = slope(&mid);
                for k in 0..LANES {
                    let done = hi[k] - lo[k] < 1e-11;
                    let up = s[k] >= 0.0;
                    hi[k] = if !done & up { mid[k] } else { hi[k] };
                    lo[k] = if !done & !up { mid[k] } else { lo[k] };
                }
            }
            for k in 0..m {
                let t = if s1[k] >= 0.0 {
                    t1[k]
                } else if s2[k] <= 0.0 {
                    t2[k]
                } else {
                    0.5 * (lo[k] + hi[k])
                };
                let v = p.z0 + dz * t + h(away(rx[k], t));
                zl[i + k] = if zl[i + k] == MISS { MISS } else { v };
            }
            i += m;
        }
    })
}

/// Lowest and highest tip height over the points `(qx, qy)`, as `Prep::height`, for a sloped move.
#[inline(always)]
pub fn flat(p: &Prep, qx: &[f64; SUB], qy: f64, zl: &mut [f64], zh: &mut [f64]) {
    let (zl, zh) = (&mut zl[..SUB], &mut zh[..SUB]);
    let ry = p.y0 - qy;
    for i in 0..SUB {
        let rx = p.x0 - qx[i];
        let b = 2.0 * (p.dx * rx + p.dy * ry);
        let c = rx * rx + ry * ry - p.r2;
        let disc = b * b - 4.0 * p.l2 * c;
        let sq = disc.sqrt();
        let t1 = ((-b - sq) / (2.0 * p.l2)).max(0.0);
        let t2 = ((-b + sq) / (2.0 * p.l2)).min(1.0);
        let za = p.z0 + (p.z1 - p.z0) * t1;
        let zb = p.z0 + (p.z1 - p.z0) * t2;
        zl[i] = if (disc < 0.0) | (t1 > t2) {
            MISS
        } else {
            za.min(zb)
        };
        zh[i] = za.max(zb);
    }
}

/// Place of each leaf in its cell: weights of the four corners and of the bump at the centre.
struct Weights {
    corner: [[f64; LEAVES]; 4],
    u: [f64; LEAVES],
    v: [f64; LEAVES],
}

static WEIGHTS: Weights = {
    let mut w = Weights {
        corner: [[0.0; LEAVES]; 4],
        u: [0.0; LEAVES],
        v: [0.0; LEAVES],
    };
    let mut k = 0;
    while k < LEAVES {
        let u = ((k % SUB) as f64 + 0.5) / SUB as f64;
        let v = ((k / SUB) as f64 + 0.5) / SUB as f64;
        w.corner[0][k] = (1.0 - u) * (1.0 - v);
        w.corner[1][k] = u * (1.0 - v);
        w.corner[2][k] = (1.0 - u) * v;
        w.corner[3][k] = u * v;
        w.u[k] = u;
        w.v[k] = v;
        k += 1;
    }
    w
};

/// Bilinear patch over the corners `f` with a bump that is exact at the centre.
#[inline(always)]
pub fn patch(f: &[f64; 4], bump: f64, out: &mut [f64; LEAVES]) {
    let w = &WEIGHTS;
    for k in 0..LEAVES {
        let bil = w.corner[0][k] * f[0]
            + w.corner[1][k] * f[1]
            + w.corner[2][k] * f[2]
            + w.corner[3][k] * f[3];
        let (u, v) = (w.u[k], w.v[k]);
        out[k] = bil + bump * 16.0 * u * (1.0 - u) * v * (1.0 - v);
    }
}

/// `cut_leaf` for the leaves of a cell. Leaves at or below `zlow` are left alone.
/// Returns if any was cut, and how many are out of reach of the flute.
#[inline(always)]
pub fn cut(
    tops: &mut [f64; LEAVES],
    zl: &[f64; LEAVES],
    zh: &[f64; LEAVES],
    zlow: f64,
    flute: f64,
    zmin: f64,
) -> (bool, u64) {
    let (mut cuts, mut blocked) = (0u64, 0u64);
    for k in 0..LEAVES {
        let top = tops[k];
        let reach = zh[k] + flute;
        let hit = !((reach <= zmin) | (zl[k] >= top) | (top <= zlow));
        let cut = hit & (reach >= top);
        tops[k] = if cut { zl[k].max(zmin) } else { top };
        cuts += cut as u64;
        blocked += (hit & !cut) as u64;
    }
    (cuts > 0, blocked)
}
