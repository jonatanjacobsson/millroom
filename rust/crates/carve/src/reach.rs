//! Surface samples and the tangent-contact reach test.
//!
//! A sample P with outward normal n is reached by a cutter if the cutter placed tangent to the
//! surface at P (the "tangent position") is not pushed up by drop-cutter. The push is the lift.
//! Everything that blocks the tangent position (the part itself, the shank, a corner larger than
//! the feature) shows up as lift, with no tolerance on a grid.
use crate::dropc::{rot, Index};
use crate::follow::Way;
use crate::input::Mode;
use crate::tool::Prof;
use millroom_geom::{Mesh, V3};

#[derive(Clone, Debug)]
pub struct Sample {
    pub p: V3,
    pub n: V3,
    pub w: f64,
    /// Rotary: distance from the axis. Planar: height.
    pub level: f64,
}

/// Deterministic, area-weighted points on the surface, one per equal share of the area.
pub fn sample_mesh(mesh: &Mesh, count: usize, mode: Mode) -> (Vec<Sample>, f64) {
    let pos = |i: u32| {
        let i = i as usize * 3;
        [mesh.positions[i], mesh.positions[i + 1], mesh.positions[i + 2]]
    };
    let mut cum = Vec::with_capacity(mesh.indices.len() / 3);
    let mut total = 0.0;
    for t in mesh.indices.as_chunks::<3>().0.iter() {
        let (a, b, c) = (pos(t[0]), pos(t[1]), pos(t[2]));
        total += 0.5 * norm(cross(sub(b, a), sub(c, a)));
        cum.push(total);
    }
    let count = count.max(1);
    let w = total / count as f64;
    let mut out = Vec::with_capacity(count);
    for k in 0..count {
        let target = (k as f64 + 0.5) * w;
        let ti = cum.partition_point(|c| *c < target).min(cum.len() - 1);
        let t = &mesh.indices[ti * 3..ti * 3 + 3];
        let (a, b, c) = (pos(t[0]), pos(t[1]), pos(t[2]));
        let nn = cross(sub(b, a), sub(c, a));
        let len = norm(nn);
        if len < 1e-15 {
            continue;
        }
        let n = [nn[0] / len, nn[1] / len, nn[2] / len];
        let (mut u, mut v) = (
            (k as f64 * 0.754_877_666_246_692_7).fract(),
            (k as f64 * 0.569_840_290_998_053_2).fract(),
        );
        if u + v > 1.0 {
            u = 1.0 - u;
            v = 1.0 - v;
        }
        let p = [
            a[0] + u * (b[0] - a[0]) + v * (c[0] - a[0]),
            a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]),
            a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]),
        ];
        let level = if mode == Mode::Rotary { p[1].hypot(p[2]) } else { p[2] };
        out.push(Sample { p, n, w, level });
    }
    (out, total)
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

#[derive(Clone, Copy, Debug)]
pub struct Cfg {
    /// Cutter x and y in the machine frame, and the rotary angle.
    pub cx: f64,
    pub cy: f64,
    pub a: f64,
    /// Vertical push of the drop above the tangent position (the allowance is not in it).
    pub lift: f64,
    /// Machine-frame normal z, used to turn the vertical lift into a distance from the surface.
    pub nz: f64,
    /// Tip height of the original cutter at the tangent position.
    pub z_tan: f64,
    /// Machine-frame height of P.
    pub zp: f64,
    pub shank: bool,
    /// Distance from P to the cutter at the dropped height (0 when the tangent position is free).
    pub gap: f64,
}

impl Cfg {
    /// Material left at P: its distance to the cutter surface (the allowance is not in it).
    pub fn left(&self) -> f64 {
        self.gap
    }
}

/// Tangent position of the cutter on sample `s` at rotary angle `a`.
fn tangent(p: &Prof, s: &Sample, a: f64) -> Option<(f64, f64, f64, f64, f64)> {
    let (sn, cs) = a.to_radians().sin_cos();
    let (pm, nm) = if a == 0.0 { (s.p, s.n) } else { (rot(s.p, sn, cs), rot(s.n, sn, cs)) };
    if nm[2] < -1e-12 {
        return None;
    }
    let h = nm[0].hypot(nm[1]);
    let g = h / nm[2].max(1e-9);
    let r = p.rstar(g);
    let (dx, dy) = if h > 1e-300 { (-nm[0] / h, -nm[1] / h) } else { (0.0, 0.0) };
    // 1e-7 mm outward, so a cutter that only touches a wall does not meet it by rounding.
    let r_out = r + 1e-7;
    Some((pm[0] - r_out * dx, pm[1] - r_out * dy, pm[2] - p.h(r), nm[2], pm[2]))
}

pub fn reach_at(ix: &Index, p: &Prof, s: &Sample, a: f64) -> Option<Cfg> {
    let (cx, cy, zd_tan, nz, zp) = tangent(p, s, a)?;
    let hit = ix.drop(p, cx, cy, a);
    let gap = if hit.zd <= zd_tan + 1e-9 {
        0.0
    } else {
        let (sn, cs) = a.to_radians().sin_cos();
        let pm = if a == 0.0 { s.p } else { rot(s.p, sn, cs) };
        p.gap((pm[0] - cx).hypot(pm[1] - cy), pm[2] - hit.zd)
    };
    Some(Cfg {
        gap,
        cx,
        cy,
        a,
        lift: hit.zd - zd_tan,
        nz,
        z_tan: zd_tan + p.shift,
        zp,
        shank: hit.shank,
    })
}

/// As `reach_at` on a way: the angle belongs to the x of the cutter, not of the sample.
pub fn reach_way(ix: &Index, p: &Prof, s: &Sample, way: &Way) -> Option<Cfg> {
    if !way.turns() {
        return reach_at(ix, p, s, way.a0);
    }
    let mut a = way.a(s.p[0]);
    for _ in 0..4 {
        a = way.a(tangent(p, s, a)?.0);
    }
    reach_at(ix, p, s, a)
}

/// Rotary angle at which the tangent position of a cutter on the centerline (y = 0) touches P.
pub fn centerline_angle(p: &Prof, s: &Sample) -> Option<f64> {
    let f = |a: f64| tangent(p, s, a).map(|t| t.1);
    let mut best: Option<(f64, f64)> = None;
    let mut prev: Option<(f64, f64)> = None;
    for k in 0..=360 {
        let a = k as f64;
        let cur = f(a).map(|y| (a, y));
        if let (Some((a0, y0)), Some((a1, y1))) = (prev, cur) {
            if y0 == 0.0 || (y0 < 0.0) != (y1 < 0.0) {
                let (mut lo, mut hi, mut ylo) = (a0, a1, y0);
                for _ in 0..40 {
                    let m = 0.5 * (lo + hi);
                    let Some(ym) = f(m) else { break };
                    if (ylo < 0.0) == (ym < 0.0) {
                        lo = m;
                        ylo = ym;
                    } else {
                        hi = m;
                    }
                }
                let a = 0.5 * (lo + hi);
                if let Some(t) = tangent(p, s, a) {
                    if t.1.abs() < 5e-3 && best.is_none_or(|b| t.3 > b.1) {
                        best = Some((a, t.3));
                    }
                }
            }
        }
        prev = cur;
    }
    best.map(|b| b.0)
}

pub fn reach_cont(ix: &Index, p: &Prof, s: &Sample, mode: Mode) -> Option<Cfg> {
    match mode {
        Mode::Planar => reach_at(ix, p, s, 0.0),
        Mode::Rotary => {
            let a = centerline_angle(p, s)?;
            let mut c = reach_at(ix, p, s, a)?;
            c.cy = 0.0;
            Some(c)
        }
    }
}

