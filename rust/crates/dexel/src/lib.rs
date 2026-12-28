//! Rotary remaining stock on lines parallel to X (dexels).
//!
//! The stock is the cylinder `y² + z² <= R²`, `x0 <= x <= x1`, about the A axis.
//! A YZ grid of cells each carries one line parallel to X, stored as a sorted
//! list of material intervals. The tool is a flat endmill whose axis lies in the
//! YZ plane (`material([0,0,1], A)`), so a line meets the cutter in one X interval.
//!
//! * At a fixed A the interval swept by a linear move is exact: the conditions
//!   `0 <= s(t) <= flute` and `|m(t)| <= r` are linear in the move parameter `t`
//!   (axial and perpendicular offset in the YZ plane) and the X extent
//!   `Px(t) ± sqrt(r² - m(t)²)` is the union over a connected `t` range, so only
//!   its two extrema are needed, found in closed form.
//! * A move that changes A is split into pieces. Each piece uses the chord of the
//!   tip path and the axis at the mid angle. The split count is chosen from a
//!   bound on the largest displacement of any cutter point, `eps = h / 4`
//!   (see [`subdivisions`]).
//! * The circular boundary is exact in volume: every cell carries the area
//!   fraction of the disc it covers (computed analytically), so the blank and
//!   cuts converge. The surface mesh is the boundary of the cell columns, with
//!   outer corners projected onto the circle.
#![forbid(unsafe_code)]

mod pinch;
use millroom_geom::{material, Cutter, Mesh, Options, RoundStock, Section, Segment, Solid, Tip};
use std::collections::HashMap;
use std::sync::Mutex;

/// Target number of lines for the adaptive grid.
const LINE_TARGET: f64 = 200_000.0;
/// Budget of (move piece, line) cut evaluations for the adaptive grid.
const PAIR_BUDGET: f64 = 1.5e8;
/// Largest grid an explicit `grid_mm` may request (cells, 56 bytes each at most).
const MAX_CELLS: usize = 2_000_000;
/// Largest number of pieces for one move that changes A.
const MAX_SUBS: usize = 2_000_000;
/// Fraction of a cell the geometric error bound may use.
/// Cutters at least this many cells in radius get sub-cell coverage on their faces;
/// thinner ones are sampled at the cell centre (the grid cannot resolve them, and
/// a budget-limited grid keeps its old speed).
const RESOLVED: f64 = 8.0;
/// Cutters at least this many cells in radius also average the interval ends
/// over the cells next to the side wall, where they vary like a square root.
const SMOOTH_WALL: f64 = 16.0;

/// Geometric error bound for a move that changes A: a tenth of a cell where the
/// cutter is resolved, a quarter of a cell otherwise.
fn eps_for(seg: &Segment, h: f64) -> f64 {
    h * if seg.radius >= RESOLVED * h {
        0.15
    } else {
        0.25
    }
}
const SLIVER: f64 = 1e-9;

/// A stretch of a line. `c` is the fraction of the cell cross-section already
/// removed there (0 solid, 1 gone and the piece is dropped).
#[derive(Clone, Copy)]
struct Piece {
    a: f64,
    b: f64,
    c: f32,
}

#[derive(Clone, Default)]
struct Line {
    cut: bool,
    /// Shank strike: the most material length (mm) the shank swept through on this line.
    hit: f32,
    iv: Vec<Piece>,
}

impl Line {
    /// Remove the fraction `phi` of the cell over `[lo, hi]`, for a line that
    /// otherwise spans `[x0, x1]`. Repeated cuts with the same face keep the
    /// largest fraction (`max` is idempotent), so passes over one floor do not add up.
    fn cut(&mut self, x0: f64, x1: f64, lo: f64, hi: f64, phi: f64, scratch: &mut Vec<Piece>) {
        let (lo, hi) = (lo.max(x0), hi.min(x1));
        if hi <= lo || hi.is_nan() || lo.is_nan() || phi.is_nan() || phi <= 1e-6 {
            return;
        }
        let full = phi >= 1.0 - 1e-6;
        let phi = phi.min(1.0) as f32;
        if !self.cut {
            self.cut = true;
            self.iv.push(Piece {
                a: x0,
                b: x1,
                c: 0.0,
            });
        }
        let iv = &mut self.iv;
        let first = iv.partition_point(|p| p.b <= lo);
        let last = iv.partition_point(|p| p.a < hi);
        if first >= last {
            return;
        }
        scratch.clear();
        let mut put = |a: f64, b: f64, c: f32| {
            if b - a > SLIVER {
                scratch.push(Piece { a, b, c });
            }
        };
        for p in &iv[first..last] {
            put(p.a, lo.min(p.b), p.c);
            let nc = if full { 1.0 } else { p.c.max(phi) };
            if nc < 1.0 - 1e-6 {
                put(p.a.max(lo), p.b.min(hi), nc);
            }
            put(hi.max(p.a), p.b, p.c);
        }
        iv.splice(first..last, scratch.iter().copied());
        // Join neighbours that now carry the same fraction.
        let end = (first + scratch.len() + 1).min(iv.len());
        let mut i = first.saturating_sub(1);
        let mut stop = end;
        while i + 1 < stop {
            if iv[i].b == iv[i + 1].a && iv[i].c == iv[i + 1].c {
                iv[i].b = iv[i + 1].b;
                iv.remove(i + 1);
                stop -= 1;
            } else {
                i += 1;
            }
        }
    }

    /// Material left, as the fraction-weighted length.
    fn length(&self, x0: f64, x1: f64) -> f64 {
        if self.cut {
            self.iv
                .iter()
                .map(|p| (1.0 - p.c as f64) * (p.b - p.a))
                .sum()
        } else {
            x1 - x0
        }
    }

    /// Solid stretches for the mesh: pieces at least half intact.
    fn solid(&self) -> MLine {
        let mut out: Vec<[f64; 2]> = Vec::with_capacity(self.iv.len());
        for p in self.iv.iter().filter(|p| p.c < 0.5) {
            match out.last_mut() {
                Some(l) if l[1] == p.a => l[1] = p.b,
                _ => out.push([p.a, p.b]),
            }
        }
        MLine {
            cut: self.cut,
            iv: out,
        }
    }
}

/// A line as the mesh sees it: plain solid intervals.
#[derive(Clone, Default)]
struct MLine {
    cut: bool,
    iv: Vec<[f64; 2]>,
}

/// Features shorter than this are below what a welded mesh can tell apart (the checker welds at
/// 1e-7 mm); the mesh drops them so that every face keeps three distinct welded corners.
const MESH_EPS: f64 = 2e-6;

impl MLine {
    /// Round the interval ends to 1e-6 mm so that equal ends of neighbouring lines are the same
    /// number, join pieces closer than `MESH_EPS` and drop pieces shorter than it. The ends at
    /// the stock faces stay exactly `x0` and `x1`. Only the mesh uses this; volumes do not.
    fn tidy(mut self, x0: f64, x1: f64) -> MLine {
        if !self.cut {
            return self;
        }
        let q = |x: f64| {
            if (x - x0).abs() <= MESH_EPS {
                x0
            } else if (x - x1).abs() <= MESH_EPS {
                x1
            } else {
                (x * 1e6).round() / 1e6
            }
        };
        let mut out: Vec<[f64; 2]> = Vec::with_capacity(self.iv.len());
        for p in &self.iv {
            let (a, b) = (q(p[0]), q(p[1]));
            match out.last_mut() {
                Some(l) if a - l[1] < MESH_EPS => l[1] = l[1].max(b),
                _ => out.push([a, b]),
            }
        }
        out.retain(|p| p[1] - p[0] >= MESH_EPS);
        self.iv = out;
        self
    }

    fn ivs<'a>(&'a self, full: &'a [[f64; 2]; 1]) -> &'a [[f64; 2]] {
        if self.cut {
            &self.iv
        } else {
            full
        }
    }
}

struct Grid {
    r: f64,
    section: Section,
    x0: f64,
    x1: f64,
    h: f64,
    n: usize,
    /// Machine-independent coordinate of the first cell edge, `-n h / 2`.
    lo: f64,
    /// Active k range `[kmin, kmax)` per row (cells that overlap the disc).
    rows: Vec<(usize, usize)>,
}

impl Grid {
    fn new(stock: &RoundStock, h: f64) -> Grid {
        let n = ((2.0 * stock.radius / h).ceil() as usize).max(1);
        let lo = -(n as f64) * h / 2.0;
        let r2 = stock.radius * stock.radius;
        let near = |a: f64, b: f64| {
            if a <= 0.0 && b >= 0.0 {
                0.0
            } else {
                a.abs().min(b.abs())
            }
        };
        let mut rows = Vec::with_capacity(n);
        for j in 0..n {
            let ya = lo + j as f64 * h;
            let dy = near(ya, ya + h);
            let (mut kmin, mut kmax) = (n, 0);
            if dy * dy < r2 {
                for k in 0..n {
                    let za = lo + k as f64 * h;
                    let dz = near(za, za + h);
                    if dy * dy + dz * dz < r2 {
                        kmin = kmin.min(k);
                        kmax = k + 1;
                    }
                }
            }
            rows.push((kmin, kmax.max(kmin)));
        }
        Grid {
            r: stock.radius,
            section: stock.section,
            x0: stock.x0,
            x1: stock.x1,
            h,
            n,
            lo,
            rows,
        }
    }

    fn weight(&self, j: usize, k: usize) -> f64 {
        let (ya, za) = (self.lo + j as f64 * self.h, self.lo + k as f64 * self.h);
        if !self.section.plain() {
            return self.section.share(ya, za, self.h, self.r);
        }
        let far = |a: f64| a.abs().max((a + self.h).abs());
        if far(ya).powi(2) + far(za).powi(2) <= self.r * self.r {
            return 1.0;
        }
        (cell_area(ya, ya + self.h, za, za + self.h, self.r) / (self.h * self.h)).clamp(0.0, 1.0)
    }

    /// Whether there is wood at a place in the untouched bar.
    fn has(&self, y: f64, z: f64) -> bool {
        if self.section.plain() { y.hypot(z) <= self.r } else { self.section.has(y, z, self.r) }
    }

    fn active(&self, j: usize, k: usize) -> bool {
        j < self.n && k < self.n && k >= self.rows[j].0 && k < self.rows[j].1
    }
}

/// Area of `[ya,yb] x [za,zb]` inside the circle of radius `r` about the origin.
fn cell_area(ya: f64, yb: f64, za: f64, zb: f64, r: f64) -> f64 {
    let (ya, yb) = (ya.max(-r), yb.min(r));
    if yb <= ya {
        return 0.0;
    }
    let anti = |y: f64| {
        0.5 * (y * (r * r - y * y).max(0.0).sqrt() + r * r * (y / r).clamp(-1.0, 1.0).asin())
    };
    let mut cuts = vec![ya, yb];
    for z in [za, zb] {
        if z.abs() < r {
            let y = (r * r - z * z).sqrt();
            for c in [-y, y] {
                if c > ya && c < yb {
                    cuts.push(c);
                }
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    let mut area = 0.0;
    for w in cuts.windows(2) {
        let (p, q) = (w[0], w[1]);
        if q <= p {
            continue;
        }
        let m = 0.5 * (p + q);
        let s = (r * r - m * m).max(0.0).sqrt();
        let (top_const, bot_const) = (zb < s, za > -s);
        let (top, bot) = (
            if top_const { zb } else { s },
            if bot_const { za } else { -s },
        );
        if top <= bot {
            continue;
        }
        let ds = anti(q) - anti(p);
        let t = if top_const { zb * (q - p) } else { ds };
        let b = if bot_const { za * (q - p) } else { -ds };
        area += t - b;
    }
    area
}

/// One piece of a move with the axis direction fixed.
struct Sub {
    p0: [f64; 3],
    dp: [f64; 3],
    /// Axis direction in the YZ plane.
    e: [f64; 2],
    r: f64,
}

/// Number of pieces for a move that changes A so that no cutter point is
/// displaced by more than `eps` from the true pose along the piece.
///
/// With `u = 1/n`, `da` the total angle (rad), `dd` the YZ travel of the
/// machine point and `m` its largest distance from the A axis, a piece
/// uses the mid-angle axis (tilt error `reach * da * u / 2`, `reach` the
/// farthest cutter point from the tip) and the chord of the tip path (the tip
/// path has `|P''| <= da² m + 2 da dd`, so the sagitta is at most
/// `(da² m + 2 da dd) u² / 8`).
fn subdivisions(seg: &Segment, flute: f64, eps: f64) -> usize {
    let da = (seg.a1 - seg.a0).abs().to_radians();
    if da <= 1e-12 || da.is_nan() {
        return 1;
    }
    let reach = flute.hypot(seg.radius);
    let m = seg.from[1]
        .hypot(seg.from[2])
        .max(seg.to[1].hypot(seg.to[2]));
    let dd = (seg.to[1] - seg.from[1]).hypot(seg.to[2] - seg.from[2]);
    let b = reach * da / 2.0 + da * dd / 4.0;
    let a = da * da * m / 8.0;
    let eps = eps.max(1e-9);
    // err(u) = a u² + b u, solved for err = eps.
    let u = 2.0 * eps / (b + (b * b + 4.0 * a * eps).sqrt());
    if u >= 1.0 {
        return 1;
    }
    ((1.0 / u).ceil() as usize).max(1)
}

/// Visit the pieces of a move. Callers have validated the move.
fn for_each_sub(seg: &Segment, n: usize, mut f: impl FnMut(&Sub)) {
    let lerp = |t: f64| {
        let m = [
            seg.from[0] + t * (seg.to[0] - seg.from[0]),
            seg.from[1] + t * (seg.to[1] - seg.from[1]),
            seg.from[2] + t * (seg.to[2] - seg.from[2]),
        ];
        (m, seg.a0 + t * (seg.a1 - seg.a0))
    };
    let tip = |i: usize| {
        if i == 0 {
            material(seg.from, seg.a0)
        } else if i == n {
            material(seg.to, seg.a1)
        } else {
            let (m, a) = lerp(i as f64 / n as f64);
            material(m, a)
        }
    };
    let mut p0 = tip(0);
    for i in 0..n {
        let p1 = tip(i + 1);
        let amid = if n == 1 && seg.a0 == seg.a1 {
            seg.a0
        } else {
            seg.a0 + (i as f64 + 0.5) / n as f64 * (seg.a1 - seg.a0)
        };
        let axis = material([0.0, 0.0, 1.0], amid);
        f(&Sub {
            p0,
            dp: [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]],
            e: [axis[1], axis[2]],
            r: seg.radius,
        });
        p0 = p1;
    }
}

/// Convex hull (counter-clockwise) of up to 8 points.
fn hull(pts: &mut [[f64; 2]; 8]) -> ([[f64; 2]; 16], usize) {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut out = [[0.0; 2]; 16];
    let mut k = 0;
    for p in pts.iter() {
        while k >= 2 && cross(out[k - 2], out[k - 1], *p) <= 0.0 {
            k -= 1;
        }
        out[k] = *p;
        k += 1;
    }
    let t = k + 1;
    for p in pts.iter().rev().skip(1) {
        while k >= t && cross(out[k - 2], out[k - 1], *p) <= 0.0 {
            k -= 1;
        }
        out[k] = *p;
        k += 1;
    }
    (out, k.saturating_sub(1).max(1))
}

fn hull_area(h: &[[f64; 2]]) -> f64 {
    let mut a = 0.0;
    for i in 0..h.len() {
        let (p, q) = (h[i], h[(i + 1) % h.len()]);
        a += p[0] * q[1] - q[0] * p[1];
    }
    a.abs() / 2.0
}

fn row_span(h: &[[f64; 2]], c: f64) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..h.len() {
        let (a, b) = (h[i], h[(i + 1) % h.len()]);
        if (a[0] <= c && c <= b[0]) || (b[0] <= c && c <= a[0]) {
            if a[0] == b[0] {
                lo = lo.min(a[1].min(b[1]));
                hi = hi.max(a[1].max(b[1]));
            } else {
                let z = a[1] + (c - a[0]) / (b[0] - a[0]) * (b[1] - a[1]);
                lo = lo.min(z);
                hi = hi.max(z);
            }
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// Outline of the swept piece in the YZ plane.
fn footprint(s: &Sub, flute: f64) -> ([[f64; 2]; 16], usize) {
    let (e, nn) = (s.e, [-s.e[1], s.e[0]]);
    let mut pts = [[0.0; 2]; 8];
    let mut i = 0;
    for t in [0.0, 1.0] {
        let (y, z) = (s.p0[1] + t * s.dp[1], s.p0[2] + t * s.dp[2]);
        for (along, side) in [(0.0, -1.0), (0.0, 1.0), (flute, -1.0), (flute, 1.0)] {
            pts[i] = [
                y + along * e[0] + side * s.r * nn[0],
                z + along * e[1] + side * s.r * nn[1],
            ];
            i += 1;
        }
    }
    hull(&mut pts)
}

/// Exact X interval of the swept piece on the line at `(y, z)`.
fn line_interval(s: &Sub, y: f64, z: f64, flute: f64, near: f64) -> Option<(f64, f64, bool)> {
    let r = s.r;
    let (e, nn) = (s.e, [-s.e[1], s.e[0]]);
    let (wy, wz) = (y - s.p0[1], z - s.p0[2]);
    let (s0, m0) = (wy * e[0] + wz * e[1], wy * nn[0] + wz * nn[1]);
    let (sv, mv) = (
        s.dp[1] * e[0] + s.dp[2] * e[1],
        s.dp[1] * nn[0] + s.dp[2] * nn[1],
    );
    // s(t) = s0 - sv t in [0, flute], m(t) = m0 - mv t in [-r, r].
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (a, b, lo, hi) in [(s0, -sv, 0.0, flute), (m0, -mv, -r, r)] {
        if b.abs() < 1e-14 {
            if a < lo || a > hi {
                return None;
            }
        } else {
            let (u, v) = ((lo - a) / b, (hi - a) / b);
            t0 = t0.max(u.min(v));
            t1 = t1.min(u.max(v));
        }
    }
    if t0 > t1 {
        return None;
    }
    let half = |t: f64| (r * r - (m0 - mv * t).powi(2)).max(0.0).sqrt();
    let px = |t: f64| s.p0[0] + s.dp[0] * t;
    let (mut lo, mut hi) = (px(t0) - half(t0), px(t0) + half(t0));
    let (mut t_lo, mut t_hi) = (t0, t0);
    let (l, h) = (px(t1) - half(t1), px(t1) + half(t1));
    if l < lo {
        (lo, t_lo) = (l, t1);
    }
    if h > hi {
        (hi, t_hi) = (h, t1);
    }
    if mv.abs() > 1e-12 {
        // Px = const + kappa m; the extreme of kappa m ± sqrt(r² - m²) is at
        // m = ± kappa r / sqrt(1 + kappa²). Both are concave/convex in t, so a
        // clamp to the valid range gives the extreme.
        let kappa = -s.dp[0] / mv;
        let mstar = r * kappa / 1.0f64.hypot(kappa);
        let tp = ((m0 - mstar) / mv).clamp(t0, t1);
        let tm = ((m0 + mstar) / mv).clamp(t0, t1);
        if px(tp) + half(tp) > hi {
            (hi, t_hi) = (px(tp) + half(tp), tp);
        }
        if px(tm) - half(tm) < lo {
            (lo, t_lo) = (px(tm) - half(tm), tm);
        }
    }
    // The ends vary like a square root where they come from a pose close to a
    // side wall.
    let gap = |t: f64| r - (m0 - mv * t).abs();
    Some((lo, hi, gap(t_lo).min(gap(t_hi)) < near))
}

/// Unit inward half-planes of the footprint, `dist = ny y + nz z + off >= 0`.
fn half_planes(poly: &[[f64; 2]], out: &mut [[f64; 3]; 16]) -> usize {
    let mut n = 0;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (dy, dz) = (b[0] - a[0], b[1] - a[1]);
        let l = dy.hypot(dz);
        if l > 1e-12 {
            let (ny, nz) = (-dz / l, dy / l);
            out[n] = [ny, nz, -(ny * a[0] + nz * a[1])];
            n += 1;
        }
    }
    n
}

/// Area and centroid of the cell `[ya,yb] x [za,zb]` clipped by half-planes.
fn clip_cell(cell: [f64; 4], planes: &[[f64; 3]]) -> (f64, [f64; 2]) {
    let mut pts = [[0.0f64; 2]; 12];
    let mut n = 4;
    pts[..4].copy_from_slice(&[
        [cell[0], cell[2]],
        [cell[1], cell[2]],
        [cell[1], cell[3]],
        [cell[0], cell[3]],
    ]);
    for pl in planes {
        let mut out = [[0.0f64; 2]; 12];
        let mut m = 0;
        for i in 0..n {
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let (dp, dq) = (
                pl[0] * p[0] + pl[1] * p[1] + pl[2],
                pl[0] * q[0] + pl[1] * q[1] + pl[2],
            );
            if dp >= 0.0 && m < 11 {
                out[m] = p;
                m += 1;
            }
            if (dp >= 0.0) != (dq >= 0.0) && m < 11 {
                let t = dp / (dp - dq);
                out[m] = [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])];
                m += 1;
            }
        }
        pts = out;
        n = m;
        if n < 3 {
            return (0.0, [0.0; 2]);
        }
    }
    let (mut area, mut cy, mut cz) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        let w = p[0] * q[1] - q[0] * p[1];
        area += w;
        cy += (p[0] + q[0]) * w;
        cz += (p[1] + q[1]) * w;
    }
    if area.abs() < 1e-18 {
        return (0.0, [0.0; 2]);
    }
    (area / 2.0, [cy / (3.0 * area), cz / (3.0 * area)])
}

/// Fraction of a square of side `h` on the inner side of a unit half-plane
/// `n . x + off >= 0` whose value at the square centre is `d`.
fn half_plane_fraction(n: [f64; 2], d: f64, h: f64) -> f64 {
    let (a, b) = (
        n[0].abs().max(n[1].abs()) * h,
        n[0].abs().min(n[1].abs()) * h,
    );
    let (hi, lo) = ((a + b) / 2.0, (a - b) / 2.0);
    let t = -d;
    if t <= -hi {
        return 1.0;
    }
    if t >= hi {
        return 0.0;
    }
    let cdf = if b < 1e-12 * h || t.abs() <= lo {
        (t + a / 2.0) / a
    } else if t < 0.0 {
        (t + hi).powi(2) / (2.0 * a * b)
    } else {
        1.0 - (hi - t).powi(2) / (2.0 * a * b)
    };
    1.0 - cdf
}

/// Cutter too thin for sub-cell coverage: every line whose centre is inside the
/// footprint loses its whole cross-section over the interval at the centre.
fn apply_centre(
    g: &Grid,
    lines: &mut [Line],
    j0: usize,
    s: &Sub,
    flute: f64,
    scratch: &mut Vec<Piece>,
) {
    let (x0, x1) = (g.x0, g.x1);
    let (xa, xb) = (
        s.p0[0].min(s.p0[0] + s.dp[0]) - s.r,
        s.p0[0].max(s.p0[0] + s.dp[0]) + s.r,
    );
    if xb <= x0 || xa >= x1 {
        return;
    }
    let (poly, len) = footprint(s, flute);
    let poly = &poly[..len];
    let (mut ylo, mut yhi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in poly {
        ylo = ylo.min(p[0]);
        yhi = yhi.max(p[0]);
    }
    let rows = lines.len() / g.n;
    let to_idx = |v: f64| (v - g.lo) / g.h - 0.5;
    let jlo = (to_idx(ylo) - 1e-9).ceil().max(j0 as f64);
    let jhi = (to_idx(yhi) + 1e-9).floor().min((j0 + rows) as f64 - 1.0);
    if jlo > jhi || jlo.is_nan() || jhi.is_nan() {
        return;
    }
    for j in jlo as usize..=jhi as usize {
        let (kmin, kmax) = g.rows[j];
        if kmin >= kmax {
            continue;
        }
        let y = g.lo + (j as f64 + 0.5) * g.h;
        let Some((zlo, zhi)) = row_span(poly, y) else {
            continue;
        };
        let klo = (to_idx(zlo) - 1e-9).ceil().max(kmin as f64);
        let khi = (to_idx(zhi) + 1e-9).floor().min(kmax as f64 - 1.0);
        if klo > khi || klo.is_nan() || khi.is_nan() {
            continue;
        }
        let row = &mut lines[(j - j0) * g.n..(j - j0 + 1) * g.n];
        let (ka, kb) = (klo as usize, khi as usize);
        for (k, line) in row.iter_mut().enumerate().take(kb + 1).skip(ka) {
            let z = g.lo + (k as f64 + 0.5) * g.h;
            if let Some((a, b, _)) = line_interval(s, y, z, flute, 0.0) {
                line.cut(x0, x1, a, b, 1.0, scratch);
            }
        }
    }
}

/// Apply one piece to the rows `j0 .. j0 + lines.len() / n`.
///
/// Cells wholly inside the footprint lose their whole cross-section over the
/// interval of the line through the centre. Cells the footprint boundary
/// crosses (tip plane, flute end, side walls) lose the exact clipped area
/// fraction over the interval at the centroid of the clipped part.
fn apply(g: &Grid, lines: &mut [Line], j0: usize, s: &Sub, flute: f64, scratch: &mut Vec<Piece>) {
    if s.r < RESOLVED * g.h {
        return apply_centre(g, lines, j0, s, flute, scratch);
    }
    let (x0, x1) = (g.x0, g.x1);
    let (xa, xb) = (
        s.p0[0].min(s.p0[0] + s.dp[0]) - s.r,
        s.p0[0].max(s.p0[0] + s.dp[0]) + s.r,
    );
    if xb <= x0 || xa >= x1 {
        return;
    }
    let (poly, len) = footprint(s, flute);
    let poly = &poly[..len];
    let (mut ylo, mut yhi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in poly {
        ylo = ylo.min(p[0]);
        yhi = yhi.max(p[0]);
    }
    let mut planes = [[0.0; 3]; 16];
    let np = half_planes(poly, &mut planes);
    let planes = &planes[..np];
    let half = g.h / 2.0;
    let wall_zone = if s.r >= SMOOTH_WALL * g.h {
        3.0 * g.h
    } else {
        0.0
    };
    let mut reach = [0.0f64; 16];
    for (r, p) in reach.iter_mut().zip(planes) {
        *r = (p[0].abs() + p[1].abs()) * half;
    }
    let rows = lines.len() / g.n;
    let cell_of = |v: f64| ((v - g.lo) / g.h).floor();
    let jlo = (cell_of(ylo) - 1.0).max(j0 as f64);
    let jhi = (cell_of(yhi) + 1.0).min((j0 + rows) as f64 - 1.0);
    if jlo > jhi || jlo.is_nan() || jhi.is_nan() {
        return;
    }
    for j in jlo as usize..=jhi as usize {
        let (kmin, kmax) = g.rows[j];
        if kmin >= kmax {
            continue;
        }
        let (ya, yb) = (g.lo + j as f64 * g.h, g.lo + (j + 1) as f64 * g.h);
        if yb < ylo || ya > yhi {
            continue;
        }
        // z range of the footprint within this row strip.
        let (sa, sb) = (row_span(poly, ya), row_span(poly, yb));
        let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
        for sp in [sa, sb].into_iter().flatten() {
            zmin = zmin.min(sp.0);
            zmax = zmax.max(sp.1);
        }
        for p in poly.iter().filter(|p| p[0] > ya && p[0] < yb) {
            zmin = zmin.min(p[1]);
            zmax = zmax.max(p[1]);
        }
        if zmin > zmax {
            continue;
        }
        let (inner_lo, inner_hi) = match (sa, sb) {
            (Some(a), Some(b)) => (a.0.max(b.0), a.1.min(b.1)),
            _ => (f64::INFINITY, f64::NEG_INFINITY),
        };
        let klo = cell_of(zmin).max(kmin as f64);
        let khi = cell_of(zmax).min(kmax as f64 - 1.0);
        if klo > khi || klo.is_nan() || khi.is_nan() {
            continue;
        }
        let row = &mut lines[(j - j0) * g.n..(j - j0 + 1) * g.n];
        let y = ya + half;
        for (k, line) in row
            .iter_mut()
            .enumerate()
            .take(khi as usize + 1)
            .skip(klo as usize)
        {
            let (za, zb) = (g.lo + k as f64 * g.h, g.lo + (k + 1) as f64 * g.h);
            let z = za + half;
            if za >= inner_lo && zb <= inner_hi {
                if let Some((mut a, mut b, near)) = line_interval(s, y, z, flute, wall_zone) {
                    if near {
                        // Gauss points across the cell along the wall normal.
                        let (nn, w) = ([-s.e[1], s.e[0]], (s.e[0].abs() + s.e[1].abs()) * half);
                        let (mut sa, mut sb, mut sw) = (a * 8.0, b * 8.0, 8.0);
                        for sign in [-1.0, 1.0] {
                            let off = sign * 0.774_596_669_241_483_4 * w;
                            if let Some((p, q, _)) =
                                line_interval(s, y + nn[0] * off, z + nn[1] * off, flute, wall_zone)
                            {
                                sa += 5.0 * p;
                                sb += 5.0 * q;
                                sw += 5.0;
                            }
                        }
                        (a, b) = (sa / sw, sb / sw);
                    }
                    line.cut(x0, x1, a, b, 1.0, scratch);
                }
                continue;
            }
            // Boundary cell: classify against each half-plane.
            let mut crossing = [[0.0; 3]; 16];
            let mut dists = [0.0f64; 16];
            let mut nc = 0;
            let mut outside = false;
            for (pl, r) in planes.iter().zip(reach.iter()) {
                let d = pl[0] * y + pl[1] * z + pl[2];
                if d <= -r {
                    outside = true;
                    break;
                }
                if d < *r {
                    crossing[nc] = *pl;
                    dists[nc] = d;
                    nc += 1;
                }
            }
            if outside {
                continue;
            }
            // Cells on the stock circle: the solid part is the cell clipped by the
            // chord of the circle, and the cut is measured against that part.
            let rc = y.hypot(z);
            let far = (y.abs() + half).hypot(z.abs() + half);
            let mut stretch = None;
            let (phi, at) = if far > g.r && rc > 1e-9 {
                let chord = [-y / rc, -z / rc, g.r];
                let cell = [ya, yb, za, zb];
                let (solid, _) = clip_cell(cell, &[chord]);
                crossing[nc] = chord;
                let (cut, at) = clip_cell(cell, &crossing[..=nc]);
                if solid <= 1e-12 {
                    continue;
                }
                (cut / solid, at)
            } else {
                match nc {
                    0 => (1.0, [y, z]),
                    1 => {
                        let (pl, d) = (crossing[0], dists[0]);
                        let phi = half_plane_fraction([pl[0], pl[1]], d, g.h);
                        // Middle of the inner stretch along the normal.
                        let w = (pl[0].abs() + pl[1].abs()) * half;
                        let t0 = (-d).max(-w);
                        let tm = (t0 + w) / 2.0;
                        stretch = Some((pl, t0, w));
                        (phi, [y + pl[0] * tm, z + pl[1] * tm])
                    }
                    _ => {
                        let (area, at) = clip_cell([ya, yb, za, zb], &crossing[..nc]);
                        (area / (g.h * g.h), at)
                    }
                }
            };
            if phi <= 1e-6 {
                continue;
            }
            // Across a straight face the ends of the interval vary (sqrt near a
            // side wall), so average them over the inner stretch of the cell.
            let found = if let Some((pl, t0, w)) = stretch {
                let (mut sa, mut sb, mut sw) = (0.0, 0.0, 0.0);
                for (f, wt) in [
                    (0.5 - 0.387_298_334_620_741_7, 5.0),
                    (0.5, 8.0),
                    (0.5 + 0.387_298_334_620_741_7, 5.0),
                ] {
                    let t = t0 + (w - t0) * f;
                    if let Some((a, b, _)) =
                        line_interval(s, y + pl[0] * t, z + pl[1] * t, flute, wall_zone)
                    {
                        sa += wt * a;
                        sb += wt * b;
                        sw += wt;
                    }
                }
                (sw > 0.0).then(|| (sa / sw, sb / sw))
            } else {
                line_interval(s, at[0], at[1], flute, wall_zone).map(|(a, b, _)| (a, b))
            };
            if let Some((a, b)) = found {
                line.cut(x0, x1, a, b, phi, scratch);
            }
        }
    }
}

// ------------------------------------------------------------ shaped cutters

/// Cost of one shaped (piece, line) evaluation relative to the flat closed form.
const SHAPED_COST: f64 = 6.0;
/// Samples per cell edge where the interval ends vary within a cell.
const SUBSAMPLES: usize = 4;

/// A cutter whose tip is not flat. The cutting solid is `K = {(r, s): h(r) <= s <= flute, r <= R}`
/// with `r` the distance from the axis and `s` the height above the tip.
#[derive(Clone, Copy, Debug)]
struct Shape {
    cutter: Cutter,
    r: f64,
    flute: f64,
}

impl Shape {
    fn new(c: &Cutter) -> Shape {
        Shape {
            cutter: *c,
            r: c.radius(),
            flute: c.flute,
        }
    }

    fn is_flat(&self) -> bool {
        self.cutter.tip == Tip::Flat
    }

    /// Radius that sets the grid: the nose of a thin tip counts, capped by a quarter of the diameter.
    fn grid_radius(&self) -> f64 {
        match self.cutter.tip {
            Tip::TaperedBall { tip_radius, .. } | Tip::Vee { tip_radius, .. } => {
                tip_radius.max(self.r * 0.25).min(self.r)
            }
            _ => self.r,
        }
    }

    fn h(&self, r: f64) -> f64 {
        self.cutter.height(r.min(self.r)).unwrap_or(f64::INFINITY)
    }

    /// Slope of the cutting surface `dh/dr` at radius `r`.
    fn dh(&self, r: f64) -> f64 {
        let sphere = |rad: f64, x: f64| {
            let d = (rad * rad - x * x).max(1e-24).sqrt();
            x / d
        };
        match self.cutter.tip {
            Tip::Flat => 0.0,
            Tip::Ball => sphere(self.r, r.min(self.r)),
            Tip::Bull(c) => {
                let f = self.r - c;
                if r <= f {
                    0.0
                } else {
                    sphere(c, (r - f).min(c))
                }
            }
            Tip::TaperedBall { tip_radius, angle } => {
                let (s, c) = angle.to_radians().sin_cos();
                if r <= tip_radius * c {
                    sphere(tip_radius, r)
                } else {
                    c / s
                }
            }
            Tip::Vee { tip_radius, angle } => {
                if r <= tip_radius {
                    0.0
                } else {
                    1.0 / angle.to_radians().tan()
                }
            }
            Tip::Profile(_) => 0.0, // refused by simulate_tools
        }
    }

    /// Largest radius of the cutter at height `s` above the tip (the inverse of `h`), and its slope.
    fn rstar(&self, s: f64) -> (f64, f64) {
        let big = self.r;
        let sphere = |rad: f64, s: f64| {
            let q = (2.0 * rad * s - s * s).max(0.0).sqrt();
            (q, (rad - s) / q.max(1e-12))
        };
        let (v, d) = match self.cutter.tip {
            Tip::Flat => (big, 0.0),
            Tip::Ball => {
                if s >= big {
                    (big, 0.0)
                } else {
                    sphere(big, s)
                }
            }
            Tip::Bull(c) => {
                if s >= c {
                    (big, 0.0)
                } else {
                    let (q, d) = sphere(c, s);
                    (big - c + q, d)
                }
            }
            Tip::TaperedBall { tip_radius, angle } => {
                let (sn, cs) = angle.to_radians().sin_cos();
                let sj = tip_radius * (1.0 - sn);
                if s <= sj {
                    sphere(tip_radius, s)
                } else {
                    (tip_radius * cs + (s - sj) * sn / cs, sn / cs)
                }
            }
            Tip::Vee { tip_radius, angle } => {
                let k = angle.to_radians().tan();
                (tip_radius + s * k, k)
            }
            Tip::Profile(_) => (big, 0.0),
        };
        if v >= big {
            (big, 0.0)
        } else {
            (v, d)
        }
    }
}

/// Root of a function that is `> 0` at `a` and `<= 0` at `b` (or the other way round).
fn bisect(mut a: f64, mut b: f64, f: impl Fn(f64) -> f64) -> f64 {
    let fa = f(a) > 0.0;
    for _ in 0..40 {
        let m = 0.5 * (a + b);
        if (f(m) > 0.0) == fa {
            a = m;
        } else {
            b = m;
        }
        if (b - a).abs() < 1e-12 {
            break;
        }
    }
    0.5 * (a + b)
}

/// Exact X interval of the swept piece of a shaped cutter on the line at `(y, z)`.
///
/// With `s(t)`, `m(t)` the axial and perpendicular offsets of the line from the pose at `t`, the
/// line meets the cutter in `Px(t) +- w(t)`, `w = sqrt(r*(s)^2 - m^2)`. The set `K` is convex, so
/// the union over `t` is connected, the valid `t` is an interval and `Px +- w` is concave/convex
/// in `t`: the extremes are found by bisection on the derivative.
fn shaped_interval(sub: &Sub, sh: &Shape, y: f64, z: f64) -> Option<(f64, f64)> {
    let r = sh.r;
    let (e, nn) = (sub.e, [-sub.e[1], sub.e[0]]);
    let (wy, wz) = (y - sub.p0[1], z - sub.p0[2]);
    let (s0, m0) = (wy * e[0] + wz * e[1], wy * nn[0] + wz * nn[1]);
    let (sv, mv) = (
        sub.dp[1] * e[0] + sub.dp[2] * e[1],
        sub.dp[1] * nn[0] + sub.dp[2] * nn[1],
    );
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (a, b, lo, hi) in [(s0, -sv, 0.0, sh.flute), (m0, -mv, -r, r)] {
        if b.abs() < 1e-14 {
            if a < lo || a > hi {
                return None;
            }
        } else {
            let (u, v) = ((lo - a) / b, (hi - a) / b);
            t0 = t0.max(u.min(v));
            t1 = t1.min(u.max(v));
        }
    }
    if t0 > t1 {
        return None;
    }
    let m_at = |t: f64| m0 - mv * t;
    let s_at = |t: f64| s0 - sv * t;
    // Contact needs `psi = h(|m|) - s <= 0`, convex in t.
    let psi = |t: f64| sh.h(m_at(t).abs()) - s_at(t);
    let dpsi = |t: f64| {
        let m = m_at(t);
        sh.dh(m.abs()) * m.signum() * (-mv) + sv
    };
    let (mut ta, mut tb) = (t0, t1);
    let (p0, p1) = (psi(t0), psi(t1));
    if p0 > 1e-12 || p1 > 1e-12 {
        let star = if dpsi(t0) >= 0.0 {
            t0
        } else if dpsi(t1) <= 0.0 {
            t1
        } else {
            bisect(t0, t1, |t| -dpsi(t))
        };
        if psi(star) > 1e-12 {
            return None;
        }
        if p0 > 1e-12 {
            ta = bisect(t0, star, psi);
        }
        if p1 > 1e-12 {
            tb = bisect(star, t1, psi);
        }
        if ta > tb {
            return None;
        }
    }
    let dx = sub.dp[0];
    let px = |t: f64| sub.p0[0] + dx * t;
    let width = |t: f64| {
        let (rs, _) = sh.rstar(s_at(t).max(0.0));
        let m = m_at(t);
        (rs * rs - m * m).max(0.0).sqrt()
    };
    // d/dt of w; +-infinity where the width is zero.
    let dwidth = |t: f64| {
        let (rs, drs) = sh.rstar(s_at(t).max(0.0));
        let m = m_at(t);
        let num = -rs * drs * sv + m * mv;
        let w = (rs * rs - m * m).max(0.0).sqrt();
        if w < 1e-9 {
            if num >= 0.0 {
                f64::INFINITY
            } else {
                f64::NEG_INFINITY
            }
        } else {
            num / w
        }
    };
    // Maximise `sign * Px + w` (concave).
    let best = |sign: f64| -> f64 {
        let d = |t: f64| sign * dx + dwidth(t);
        let t = if d(ta) <= 0.0 {
            ta
        } else if d(tb) >= 0.0 {
            tb
        } else {
            bisect(ta, tb, |t| -d(t))
        };
        sign * px(t) + width(t)
    };
    let hi = best(1.0);
    let lo = -best(-1.0);
    (hi > lo).then_some((lo, hi))
}

/// Interval ends are rounded to 1e-6 mm so that the same physical end found by neighbouring lines
/// is the same number; the mesh joins faces by exact coordinates.
fn snap(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// Cut one cell of a shaped piece. The cell centre is `(y, z)`.
fn cell_shaped(
    g: &Grid,
    line: &mut Line,
    y: f64,
    z: f64,
    s: &Sub,
    sh: &Shape,
    scratch: &mut Vec<Piece>,
) {
    let h = g.h;
    let q = 0.288_675_134_594_812_9 * h;
    let mut coarse = [None; 5];
    let mut some = 0;
    for (c, (oy, oz)) in coarse
        .iter_mut()
        .zip([(0.0, 0.0), (-q, -q), (q, -q), (-q, q), (q, q)])
    {
        *c = shaped_interval(s, sh, y + oy, z + oz);
        some += usize::from(c.is_some());
    }
    if some == 0 {
        return;
    }
    let inside = if g.section.plain() {
        (y.abs() + h / 2.0).hypot(z.abs() + h / 2.0) <= g.r
    } else {
        g.weight(((y - g.lo) / h) as usize, ((z - g.lo) / h) as usize) >= 1.0
    };
    if some == 5 && inside {
        let (mut lmin, mut lmax, mut hmin, mut hmax) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        let (mut lsum, mut hsum) = (0.0, 0.0);
        for (lo, hi) in coarse[1..].iter().flatten() {
            lmin = lmin.min(*lo);
            lmax = lmax.max(*lo);
            hmin = hmin.min(*hi);
            hmax = hmax.max(*hi);
            lsum += lo;
            hsum += hi;
        }
        // The ends are smooth across the cell: the mean of the Gauss points is the cell mean.
        if lmax - lmin <= 0.15 * h && hmax - hmin <= 0.15 * h {
            line.cut(g.x0, g.x1, snap(lsum / 4.0), snap(hsum / 4.0), 1.0, scratch);
            return;
        }
    }
    // Fine samples across the cell.
    let n = SUBSAMPLES;
    let mut ivs = [(0.0f64, 0.0f64); SUBSAMPLES * SUBSAMPLES];
    let (mut count, mut solid) = (0usize, 0usize);
    for i in 0..n {
        for j in 0..n {
            let oy = ((i as f64 + 0.5) / n as f64 - 0.5) * h;
            let oz = ((j as f64 + 0.5) / n as f64 - 0.5) * h;
            if !g.has(y + oy, z + oz) {
                continue;
            }
            solid += 1;
            if let Some(iv) = shaped_interval(s, sh, y + oy, z + oz) {
                ivs[count] = iv;
                count += 1;
            }
        }
    }
    if count == 0 || solid == 0 {
        return;
    }
    let w = 1.0 / solid as f64;
    let mut xs = [0.0f64; 2 * SUBSAMPLES * SUBSAMPLES];
    for (k, iv) in ivs[..count].iter_mut().enumerate() {
        *iv = (snap(iv.0), snap(iv.1));
        xs[2 * k] = iv.0;
        xs[2 * k + 1] = iv.1;
    }
    let xs = &mut xs[..2 * count];
    xs.sort_by(f64::total_cmp);
    for k in 0..xs.len() - 1 {
        let (a, b) = (xs[k], xs[k + 1]);
        if b - a <= 1e-9 {
            continue;
        }
        let mid = 0.5 * (a + b);
        let cover: f64 = ivs[..count]
            .iter()
            .filter(|(lo, hi)| *lo <= mid && *hi >= mid)
            .count() as f64
            * w;
        if cover > 1e-6 {
            line.cut(g.x0, g.x1, a, b, cover.min(1.0), scratch);
        }
    }
}

/// Apply one piece of a shaped cutter to the rows `j0 .. j0 + lines.len() / n`.
fn apply_shaped(
    g: &Grid,
    lines: &mut [Line],
    j0: usize,
    s: &Sub,
    sh: &Shape,
    scratch: &mut Vec<Piece>,
) {
    let (xa, xb) = (
        s.p0[0].min(s.p0[0] + s.dp[0]) - s.r,
        s.p0[0].max(s.p0[0] + s.dp[0]) + s.r,
    );
    if xb <= g.x0 || xa >= g.x1 {
        return;
    }
    let (poly, len) = footprint(s, sh.flute);
    let poly = &poly[..len];
    let (mut ylo, mut yhi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in poly {
        ylo = ylo.min(p[0]);
        yhi = yhi.max(p[0]);
    }
    let mut planes = [[0.0; 3]; 16];
    let np = half_planes(poly, &mut planes);
    let planes = &planes[..np];
    let half = g.h / 2.0;
    let mut reach = [0.0f64; 16];
    for (r, p) in reach.iter_mut().zip(planes) {
        *r = (p[0].abs() + p[1].abs()) * half;
    }
    let rows = lines.len() / g.n;
    let cell_of = |v: f64| ((v - g.lo) / g.h).floor();
    let jlo = (cell_of(ylo) - 1.0).max(j0 as f64);
    let jhi = (cell_of(yhi) + 1.0).min((j0 + rows) as f64 - 1.0);
    if jlo > jhi || jlo.is_nan() || jhi.is_nan() {
        return;
    }
    for j in jlo as usize..=jhi as usize {
        let (kmin, kmax) = g.rows[j];
        if kmin >= kmax {
            continue;
        }
        let (ya, yb) = (g.lo + j as f64 * g.h, g.lo + (j + 1) as f64 * g.h);
        if yb < ylo || ya > yhi {
            continue;
        }
        let (sa, sb) = (row_span(poly, ya), row_span(poly, yb));
        let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
        for sp in [sa, sb].into_iter().flatten() {
            zmin = zmin.min(sp.0);
            zmax = zmax.max(sp.1);
        }
        for p in poly.iter().filter(|p| p[0] > ya && p[0] < yb) {
            zmin = zmin.min(p[1]);
            zmax = zmax.max(p[1]);
        }
        if zmin > zmax {
            continue;
        }
        let klo = cell_of(zmin).max(kmin as f64);
        let khi = cell_of(zmax).min(kmax as f64 - 1.0);
        if klo > khi || klo.is_nan() || khi.is_nan() {
            continue;
        }
        let row = &mut lines[(j - j0) * g.n..(j - j0 + 1) * g.n];
        let y = ya + half;
        for (k, line) in row
            .iter_mut()
            .enumerate()
            .take(khi as usize + 1)
            .skip(klo as usize)
        {
            let z = g.lo + (k as f64 + 0.5) * g.h;
            let out = planes
                .iter()
                .zip(reach.iter())
                .any(|(pl, r)| pl[0] * y + pl[1] * z + pl[2] <= -*r);
            if !out {
                cell_shaped(g, line, y, z, s, sh, scratch);
            }
        }
    }
}

/// Whether any of the 4 x 4 samples of the cell lies inside the stock circle: the cells the shaped
/// cut can touch. A boundary cell with no such sample is a sliver the cutters never remove, so
/// leaving it is not a strike.
fn cell_has_stock(g: &Grid, y: f64, z: f64) -> bool {
    let n = SUBSAMPLES;
    (0..n).any(|i| {
        (0..n).any(|j| {
            let oy = ((i as f64 + 0.5) / n as f64 - 0.5) * g.h;
            let oz = ((j as f64 + 0.5) / n as f64 - 0.5) * g.h;
            g.has(y + oy, z + oz)
        })
    })
}

/// Record the lines the shank (a cylinder above the flute) sweeps through while they still hold
/// material. The shank never cuts: the material stays and the strike is reported.
fn strike_shank(g: &Grid, lines: &mut [Line], j0: usize, s: &Sub, flute: f64, rs: f64) {
    let (e, nn) = (s.e, [-s.e[1], s.e[0]]);
    // Tips of the pose and the farthest stock point along the axis bound the shank length.
    let tip_s = |p: [f64; 3]| -(p[1] * e[0] + p[2] * e[1]);
    let top = tip_s(s.p0).max(tip_s([
        s.p0[0] + s.dp[0],
        s.p0[1] + s.dp[1],
        s.p0[2] + s.dp[2],
    ])) + g.r;
    if top <= flute {
        return;
    }
    // The shank as a flat piece that starts at the flute.
    let shifted = Sub {
        p0: [s.p0[0], s.p0[1] + flute * e[0], s.p0[2] + flute * e[1]],
        dp: s.dp,
        e,
        r: rs,
    };
    let long = top - flute;
    let (poly, len) = footprint(&shifted, long);
    let poly = &poly[..len];
    let (mut ylo, mut yhi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in poly {
        ylo = ylo.min(p[0]);
        yhi = yhi.max(p[0]);
    }
    let _ = nn;
    let rows = lines.len() / g.n;
    let to_idx = |v: f64| (v - g.lo) / g.h - 0.5;
    let jlo = (to_idx(ylo) - 1e-9).ceil().max(j0 as f64);
    let jhi = (to_idx(yhi) + 1e-9).floor().min((j0 + rows) as f64 - 1.0);
    if jlo > jhi || jlo.is_nan() || jhi.is_nan() {
        return;
    }
    for j in jlo as usize..=jhi as usize {
        let (kmin, kmax) = g.rows[j];
        if kmin >= kmax {
            continue;
        }
        let y = g.lo + (j as f64 + 0.5) * g.h;
        let Some((zlo, zhi)) = row_span(poly, y) else {
            continue;
        };
        let klo = (to_idx(zlo) - 1e-9).ceil().max(kmin as f64);
        let khi = (to_idx(zhi) + 1e-9).floor().min(kmax as f64 - 1.0);
        if klo > khi || klo.is_nan() || khi.is_nan() {
            continue;
        }
        let row = &mut lines[(j - j0) * g.n..(j - j0 + 1) * g.n];
        for (k, line) in row
            .iter_mut()
            .enumerate()
            .take(khi as usize + 1)
            .skip(klo as usize)
        {
            let z = g.lo + (k as f64 + 0.5) * g.h;
            if !cell_has_stock(g, y, z) {
                continue;
            }
            let Some((a, b, _)) = line_interval(&shifted, y, z, long, 0.0) else {
                continue;
            };

            let mut overlap = 0.0f64;
            if line.cut {
                for p in line.iv.iter().filter(|p| p.c < 0.5) {
                    overlap += (p.b.min(b) - p.a.max(a)).max(0.0);
                }
            } else {
                overlap = (b.min(g.x1) - a.max(g.x0)).max(0.0);
            }
            // A sliver shorter than a quarter cell is the difference between the cell-mean ends the
            // flute cut with and the exact ends of the shank at the cell centre, not stock the
            // flute left: below the resolution of the grid.
            if overlap > 0.25 * g.h && overlap as f32 > line.hit {
                line.hit = overlap as f32;
            }
        }
    }
}

struct Plan<'a> {
    cuts: Vec<&'a Segment>,
    skipped: usize,
    /// Per-cut cutters. None: every cut is a flat endmill of the move's radius and the plain flute.
    kit: Option<Kit>,
}

/// Cutter data for tool mode, parallel to `Plan::cuts`.
struct Kit {
    shapes: Vec<Shape>,
    /// Index into `shapes` for every cut.
    tool: Vec<u16>,
    /// Shank radius per shape.
    shank: Vec<f64>,
}

impl Plan<'_> {
    fn flute_at(&self, i: usize, flute: f64) -> f64 {
        self.kit
            .as_ref()
            .map_or(flute, |k| k.shapes[k.tool[i] as usize].flute)
    }
    fn shape_at(&self, i: usize) -> Option<&Shape> {
        let k = self.kit.as_ref()?;
        let sh = &k.shapes[k.tool[i] as usize];
        (!sh.is_flat()).then_some(sh)
    }
}

fn plan<'a>(stock: &RoundStock, moves: &'a [Segment], flute: f64) -> Result<Plan<'a>, String> {
    let ok = |v: &[f64]| v.iter().all(|x| x.is_finite());
    if !ok(&[stock.x0, stock.x1, stock.radius]) || stock.radius <= 0.0 || stock.x1 <= stock.x0 {
        return Err("stock must be a finite cylinder with positive radius and length".into());
    }
    if !flute.is_finite() || flute <= 0.0 {
        return Err("flute length must be finite and positive".into());
    }
    let mut cuts = Vec::new();
    let mut skipped = 0;
    for s in moves.iter().filter(|s| !s.rapid) {
        let all = [
            s.from[0], s.from[1], s.from[2], s.to[0], s.to[1], s.to[2], s.a0, s.a1, s.radius,
        ];
        if !ok(&all) {
            return Err(format!("line {}: move has a non-finite coordinate", s.line));
        }
        if s.radius <= 0.0 {
            skipped += 1;
        } else {
            cuts.push(s);
        }
    }
    Ok(Plan {
        cuts,
        skipped,
        kit: None,
    })
}

/// Estimated number of (piece, line) evaluations at grid `h`.
fn estimate_pairs(stock: &RoundStock, plan: &Plan, flute: f64, h: f64) -> f64 {
    let r = stock.radius;
    let mut pairs = 0.0;
    for (i, seg) in plan.cuts.iter().enumerate() {
        let flute = plan.flute_at(i, flute);
        let n = subdivisions(seg, flute, eps_for(seg, h));
        let p0 = material(seg.from, seg.a0);
        let axis = material([0.0, 0.0, 1.0], seg.a0);
        let (e, rad) = ([axis[1], axis[2]], seg.radius);
        let q = material(seg.to, seg.a1);
        // One piece of a split move covers about the start footprint.
        let dp = if n == 1 {
            [q[0] - p0[0], q[1] - p0[1], q[2] - p0[2]]
        } else {
            [0.0; 3]
        };
        let sub = Sub { p0, dp, e, r: rad };
        let (poly, len) = footprint(&sub, flute);
        let poly = &poly[..len];
        let area = hull_area(poly);
        let (mut ylo, mut yhi, mut zlo, mut zhi) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for p in poly {
            ylo = ylo.min(p[0]);
            yhi = yhi.max(p[0]);
            zlo = zlo.min(p[1]);
            zhi = zhi.max(p[1]);
        }
        let bbox = ((yhi - ylo) * (zhi - zlo)).max(1e-12);
        let clip = ((yhi.min(r) - ylo.max(-r)).max(0.0)) * ((zhi.min(r) - zlo.max(-r)).max(0.0));
        // A shaped cutter evaluates several samples per cell.
        let cost = if plan.shape_at(i).is_some() {
            SHAPED_COST
        } else {
            1.0
        };
        pairs += cost * n as f64 * area * (clip / bbox) / (h * h);
    }
    pairs
}

/// Grid for the accuracy target. Cut faces are clipped to the cell, so the
/// error of a flat face does not grow with the cell; what remains comes from
/// the curved parts of the cutter (its side wall, `h / r` relative) and from the
/// stock circle (`h / R`). `h = min(r / 35, R / 120)` keeps both near 0.02 %
/// (checked on the three rotary reference cases and random offsets). The work
/// and line budgets can only make it coarser.
fn choose_grid(stock: &RoundStock, plan: &Plan, flute: f64) -> (f64, Option<String>) {
    let r = stock.radius;
    let rmin = plan
        .cuts
        .iter()
        .enumerate()
        .map(|(i, s)| plan.shape_at(i).map_or(s.radius, Shape::grid_radius))
        .fold(f64::INFINITY, f64::min);
    let accuracy = (r / 120.0).min(rmin / 35.0);
    let mut h = accuracy.max(r * (std::f64::consts::PI / LINE_TARGET).sqrt());
    let hmax = r / 8.0;
    while h < hmax && estimate_pairs(stock, plan, flute, h) > PAIR_BUDGET {
        h *= 1.25;
    }
    if h >= hmax {
        (
            hmax,
            Some(format!(
                "the work budget needed a grid coarser than R/8; clamped to {hmax:.4} mm and the run may be slow"
            )),
        )
    } else {
        (h, None)
    }
}

fn run(
    g: &Grid,
    lines: &mut [Line],
    plan: &Plan,
    flute: f64,
    threads: usize,
) -> Result<(), String> {
    let n = g.n;
    let per = n.div_ceil(threads * 3).max(1);
    let mut counts = Vec::with_capacity(plan.cuts.len());
    for (i, s) in plan.cuts.iter().enumerate() {
        let c = subdivisions(s, plan.flute_at(i, flute), eps_for(s, g.h));
        if c > MAX_SUBS {
            return Err(format!(
                "line {}: the rotation needs {c} pieces; too fine for this grid",
                s.line
            ));
        }
        counts.push(c);
    }
    let chunks: Vec<(usize, &mut [Line])> = lines
        .chunks_mut(per * n)
        .enumerate()
        .map(|(i, c)| (i * per, c))
        .collect();
    let queue = Mutex::new(chunks);
    let work = || {
        let mut scratch = Vec::new();
        loop {
            let item = match queue.lock() {
                Ok(mut q) => q.pop(),
                Err(_) => None,
            };
            let Some((j0, chunk)) = item else { break };
            let rows = chunk.len() / n;
            let (ya, yb) = (g.lo + j0 as f64 * g.h, g.lo + (j0 + rows) as f64 * g.h);
            for (i, (seg, &count)) in plan.cuts.iter().zip(&counts).enumerate() {
                let flute = plan.flute_at(i, flute);
                let ext = flute + seg.radius + g.h;
                let rho = seg.from[1]
                    .hypot(seg.from[2])
                    .max(seg.to[1].hypot(seg.to[2]));
                // The shank can only reach the stock when the farthest stock point is above the flute.
                let shank = plan
                    .kit
                    .as_ref()
                    .map(|k| k.shank[k.tool[i] as usize])
                    .filter(|r| *r > 0.0 && rho + g.r > flute);
                if shank.is_none() {
                    if seg.a0 == seg.a1 {
                        let (py0, py1) =
                            (material(seg.from, seg.a0)[1], material(seg.to, seg.a1)[1]);
                        if py0.max(py1) + ext < ya || py0.min(py1) - ext > yb {
                            continue;
                        }
                    } else if rho + ext < ya.abs().min(yb.abs()) && !(ya <= 0.0 && yb >= 0.0) {
                        continue;
                    }
                }
                let shape = plan.shape_at(i);
                for_each_sub(seg, count, |s| {
                    // Within one piece the flute meets the stock first when the tip travels away
                    // from the shank (a plunge sweeps the column above it before the shank
                    // arrives); the shank leads when the tip travels toward it. Lateral pieces
                    // leave both orders the same material, so check the shank first.
                    let shank_first = s.dp[1] * s.e[0] + s.dp[2] * s.e[1] >= 0.0;
                    if let (Some(rs), true) = (shank, shank_first) {
                        strike_shank(g, chunk, j0, s, flute, rs);
                    }
                    match shape {
                        None => apply(g, chunk, j0, s, flute, &mut scratch),
                        Some(sh) => apply_shaped(g, chunk, j0, s, sh, &mut scratch),
                    }
                    if let (Some(rs), false) = (shank, shank_first) {
                        strike_shank(g, chunk, j0, s, flute, rs);
                    }
                });
            }
        }
    };
    if threads <= 1 {
        work();
    } else {
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(work);
            }
        });
    }
    Ok(())
}

// ---------------------------------------------------------------- mesh

struct Mesher<'a> {
    g: &'a Grid,
    verts: HashMap<(u32, u64), u32>,
    pos: Vec<f64>,
    nom: Vec<[f64; 3]>,
    idx: Vec<u32>,
}

impl Mesher<'_> {
    fn vid(&mut self, cj: usize, ck: usize, x: f64) -> u32 {
        let key = ((cj * (self.g.n + 1) + ck) as u32, x.to_bits());
        if let Some(&v) = self.verts.get(&key) {
            return v;
        }
        let (y, z) = (
            self.g.lo + cj as f64 * self.g.h,
            self.g.lo + ck as f64 * self.g.h,
        );
        let rr = y.hypot(z);
        let (cy, cz) = if let Some(f) = self.g.section.flat {
            (y.clamp(-f[0], f[0]), z.clamp(-f[1], f[1]))
        } else if rr > self.g.r {
            (y * self.g.r / rr, z * self.g.r / rr)
        } else {
            (y, z)
        };
        let id = self.nom.len() as u32;
        self.nom.push([x, y, z]);
        self.pos.extend_from_slice(&[x, cy, cz]);
        self.verts.insert(key, id);
        id
    }

    /// Triangle wound so its (unclamped) normal agrees with `want`.
    fn tri(&mut self, a: u32, b: u32, c: u32, want: [f64; 3]) {
        let (pa, pb, pc) = (
            self.nom[a as usize],
            self.nom[b as usize],
            self.nom[c as usize],
        );
        let u = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
        let v = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        if n[0] * want[0] + n[1] * want[1] + n[2] * want[2] >= 0.0 {
            self.idx.extend_from_slice(&[a, b, c]);
        } else {
            self.idx.extend_from_slice(&[a, c, b]);
        }
    }

    fn strip(&mut self, a: &[(u32, f64)], b: &[(u32, f64)], want: [f64; 3]) {
        let (mut i, mut j) = (0, 0);
        while i + 1 < a.len() || j + 1 < b.len() {
            let adv_a = if i + 1 >= a.len() {
                false
            } else if j + 1 >= b.len() {
                true
            } else {
                a[i + 1].1 <= b[j + 1].1
            };
            if adv_a {
                self.tri(a[i].0, a[i + 1].0, b[j].0, want);
                i += 1;
            } else {
                self.tri(a[i].0, b[j + 1].0, b[j].0, want);
                j += 1;
            }
        }
    }
}

fn cell_ivs<'a>(
    g: &Grid,
    lines: &'a [MLine],
    j: i64,
    k: i64,
    full: &'a [[f64; 2]; 1],
) -> &'a [[f64; 2]] {
    if j < 0 || k < 0 || !g.active(j as usize, k as usize) {
        return &[];
    }
    lines[j as usize * g.n + k as usize].ivs(full)
}

fn diff(p: &[[f64; 2]], q: &[[f64; 2]], out: &mut Vec<[f64; 2]>) {
    out.clear();
    for iv in p {
        let mut cur = iv[0];
        for qq in q {
            if qq[1] <= cur {
                continue;
            }
            if qq[0] >= iv[1] {
                break;
            }
            if qq[0] > cur {
                out.push([cur, qq[0]]);
            }
            cur = cur.max(qq[1]);
            if cur >= iv[1] {
                break;
            }
        }
        if cur < iv[1] {
            out.push([cur, iv[1]]);
        }
    }
}

fn build_mesh(g: &Grid, lines: &[MLine]) -> Mesh {
    let full = [[g.x0, g.x1]];
    let mut m = Mesher {
        g,
        verts: HashMap::new(),
        pos: Vec::new(),
        nom: Vec::new(),
        idx: Vec::new(),
    };

    // X-facing caps, grouped by (side, x) and merged into row runs.
    let mut caps: Vec<(u8, u64, u32, u32)> = Vec::new();
    for j in 0..g.n {
        for k in g.rows[j].0..g.rows[j].1 {
            for iv in lines[j * g.n + k].ivs(&full) {
                caps.push((0, iv[0].to_bits(), j as u32, k as u32));
                caps.push((1, iv[1].to_bits(), j as u32, k as u32));
            }
        }
    }
    caps.sort_unstable();
    let key = |j: i64, k: i64| ((j as u64) << 32) | k as u64;
    let mut gi = 0;
    while gi < caps.len() {
        let mut ge = gi;
        while ge < caps.len() && caps[ge].0 == caps[gi].0 && caps[ge].1 == caps[gi].1 {
            ge += 1;
        }
        let (side, x) = (caps[gi].0, f64::from_bits(caps[gi].1));
        let want = [if side == 0 { -1.0 } else { 1.0 }, 0.0, 0.0];
        let set: Vec<u64> = caps[gi..ge]
            .iter()
            .map(|c| key(c.2 as i64, c.3 as i64))
            .collect();
        let has = |j: i64, k: i64| j >= 0 && k >= 0 && set.binary_search(&key(j, k)).is_ok();
        let mut i = 0;
        while i < set.len() {
            let (j, k0) = ((set[i] >> 32) as i64, (set[i] & 0xffff_ffff) as i64);
            let mut k1 = k0;
            while i + 1 < set.len() && set[i + 1] == key(j, k1 + 1) {
                k1 += 1;
                i += 1;
            }
            i += 1;
            // Chains on the bottom (row j) and top (row j + 1) edges.
            let mut chains: [Vec<(u32, f64)>; 2] = [Vec::new(), Vec::new()];
            for (side_row, chain) in chains.iter_mut().enumerate() {
                let nb = if side_row == 0 { j - 1 } else { j + 1 };
                for c in k0..=k1 + 1 {
                    let before = c > k0 && !has(nb, c - 1);
                    let after = c <= k1 && !has(nb, c);
                    if c == k0 || c == k1 + 1 || before || after {
                        let cj = (j + side_row as i64) as usize;
                        chain.push((m.vid(cj, c as usize, x), c as f64));
                    }
                }
            }
            let [bottom, top] = chains;
            m.strip(&bottom, &top, want);
        }
        gi = ge;
    }

    // Side walls between a line and its neighbour.
    let mut pieces = Vec::new();
    let mut br = Vec::new();
    let mut chain_a = Vec::new();
    let mut chain_b = Vec::new();
    for j in 0..g.n {
        for k in g.rows[j].0..g.rows[j].1 {
            let p = lines[j * g.n + k].ivs(&full);
            if p.is_empty() {
                continue;
            }
            let (ji, ki) = (j as i64, k as i64);
            // (neighbour, corner a, corner b, outward normal)
            let sides = [
                ((ji + 1, ki), (j + 1, k), (j + 1, k + 1), [0.0, 1.0, 0.0]),
                ((ji - 1, ki), (j, k), (j, k + 1), [0.0, -1.0, 0.0]),
                ((ji, ki + 1), (j, k + 1), (j + 1, k + 1), [0.0, 0.0, 1.0]),
                ((ji, ki - 1), (j, k), (j + 1, k), [0.0, 0.0, -1.0]),
            ];
            for (nb, ca, cb, want) in sides {
                diff(p, cell_ivs(g, lines, nb.0, nb.1, &full), &mut pieces);
                for pc in &pieces {
                    for (corner, chain) in [(ca, &mut chain_a), (cb, &mut chain_b)] {
                        br.clear();
                        for dj in 0..2usize {
                            for dk in 0..2usize {
                                if corner.0 >= dj && corner.1 >= dk {
                                    let (cj, ck) = ((corner.0 - dj) as i64, (corner.1 - dk) as i64);
                                    for iv in cell_ivs(g, lines, cj, ck, &full) {
                                        br.extend_from_slice(&[iv[0], iv[1]]);
                                    }
                                }
                            }
                        }
                        let mut xs: Vec<f64> = br.clone();
                        xs.sort_by(f64::total_cmp);
                        xs.dedup();
                        chain.clear();
                        chain.push((m.vid(corner.0, corner.1, pc[0]), pc[0]));
                        for &x in &xs {
                            if x > pc[0] && x < pc[1] {
                                chain.push((m.vid(corner.0, corner.1, x), x));
                            }
                        }
                        chain.push((m.vid(corner.0, corner.1, pc[1]), pc[1]));
                    }
                    m.strip(&chain_a, &chain_b, want);
                }
            }
        }
    }
    pinch::make_manifold(&mut m.pos, &mut m.nom, &mut m.idx);
    Mesh {
        positions: m.pos,
        indices: m.idx,
    }
}

// ------------------------------------------------------------ simulate

/// Remaining stock after the cutting moves, as a closed mesh and a volume.
///
/// `flute` is the cutter length from the tip along its axis.
pub fn simulate(
    stock: &RoundStock,
    moves: &[Segment],
    flute: f64,
    options: &Options,
) -> Result<Solid, String> {
    let plan = plan(stock, moves, flute)?;
    finish(stock, plan, flute, options)
}

/// Remaining stock with a cutter per move: `ids[i]` indexes `cutters` for `moves[i]` and
/// `shank_radius[c]` is the radius of the cylinder above the flute of cutter `c`.
/// The cutter replaces the move's flat radius. Material above the flute that the shank
/// would hit is never cut; it is reported in the limitations.
pub fn simulate_tools(
    stock: &RoundStock,
    moves: &[Segment],
    cutters: &[Cutter],
    shank_radius: &[f64],
    ids: &[u16],
    options: &Options,
) -> Result<Solid, String> {
    if ids.len() != moves.len() {
        return Err("tool ids must be given for every move".into());
    }
    if shank_radius.len() != cutters.len() || cutters.is_empty() {
        return Err("a shank radius is needed for every cutter".into());
    }
    for c in cutters {
        let ok = !matches!(c.tip, Tip::Profile(_)) && c.diameter.is_finite() && c.diameter > 0.0 && c.flute.is_finite() && c.flute > 0.0;
        if !ok {
            return Err("cutter diameter and flute must be finite and positive".into());
        }
    }
    if shank_radius.iter().any(|r| !r.is_finite() || *r < 0.0) {
        return Err("shank radius must be finite and not negative".into());
    }
    if ids.iter().any(|i| *i as usize >= cutters.len()) {
        return Err("a move names a cutter that is not in the list".into());
    }
    let adj: Vec<Segment> = moves
        .iter()
        .zip(ids)
        .map(|(m, i)| Segment {
            radius: cutters[*i as usize].radius(),
            ..*m
        })
        .collect();
    let longest = cutters.iter().map(|c| c.flute).fold(0.0, f64::max);
    let mut plan = plan(stock, &adj, longest)?;
    let tool = adj
        .iter()
        .zip(ids)
        .filter(|(m, _)| !m.rapid && m.radius > 0.0)
        .map(|(_, i)| *i)
        .collect();
    plan.kit = Some(Kit {
        shapes: cutters.iter().map(Shape::new).collect(),
        tool,
        shank: shank_radius.to_vec(),
    });
    finish(stock, plan, longest, options)
}

fn finish(stock: &RoundStock, plan: Plan, flute: f64, options: &Options) -> Result<Solid, String> {
    let threads = options.threads.clamp(1, 64);
    let mut notes = Vec::new();
    let h = match options.grid_mm {
        Some(h) => {
            if !h.is_finite() || h <= 0.0 {
                return Err("grid_mm must be finite and positive".into());
            }
            let n = (2.0 * stock.radius / h).ceil();
            if n * n > MAX_CELLS as f64 {
                return Err(format!(
                    "grid_mm {h} would need {} cells; the limit is {MAX_CELLS}",
                    n * n
                ));
            }
            h
        }
        None => {
            let (h, note) = choose_grid(stock, &plan, flute);
            notes.extend(note);
            h
        }
    };
    let g = Grid::new(stock, h);
    let mut lines = vec![Line::default(); g.n * g.n];
    if !g.section.plain() {
        // beside a square bar, and in the hole of a pipe, there is nothing from the start
        let mut scratch = Vec::new();
        for j in 0..g.n {
            for k in g.rows[j].0..g.rows[j].1 {
                let middle = |i: usize| g.lo + (i as f64 + 0.5) * g.h;
                let from = g.section.from(middle(j), middle(k));
                if g.weight(j, k) < 0.5 {
                    lines[j * g.n + k].cut(g.x0, g.x1, g.x0 - 1.0, g.x1 + 1.0, 1.0, &mut scratch);
                } else if from > 0.0 {
                    lines[j * g.n + k].cut(g.x0, g.x1, g.x0 - 1.0, g.x0 + from, 1.0, &mut scratch);
                }
            }
        }
    }
    run(&g, &mut lines, &plan, flute, threads)?;

    let mut volume = 0.0;
    for j in 0..g.n {
        for k in g.rows[j].0..g.rows[j].1 {
            let len = lines[j * g.n + k].length(g.x0, g.x1);
            if len > 0.0 {
                volume += g.weight(j, k) * len;
            }
        }
    }
    volume *= h * h;
    let (mut struck, mut struck_volume) = (0usize, 0.0);
    for j in 0..g.n {
        for k in g.rows[j].0..g.rows[j].1 {
            let hit = lines[j * g.n + k].hit;
            if hit > 0.0 {
                struck += 1;
                struck_volume += g.weight(j, k) * hit as f64 * h * h;
            }
        }
    }
    let solid: Vec<MLine> = lines.iter().map(|l| l.solid().tidy(g.x0, g.x1)).collect();
    drop(lines);
    let mesh = build_mesh(&g, &solid);

    let narrow = plan
        .cuts
        .iter()
        .enumerate()
        .map(|(i, s)| plan.shape_at(i).map_or(s.radius, Shape::grid_radius))
        .fold(f64::INFINITY, f64::min);
    let first = match &plan.kit {
        None => "Flat endmill only: a cylinder of the move's radius from the tip to the flute length along the axis; no ball, tapered or holder collision.".to_string(),
        Some(k) => format!(
            "Cutters are solids of revolution: {} up to the flute length along the axis. The shank is a cylinder above the flute; it never cuts and there is no holder collision. A cut that needs the shank to enter material is not made.",
            tips(k, &plan)
        ),
    };
    let mut limitations = vec![
        first,
        "A is the rotation about X in geom::material (A = 0 puts the tool axis along +Z with the tip at the machine Z); the real zero and direction of the machine A axis are assumed, not verified.".to_string(),
        format!(
            "Grid {h:.4} mm, {} lines. Cutters at least {RESOLVED} cells in radius ({:.3} mm) lose the exact clipped area fraction of boundary cells, so flat and slanted faces are not biased by the grid (about 0.01 to 0.02 % on the analytic cases); thinner cutters are sampled at line centres, with an error of up to half a cell times the face area. The circular boundary is area-weighted.",
            g.rows.iter().map(|r| r.1 - r.0).sum::<usize>(),
            RESOLVED * h
        ),
        format!(
            "The mesh is the stair-step boundary of the cell columns with outer corners on the circle, a face at an angle deviates up to {:.3} mm (0.71 cell) from the true surface; mesh volume differs from remaining_volume by the same half-cell effect.",
            0.71 * h
        ),
        format!(
            "Moves that change A are split so no cutter point moves more than {:.4} to {:.4} mm (0.15 or 0.25 cell) from the true pose.",
            0.15 * h,
            0.25 * h
        ),
    ];
    if narrow.is_finite() && narrow < 1.5 * h {
        limitations.push(format!("The narrowest tool radius {narrow:.3} mm is under 1.5 cells, so cuts may be missed or exaggerated."));
    }
    if plan.skipped > 0 {
        limitations.push(format!(
            "{} cutting moves had no tool radius and were ignored.",
            plan.skipped
        ));
    }
    if plan
        .kit
        .as_ref()
        .is_some_and(|k| k.shapes.iter().any(|s| !s.is_flat()))
    {
        limitations.push(format!(
            "Shaped tips: each cell is sampled 2 x 2 and, where the ends of the cut interval vary by more than 0.15 cell or the cell meets the stock circle or the cutter outline, {SUBSAMPLES} x {SUBSAMPLES}; the cell then keeps the fraction of its samples that the cutter covers (a fraction is only raised by later cuts, never summed, so adjacent passes through one cell are underestimated by up to the cell size). The interval ends are exact for each sample."
        ));
    }
    if struck > 0 {
        limitations.push(format!(
            "SHANK STRIKE: the shank would sweep through material above the flute on {struck} lines, about {struck_volume:.2} mm3 (first strike per line). That material was kept, so the remaining stock is an upper bound there and the program collides on a real machine."
        ));
    }
    limitations.extend(notes);
    Ok(Solid {
        mesh,
        remaining_volume: volume,
        resolution: Some(h),
        cuts: plan.cuts.len(),
        limitations,
    })
}

/// Names of the tips used, for the limitations.
fn tips(k: &Kit, plan: &Plan) -> String {
    let mut used = vec![false; k.shapes.len()];
    for t in &k.tool {
        used[*t as usize] = true;
    }
    let _ = plan;
    let mut names: Vec<&str> = k
        .shapes
        .iter()
        .zip(&used)
        .filter(|(_, u)| **u)
        .map(|(s, _)| match s.cutter.tip {
            Tip::Flat => "flat",
            Tip::Ball => "ball",
            Tip::Bull(_) => "bull nose",
            Tip::TaperedBall { .. } => "tapered ball",
            Tip::Vee { .. } => "vee",
            Tip::Profile(_) => "profile",
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        "no cutting move".to_string()
    } else {
        names.join(", ")
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tools_tests;
