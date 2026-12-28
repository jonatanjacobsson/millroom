//! Rotary walk (A axis along X). The stock is a radial map R(x, theta) in the material frame; the tool is
//! tested in the machine frame, where the stock turns with A: a map cell at angle theta sits at the machine
//! angle phi = theta + A. Rotating unit bodies (chuck, jaws, pulley, live center cone) turn with A; fixed
//! ones (headstock, tailstock, quill) do not. Same culling rule as the planar walk: a coarse test per piece
//! first, exact tests per pose second, and every cut applied in order.
use crate::dexel::{Bound, Lines};
use crate::field::Field;
use crate::groups::{Groups, Hit, Sev, Spec};
use crate::model::{Body, Job, Shape as TShape, Tool};
use crate::trace::{Seg, P};
use crate::unit::{Shape as UShape, Unit, UnitBody};
use crate::walk::{combine, rect_gap, rect_sd, Opts, Stats, EPS};
use millroom_geom::{Cutter, Tip};
use std::f64::consts::{PI, TAU};

const PIECE_MM: f64 = 16.0;

pub struct RWalker<'a> {
    pub job: &'a Job,
    pub unit: Unit,
    pub field: Field,
    pub groups: Groups,
    pub opts: Opts,
    pub stats: Stats,
    pub radius: f64,
    ny: usize,
    cy: f64,
    cos_t: std::sync::Arc<[f64]>,
    sin_t: std::sync::Arc<[f64]>,
    /// X of the sides of the columns.
    edges: std::sync::Arc<[f64]>,
    /// (cos, sin) of the middle of every row.
    mid: std::sync::Arc<[(f64, f64)]>,
    env: Vec<[f64; 6]>,
    /// Directions of the machine axes.
    square: Turn,
    /// Per body its place at angle `placed_at`, when asked for.
    placed: Vec<Option<([f64; 2], Turn)>>,
    placed_at: f64,
    /// Names of findings: part, what it meets, code.
    codes: Vec<(&'static str, &'static str, std::sync::Arc<str>)>,
    pub floor: f64,
    /// The top of the table, from which the plate is measured: the floor, or higher when the unit is sunk into it.
    pub table: f64,
    pub undefined: std::collections::BTreeSet<u32>,
    /// Exact remaining stock (X lines): confirms what the radial map reports.
    pub dex: crate::dexel::Dexel,
    /// Findings of the radial map that the exact stock did not confirm (the map is a superset).
    pub dropped: u64,
    /// Only take the cuts, check nothing.
    only_cut: bool,
    /// Cuts of the radial map not taken yet, while nothing is checked.
    later: Vec<Radial>,
    lists: Lists,
    bored: std::collections::HashMap<(i64, i64, i64), f64>,
}

/// Part of the tool assembly at a pose: a vertical cylinder (radius) or a rectangle, between two heights.
#[derive(Clone, Copy)]
struct Part {
    name: &'static str,
    est: bool,
    shape: TShape,
    zl: f64,
    zh: f64,
}

/// One or two windows of cells around the axis. In place: every position asks for some, on every thread, and
/// the allocator of the static build makes threads wait for each other.
struct Windows {
    list: [(usize, usize); 2],
    n: usize,
}

impl std::ops::Deref for Windows {
    type Target = [(usize, usize)];
    fn deref(&self) -> &Self::Target {
        &self.list[..self.n]
    }
}

fn wrap(a: f64) -> f64 {
    a.rem_euclid(TAU)
}

/// Angular extent (phi_min, phi_max) of a rectangle in the (y, z) plane seen from the origin; None when
/// the rectangle contains the origin (every angle).
fn extent(y0: f64, y1: f64, z0: f64, z1: f64) -> Option<(f64, f64)> {
    if y0 <= 0.0 && y1 >= 0.0 && z0 <= 0.0 && z1 >= 0.0 {
        return None;
    }
    let cx = (y0 + y1) / 2.0;
    let cz = (z0 + z1) / 2.0;
    let mid = cz.atan2(cx);
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    for (y, z) in [(y0, z0), (y0, z1), (y1, z0), (y1, z1)] {
        let mut d = z.atan2(y) - mid;
        while d > PI {
            d -= TAU;
        }
        while d < -PI {
            d += TAU;
        }
        lo = lo.min(d);
        hi = hi.max(d);
    }
    Some((mid + lo, mid + hi))
}

/// Flute coverage of the radial line (x, phi) as an interval of radius, or None. Flat is analytic, the
/// other tips refine by bisection (the cutter is convex).
fn covered(c: &Cutter, tip: [f64; 3], x: f64, cphi: f64, sphi: f64, rmax: f64) -> Option<(f64, f64)> {
    let rc = c.radius();
    let dx = x - tip[0];
    let w2 = rc * rc - dx * dx;
    if w2 < 0.0 {
        return None;
    }
    let w = w2.sqrt();
    let (mut lo, mut hi) = (0.0f64, rmax);
    let mut cut = |a: f64, b: f64, k: f64| -> bool {
        // a <= rho * k <= b
        if k.abs() < 1e-12 {
            return a <= 0.0 && 0.0 <= b;
        }
        let (p, q) = (a / k, b / k);
        let (p, q) = if p <= q { (p, q) } else { (q, p) };
        lo = lo.max(p);
        hi = hi.min(q);
        true
    };
    if !cut(tip[1] - w, tip[1] + w, cphi) || !cut(tip[2], tip[2] + c.flute, sphi) || lo > hi {
        return None;
    }
    if matches!(c.tip, millroom_geom::Tip::Flat) {
        return Some((lo, hi));
    }
    if matches!(c.tip, millroom_geom::Tip::Ball) {
        // sphere of radius rc about (tip + rc up) united with the cylinder above its equator: one interval
        let cz = tip[2] + rc;
        let (b, k) = (cphi * tip[1] + sphi * cz, dx * dx + tip[1] * tip[1] + cz * cz - rc * rc);
        let disc = b * b - k;
        let sph = if disc >= 0.0 { Some((b - disc.sqrt(), b + disc.sqrt())) } else { None };
        // the cylinder part above the equator: recompute with its own z range
        let (mut l2, mut h2) = (0.0f64, rmax);
        let mut ok = true;
        for (a, bb, kk) in [(tip[1] - w, tip[1] + w, cphi), (cz, tip[2] + c.flute, sphi)] {
            if kk.abs() < 1e-12 {
                ok &= a <= 0.0 && 0.0 <= bb;
            } else {
                let (p, q) = (a / kk, bb / kk);
                let (p, q) = if p <= q { (p, q) } else { (q, p) };
                l2 = l2.max(p);
                h2 = h2.min(q);
            }
        }
        let cyl = if ok && l2 <= h2 { Some((l2, h2)) } else { None };
        return match (sph, cyl) {
            (Some((a, b)), Some((l, h))) => Some((a.max(0.0).min(l), b.min(rmax).max(h))),
            (Some((a, b)), None) => Some((a.max(0.0), b.min(rmax))).filter(|(a, b)| a <= b),
            (None, Some(v)) => Some(v),
            (None, None) => None,
        };
    }
    let inside = |rho: f64| {
        let (dy, dz) = (rho * cphi - tip[1], rho * sphi - tip[2]);
        let r = (dx * dx + dy * dy).sqrt();
        c.height(r).is_some_and(|g| dz >= g - 1e-12)
    };
    // find an inside point of [lo, hi]
    let mut seed = None;
    for k in 0..=16 {
        let t = lo + (hi - lo) * k as f64 / 16.0;
        if inside(t) {
            seed = Some(t);
            break;
        }
    }
    let seed = seed?;
    let bis = |mut a: f64, mut b: f64| {
        // a inside, b outside
        for _ in 0..24 {
            let m = (a + b) / 2.0;
            if inside(m) {
                a = m;
            } else {
                b = m;
            }
        }
        a
    };
    let l = if inside(lo) { lo } else { bis(seed, lo) };
    let h = if inside(hi) { hi } else { bis(seed, hi) };
    Some((l, h))
}

fn rot(v: [f64; 2], a: f64) -> [f64; 2] {
    let (s, c) = a.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// mm. Above every rounding error, so that a cell just cut to the cutter is not tried again.
const FINE: f64 = 1e-9;

/// Cosine and sine of an angle and of the angle a quarter turn on.
type Turn = [[f64; 2]; 2];

fn turn(a: f64) -> Turn {
    let b = a + PI / 2.0;
    [[a.cos(), a.sin()], [b.cos(), b.sin()]]
}

/// Gap between two oriented rectangles (centre, half sizes, angle): negative when they overlap
/// (penetration along the best separating axis), the largest separation otherwise (a lower bound of the
/// distance). From `enough` on the first separation found will do.
fn sat_gap(ca: [f64; 2], ha: [f64; 2], ta: &Turn, cb: [f64; 2], hb: [f64; 2], tb: &Turn, enough: f64) -> f64 {
    let mut best = f64::NEG_INFINITY;
    for ax in [ta[0], ta[1], tb[0], tb[1]] {
        let proj = |c: [f64; 2], h: [f64; 2], t: &Turn| {
            let (u, v) = (t[0], [-t[0][1], t[0][0]]);
            let r = h[0] * (u[0] * ax[0] + u[1] * ax[1]).abs() + h[1] * (v[0] * ax[0] + v[1] * ax[1]).abs();
            let m = c[0] * ax[0] + c[1] * ax[1];
            (m - r, m + r)
        };
        let (a0, a1) = proj(ca, ha, ta);
        let (b0, b1) = proj(cb, hb, tb);
        best = best.max((b0 - a1).max(a0 - b1));
        if best >= enough {
            break;
        }
    }
    best
}

/// Per cell of a row whether the cutter with this bound can lower it: not below 0 when the next lower value of its
/// height is inside at all four corners. The two sides of the row have these directions (cosine, sine).
fn reach_row(bound: &Bound, tip: [f64; 3], turn: [(f64, f64); 2], least: f32, edges: &[f64], row: &[f32], out: &mut [f64]) {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: the processor has AVX2.
        return unsafe { reach_avx2(bound, tip, turn, least, edges, row, out) };
    }
    reach(bound, tip, turn, least, edges, row, out);
}

/// `reach_row` for processors that take four numbers at a time. The numbers are the same.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn reach_avx2(bound: &Bound, tip: [f64; 3], turn: [(f64, f64); 2], least: f32, edges: &[f64], row: &[f32], out: &mut [f64]) {
    reach(bound, tip, turn, least, edges, row, out);
}

#[inline(always)]
fn reach(bound: &Bound, tip: [f64; 3], turn: [(f64, f64); 2], least: f32, edges: &[f64], row: &[f32], out: &mut [f64]) {
    match bound.tip() {
        Tip::Ball => reach_with(|h| bound.ball2(h), bound, tip, turn, least, edges, row, out),
        Tip::TaperedBall { tip_radius, .. } => reach_with(|h| bound.taper2(tip_radius, h), bound, tip, turn, least, edges, row, out),
        _ => reach_with(|_| bound.flat2(), bound, tip, turn, least, edges, row, out),
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn reach_with(wide2: impl Fn(f64) -> f64, bound: &Bound, tip: [f64; 3], turn: [(f64, f64); 2], least: f32, edges: &[f64], row: &[f32], out: &mut [f64]) {
    let n = row.len();
    let (left, right, out) = (&edges[..n], &edges[1..n + 1], &mut out[..n]);
    for k in 0..n {
        let lower = f32::from_bits(row[k].to_bits().wrapping_sub(1)) as f64;
        let (dl, dr) = (left[k] - tip[0], right[k] - tip[0]);
        let (dl2, dr2) = (dl * dl, dr * dr);
        let far2 = if dl2 > dr2 { dl2 } else { dr2 };
        let side = |t: (f64, f64)| {
            let (dy, h) = (lower * t.0 - tip[1], lower * t.1 - tip[2]);
            let room = wide2(h + bound.slack()) - dy * dy - far2;
            if h >= -bound.slack() && h <= bound.top() { room } else { -1.0 }
        };
        let (a, b) = (side(turn[0]), side(turn[1]));
        let room = if a < b { a } else { b };
        out[k] = if row[k] > least { room } else { -1.0 };
    }
}

/// The radial map without its heights.
struct Map {
    /// X of the sides of the columns.
    edges: std::sync::Arc<[f64]>,
    nx: usize,
    ny: usize,
    cos_t: std::sync::Arc<[f64]>,
    sin_t: std::sync::Arc<[f64]>,
}

/// A cutter at one position, for the radial map: columns and windows of rows it reaches.
struct Radial {
    cutter: Cutter,
    bound: Bound,
    p: P,
    /// Cosine and sine of the angle.
    turn: (f64, f64),
    x: (usize, usize),
    windows: Windows,
}

/// Lowest and highest height of the cutter over a node, None outside it.
type Node = Option<(f64, f64)>;

/// Lists that one cut after another works in, so that threads do not wait for the allocator.
#[derive(Default)]
struct Lists {
    rows: [Vec<Option<Node>>; 2],
    room: Vec<f64>,
}

impl Radial {
    /// Lower the cells of window `n` that `cells` holds, whole rows from row `from` on. True when any got lower.
    fn take(&self, map: &Map, n: usize, cells: &mut [f32], from: usize, lists: &mut Lists) -> bool {
        let Radial { cutter: c, bound, p, turn: (ca, sa), x: (ax, bx), .. } = self;
        let (ia, ib) = self.windows[n];
        let end = (ib + 1).min(from + cells.len() / map.nx);
        let start = ia.max(from);
        if start >= end {
            return false;
        }
        let tip = [p.x, p.y, p.z];
        // node lattice: columns ax..=bx+1, rows start..=end (wrapping). Two rows at a time, each node when it is needed.
        let nc = bx - ax + 2;
        let turned = |iy: usize| {
            let (ct, st) = (map.cos_t[iy % map.ny], map.sin_t[iy % map.ny]);
            (ct * ca - st * sa, st * ca + ct * sa)
        };
        let x_of = |k: usize| map.edges[ax + k];
        let Lists { rows, room } = lists;
        for row in rows.iter_mut() {
            row.clear();
            row.resize(nc, None);
        }
        room.clear();
        room.resize(nc, 0.0);
        let mut below = turned(start);
        let mut hit = false;
        for iy in start..end {
            let turn = [below, turned(iy + 1)];
            below = turn[1];
            // A cell only gets lower when the next lower value of its height is still inside the cutter, so above the
            // tip at both sides of the row.
            let least = least_height(p.z, [turn[0].1, turn[1].1]);
            if least < f32::INFINITY {
                let row = &mut cells[(iy - from) * map.nx..][*ax..=*bx];
                // A cell is lowered when the next lower value of its height lies inside the cutter at all four corners.
                reach_row(bound, [p.x, p.y, p.z], turn, least, &map.edges[*ax..=bx + 1], row, room);
                for k in 0..row.len() {
                    if room[k] < 0.0 {
                        continue;
                    }
                    let height = &mut row[k];
                    let rr = *height as f64;
                    let mut lo_max = 0.0f64;
                    let mut ok = true;
                    for (i, k) in [(0, k), (0, k + 1), (1, k), (1, k + 1)] {
                        let node: Node = *rows[i][k].get_or_insert_with(|| covered(c, tip, x_of(k), turn[i].0, turn[i].1, 1.0e9));
                        match node {
                            Some((lo, hi)) if hi >= rr - 1e-9 && lo <= rr => lo_max = lo_max.max(lo),
                            // Also when the cutter is inside the stock under material it does not reach: that is not
                            // removable from a radial map.
                            _ => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    let top = crate::field::up(lo_max);
                    if ok && top < *height {
                        *height = top;
                        hit = true;
                    }
                }
            }
            rows.swap(0, 1);
            rows[1].fill(None);
        }
        hit
    }
}

/// Height a cell of the radial map must exceed for the cutter to be inside it. The two sides of the cell point up by
/// these sines.
fn least_height(tip_z: f64, sines: [f64; 2]) -> f32 {
    let need = tip_z - FINE;
    let mut least = 0.0f32;
    for s in sines {
        if s > 0.0 {
            least = least.max(crate::field::up(need / s * (1.0 - 1e-12)));
        } else if need > 0.0 {
            least = f32::INFINITY;
        }
    }
    least
}

/// `x.hypot(y) <= r`, without the slow function where the squares tell.
fn within(x: f64, y: f64, r: f64) -> bool {
    let (d2, r2) = (x * x + y * y, r * r);
    if (d2 - r2).abs() > 1e-9 * r2 {
        d2 < r2
    } else {
        x.hypot(y) <= r
    }
}

/// Centre and direction of a body's cross section at angle `a`.
fn placed(b: &UnitBody, a: f64) -> ([f64; 2], Turn) {
    match &b.shape {
        UShape::XCyl { .. } => ([0.0; 2], [[0.0; 2]; 2]),
        UShape::Box { c, rot: r, .. } if b.rotating => (rot(*c, a), turn(r + a)),
        UShape::Box { c, rot, .. } => (*c, turn(*rot)),
    }
}

impl<'a> RWalker<'a> {
    pub fn new(job: &'a Job, unit: Unit, opts: Opts) -> RWalker<'a> {
        let s = job.stock;
        let radius = s[4];
        let ny = ((TAU * radius / opts.cell).ceil() as usize).max(8);
        let cy = TAU / ny as f64;
        let nx = (((s[3] - s[0]) / opts.cell).ceil() as usize).max(1);
        // the highest place in every cell; the angle goes from Y towards Z here
        let top = |i: usize| match job.section.flat {
            None => radius,
            Some(f) => {
                let (a, b) = (i as f64 * cy, (i + 1) as f64 * cy);
                let corner = f[1].atan2(f[0]);
                let round = [corner, PI - corner, PI + corner, TAU - corner].iter().any(|c| (a..=b).contains(c));
                let at = |t: f64| job.section.outside(PI / 2.0 - t, radius);
                if round { radius } else { at(a).max(at(b)) }
            }
        };
        let mut field = Field::with_cells(s[0], 0.0, opts.cell, cy, nx, ny, top);
        if let (Some(held), Some(t)) = (job.section.held(), job.section.tenon) {
            let within = ((t[2] / opts.cell).floor() as usize).min(nx); // the last cell keeps the height of the bar
            let corner = t[0].hypot(t[1]);
            for (i, row) in field.cells_mut().chunks_mut(nx).enumerate() {
                // the highest of the row: its sides, or a corner between them
                let at = |k: usize| held.outside(PI / 2.0 - (i as f64 + k as f64 / 8.0) * cy, corner);
                let high = ((0..=8).map(at).fold(0.0, f64::max) + t[0].max(t[1]) * cy / 8.0).min(corner);
                row[..within].iter_mut().for_each(|h| *h = h.min(crate::field::up(high)));
            }
            if within > 0 {
                field.refresh_cells(0, within - 1, 0, ny - 1);
            }
        }
        let cos_t = (0..ny).map(|i| (i as f64 * cy).cos()).collect();
        let sin_t = (0..ny).map(|i| (i as f64 * cy).sin()).collect();
        let mut env = vec![];
        for b in &unit.bodies {
            env.push(match &b.shape {
                UShape::XCyl { x0, x1, r } => [*x0, -r, -r, *x1, *r, *r],
                UShape::Box { x0, x1, c, s, .. } if b.rotating => {
                    let e = (c[0].hypot(c[1])) + s[0].hypot(s[1]) / 2.0;
                    [*x0, -e, -e, *x1, e, e]
                }
                UShape::Box { x0, x1, c, s, .. } => [*x0, c[0] - s[0] / 2.0, c[1] - s[1] / 2.0, *x1, c[0] + s[0] / 2.0, c[1] + s[1] / 2.0],
            });
        }
        let floor = -unit.center_height;
        let table = unit.table.unwrap_or(floor);
        RWalker {
            job,
            unit,
            field,
            groups: Groups::default(),
            undefined: Default::default(),
            dex: crate::dexel::Dexel::new(radius, &job.section, s[0], s[3], opts.cell.min(0.5)),
            dropped: 0,
            bored: Default::default(),
            only_cut: false,
            later: vec![],
            lists: Lists::default(),
            opts,
            stats: Stats { poses: 0, exact_poses: 0, pieces: 0, pieces_flagged: 0 },
            radius,
            ny,
            cy,
            cos_t,
            sin_t,
            edges: (0..=nx).map(|k| s[0] + k as f64 * opts.cell).collect(),
            mid: (0..ny).map(|i| (i as f64 + 0.5) * cy).map(|t| (t.cos(), t.sin())).collect(),
            square: turn(0.0),
            placed: vec![None; env.len()],
            placed_at: f64::NAN,
            codes: vec![],
            env,
            floor,
            table,
        }
    }

    /// Take out what earlier jobs cut from the bar while it sat in the chuck. Nothing is checked on the way.
    pub fn cut_prior(&mut self) {
        self.only_cut = true;
        for p in &self.job.prior {
            let mut n = 0usize;
            for m in &p.moves {
                let at = |t: f64| {
                    let v = |k: usize| m[k] + (m[k + 4] - m[k]) * t;
                    P { x: v(0), y: v(1), z: v(2), a: v(3) }
                };
                let steps = self.poses(at(0.0), at(1.0)).0;
                for s in 0..=steps {
                    let p0 = at(s as f64 / steps as f64);
                    if n.is_multiple_of(3) {
                        self.cut(&p.cutter, p0);
                    }
                    n += 1;
                    self.dex.cut(&p.cutter, p0);
                }
            }
        }
        self.take_cuts();
        self.only_cut = false;
    }

    pub fn step(&self) -> f64 {
        self.opts.cell * 0.5
    }

    pub fn sampling_mm(&self) -> f64 {
        self.step() / 2.0
    }

    fn add(&mut self, spec: Spec, seg: &Seg, p: P, depth: f64) {
        self.groups.add(&spec, seg.mv as u64, Hit { line: seg.line, point: p, depth });
    }

    /// Every move in order. A long program is cut into parts: a first pass takes only the cuts and keeps the stock at the
    /// start of each part, and the parts are checked from there at the same time. Most programs never come near the
    /// stock with anything but the flute, so that is tried without the exact stock, which takes most of the time. The
    /// parts that ask for it are checked again from their start, with it.
    pub fn run(&mut self, segs: &[Seg], mut progress: impl FnMut(usize, usize)) {
        let n = segs.len();
        let work: Vec<usize> = segs.iter().map(|g| self.poses(g.from, g.to).0).collect();
        let total: usize = work.iter().sum();
        if total < 20_000 {
            segs.iter().for_each(|g| self.segment(g));
            return progress(n, n);
        }
        // Parts of about the same number of positions. All segments of a move stay together.
        let size = (total / (self.dex.threads * 6)).max(10_000);
        let mut parts: Vec<std::ops::Range<usize>> = vec![];
        let (mut from, mut sum) = (0, 0);
        for i in 0..n {
            sum += work[i];
            if i + 1 == n || sum >= size && segs[i + 1].mv != segs[i].mv {
                parts.push(from..i + 1);
                (from, sum) = (i + 1, 0);
            }
        }
        let mut found: Vec<Option<RWalker>> = parts.iter().map(|_| None).collect();
        let mut ready = 0;
        let mut done = |segs: usize| {
            ready += segs;
            progress(ready, n);
        };
        let (field, bored) = (self.field.clone(), self.bored.clone());
        self.dex.leave();
        let asked = self.check(segs, &parts, &mut found, &mut done);
        self.dex.follow(&asked);
        if let Some(last) = found.iter().rposition(Option::is_none) {
            let end = std::mem::replace(&mut self.field, field);
            self.bored = bored;
            self.check(segs, &parts[..=last], &mut found, &mut done);
            self.field = end;
        }
        for w in found {
            let w = w.expect("a part of the program was not checked");
            self.groups.append(w.groups);
            self.undefined.extend(w.undefined);
            self.dropped += w.dropped;
            self.stats.poses += w.stats.poses;
            self.stats.exact_poses += w.stats.exact_poses;
            self.stats.pieces += w.stats.pieces;
            self.stats.pieces_flagged += w.stats.pieces_flagged;
        }
    }

    /// Check the parts not found yet, each from the stock the parts before it leave. A part that asked for an exact
    /// stock that is not kept stays open; the lines of the stock it asked for are returned.
    fn check(&mut self, segs: &[Seg], parts: &[std::ops::Range<usize>], found: &mut [Option<RWalker<'a>>], done: &mut impl FnMut(usize)) -> Lines {
        self.only_cut = true;
        let mut asked = Lines::default();
        // Without room in the channel: no more copies of the stock than threads that work on them, and one.
        let (send, take) = std::sync::mpsc::sync_channel::<(usize, RWalker)>(0);
        let take = std::sync::Mutex::new(take);
        let (give, given) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            for _ in 0..self.dex.threads {
                let (take, give) = (&take, give.clone());
                s.spawn(move || loop {
                    let next = take.lock().unwrap().recv();
                    let Ok((i, mut w)) = next else { break };
                    for seg in &segs[parts[i].clone()] {
                        w.segment(seg);
                    }
                    w.forget_stock();
                    if give.send((i, w)).is_err() {
                        break;
                    }
                });
            }
            drop(give);
            let open: Vec<bool> = found.iter().map(Option::is_none).collect();
            let mut keep = |(i, w): (usize, RWalker<'a>)| {
                if w.dex.asked().is_empty() {
                    done(parts[i].len());
                    found[i] = Some(w);
                } else {
                    asked.join(w.dex.asked());
                }
            };
            for (i, part) in parts.iter().enumerate() {
                if open[i] && send.send((i, self.copy())).is_err() {
                    break;
                }
                for seg in &segs[part.clone()] {
                    self.segment(seg);
                }
                given.try_iter().for_each(&mut keep);
            }
            drop(send);
            given.iter().for_each(keep);
        });
        self.take_cuts();
        self.only_cut = false;
        asked
    }

    /// A walker that goes on from here, on one thread, with nothing found yet.
    fn copy(&mut self) -> RWalker<'a> {
        self.take_cuts();
        RWalker {
            job: self.job,
            unit: self.unit.clone(),
            field: self.field.clone(),
            groups: Groups::default(),
            opts: self.opts,
            stats: Stats { poses: 0, exact_poses: 0, pieces: 0, pieces_flagged: 0 },
            radius: self.radius,
            ny: self.ny,
            cy: self.cy,
            cos_t: self.cos_t.clone(),
            sin_t: self.sin_t.clone(),
            edges: self.edges.clone(),
            mid: self.mid.clone(),
            env: self.env.clone(),
            square: self.square,
            placed: vec![None; self.env.len()],
            placed_at: f64::NAN,
            codes: vec![],
            floor: self.floor,
            table: self.table,
            undefined: Default::default(),
            dex: self.dex.copy(),
            dropped: 0,
            bored: self.bored.clone(),
            only_cut: false,
            later: vec![],
            lists: Lists::default(),
        }
    }

    fn forget_stock(&mut self) {
        self.field = Field::with_cells(0.0, 0.0, 1.0, 1.0, 1, 1, |_| 0.0);
        self.dex.forget();
        self.bored = Default::default();
    }

    /// Positions along a segment, and the pieces of it that are looked at one by one.
    fn poses(&self, a: P, b: P) -> (usize, usize) {
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt();
        let dang = (b.a - a.a).abs().to_radians();
        let step = self.step();
        // the angle step is the same arc length at the stock radius
        let n_all = ((len / step).ceil().max((dang * self.radius / step).ceil()) as usize).max(1);
        let pieces = ((len / PIECE_MM).ceil().max((dang * self.radius / PIECE_MM).ceil()) as usize).max(1);
        (n_all, pieces)
    }

    fn segment(&mut self, seg: &Seg) {
        let job = self.job;
        let key = if seg.tool == 0 && job.tools.contains_key(&1) { 1 } else { seg.tool };
        let Some(Ok(tool)) = job.tools.get(&key) else {
            if self.only_cut {
                return;
            }
            self.undefined.insert(seg.tool);
            let spec = Spec { code: "tool_undefined", sev: Sev::Process, part: None, target: None, estimated: false, tool: seg.tool };
            self.groups.add(&spec, seg.mv as u64, Hit { line: seg.line, point: seg.to, depth: 0.0 });
            return;
        };
        let (a, b) = (seg.from, seg.to);
        let (n_all, pieces) = self.poses(a, b);
        let lerp = |t: f64| P { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, z: a.z + (b.z - a.z) * t, a: a.a + (b.a - a.a) * t };
        let spot = ((a.x * 1e4).round() as i64, (a.y * 1e4).round() as i64, (a.a * 1e4).round() as i64);
        let vertical = a.x == b.x && a.y == b.y && a.a == b.a;
        // straight up out of the cut, or back down a hole a vertical feed move already bored this deep
        let straight_up = seg.rapid && vertical && b.z >= a.z.min(self.bored.get(&spot).copied().unwrap_or(f64::INFINITY)) - 1e-6;
        if !seg.rapid && vertical {
            let e = self.bored.entry(spot).or_insert(f64::INFINITY);
            *e = e.min(a.z).min(b.z);
        }
        if seg.rapid && self.only_cut {
            return;
        }
        let parts = if self.only_cut { vec![] } else { self.parts(tool) };
        let mut first = true;
        let mut n_cut = 0usize;
        for k in 0..pieces {
            let (t0, t1) = (k as f64 / pieces as f64, (k + 1) as f64 / pieces as f64);
            self.stats.pieces += !self.only_cut as u64;
            let flagged = !self.only_cut && self.coarse(tool, lerp(t0), lerp(t1), seg.rapid);
            if flagged {
                self.stats.pieces_flagged += 1;
            }
            if seg.rapid && !flagged {
                continue;
            }
            let n = ((n_all as f64 / pieces as f64).ceil() as usize).max(1);
            for s in 0..=n {
                if s == 0 && !first {
                    continue;
                }
                first = false;
                let p = lerp(t0 + (t1 - t0) * s as f64 / n as f64);
                self.stats.poses += !self.only_cut as u64;
                if flagged {
                    self.stats.exact_poses += 1;
                    self.pose(tool, &parts, seg, p, straight_up);
                }
                if seg.rapid {
                    continue;
                }
                // the radial map only culls (it is a superset of the exact stock): every third pose is enough
                if n_cut.is_multiple_of(3) {
                    self.cut(&tool.cutter, p);
                }
                n_cut += 1;
                if seg.spindle || self.only_cut {
                    self.dex.cut(&tool.cutter, p);
                } else if self.dex.cut_now(&tool.cutter, p) {
                    self.add(Spec { code: "spindle_off_in_cut", sev: Sev::Process, part: None, target: Some("stock"), estimated: false, tool: tool.number }, seg, p, 0.0);
                }
            }
        }
    }

    /// "PART_OTHER", put together once.
    fn code(&mut self, part: &'static str, other: &'static str) -> std::sync::Arc<str> {
        if let Some(c) = self.codes.iter().find(|c| c.0 == part && c.1 == other) {
            return c.2.clone();
        }
        let code: std::sync::Arc<str> = format!("{part}_{other}").into();
        self.codes.push((part, other, code.clone()));
        code
    }

    fn parts(&self, tool: &Tool) -> Vec<Part> {
        let mut v = vec![Part { name: "flute", est: false, shape: TShape::Cyl(tool.cutter.radius()), zl: 0.0, zh: tool.cutter.flute }];
        for b in &tool.bodies {
            let Body { part, est, shape, z0, z1 } = b.clone();
            v.push(Part { name: part, est, shape, zl: z0, zh: z1 });
        }
        v
    }

    /// Cheap superset: any part's envelope near a body, the plate or the stock.
    fn coarse(&self, tool: &Tool, p0: P, p1: P, rapid: bool) -> bool {
        let m = self.opts.margin + self.sampling_mm() + self.angle_slop(p0, p1);
        let (x0, x1) = (p0.x.min(p1.x), p0.x.max(p1.x));
        let (y0, y1) = (p0.y.min(p1.y), p0.y.max(p1.y));
        let (zmin, zmax) = (p0.z.min(p1.z), p0.z.max(p1.z));
        let mut rmax = tool.cutter.radius();
        let mut ztop = tool.cutter.flute;
        for b in &tool.bodies {
            let (rx, ya, yb) = match b.shape {
                TShape::Cyl(r) => (r, -r, r),
                TShape::Rect { x0, x1, y0, y1 } => (x1.max(-x0), y0, y1),
            };
            rmax = rmax.max(rx).max(ya.abs()).max(yb.abs());
            ztop = ztop.max(b.z1);
        }
        let area = [x0 - rmax - m, y0 - rmax - m, zmin - m, x1 + rmax + m, y1 + rmax + m, zmax + ztop + m];
        let hit = |e: &[f64; 6]| area[0] < e[3] && area[3] > e[0] && area[1] < e[4] && area[4] > e[1] && area[2] < e[5] && area[5] > e[2];
        if self.env.iter().any(hit) {
            return true;
        }
        if let Some(pl) = &self.job.plate {
            let pz = self.table + (pl.z0 - self.job.table_z);
            let e = [x0 + pl.x0 - m, y0 + pl.y0 - m, pz - m, x1 + pl.x1 + m, y1 + pl.y1 + m, pz + (pl.z1 - pl.z0) + m];
            let r = self.radius + self.opts.margin;
            // the stock (a cylinder) or any rotating body near the plate: envelope test with radius r
            if e[0] < self.job.stock[3] && e[3] > self.job.stock[0] && e[1] < r && e[4] > -r && e[2] < r && e[5] > -r {
                return true;
            }
            if self.env.iter().any(|b| e[0] < b[3] && e[3] > b[0] && e[1] < b[4] && e[4] > b[1] && e[2] < b[5] && e[5] > b[2]) {
                return true;
            }
        }
        // the table
        if zmin < self.floor + EPS {
            return true;
        }
        // the stock: the part could reach the cylinder
        let rr = self.radius + self.opts.margin + m;
        let near = area[0] < self.job.stock[3] && area[3] > self.job.stock[0] && area[1] < rr && area[4] > -rr && area[2] < rr && area[5] > -rr;
        if near {
            let rmax_field = self.field.global_max();
            // bodies above the flute reach the stock only when low enough
            let low = tool.bodies.iter().map(|b| zmin + b.z0).fold(f64::INFINITY, f64::min);
            if low < rmax_field + m || (rapid && zmin < rmax_field + m) || !rapid {
                return true;
            }
        }
        false
    }

    fn angle_slop(&self, p0: P, p1: P) -> f64 {
        // between samples A changes by at most one step of arc length at the largest unit radius
        let _ = (p0, p1);
        0.0
    }

    /// Remove the cells the flute covers wholly (all four corners), at this pose.
    fn cut(&mut self, c: &Cutter, p: P) {
        let rc = c.radius();
        let a = p.a.to_radians();
        let Some(x) = self.xrange(p.x - rc, p.x + rc) else { return };
        let windows = self.theta_windows(p.y - rc, p.y + rc, p.z, p.z + c.flute, a);
        let cut = Radial { cutter: *c, bound: Bound::new(c, FINE), p, turn: (a.cos(), a.sin()), x, windows };
        if self.only_cut {
            self.later.push(cut);
            if self.later.len() >= 2048 {
                self.take_cuts();
            }
            return;
        }
        let map = self.map();
        let mut lists = std::mem::take(&mut self.lists);
        for n in 0..cut.windows.len() {
            let (ia, ib) = cut.windows[n];
            if cut.take(&map, n, self.field.cells_mut(), 0, &mut lists) {
                self.field.refresh_cells(x.0, x.1, ia, ib);
            }
        }
        self.lists = lists;
    }

    fn map(&self) -> Map {
        Map { edges: self.edges.clone(), nx: self.field.nx, ny: self.ny, cos_t: self.cos_t.clone(), sin_t: self.sin_t.clone() }
    }

    /// Take the waiting cuts of the radial map. The rows do not depend on each other.
    fn take_cuts(&mut self) {
        if self.later.is_empty() {
            return;
        }
        let cuts = std::mem::take(&mut self.later);
        let map = self.map();
        let (nx, threads) = (map.nx, self.dex.threads);
        let parts = std::sync::Mutex::new(self.field.cells_mut().chunks_mut(8 * nx).enumerate());
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    let mut lists = Lists::default();
                    loop {
                        let next = parts.lock().unwrap().next();
                        let Some((i, cells)) = next else { break };
                        for cut in &cuts {
                            for n in 0..cut.windows.len() {
                                cut.take(&map, n, cells, i * 8, &mut lists);
                            }
                        }
                    }
                });
            }
        });
        self.field.refresh_cells(0, self.field.nx - 1, 0, self.field.ny - 1);
    }

    fn xrange(&self, lo: f64, hi: f64) -> Option<(usize, usize)> {
        let a = ((lo - self.field.x0) / self.opts.cell).floor();
        let b = ((hi - self.field.x0) / self.opts.cell).floor();
        if b < 0.0 || a >= self.field.nx as f64 {
            return None;
        }
        Some((a.max(0.0) as usize, (b as usize).min(self.field.nx - 1)))
    }

    /// Cell index windows (ia..=ib, not wrapping; one or two) of the angles theta = phi - A that a
    /// machine-frame rectangle y in [y0, y1], z in [z0, z1] covers, padded by one cell.
    fn theta_windows(&self, y0: f64, y1: f64, z0: f64, z1: f64, a: f64) -> Windows {
        let whole = Windows { list: [(0, self.ny - 1), (0, 0)], n: 1 };
        let Some((p0, p1)) = extent(y0, y1, z0, z1) else { return whole };
        let (t0, t1) = (p0 - a, p1 - a);
        if t1 - t0 >= TAU - 2.0 * self.cy {
            return whole;
        }
        let i0 = (wrap(t0) / self.cy).floor() as isize - 1;
        let n = ((t1 - t0) / self.cy).ceil() as isize + 3;
        let ny = self.ny as isize;
        let s = i0.rem_euclid(ny);
        let e = s + n - 1;
        if e < ny {
            Windows { list: [(s as usize, e as usize), (0, 0)], n: 1 }
        } else {
            Windows { list: [(s as usize, self.ny - 1), (0, ((e - ny).min(ny - 1)) as usize)], n: 2 }
        }
    }

    fn pose(&mut self, tool: &Tool, parts: &[Part], seg: &Seg, p: P, straight_up: bool) {
        let m = self.opts.margin;
        let inf = self.sampling_mm();
        let t = tool.number;
        let a = p.a.to_radians();
        if a != self.placed_at {
            self.placed_at = a;
            self.placed.fill(None);
        }
        // flute vs remaining stock on a rapid
        if seg.rapid && !straight_up {
            let d = self.flute_overlap(&tool.cutter, p);
            if d > 0.0 && !self.confirm_flute(&tool.cutter, p) {
                self.dropped += 1;
            } else if d > 0.0 {
                let sev = if d <= self.opts.cell * std::f64::consts::SQRT_2 / 2.0 + inf { Sev::Margin } else { Sev::Collision };
                self.add(Spec { code: "flute_stock_rapid", sev, part: Some("flute"), target: Some("stock"), estimated: false, tool: t }, seg, p, d);
            }
        }
        // parts above the flute against the stock
        for pt in parts.iter().skip(1) {
            let (d, sev) = self.part_vs_stock(pt, p, m, inf);
            let d = match d {
                Some(d) if sev == Sev::Collision && self.confirm_part(pt, p, 0.0) => Some((d, Sev::Collision)),
                Some(d) if self.confirm_part(pt, p, m) => Some((d.min(m.max(1e-9)), Sev::Margin)),
                Some(_) => {
                    self.dropped += 1;
                    None
                }
                None => None,
            };
            if let Some((d, sev)) = d {
                let code = self.code(pt.name, "stock");
                self.add(Spec { code: &code, sev, part: Some(pt.name), target: Some("stock"), estimated: pt.est, tool: t }, seg, p, d);
            }
        }
        // every part against the unit bodies
        let reach = parts.iter().map(|q| match q.shape { TShape::Cyl(r) => r, TShape::Rect { x0, x1, y0, y1 } => x1.max(-x0).max(y0.abs()).max(y1.abs()) }).fold(0.0, f64::max);
        let ztop = parts.iter().map(|q| q.zh).fold(0.0, f64::max);
        let near = |e: &[f64; 6]| {
            p.x - reach - m - inf < e[3] && p.x + reach + m + inf > e[0] && p.y - reach - m - inf < e[4] && p.y + reach + m + inf > e[1]
                && p.z - m < e[5] && p.z + ztop + m > e[2]
        };
        let ub = std::mem::take(&mut self.unit.bodies);
        for bi in 0..ub.len() {
            if !near(&self.env[bi]) {
                continue;
            }
            let body = &ub[bi];
            let e = self.env[bi];
            for pt in parts {
                // the part's own envelope against the body's
                let (xa, xb, ya, yb) = match pt.shape {
                    TShape::Cyl(r) => (-r, r, -r, r),
                    TShape::Rect { x0, x1, y0, y1 } => (x0, x1, y0, y1),
                };
                let g = m + inf;
                if p.x + xa - g > e[3] || p.x + xb + g < e[0] || p.y + ya - g > e[4] || p.y + yb + g < e[1] || p.z + pt.zl - g > e[5] || p.z + pt.zh + g < e[2] {
                    continue;
                }
                let at = *self.placed[bi].get_or_insert_with(|| placed(body, a));
                let gap = self.gap_part_body(pt, p, body, &at, inf);
                if gap >= m {
                    continue;
                }
                let code = self.code(pt.name, body_code(body));
                if gap < 0.0 {
                    self.add(Spec { code: &code, sev: Sev::Collision, part: Some(pt.name), target: Some(&body.name), estimated: pt.est || body.est, tool: t }, seg, p, -gap);
                } else if gap < m {
                    self.add(Spec { code: &code, sev: Sev::Margin, part: Some(pt.name), target: Some(&body.name), estimated: pt.est || body.est, tool: t }, seg, p, m - gap);
                }
            }
        }
        // the Z plate
        if let Some(pl) = &self.job.plate {
            let pz0 = self.table + (pl.z0 - self.job.table_z);
            let pz1 = pz0 + (pl.z1 - pl.z0);
            let (rx0, rx1, ry0, ry1) = (p.x + pl.x0, p.x + pl.x1, p.y + pl.y0, p.y + pl.y1);
            // against the stock: a radial segment reaching into the plate box
            let sd = self.plate_vs_stock([rx0, rx1, ry0, ry1, pz0, pz1], a, inf, m);
            let sd = match sd {
                Some((d, Sev::Collision)) if self.confirm_box([rx0, rx1, ry0, ry1, pz0, pz1], p.a, 0.0) => Some((d, Sev::Collision)),
                Some((d, _)) if self.confirm_box([rx0, rx1, ry0, ry1, pz0, pz1], p.a, m) => Some((d.min(m.max(1e-9)), Sev::Margin)),
                Some(_) => {
                    self.dropped += 1;
                    None
                }
                None => None,
            };
            if let Some((d, sev)) = sd {
                self.add(Spec { code: "z_plate_stock", sev, part: Some("z_plate"), target: Some("stock"), estimated: true, tool: t }, seg, p, d);
            }
            for bi in 0..ub.len() {
                let e = &self.env[bi];
                if rx0 - m - inf > e[3] || rx1 + m + inf < e[0] || ry0 - m - inf > e[4] || ry1 + m + inf < e[1] || pz0 - m > e[5] || pz1 + m < e[2] {
                    continue;
                }
                let body = &ub[bi];
                let at = *self.placed[bi].get_or_insert_with(|| placed(body, a));
                let gap = self.gap_box_body([rx0 - inf, rx1 + inf, ry0 - inf, ry1 + inf, pz0, pz1], body, &at);
                if gap >= m {
                    continue;
                }
                let code = self.code("z_plate", body_code(body));
                if gap < 0.0 {
                    self.add(Spec { code: &code, sev: Sev::Collision, part: Some("z_plate"), target: Some(&body.name), estimated: true, tool: t }, seg, p, -gap);
                } else if gap < m {
                    self.add(Spec { code: &code, sev: Sev::Margin, part: Some("z_plate"), target: Some(&body.name), estimated: true, tool: t }, seg, p, m - gap);
                }
            }
        }
        self.unit.bodies = ub;
        // the table (the floor under the unit)
        for pt in parts {
            let low = p.z + pt.zl;
            if low < self.floor - EPS && (pt.name != "flute" || true) {
                let code = self.code(pt.name, "table");
                self.add(Spec { code: &code, sev: Sev::Collision, part: Some(pt.name), target: Some("table"), estimated: pt.est, tool: t }, seg, p, self.floor - low);
                if pt.name == "flute" {
                    break;
                }
            }
        }
    }

    fn confirm_flute(&mut self, c: &Cutter, p: P) -> bool {
        let rc = c.radius();
        let (tx, ty, tz, fl) = (p.x, p.y, p.z, c.flute);
        self.dex.touches(p.a, [ty - rc, ty + rc, tz, tz + fl], |ly, lz| {
            let h = lz - tz;
            let rm = crate::dexel::rmax(c, h);
            let dw = ly - ty;
            if !(0.0..=fl).contains(&h) || dw.abs() >= rm {
                return None;
            }
            let hx = (rm * rm - dw * dw).sqrt();
            Some((tx - hx, tx + hx))
        })
    }

    /// A tool part grown by `infl` against the exact stock.
    fn confirm_part(&mut self, pt: &Part, p: P, infl: f64) -> bool {
        let (zl, zh) = (p.z + pt.zl - infl, p.z + pt.zh + infl);
        let (tx, ty) = (p.x, p.y);
        match pt.shape {
            TShape::Cyl(rp) => {
                let rr = rp + infl;
                self.dex.touches(p.a, [ty - rr, ty + rr, zl, zh], |ly, lz| {
                    let dw = ly - ty;
                    if lz < zl || lz > zh || dw.abs() >= rr {
                        return None;
                    }
                    let hx = (rr * rr - dw * dw).sqrt();
                    Some((tx - hx, tx + hx))
                })
            }
            TShape::Rect { x0, x1, y0, y1 } => self.dex.touches(p.a, [ty + y0 - infl, ty + y1 + infl, zl, zh], |_, lz| if lz < zl || lz > zh { None } else { Some((tx + x0 - infl, tx + x1 + infl)) }),
        }
    }

    fn confirm_box(&mut self, b: [f64; 6], a_deg: f64, infl: f64) -> bool {
        self.dex.touches(a_deg, [b[2] - infl, b[3] + infl, b[4] - infl, b[5] + infl], |_, _| Some((b[0] - infl, b[1] + infl)))
    }

    /// Deepest overlap of the flute with the stock (> 0 when inside), cells counted at their centre.
    fn flute_overlap(&self, c: &Cutter, p: P) -> f64 {
        let rc = c.radius() + self.sampling_mm();
        let Some((ax, bx)) = self.xrange(p.x - rc, p.x + rc) else { return f64::NEG_INFINITY };
        let a = p.a.to_radians();
        let (ca, sa) = (a.cos(), a.sin());
        let tip = [p.x, p.y, p.z];
        let mut deepest = f64::NEG_INFINITY;
        for &(ia, ib) in self.theta_windows(p.y - rc, p.y + rc, p.z, p.z + c.flute, a).iter() {
            for iy in ia..=ib {
                let iy = iy % self.ny;
                let iy1 = (iy + 1) % self.ny;
                let sine = |i: usize| self.sin_t[i] * ca + self.cos_t[i] * sa;
                let least = least_height(p.z, [sine(iy), sine(iy1)]);
                for ix in ax..=bx {
                    let height = self.field.get(ix, iy);
                    if height <= least {
                        continue;
                    }
                    let r = height as f64;
                    // wholly inside the cutter (all four corners), the rule of a cut
                    let mut depth = f64::INFINITY;
                    for (cx, cyi) in [(ix, iy), (ix + 1, iy), (ix, iy1), (ix + 1, iy1)] {
                        let x = self.field.x0 + cx as f64 * self.opts.cell;
                        let (ct, st) = (self.cos_t[cyi % self.ny], self.sin_t[cyi % self.ny]);
                        let (cphi, sphi) = (ct * ca - st * sa, st * ca + ct * sa);
                        match covered(c, tip, x, cphi, sphi, r) {
                            Some((lo, hi)) if lo < r => depth = depth.min(r.min(hi) - lo),
                            _ => {
                                depth = f64::NEG_INFINITY;
                                break;
                            }
                        }
                    }
                    if depth.is_finite() {
                        deepest = deepest.max(depth);
                    }
                }
            }
        }
        deepest
    }

    /// A part above the flute against the remaining stock. Stock cells have their boundary point at
    /// (x, R cos phi, R sin phi): the highest stock point of a column is on the boundary.
    fn part_vs_stock(&self, pt: &Part, p: P, m: f64, inf: f64) -> (Option<f64>, Sev) {
        let zlow = p.z + pt.zl;
        let a = p.a.to_radians();
        let rmax = self.field.global_max();
        if rmax <= zlow - m {
            return (None, Sev::Collision);
        }
        let (x0, x1, y0, y1) = match pt.shape {
            TShape::Cyl(r) => (-r, r, p.y - r, p.y + r),
            TShape::Rect { x0, x1, y0, y1 } => (x0, x1, p.y + y0, p.y + y1),
        };
        let Some((ax, bx)) = self.xrange(p.x + x0 - inf, p.x + x1 + inf) else { return (None, Sev::Collision) };
        let top = self.field.max_window(ax, bx, 0, self.ny - 1, zlow - m);
        if top <= zlow - m {
            return (None, Sev::Collision);
        }
        let cell = self.opts.cell;
        let (ca, sa) = (a.cos(), a.sin());
        let mut worst: Option<f64> = None;
        let mut sev = Sev::Margin;
        // From the middle out: the highest stock is there, and then most of the rest cannot change the answer.
        let windows = self.theta_windows(y0 - inf - cell, y1 + inf + cell, zlow - m, rmax + 1.0, a);
        let count: usize = windows.iter().map(|(ia, ib)| ib + 1 - ia).sum();
        for n in 0..count {
            let mut nth = if n % 2 == count % 2 { (count + n) / 2 } else { (count - n) / 2 };
            for (ia, ib) in windows.iter() {
                let len = ib + 1 - ia;
                if nth >= len {
                    nth -= len;
                    continue;
                }
                let iy = (ia + nth) % self.ny;
                let (ct, st) = self.mid[iy];
                let (cphi, sphi) = (ct * ca - st * sa, st * ca + ct * sa);
                // The height from which a cell of this row can change the answer.
                let from = |worst: Option<f64>, sev: Sev| {
                    let z = match worst {
                        None => zlow - m,
                        Some(w) if sev == Sev::Collision => zlow - m + w,
                        Some(w) => zlow.min(zlow - m + w),
                    };
                    let slack = 1e-6 + z.abs() * 1e-9;
                    let r = if sphi > 1e-6 { (z - slack) / sphi } else if z > slack + 1e-6 * rmax.abs().max(1.0) * 2.0 { f64::INFINITY } else { f64::NEG_INFINITY };
                    (r - cell * 0.71 - slack) as f32
                };
                let mut least = from(worst, sev);
                if least as f64 > top || least > 0.0 && self.field.max_window(ax, bx, iy, iy, least.next_down() as f64) < least as f64 {
                    break;
                }
                for ix in ax..=bx {
                    let height = self.field.get(ix, iy);
                    if height < least {
                        continue;
                    }
                    let r = height as f64 + cell * 0.71;
                    let z = r * sphi;
                    if z <= zlow - m {
                        continue;
                    }
                    // Only a deeper cell, or the first one past the margin, changes the answer.
                    let d = (z - (zlow - m)).min(pt.zh - pt.zl + m);
                    if worst.is_some_and(|w| w >= d) && (sev == Sev::Collision || z <= zlow) {
                        continue;
                    }
                    let y = r * cphi;
                    let x = self.field.x0 + (ix as f64 + 0.5) * cell;
                    let inside = match pt.shape {
                        TShape::Cyl(rp) => within(x - p.x, y - p.y, rp + inf + cell * 0.71),
                        TShape::Rect { .. } => x - p.x <= x1 + inf + cell && p.x - x <= -x0 + inf + cell && y >= y0 - inf - cell && y <= y1 + inf + cell,
                    };
                    if inside {
                        if z > zlow {
                            sev = Sev::Collision;
                        }
                        worst = Some(worst.map_or(d, |w| w.max(d)));
                        if sev == Sev::Collision && d >= pt.zh - pt.zl + m {
                            // As deep as it can get.
                            return (Some((d - m).max(0.0)), sev);
                        }
                        least = from(worst, sev);
                    }
                }
                break;
            }
        }
        match worst {
            Some(d) if sev == Sev::Collision => (Some((d - m).max(0.0)), Sev::Collision),
            Some(d) => (Some(d), Sev::Margin),
            None => (None, Sev::Collision),
        }
    }

    /// Gap between a tool part at a pose and a unit body (negative = overlap).
    fn gap_part_body(&self, pt: &Part, p: P, b: &UnitBody, (cc, tb): &([f64; 2], Turn), inf: f64) -> f64 {
        let (px0, px1, y0, y1) = match pt.shape {
            TShape::Cyl(r) => (p.x - r, p.x + r, p.y, p.y),
            TShape::Rect { x0, x1, y0, y1 } => (p.x + x0, p.x + x1, p.y + y0, p.y + y1),
        };
        let (zl, zh) = (p.z + pt.zl, p.z + pt.zh);
        let (bx0, bx1) = match &b.shape {
            UShape::XCyl { x0, x1, .. } | UShape::Box { x0, x1, .. } => (*x0, *x1),
        };
        let gx = (px0 - bx1).max(bx0 - px1) - inf;
        // half width in y of the part where the x ranges come closest
        let dxmin = (bx0 - p.x).max(p.x - bx1).max(0.0);
        let omega = match pt.shape {
            TShape::Cyl(r) => if dxmin < r { (r * r - dxmin * dxmin).sqrt() } else { 0.0 },
            TShape::Rect { .. } => (y1 - y0) / 2.0,
        } + inf;
        let (yc, hy) = match pt.shape {
            TShape::Cyl(_) => (p.y, omega),
            TShape::Rect { .. } => ((y0 + y1) / 2.0, omega),
        };
        let yz = [yc - hy, zl, yc + hy, zh]; // y0, z0, y1, z1
        match &b.shape {
            UShape::XCyl { r, .. } => {
                let sd = rect_sd([0.0, 0.0], [yz[0], yz[1], yz[2], yz[3]]);
                combine(gx, sd - r)
            }
            UShape::Box { s, .. } => {
                let g_yz = sat_gap([yc, (zl + zh) / 2.0], [hy, (zh - zl) / 2.0], &self.square, *cc, [s[0] / 2.0, s[1] / 2.0], tb, self.opts.margin);
                combine(gx, g_yz)
            }
        }
    }

    /// Gap between an axis aligned box (x0, x1, y0, y1, z0, z1) and a unit body.
    fn gap_box_body(&self, bx: [f64; 6], b: &UnitBody, (cc, tb): &([f64; 2], Turn)) -> f64 {
        let (ux0, ux1) = match &b.shape {
            UShape::XCyl { x0, x1, .. } | UShape::Box { x0, x1, .. } => (*x0, *x1),
        };
        let gx = (bx[0] - ux1).max(ux0 - bx[1]);
        let yc = (bx[2] + bx[3]) / 2.0;
        let zc = (bx[4] + bx[5]) / 2.0;
        let hy = (bx[3] - bx[2]) / 2.0;
        let hz = (bx[5] - bx[4]) / 2.0;
        match &b.shape {
            UShape::XCyl { r, .. } => combine(gx, rect_sd([0.0, 0.0], [bx[2], bx[4], bx[3], bx[5]]) - r),
            UShape::Box { s, .. } => {
                combine(gx, sat_gap([yc, zc], [hy, hz], &self.square, *cc, [s[0] / 2.0, s[1] / 2.0], tb, self.opts.margin))
            }
        }
    }

    /// The plate against the turning stock: a radial segment of the map that reaches into the plate box.
    fn plate_vs_stock(&self, b: [f64; 6], a: f64, inf: f64, m: f64) -> Option<(f64, Sev)> {
        let (y0, y1, z0, z1) = (b[2] - inf - m, b[3] + inf + m, b[4] - m, b[5] + m);
        // the plate cannot reach the stock when its rectangle is farther from the axis than the stock is
        if rect_sd([0.0, 0.0], [y0, z0, y1, z1]) > self.field.global_max() + 2.0 * self.opts.cell {
            return None;
        }
        let (ax, bx) = self.xrange(b[0] - inf, b[1] + inf)?;
        let (ca, sa) = (a.cos(), a.sin());
        let cell = self.opts.cell;
        let mut worst: Option<(f64, Sev)> = None;
        for &(ia, ib) in self.theta_windows(y0, y1, z0, z1, a).iter() {
            for iy in ia..=ib {
                let iy = iy % self.ny;
                let (ct, st) = self.mid[iy];
                let (cphi, sphi) = (ct * ca - st * sa, st * ca + ct * sa);
                for ix in ax..=bx {
                    let r = self.field.get(ix, iy) as f64 + cell * 0.71;
                    if r <= 0.0 {
                        continue;
                    }
                    // segment origin -> r (cphi, sphi) against the rectangle (slab test), grown by the margin
                    if let Some(depth) = seg_rect(r * cphi, r * sphi, y0, y1, z0, z1) {
                        let inner = seg_rect(r * cphi, r * sphi, b[2] - inf, b[3] + inf, b[4], b[5]).is_some();
                        let sev = if inner { Sev::Collision } else { Sev::Margin };
                        let d = if inner { depth } else { (m - (depth_outside(r * cphi, r * sphi, &b))).max(0.0) };
                        let better = worst.is_none_or(|(w, ws)| (sev < ws) || (sev == ws && d > w));
                        if better {
                            worst = Some((d, sev));
                        }
                    }
                }
            }
        }
        worst
    }
}

fn body_code(b: &UnitBody) -> &'static str {
    let n = b.name.as_str();
    if n.starts_with("chuck") {
        "chuck"
    } else if n.starts_with("jaw") {
        "jaws"
    } else if n.starts_with("live center") || n.starts_with("quill") || n.starts_with("tailstock") || n.starts_with("handwheel") || n == "oiler" {
        "tailstock"
    } else if n.starts_with("table") {
        "table_edge"
    } else if n.starts_with("box") {
        "rotary_box"
    } else {
        "rotary_base"
    }
}

/// Segment from the origin to (ex, ez) against the rectangle [y0,y1] x [z0,z1]; Some(length inside) if it
/// crosses it.
fn seg_rect(ex: f64, ez: f64, y0: f64, y1: f64, z0: f64, z1: f64) -> Option<f64> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (o, d, lo, hi) in [(0.0, ex, y0, y1), (0.0, ez, z0, z1)] {
        if d.abs() < 1e-12 {
            if o < lo || o > hi {
                return None;
            }
        } else {
            let (a, b) = ((lo - o) / d, (hi - o) / d);
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((t1 - t0) * ex.hypot(ez))
}

fn depth_outside(ex: f64, ez: f64, b: &[f64; 6]) -> f64 {
    // distance from the segment end to the box rectangle (a stand-in for the gap of a margin finding)
    rect_gap([ex, ez, ex, ez], [b[2], b[4], b[3], b[5]]).max(0.0)
}

#[allow(dead_code)]
fn _keep(_: &Cutter) {}
