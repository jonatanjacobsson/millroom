//! Three-axis remaining stock on Z columns.
//!
//! The stock is a grid of columns over XY. For every cutting segment the lower
//! envelope of the swept flat disc is evaluated in closed form at a point: the
//! tool centre is within the radius for a parameter interval `[t1, t2]` that
//! follows from one quadratic, and because the tip height is linear in the
//! parameter the envelope is its value at one of the two ends. No cutter
//! positions are sampled along the move.
//!
//! A column keeps one material interval `[zmin, top]`. Where the sweep only
//! covers part of a column, the column is refined into `SUB x SUB` leaves
//! (tile local, released again when the leaves agree), and its height for the
//! mesh and the volume is the mean of the leaves. That is the sub-cell
//! weighting: boundaries are resolved to `cell / SUB` instead of `cell / 2`.
//!
//! The flute limits the reach. A cut that would leave material hanging above
//! the flute is not applied, the material is kept and the result says so.
#[cfg(test)]
mod point;
mod rows;

use millroom_geom::{BoxStock, Cutter, Mesh, Options, Segment, Solid, Tip};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

/// Leaves per column edge. A column is refined only where a sweep boundary crosses it.
const SUB: usize = 8;
const LEAVES: usize = SUB * SUB;
/// Tile edge in columns. Tiles are the unit of parallel work.
const TILE: usize = 64;
const DEFAULT_CELLS: f64 = 1_200_000.0;
const MAX_CELLS: f64 = 2_500_000.0;
const NO_DETAIL: u32 = u32::MAX;
const NO_SHAPE: u32 = u32::MAX;

/// One cutting move prepared for evaluation.
struct Prep {
    x0: f64,
    y0: f64,
    z0: f64,
    x1: f64,
    y1: f64,
    z1: f64,
    r: f64,
    r2: f64,
    dx: f64,
    dy: f64,
    l2: f64,
    len: f64,
    ux: f64,
    uy: f64,
    /// No horizontal travel: the envelope is the disc at constant height range.
    plunge: bool,
    /// Same height at both ends, so the envelope is uniform in the sweep.
    uniform: bool,
    zlow: f64,
    xmin: f64,
    xmax: f64,
    ymin: f64,
    ymax: f64,
    /// Cutting length of the cutter of this move.
    flute: f64,
    /// Cutter shape for non flat tips. Flat cutters keep the closed form sweep.
    shape: u32,
}

impl Prep {
    fn new(s: &Segment) -> Self {
        let (dx, dy) = (s.to[0] - s.from[0], s.to[1] - s.from[1]);
        let l2 = dx * dx + dy * dy;
        let len = l2.sqrt();
        let plunge = l2 < 1e-24;
        let (ux, uy) = if plunge {
            (1.0, 0.0)
        } else {
            (dx / len, dy / len)
        };
        let r = s.radius;
        Prep {
            x0: s.from[0],
            y0: s.from[1],
            z0: s.from[2],
            x1: s.to[0],
            y1: s.to[1],
            z1: s.to[2],
            r,
            r2: r * r,
            dx,
            dy,
            l2,
            len,
            ux,
            uy,
            plunge,
            uniform: plunge || s.from[2] == s.to[2],
            zlow: s.from[2].min(s.to[2]),
            xmin: s.from[0].min(s.to[0]) - r,
            xmax: s.from[0].max(s.to[0]) + r,
            ymin: s.from[1].min(s.to[1]) - r,
            ymax: s.from[1].max(s.to[1]) + r,
            flute: f64::INFINITY,
            shape: NO_SHAPE,
        }
    }

    /// X extent on the line `y` of the points that the cutter covers from the start of the move to
    /// its end. A little smaller than it is, so rounding cannot take a point out of either disc.
    fn x_whole(&self, y: f64) -> Option<(f64, f64)> {
        let r = self.r * (1.0 - 1e-6);
        let half = |cy: f64| {
            let d2 = r * r - (y - cy) * (y - cy);
            (d2 >= 0.0).then(|| d2.sqrt())
        };
        let (a, b) = (half(self.y0)?, half(self.y1)?);
        let (lo, hi) = (
            (self.x0 - a).max(self.x1 - b),
            (self.x0 + a).min(self.x1 + b),
        );
        (lo <= hi).then_some((lo, hi))
    }

    /// X extent of the swept capsule on the line `y`.
    fn x_range(&self, y: f64) -> Option<(f64, f64)> {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for (cx, cy) in [(self.x0, self.y0), (self.x1, self.y1)] {
            let d2 = self.r2 - (y - cy) * (y - cy);
            if d2 >= 0.0 {
                let w = d2.sqrt();
                lo = lo.min(cx - w);
                hi = hi.max(cx + w);
            }
        }
        if !self.plunge {
            let dy0 = y - self.y0;
            let cons = [
                (self.ux, -self.ux * self.x0 + self.uy * dy0, 0.0, self.len),
                (-self.uy, self.uy * self.x0 + self.ux * dy0, -self.r, self.r),
            ];
            let (mut a, mut b) = (f64::NEG_INFINITY, f64::INFINITY);
            let mut empty = false;
            for (k, off, cl, ch) in cons {
                if k.abs() < 1e-12 {
                    if off < cl || off > ch {
                        empty = true;
                    }
                } else {
                    let (p, q) = ((cl - off) / k, (ch - off) / k);
                    a = a.max(p.min(q));
                    b = b.min(p.max(q));
                }
            }
            if !empty && a <= b {
                lo = lo.min(a);
                hi = hi.max(b);
            }
        }
        (lo <= hi).then_some((lo, hi))
    }
}

/// Largest slope used for the cutter profile at its rim, where the sphere is vertical.
const MAX_SLOPE: f64 = 1e12;

/// Profile of a non flat tip: height of the cutting surface above the tip and its slope.
#[derive(Clone, Copy, Debug)]
struct Shape {
    cutter: Cutter,
    /// Sine, cosine and tangent of the cone half angle (tapered ball, vee).
    sin: f64,
    cos: f64,
    tan: f64,
}

impl Shape {
    fn new(cutter: Cutter) -> Self {
        let angle = match cutter.tip {
            Tip::TaperedBall { angle, .. } | Tip::Vee { angle, .. } => angle.to_radians(),
            _ => 0.0,
        };
        let (sin, cos) = angle.sin_cos();
        Shape {
            cutter,
            sin,
            cos,
            tan: angle.tan(),
        }
    }

    fn radius(&self) -> f64 {
        self.cutter.radius()
    }

    fn is_ball(&self) -> bool {
        matches!(self.cutter.tip, Tip::Ball)
    }

    /// Radius that decides how fine the grid must be to resolve the tip.
    fn grid_radius(&self) -> f64 {
        let edge = self.radius();
        let nose = match self.cutter.tip {
            Tip::TaperedBall { tip_radius, .. } if tip_radius < edge / 2.0 => {
                tip_radius.max(edge / 8.0)
            }
            Tip::Vee { tip_radius, .. } => {
                if tip_radius > 0.0 {
                    tip_radius.max(edge / 8.0)
                } else {
                    edge / 4.0
                }
            }
            _ => edge,
        };
        nose.min(edge)
    }
}

fn tip_name(t: &Tip) -> &'static str {
    match t {
        Tip::Flat => "flat endmill",
        Tip::Ball => "ball nose",
        Tip::Bull(_) => "bull nose",
        Tip::TaperedBall { .. } => "tapered ball nose",
        Tip::Vee { .. } => "vee",
        Tip::Profile(_) => "profile",
    }
}

impl Prep {
    /// Distance from `(qx, qy)` to the XY path of the tool centre.
    fn dist(&self, qx: f64, qy: f64) -> f64 {
        let (rx, ry) = (self.x0 - qx, self.y0 - qy);
        if self.plunge {
            return (rx * rx + ry * ry).sqrt();
        }
        let t = (-(rx * self.dx + ry * self.dy) / self.l2).clamp(0.0, 1.0);
        let (ex, ey) = (rx + t * self.dx, ry + t * self.dy);
        (ex * ex + ey * ey).sqrt()
    }
}

struct Grid {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    hx: f64,
    hy: f64,
    nx: usize,
    ny: usize,
    zmin: f64,
    zmax: f64,
    /// Profiles of the non flat cutters, indexed by `Prep::shape`.
    shapes: Vec<Shape>,
}

impl Grid {
    fn xs(&self, i: usize) -> f64 {
        if i >= self.nx {
            self.x1
        } else {
            self.x0 + (self.x1 - self.x0) * i as f64 / self.nx as f64
        }
    }
    fn ys(&self, j: usize) -> f64 {
        if j >= self.ny {
            self.y1
        } else {
            self.y0 + (self.y1 - self.y0) * j as f64 / self.ny as f64
        }
    }
}

enum Leaf {
    Same,
    Cut,
    Blocked,
}

/// Remove `[zl, zh + flute]` from the material `[zmin, top]`.
fn cut_leaf(top: &mut f64, zl: f64, zh: f64, g: &Grid, flute: f64) -> Leaf {
    let reach = zh + flute;
    if reach <= g.zmin || zl >= *top {
        Leaf::Same
    } else if reach >= *top {
        *top = zl.max(g.zmin);
        Leaf::Cut
    } else {
        Leaf::Blocked
    }
}

struct TileState<'a> {
    g: &'a Grid,
    tops: Vec<f64>,
    /// Highest leaf of each column.
    caps: Vec<f64>,
    det: Vec<u32>,
    /// Leaves of the columns that are not flat.
    pool: Vec<[f64; LEAVES]>,
    free: Vec<u32>,
    blocked: u64,
}

impl TileState<'_> {
    /// Keeps the leaves of a column that changed: as one height when they agree.
    #[inline(always)]
    fn store(&mut self, c: usize, leaves: &[f64; LEAVES]) {
        let first = leaves[0];
        let d = self.det[c];
        if leaves.iter().all(|v| *v == first) {
            self.tops[c] = first;
            self.caps[c] = first;
            if d != NO_DETAIL {
                self.det[c] = NO_DETAIL;
                self.free.push(d);
            }
            return;
        }
        self.caps[c] = leaves.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if d != NO_DETAIL {
            self.pool[d as usize] = *leaves;
        } else if let Some(k) = self.free.pop() {
            self.pool[k as usize] = *leaves;
            self.det[c] = k;
        } else {
            self.det[c] = self.pool.len() as u32;
            self.pool.push(*leaves);
        }
    }

    #[inline(always)]
    fn leaves(&self, c: usize) -> [f64; LEAVES] {
        match self.det[c] {
            NO_DETAIL => [self.tops[c]; LEAVES],
            d => self.pool[d as usize],
        }
    }

    fn uniform(&mut self, c: usize, zl: f64, zh: f64, flute: f64) -> bool {
        let g = self.g;
        if self.caps[c] <= zl {
            return false;
        }
        if self.det[c] == NO_DETAIL {
            match cut_leaf(&mut self.tops[c], zl, zh, g, flute) {
                Leaf::Cut => {
                    self.caps[c] = self.tops[c];
                    true
                }
                Leaf::Blocked => {
                    self.blocked += LEAVES as u64;
                    false
                }
                Leaf::Same => false,
            }
        } else {
            let mut leaves = self.leaves(c);
            let mut changed = false;
            for t in leaves.iter_mut() {
                match cut_leaf(t, zl, zh, g, flute) {
                    Leaf::Cut => changed = true,
                    Leaf::Blocked => self.blocked += 1,
                    Leaf::Same => {}
                }
            }
            if changed {
                self.store(c, &leaves);
            }
            changed
        }
    }

    /// A cell under the edge of a flat cutter, or under a sloped move of one.
    #[inline(always)]
    fn generic(
        &mut self,
        c: usize,
        i: usize,
        j: usize,
        p: &Prep,
        rows: &[Option<(f64, f64)>; SUB],
    ) -> bool {
        let g = self.g;
        if self.caps[c] <= p.zlow {
            return false;
        }
        let (xa, ya) = (g.xs(i), g.ys(j));
        let (sx, sy) = (
            (g.xs(i + 1) - xa) / SUB as f64,
            (g.ys(j + 1) - ya) / SUB as f64,
        );
        if !p.uniform {
            // The leaves lie well within half a diagonal of the middle of the cell.
            let half = 0.5 * SUB as f64 * (sx * sx + sy * sy).sqrt();
            if p.dist(xa + 0.5 * SUB as f64 * sx, ya + 0.5 * SUB as f64 * sy) > p.r + half {
                return false;
            }
        }
        let mut local = self.leaves(c);
        let (changed, blocked) = if p.uniform {
            let (mut changed, mut blocked) = (false, 0u64);
            let (zl, zh) = (p.zlow, p.z0.max(p.z1));
            for (b, row) in rows.iter().enumerate() {
                // The leaves inside are one interval of the row.
                let Some((lo, hi)) = row else { continue };
                let a0 = floor_idx(((lo - xa) / sx - 0.5).ceil(), 0, SUB);
                let a1 = floor_idx(((hi - xa) / sx - 0.5).floor() + 1.0, 0, SUB);
                for a in a0..a1 {
                    match cut_leaf(&mut local[b * SUB + a], zl, zh, g, p.flute) {
                        Leaf::Cut => changed = true,
                        Leaf::Blocked => blocked += 1,
                        Leaf::Same => {}
                    }
                }
            }
            (changed, blocked)
        } else {
            let qx: [f64; SUB] = std::array::from_fn(|a| xa + (a as f64 + 0.5) * sx);
            let (mut zl, mut zh) = ([0.0; LEAVES], [0.0; LEAVES]);
            for b in 0..SUB {
                let qy = ya + (b as f64 + 0.5) * sy;
                rows::flat(p, &qx, qy, &mut zl[b * SUB..], &mut zh[b * SUB..]);
            }
            rows::cut(&mut local, &zl, &zh, f64::NEG_INFINITY, p.flute, g.zmin)
        };
        self.blocked += blocked;
        if changed {
            self.store(c, &local);
        }
        changed
    }

    /// The cells `i0..i1` of a row under a shaped tip. Cells fully inside the sweep whose five
    /// samples agree on being below (or above) the material are one smooth patch and take one
    /// value; every other cell is evaluated leaf by leaf, each leaf with its own height.
    #[inline(always)]
    fn shaped_row(
        &mut self,
        row: usize,
        (ci0, i0, i1): (usize, usize, usize),
        j: usize,
        p: &Prep,
        sh: &Shape,
        w: &mut Row,
    ) -> bool {
        let g = self.g;
        let n = i1 - i0;
        let (ya, yb) = (g.ys(j), g.ys(j + 1));
        let cy = 0.5 * (ya + yb);
        let xs = &w.xs[i0 - ci0..][..n + 1];
        let caps = &self.caps[row + i0 - ci0..][..n];
        // Cells that the tip may reach below what is left there.
        let (mid, near) = (&mut w.mid[..n], &mut w.near[..n]);
        for k in 0..n {
            mid[k] = 0.5 * (xs[k] + xs[k + 1]);
        }
        rows::dist(p, mid, cy, near);
        for k in 0..n {
            let (x, y) = (xs[k + 1] - xs[k], yb - ya);
            let half = 0.5 * (x * x + y * y).sqrt();
            let d = near[k] - half;
            w.out[k] = d > p.r;
            near[k] = d.max(0.0);
        }
        let low = &mut w.low[..n];
        rows::profile(sh, near, low);
        let need = &mut w.need[..n];
        for k in 0..n {
            need[k] = !(w.out[k] | (caps[k] <= p.zlow) | (caps[k] <= p.zlow + low[k]));
        }
        let Some(a) = need.iter().position(|v| *v) else {
            return false;
        };
        let b = need.iter().rposition(|v| *v).map_or(a, |k| k + 1);
        // Heights in the middle of those cells and along both of their edges.
        rows::shaped(p, sh, &mid[a..b], cy, &mut w.zc[a..], &mut w.zh[a..]);
        let (from, to) = (i0 - ci0 + a, i0 - ci0 + b + 1);
        let below = w.edge(p, sh, ya, j, from, to);
        let above = w.edge(p, sh, yb, j + 1, from, to);
        // A cell inside the sweep has a continuous surface: five samples (corners and centre)
        // describe it as a bilinear patch plus a bump that is exact at the centre.
        let inside = p.r * (1.0 - 1e-9);
        let mut changed = false;
        for k in (a..b).filter(|k| w.need[*k]) {
            let (c, x) = (row + i0 - ci0 + k, i0 - ci0 + k);
            let (e0, e1) = (&w.edges[below], &w.edges[above]);
            let far = [e0.dist[x], e0.dist[x + 1], e1.dist[x], e1.dist[x + 1]];
            let f = [e0.z[x], e0.z[x + 1], e1.z[x], e1.z[x + 1]];
            let (zc, zh) = (w.zc[k], w.zh[k]);
            let whole = far.iter().all(|d| *d <= inside)
                && zc != rows::MISS
                && f.iter().all(|z| *z != rows::MISS);
            let mut zl = [0.0; LEAVES];
            let mut high = [zh; LEAVES];
            if whole {
                let lo = f.iter().copied().fold(zc, f64::min);
                let hi = f.iter().copied().fold(zc, f64::max);
                if self.det[c] == NO_DETAIL {
                    let top = self.tops[c];
                    if lo >= top {
                        continue;
                    }
                    if hi <= top {
                        changed |= self.uniform(c, zc, zh, p.flute);
                        continue;
                    }
                }
                let bump = zc - 0.25 * (f[0] + f[1] + f[2] + f[3]);
                rows::patch(&f, bump, &mut zl);
            } else {
                let (xa, sx) = (w.xs[x], (w.xs[x + 1] - w.xs[x]) / SUB as f64);
                let sy = (yb - ya) / SUB as f64;
                let qx: [f64; SUB] = std::array::from_fn(|a| xa + (a as f64 + 0.5) * sx);
                for b in 0..SUB {
                    let qy = ya + (b as f64 + 0.5) * sy;
                    let at = b * SUB;
                    rows::shaped(p, sh, &qx, qy, &mut zl[at..], &mut high[at..]);
                }
            }
            let mut local = self.leaves(c);
            let (cut, blocked) = rows::cut(&mut local, &zl, &high, p.zlow, p.flute, g.zmin);
            self.blocked += blocked;
            if cut {
                self.store(c, &local);
                changed = true;
            }
        }
        changed
    }

    fn height(&self, c: usize) -> f64 {
        if self.det[c] == NO_DETAIL {
            self.tops[c]
        } else {
            let sum: f64 = self.pool[self.det[c] as usize]
                .iter()
                .map(|t| t - self.g.zmin)
                .sum();
            self.g.zmin + sum / LEAVES as f64
        }
    }
}

/// Heights of one move along a line of cell corners.
struct Edge {
    /// Move, line and the corners `from..to` that are filled in.
    key: (u32, usize, usize, usize),
    dist: [f64; TILE + 1],
    z: [f64; TILE + 1],
}

/// Working values for one row of cells of a tile.
struct Row {
    /// X of the cell edges of the tile.
    xs: [f64; TILE + 1],
    id: u32,
    mid: [f64; TILE],
    near: [f64; TILE],
    low: [f64; TILE],
    out: [bool; TILE],
    need: [bool; TILE],
    zc: [f64; TILE],
    zh: [f64; TILE],
    /// The lines below and above: a line is used again for the next row.
    edges: [Edge; 2],
}

impl Row {
    fn new(g: &Grid, ci0: usize) -> Row {
        let edge = || Edge {
            key: (u32::MAX, 0, 0, 0),
            dist: [0.0; TILE + 1],
            z: [0.0; TILE + 1],
        };
        Row {
            xs: std::array::from_fn(|k| g.xs(ci0 + k)),
            id: 0,
            mid: [0.0; TILE],
            near: [0.0; TILE],
            low: [0.0; TILE],
            out: [false; TILE],
            need: [false; TILE],
            zc: [0.0; TILE],
            zh: [0.0; TILE],
            edges: [edge(), edge()],
        }
    }

    /// Fills in the corners `from..to` of line `j`, unless they are there. Returns the place.
    #[inline(always)]
    fn edge(&mut self, p: &Prep, sh: &Shape, y: f64, j: usize, from: usize, to: usize) -> usize {
        let e = &mut self.edges[j % 2];
        let (id, line, a, b) = e.key;
        if id != self.id || line != j || a > from || b < to {
            e.key = (self.id, j, from, to);
            let xs = &self.xs[from..to];
            let mut high = [0.0; TILE + 1];
            rows::dist(p, xs, y, &mut e.dist[from..to]);
            rows::shaped(p, sh, xs, y, &mut e.z[from..to], &mut high);
        }
        j % 2
    }
}

struct TileOut {
    heights: Vec<f64>,
    blocked: u64,
}

fn floor_idx(v: f64, lo: usize, hi: usize) -> usize {
    if v.is_nan() || v <= lo as f64 {
        lo
    } else if v >= hi as f64 {
        hi
    } else {
        v.floor() as usize
    }
}

fn ceil_idx(v: f64, lo: usize, hi: usize) -> usize {
    floor_idx(v.ceil(), lo, hi)
}

#[allow(clippy::too_many_arguments)]
fn process_tile(
    g: &Grid,
    preps: &[Prep],
    ids: &[u32],
    cut_flags: &[AtomicU8],
    ci0: usize,
    ci1: usize,
    cj0: usize,
    cj1: usize,
) -> TileOut {
    #[cfg(target_arch = "x86_64")]
    {
        /// The same code in wider lanes: the same operations, so the same bits.
        #[target_feature(enable = "avx2")]
        #[allow(clippy::too_many_arguments)]
        fn wide(
            g: &Grid,
            preps: &[Prep],
            ids: &[u32],
            cut_flags: &[AtomicU8],
            ci0: usize,
            ci1: usize,
            cj0: usize,
            cj1: usize,
        ) -> TileOut {
            tile(g, preps, ids, cut_flags, ci0, ci1, cj0, cj1)
        }
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has AVX2.
            return unsafe { wide(g, preps, ids, cut_flags, ci0, ci1, cj0, cj1) };
        }
    }
    tile(g, preps, ids, cut_flags, ci0, ci1, cj0, cj1)
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn tile(
    g: &Grid,
    preps: &[Prep],
    ids: &[u32],
    cut_flags: &[AtomicU8],
    ci0: usize,
    ci1: usize,
    cj0: usize,
    cj1: usize,
) -> TileOut {
    let tw = ci1 - ci0;
    let n = tw * (cj1 - cj0);
    let mut st = TileState {
        g,
        tops: vec![g.zmax; n],
        caps: vec![g.zmax; n],
        det: vec![NO_DETAIL; n],
        pool: Vec::new(),
        free: Vec::new(),
        blocked: 0,
    };
    let mut work = Row::new(g, ci0);
    for &id in ids {
        let p = &preps[id as usize];
        work.id = id;
        let j_lo = floor_idx((p.ymin - g.y0) / g.hy, cj0, cj1);
        let j_hi = ceil_idx((p.ymax - g.y0) / g.hy, cj0, cj1);
        let mut changed = false;
        for j in j_lo..j_hi {
            let (ya, yb) = (g.ys(j), g.ys(j + 1));
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for y in [ya, yb, p.y0.clamp(ya, yb), p.y1.clamp(ya, yb)] {
                if let Some((l, h)) = p.x_range(y) {
                    lo = lo.min(l);
                    hi = hi.max(h);
                }
            }
            if lo > hi {
                continue;
            }
            let i0 = floor_idx((lo - g.x0) / g.hx - 1.0, ci0, ci1);
            let i1 = ceil_idx((hi - g.x0) / g.hx + 1.0, ci0, ci1);
            let row = (j - cj0) * tw;
            if p.shape != NO_SHAPE {
                if i0 < i1 {
                    let sh = &g.shapes[p.shape as usize];
                    changed |= st.shaped_row(row, (ci0, i0, i1), j, p, sh, &mut work);
                }
                continue;
            }
            // Cells whose four corners are inside the (convex) sweep.
            let (mut il, mut ih) = (i1, i1);
            let (mut zl, mut zh) = (p.zlow, p.z0.max(p.z1));
            let inside = if p.uniform {
                p.x_range(ya).zip(p.x_range(yb))
            } else {
                // Under the cutter during the whole sloped move: the leaves take both ends of it.
                let end = p.z0 + (p.z1 - p.z0);
                (zl, zh) = (p.z0.min(end), p.z0.max(end));
                p.x_whole(ya).zip(p.x_whole(yb))
            };
            if let Some((a, b)) = inside {
                let (ilo, ihi) = (a.0.max(b.0), a.1.min(b.1));
                if ilo < ihi {
                    il = ceil_idx((ilo - g.x0) / g.hx, i0, i1);
                    ih = floor_idx((ihi - g.x0) / g.hx, i0, i1);
                    if ih <= il {
                        il = i1;
                        ih = i1;
                    }
                }
            }
            let mut rows = [None; SUB];
            if p.uniform {
                let sy = (yb - ya) / SUB as f64;
                for (b, r) in rows.iter_mut().enumerate() {
                    *r = p.x_range(ya + (b as f64 + 0.5) * sy);
                }
            }
            for i in i0..il.min(i1) {
                changed |= st.generic(row + i - ci0, i, j, p, &rows);
            }
            if il < ih {
                for c in row + il - ci0..row + ih - ci0 {
                    // `zl` can be a rounding below the stated depth: a cell at that depth is done.
                    changed |= st.caps[c] > p.zlow && st.uniform(c, zl, zh, p.flute);
                }
            }
            for i in ih.max(il).max(i0)..i1 {
                changed |= st.generic(row + i - ci0, i, j, p, &rows);
            }
        }
        if changed {
            cut_flags[id as usize].store(1, Ordering::Relaxed);
        }
    }
    let heights = (0..n).map(|c| st.height(c)).collect();
    TileOut {
        heights,
        blocked: st.blocked,
    }
}

#[derive(Default)]
struct Mix(u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(*b as u64);
        }
    }
    fn write_u32(&mut self, v: u32) {
        self.write_u64(v as u64);
    }
    fn write_u64(&mut self, v: u64) {
        let h = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
        self.0 = h ^ (h >> 29);
    }
}

struct MeshBuilder {
    mesh: Mesh,
    map: HashMap<(u32, u32, u64), u32, BuildHasherDefault<Mix>>,
}

impl MeshBuilder {
    fn vertex(&mut self, g: &Grid, i: usize, j: usize, z: f64) -> u32 {
        let key = (i as u32, j as u32, z.to_bits());
        if let Some(v) = self.map.get(&key) {
            return *v;
        }
        let id = (self.mesh.positions.len() / 3) as u32;
        self.mesh.positions.extend([g.xs(i), g.ys(j), z]);
        self.map.insert(key, id);
        id
    }

    /// A planar convex loop, counter-clockwise seen from outside.
    fn poly(&mut self, pts: &[u32]) {
        if pts.len() < 3 {
            return;
        }
        if pts.len() == 3 {
            self.mesh.indices.extend_from_slice(pts);
            return;
        }
        if pts.len() == 4 {
            self.mesh
                .indices
                .extend([pts[0], pts[1], pts[2], pts[0], pts[2], pts[3]]);
            return;
        }
        let mut c = [0.0; 3];
        for &p in pts {
            for (k, ck) in c.iter_mut().enumerate() {
                *ck += self.mesh.positions[p as usize * 3 + k];
            }
        }
        for ck in c.iter_mut() {
            *ck /= pts.len() as f64;
        }
        let id = (self.mesh.positions.len() / 3) as u32;
        self.mesh.positions.extend(c);
        for k in 0..pts.len() {
            self.mesh
                .indices
                .extend([id, pts[k], pts[(k + 1) % pts.len()]]);
        }
    }
}

fn perimeter(i0: usize, i1: usize, j0: usize, j1: usize) -> Vec<(usize, usize)> {
    let mut v = Vec::with_capacity(2 * (i1 - i0 + j1 - j0));
    v.extend((i0..i1).map(|i| (i, j0)));
    v.extend((j0..j1).map(|j| (i1, j)));
    v.extend((i0 + 1..=i1).rev().map(|i| (i, j1)));
    v.extend((j0 + 1..=j1).rev().map(|j| (i0, j)));
    v
}

fn build_mesh(g: &Grid, h: &[f64]) -> Result<Mesh, String> {
    let (nx, ny, zmin) = (g.nx, g.ny, g.zmin);
    let at = |i: isize, j: isize| -> f64 {
        if i < 0 || j < 0 || i >= nx as isize || j >= ny as isize {
            zmin
        } else {
            h[j as usize * nx + i as usize]
        }
    };
    let solid = |i: usize, j: usize| h[j * nx + i] > zmin;
    let mut mb = MeshBuilder {
        mesh: Mesh::default(),
        map: HashMap::default(),
    };
    // Greedy rectangles for the top (equal height) and the bottom (all solid columns).
    for top in [true, false] {
        let mut seen = vec![false; nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                if seen[j * nx + i] || !solid(i, j) {
                    continue;
                }
                let key = h[j * nx + i].to_bits();
                let same = |ii: usize, jj: usize, seen: &[bool]| {
                    !seen[jj * nx + ii]
                        && solid(ii, jj)
                        && (!top || h[jj * nx + ii].to_bits() == key)
                };
                let mut w = 1;
                while i + w < nx && same(i + w, j, &seen) {
                    w += 1;
                }
                let mut d = 1;
                'grow: while j + d < ny {
                    for ii in i..i + w {
                        if !same(ii, j + d, &seen) {
                            break 'grow;
                        }
                    }
                    d += 1;
                }
                for jj in j..j + d {
                    for ii in i..i + w {
                        seen[jj * nx + ii] = true;
                    }
                }
                let z = if top { h[j * nx + i] } else { zmin };
                let mut loop_pts: Vec<u32> = perimeter(i, i + w, j, j + d)
                    .into_iter()
                    .map(|(a, b)| mb.vertex(g, a, b, z))
                    .collect();
                if !top {
                    loop_pts.reverse();
                }
                mb.poly(&loop_pts);
            }
        }
    }
    // Heights found on the vertical line through grid vertex (i, j) strictly inside (lo, hi).
    let breaks = |i: usize, j: usize, lo: f64, hi: f64| -> Vec<f64> {
        let (i, j) = (i as isize, j as isize);
        let mut v: Vec<f64> = [(i - 1, j - 1), (i, j - 1), (i - 1, j), (i, j)]
            .iter()
            .map(|&(a, b)| at(a, b))
            .filter(|z| *z > lo && *z < hi)
            .collect();
        v.sort_by(|a, b| a.total_cmp(b));
        v.dedup();
        v
    };
    // Walls on lines of constant x (vertical = true) or constant y.
    for vertical in [true, false] {
        let (lines, span) = if vertical { (nx + 1, ny) } else { (ny + 1, nx) };
        for line in 0..lines {
            // (lo, hi, low_side_is_higher) of the cell edge k along the line.
            let edge = |k: usize| -> Option<(f64, f64, bool)> {
                let (a, b) = if vertical {
                    (
                        at(line as isize - 1, k as isize),
                        at(line as isize, k as isize),
                    )
                } else {
                    (
                        at(k as isize, line as isize - 1),
                        at(k as isize, line as isize),
                    )
                };
                (a != b).then(|| (a.min(b), a.max(b), a > b))
            };
            let mut k = 0;
            while k < span {
                let Some(e) = edge(k) else {
                    k += 1;
                    continue;
                };
                let mut end = k + 1;
                while end < span
                    && edge(end).is_some_and(|f| f.0 == e.0 && f.1 == e.1 && f.2 == e.2)
                {
                    end += 1;
                }
                let (lo, hi, low_higher) = e;
                let pos = |t: usize| if vertical { (line, t) } else { (t, line) };
                let mut pts: Vec<u32> = Vec::new();
                for t in k..=end {
                    let (a, b) = pos(t);
                    pts.push(mb.vertex(g, a, b, lo));
                }
                let (a, b) = pos(end);
                for z in breaks(a, b, lo, hi) {
                    pts.push(mb.vertex(g, a, b, z));
                }
                for t in (k..=end).rev() {
                    let (a, b) = pos(t);
                    pts.push(mb.vertex(g, a, b, hi));
                }
                let (a, b) = pos(k);
                for z in breaks(a, b, lo, hi).into_iter().rev() {
                    pts.push(mb.vertex(g, a, b, z));
                }
                // Standard order faces +x (vertical lines) or -y (horizontal lines).
                let standard = if vertical { low_higher } else { !low_higher };
                if !standard {
                    pts.reverse();
                }
                mb.poly(&pts);
                if mb.mesh.positions.len() / 3 >= u32::MAX as usize - 8 {
                    return Err("mesh exceeds the 32 bit index range".into());
                }
                k = end;
            }
        }
    }
    Ok(mb.mesh)
}

/// One tool table for `simulate_tools`.
struct Tools<'a> {
    cutters: &'a [Cutter],
    shank: &'a [f64],
    ids: &'a [u16],
}

pub fn simulate(
    stock: &BoxStock,
    moves: &[Segment],
    flute: f64,
    options: &Options,
) -> Result<Solid, String> {
    run_engine(stock, moves, flute, None, options)
}

/// Remaining stock with real cutter shapes. `cutters[ids[i]]` cuts `moves[i]`; the radius and the
/// flute come from the cutter (`Segment::radius` is ignored). The shank is only reported.
pub fn simulate_tools(
    stock: &BoxStock,
    moves: &[Segment],
    cutters: &[Cutter],
    shank_radius: &[f64],
    ids: &[u16],
    options: &Options,
) -> Result<Solid, String> {
    if ids.len() != moves.len() {
        return Err(format!(
            "{} tool ids for {} moves: one id per move is required",
            ids.len(),
            moves.len()
        ));
    }
    if shank_radius.len() != cutters.len() {
        return Err(format!(
            "{} shank radii for {} cutters",
            shank_radius.len(),
            cutters.len()
        ));
    }
    if let Some(bad) = ids.iter().find(|id| **id as usize >= cutters.len()) {
        return Err(format!(
            "tool id {bad} is not in the tool table of {} cutters",
            cutters.len()
        ));
    }
    for (n, c) in cutters.iter().enumerate() {
        let edge = c.radius();
        let ok = c.diameter.is_finite()
            && c.diameter > 0.0
            && c.flute.is_finite()
            && c.flute > 0.0
            && match c.tip {
                Tip::Flat | Tip::Ball => true,
                Tip::Profile(_) => false,
                Tip::Bull(r) => r.is_finite() && r > 0.0 && r <= edge * (1.0 + 1e-9),
                Tip::TaperedBall { tip_radius, angle } => {
                    tip_radius.is_finite()
                        && tip_radius > 0.0
                        && tip_radius < edge
                        && angle.is_finite()
                        && angle > 0.0
                        && angle < 90.0
                }
                Tip::Vee { tip_radius, angle } => {
                    tip_radius.is_finite()
                        && tip_radius >= 0.0
                        && tip_radius < edge
                        && angle.is_finite()
                        && angle > 0.0
                        && angle < 90.0
                }
            };
        if !ok {
            return Err(format!(
                "cutter {n} is not valid (diameter, flute and tip numbers must be finite and positive): {c:?}"
            ));
        }
        if !(shank_radius[n].is_finite() && shank_radius[n] >= 0.0) {
            return Err(format!(
                "shank radius of cutter {n} must be finite and >= 0"
            ));
        }
    }
    let tools = Tools {
        cutters,
        shank: shank_radius,
        ids,
    };
    run_engine(stock, moves, f64::NAN, Some(&tools), options)
}

fn run_engine(
    stock: &BoxStock,
    moves: &[Segment],
    flute: f64,
    tools: Option<&Tools>,
    options: &Options,
) -> Result<Solid, String> {
    let (lo, hi) = (stock.min, stock.max);
    if lo.iter().chain(hi.iter()).any(|v| !v.is_finite()) || (0..3).any(|k| hi[k] <= lo[k]) {
        return Err("stock box is empty or not finite".into());
    }
    let mut limitations = Vec::new();
    let flute_eff = if tools.is_some() {
        f64::INFINITY
    } else if flute.is_finite() && flute > 0.0 {
        flute
    } else {
        limitations.push(
            "Flute length is missing or not positive: the cutter reach is treated as unlimited."
                .to_string(),
        );
        f64::INFINITY
    };
    // Prepare the cutting moves that can touch the stock.
    let mut preps: Vec<Prep> = Vec::new();
    let (mut bad, mut a_moves) = (0usize, 0usize);
    // Index of the profile of each cutter in the table (`NO_SHAPE` for flat tips).
    let mut shape_table: Vec<Shape> = Vec::new();
    let shapes: Vec<u32> = tools
        .map(|t| {
            t.cutters
                .iter()
                .map(|c| {
                    if c.tip == Tip::Flat {
                        NO_SHAPE
                    } else {
                        shape_table.push(Shape::new(*c));
                        (shape_table.len() - 1) as u32
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let mut used = vec![false; tools.map_or(0, |t| t.cutters.len())];
    for (mi, s) in moves.iter().enumerate().filter(|(_, s)| !s.rapid) {
        let tool = tools.map(|t| t.ids[mi] as usize);
        let radius = match (tools, tool) {
            (Some(t), Some(k)) => t.cutters[k].radius(),
            _ => s.radius,
        };
        let finite = s.from.iter().chain(s.to.iter()).all(|v| v.is_finite())
            && radius.is_finite()
            && radius > 0.0;
        if !finite {
            bad += 1;
            continue;
        }
        if s.a0 != s.a1 {
            a_moves += 1;
        }
        let mut p = match tool {
            Some(_) => Prep::new(&Segment { radius, ..*s }),
            None => Prep::new(s),
        };
        p.flute = flute_eff;
        if let (Some(t), Some(k)) = (tools, tool) {
            p.flute = t.cutters[k].flute;
            if shapes[k] != NO_SHAPE {
                p.shape = shapes[k];
                p.uniform = false;
            }
        }
        let reach = p.z0.max(p.z1) + p.flute;
        if p.zlow >= hi[2]
            || reach <= lo[2]
            || p.xmax <= lo[0]
            || p.xmin >= hi[0]
            || p.ymax <= lo[1]
            || p.ymin >= hi[1]
        {
            continue;
        }
        if let Some(k) = tool {
            used[k] = true;
        }
        preps.push(p);
    }
    if bad > 0 {
        limitations.push(format!(
            "{bad} cutting moves with a missing or non-positive cutter radius or a non-finite coordinate were ignored."
        ));
    }
    if a_moves > 0 {
        limitations.push(format!(
            "{a_moves} moves change A; the A axis is ignored and the cutter is treated as vertical."
        ));
    }

    // Grid from stock size, smallest cutter radius and the cell budget.
    let (sx, sy) = (hi[0] - lo[0], hi[1] - lo[1]);
    let r_min = preps
        .iter()
        .map(|p| match p.shape {
            NO_SHAPE => p.r,
            k => shape_table[k as usize].grid_radius(),
        })
        .fold(f64::INFINITY, f64::min);
    let budget_h = (sx * sy / DEFAULT_CELLS).sqrt();
    let mut h = match options.grid_mm {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => {
            if r_min.is_finite() {
                budget_h.max(r_min / 16.0)
            } else {
                budget_h
            }
        }
    };
    let cells = |h: f64| (sx / h).ceil().max(1.0) * (sy / h).ceil().max(1.0);
    if cells(h) > MAX_CELLS {
        let coarse = (sx * sy / MAX_CELLS).sqrt() * 1.0001;
        limitations.push(format!(
            "Requested grid {h:.4} mm needs more than {MAX_CELLS:.0} columns; {coarse:.4} mm was used."
        ));
        h = coarse;
    }
    let nx = (sx / h).ceil().max(1.0) as usize;
    let ny = (sy / h).ceil().max(1.0) as usize;
    let g = Grid {
        x0: lo[0],
        y0: lo[1],
        x1: hi[0],
        y1: hi[1],
        hx: sx / nx as f64,
        hy: sy / ny as f64,
        nx,
        ny,
        zmin: lo[2],
        zmax: hi[2],
        shapes: shape_table,
    };

    // Bin the moves into tiles, in move order.
    let (tx, ty) = (nx.div_ceil(TILE), ny.div_ceil(TILE));
    let mut bins: Vec<Vec<u32>> = vec![Vec::new(); tx * ty];
    for (id, p) in preps.iter().enumerate() {
        let i0 = floor_idx((p.xmin - g.x0) / g.hx, 0, nx);
        let i1 = ceil_idx((p.xmax - g.x0) / g.hx, 0, nx);
        let j0 = floor_idx((p.ymin - g.y0) / g.hy, 0, ny);
        let j1 = ceil_idx((p.ymax - g.y0) / g.hy, 0, ny);
        if i1 <= i0 || j1 <= j0 {
            continue;
        }
        for tj in j0 / TILE..=(j1 - 1) / TILE {
            for ti in i0 / TILE..=(i1 - 1) / TILE {
                bins[tj * tx + ti].push(id as u32);
            }
        }
    }
    let flags: Vec<AtomicU8> = (0..preps.len()).map(|_| AtomicU8::new(0)).collect();
    let next = AtomicUsize::new(0);
    let workers = options.threads.max(1).min(tx * ty);
    let run = || -> Vec<(usize, TileOut)> {
        let mut out = Vec::new();
        loop {
            let t = next.fetch_add(1, Ordering::Relaxed);
            if t >= tx * ty {
                return out;
            }
            let (ti, tj) = (t % tx, t / tx);
            let (ci0, cj0) = (ti * TILE, tj * TILE);
            let o = process_tile(
                &g,
                &preps,
                &bins[t],
                &flags,
                ci0,
                (ci0 + TILE).min(nx),
                cj0,
                (cj0 + TILE).min(ny),
            );
            out.push((t, o));
        }
    };
    let batches: Vec<Vec<(usize, TileOut)>> = if workers <= 1 {
        vec![run()]
    } else {
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers).map(|_| s.spawn(run)).collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .map_err(|_| "heightfield worker panicked".to_string())
                })
                .collect::<Result<Vec<_>, String>>()
        })?
    };
    let mut heights = vec![g.zmax; nx * ny];
    let mut blocked = 0u64;
    for (t, o) in batches.into_iter().flatten() {
        let (ti, tj) = (t % tx, t / tx);
        let (ci0, cj0) = (ti * TILE, tj * TILE);
        let tw = (ci0 + TILE).min(nx) - ci0;
        for (c, v) in o.heights.iter().enumerate() {
            heights[(cj0 + c / tw) * nx + ci0 + c % tw] = *v;
        }
        blocked += o.blocked;
    }
    let cuts = flags
        .iter()
        .filter(|f| f.load(Ordering::Relaxed) != 0)
        .count();

    // Volume in a fixed summation order, independent of threads.
    let mut volume = 0.0;
    for j in 0..ny {
        let row: f64 = (0..nx).map(|i| heights[j * nx + i] - g.zmin).sum();
        volume += row * g.hx * g.hy;
    }
    let mesh = build_mesh(&g, &heights)?;

    let mut tips = String::from("flat endmill");
    if let Some(t) = tools {
        let mut names: Vec<&str> = Vec::new();
        for (k, c) in t.cutters.iter().enumerate().filter(|(k, _)| used[*k]) {
            let _ = k;
            let n = tip_name(&c.tip);
            if !names.contains(&n) {
                names.push(n);
            }
        }
        if !names.is_empty() {
            tips = names.join(" + ");
        }
        let shank = t
            .cutters
            .iter()
            .enumerate()
            .filter(|(k, _)| used[*k])
            .map(|(k, _)| t.shank[k])
            .fold(0.0, f64::max);
        if blocked > 0 {
            limitations.push(format!(
                "About {} column cuts reach deeper than the flute of the cutter in use allows. The material above the flute was kept, so the remaining stock there is an upper bound (the shank would collide on a real machine).",
                blocked / LEAVES as u64
            ));
        }
        limitations.push(format!(
            "The shank is assumed to be a cylinder of shank radius {shank:.3} mm (largest of the cutters used) above the flute; the flute reach is the only collision rule, so blocked material was kept and anything the shank would hit beyond that is not modelled."
        ));
    } else if blocked > 0 {
        limitations.push(format!(
            "About {} column cuts reach deeper than the {:.3} mm flute allows. The material above the flute was kept, so the remaining stock there is an upper bound (the shank would collide on a real machine).",
            blocked / LEAVES as u64,
            flute
        ));
    }
    limitations.push(format!(
        "Z columns on a {:.4} mm grid ({nx} x {ny}), {tips}, vertical spindle; boundaries are resolved with {SUB} x {SUB} sub-cell samples, so edges are accurate to about {:.4} mm. Undercuts are not represented and the cutter body above the flute is not modelled.",
        g.hx.max(g.hy),
        g.hx.max(g.hy) / (2.0 * SUB as f64)
    ));
    Ok(Solid {
        mesh,
        remaining_volume: volume,
        resolution: Some(g.hx.max(g.hy)),
        cuts,
        limitations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const FP_A: u64 = 0x6957b8efc58f1b4f;
    const FP_B: u64 = 0xcc159dd293c5ce8f;
    use std::f64::consts::PI;

    fn stock() -> BoxStock {
        BoxStock {
            min: [0.0, 0.0, 0.0],
            max: [40.0, 30.0, 10.0],
        }
    }
    const V0: f64 = 40.0 * 30.0 * 10.0;

    fn seg(from: [f64; 3], to: [f64; 3], radius: f64) -> Segment {
        Segment {
            line: 1,
            rapid: false,
            from,
            to,
            a0: 0.0,
            a1: 0.0,
            radius,
        }
    }

    fn run(moves: &[Segment], flute: f64, grid: f64, threads: usize) -> Solid {
        simulate(
            &stock(),
            moves,
            flute,
            &Options {
                grid_mm: Some(grid),
                threads,
            },
        )
        .unwrap()
    }

    fn check_mesh(s: &Solid) {
        if s.remaining_volume > 0.0 {
            assert!(s.mesh.is_closed(), "mesh must be closed");
            let rel = (s.mesh.volume() - s.remaining_volume).abs() / s.remaining_volume;
            assert!(rel < 1e-9, "mesh volume differs by {rel}");
        }
    }

    /// The end of a ramp can round to just below its stated depth. A floor that is there stays as it is.
    #[test]
    fn short_ramp_leaves_a_floor_at_its_depth() {
        let (top, floor) = (6.0, 1.1);
        assert!(top + (floor - top) < floor);
        let moves = [
            seg([10.0, 15.0, floor], [30.0, 15.0, floor], 3.0),
            seg([20.0, 15.0, top], [20.001, 15.0, floor], 3.0),
        ];
        let s = run(&moves, 50.0, 0.25, 1);
        assert_eq!(s.mesh, run(&moves[..1], 50.0, 0.25, 1).mesh);
    }

    /// Slot, not aligned to the grid.
    fn slot() -> (Vec<Segment>, f64) {
        let m = vec![seg([10.3, 15.137, 6.0], [30.6, 15.137, 6.0], 2.0)];
        let len: f64 = 30.6 - 10.3;
        (m, (len * 4.0 + PI * 4.0) * 4.0)
    }

    #[test]
    fn slot_volume_and_convergence() {
        let (m, removed) = slot();
        let mut errs = Vec::new();
        for h in [0.4, 0.2, 0.1, 0.05] {
            let s = run(&m, 20.0, h, 2);
            check_mesh(&s);
            let err = (V0 - removed - s.remaining_volume).abs();
            println!("slot grid {h}: error {err:.5} mm3 of {removed:.2} removed");
            errs.push(err);
        }
        assert!(errs[3] < errs[0] / 3.0, "{errs:?}");
        assert!(errs[3] < removed * 1e-3, "{errs:?}");
        assert!(errs[0] < removed * 8e-3, "{errs:?}");
    }

    #[test]
    fn plunge_disc() {
        let m = [seg([20.2, 14.9, 10.0], [20.2, 14.9, 4.0], 3.0)];
        let removed = PI * 9.0 * 6.0;
        let mut errs = Vec::new();
        for h in [0.4, 0.2, 0.1] {
            let s = run(&m, 20.0, h, 1);
            check_mesh(&s);
            errs.push((V0 - removed - s.remaining_volume).abs());
            println!("plunge grid {h}: error {:.5}", errs[errs.len() - 1]);
        }
        assert!(errs[2] < errs[0] / 2.0, "{errs:?}");
        assert!(errs[2] < removed * 2e-3);
    }

    #[test]
    fn ramp_volume() {
        // Closed form: 6 * (L/2 * 2r + ... ) = 6 * (10 * 4 + 2 * pi * 2 ) = 240 + 24 pi.
        let m = [seg([10.0, 15.0, 10.0], [30.0, 15.0, 4.0], 2.0)];
        let removed = 240.0 + 24.0 * PI;
        let mut errs = Vec::new();
        for h in [0.4, 0.2, 0.1, 0.05] {
            let s = run(&m, 20.0, h, 2);
            check_mesh(&s);
            errs.push((V0 - removed - s.remaining_volume).abs());
            println!(
                "ramp grid {h}: error {:.5} of {removed:.2}",
                errs[errs.len() - 1]
            );
        }
        assert!(errs.iter().all(|e| *e < removed * 2e-4), "{errs:?}");
        assert!(errs[3] < removed * 2e-3, "{errs:?}");
    }

    #[test]
    fn overlapping_passes() {
        let m = [
            seg([10.0, 15.0, 6.0], [30.0, 15.0, 6.0], 2.0),
            seg([30.0, 16.0, 6.0], [10.0, 16.0, 6.0], 2.0),
        ];
        let lens = 8.0 * 0.25_f64.acos() - 0.5 * 15.0_f64.sqrt();
        let union = 2.0 * (80.0 + 4.0 * PI) - 60.0 - lens;
        let removed = union * 4.0;
        let s = run(&m, 20.0, 0.1, 2);
        check_mesh(&s);
        let err = (V0 - removed - s.remaining_volume).abs();
        println!("overlap error {err:.5} of {removed:.2}");
        assert!(err < removed * 1e-3);
        assert_eq!(s.cuts, 2);
    }

    #[test]
    fn deeper_pass_adds_only_difference() {
        let m = [
            seg([10.0, 15.0, 6.0], [30.0, 15.0, 6.0], 2.0),
            seg([10.0, 15.0, 3.0], [30.0, 15.0, 3.0], 2.0),
        ];
        let removed = (80.0 + 4.0 * PI) * 7.0;
        let s = run(&m, 20.0, 0.1, 1);
        check_mesh(&s);
        assert!((V0 - removed - s.remaining_volume).abs() < removed * 1e-3);
    }

    #[test]
    fn helix_from_segments() {
        let (cx, cy, rh, r) = (20.0, 15.0, 6.0, 2.0);
        let (turns, n, depth) = (3usize, 360usize, 4.0);
        let mut m = Vec::new();
        let total = turns * n;
        let pt = |k: usize, z: f64| {
            let a = 2.0 * PI * (k % n) as f64 / n as f64;
            [cx + rh * a.cos(), cy + rh * a.sin(), z]
        };
        for k in 0..total {
            let z0 = 10.0 - depth * k as f64 / total as f64;
            let z1 = 10.0 - depth * (k + 1) as f64 / total as f64;
            m.push(seg(pt(k, z0), pt(k + 1, z1), r));
        }
        for k in 0..n {
            m.push(seg(pt(k, 10.0 - depth), pt(k + 1, 10.0 - depth), r));
        }
        let removed = 4.0 * PI * rh * r * depth;
        let s = run(&m, 20.0, 0.1, 2);
        check_mesh(&s);
        let err = (V0 - removed - s.remaining_volume).abs();
        println!("helix error {err:.4} of {removed:.2}");
        assert!(err < removed * 1e-3);
    }

    #[test]
    fn flute_limit_keeps_material() {
        let m = [seg([20.0, 15.0, 0.0], [20.0, 15.0, 0.0], 3.0)];
        let s = run(&m, 3.0, 0.2, 1);
        check_mesh(&s);
        assert!((s.remaining_volume - V0).abs() < 1e-6);
        assert!(s.limitations.iter().any(|t| t.contains("flute")));
        // Stepping down in flute sized passes does cut to the bottom.
        let steps: Vec<Segment> = [7.0, 4.0, 1.0, 0.0]
            .iter()
            .map(|z| seg([20.0, 15.0, *z], [20.0, 15.0, *z], 3.0))
            .collect();
        let s = run(&steps, 3.0, 0.1, 1);
        check_mesh(&s);
        let removed = PI * 9.0 * 10.0;
        assert!((V0 - removed - s.remaining_volume).abs() < removed * 2e-3);
        assert!(!s.limitations.iter().any(|t| t.contains("column cuts")));
    }

    #[test]
    fn cutter_outside_stock() {
        let m = [
            seg([-20.0, 15.0, 5.0], [-10.0, 15.0, 5.0], 2.0),
            seg([20.0, 15.0, 12.0], [25.0, 15.0, 12.0], 2.0),
            seg([20.0, 50.0, 2.0], [25.0, 50.0, 2.0], 2.0),
        ];
        let s = run(&m, 20.0, 0.5, 2);
        check_mesh(&s);
        assert!((s.remaining_volume - V0).abs() < 1e-9);
        assert_eq!(s.cuts, 0);
    }

    #[test]
    fn through_cut_and_empty_result() {
        let m = [seg([10.0, 15.0, -1.0], [30.0, 15.0, -1.0], 2.0)];
        let s = run(&m, 30.0, 0.1, 2);
        check_mesh(&s);
        let removed = (80.0 + 4.0 * PI) * 10.0;
        assert!((V0 - removed - s.remaining_volume).abs() < removed * 1e-3);
        // Everything gone.
        let all = [seg([-5.0, -5.0, -1.0], [-5.0, -5.0, -1.0], 100.0)];
        let s = run(&all, 30.0, 1.0, 1);
        assert_eq!(s.remaining_volume, 0.0);
        assert!(s.mesh.indices.is_empty());
    }

    #[test]
    fn stock_edge_cut_is_clipped() {
        let m = [seg([-1.0, 15.0, 5.0], [10.0, 15.0, 5.0], 2.0)];
        let s = run(&m, 20.0, 0.1, 1);
        check_mesh(&s);
        // Capsule x -3..12 minus the part left of the stock edge: half disc (2 pi) and the strip -1..0.
        let full = (11.0 * 4.0 + PI * 4.0) - (PI * 2.0 + 4.0);
        let removed = full * 5.0;
        assert!((V0 - removed - s.remaining_volume).abs() < removed * 2e-3);
    }

    #[test]
    fn odd_input_does_not_panic() {
        let mut m = vec![
            seg([f64::NAN, 0.0, 0.0], [1.0, 1.0, 1.0], 2.0),
            seg([1.0, 1.0, 1.0], [2.0, 2.0, 1.0], 0.0),
            seg([1.0, 1.0, 1.0], [2.0, 2.0, 1.0], f64::INFINITY),
        ];
        m.push(Segment {
            rapid: true,
            ..seg([0.0; 3], [40.0, 30.0, -5.0], 3.0)
        });
        m.push(Segment {
            a1: 30.0,
            ..seg([5.0, 5.0, 8.0], [9.0, 5.0, 8.0], 1.0)
        });
        for flute in [f64::NAN, -1.0, 0.0, 5.0] {
            let s = run(&m, flute, 0.5, 3);
            assert!(s.remaining_volume > 0.0);
            assert!(s.limitations.iter().any(|t| t.contains("ignored")));
        }
        assert!(simulate(
            &BoxStock {
                min: [0.0; 3],
                max: [0.0, 1.0, 1.0]
            },
            &[],
            1.0,
            &Options {
                grid_mm: None,
                threads: 0
            }
        )
        .is_err());
        // Automatic grid, no moves.
        let s = simulate(
            &stock(),
            &[],
            5.0,
            &Options {
                grid_mm: None,
                threads: 0,
            },
        )
        .unwrap();
        assert!((s.remaining_volume - V0).abs() < 1e-6);
        check_mesh(&s);
    }

    #[test]
    fn deterministic_for_any_thread_count() {
        let mut m = Vec::new();
        for k in 0..400 {
            let a = k as f64 * 0.37;
            let b = a + 0.37;
            m.push(seg(
                [
                    20.0 + 15.0 * a.cos(),
                    15.0 + 10.0 * (1.3 * a).sin(),
                    5.0 + (k % 5) as f64 * 0.4,
                ],
                [
                    20.0 + 15.0 * b.cos(),
                    15.0 + 10.0 * (1.3 * b).sin(),
                    5.0 + ((k + 1) % 5) as f64 * 0.4,
                ],
                1.0 + (k % 3) as f64 * 0.25,
            ));
        }
        let a = run(&m, 20.0, 0.1, 1);
        check_mesh(&a);
        for t in [2, 3, 8] {
            let b = run(&m, 20.0, 0.1, t);
            assert_eq!(a.mesh, b.mesh);
            assert_eq!(a.remaining_volume.to_bits(), b.remaining_volume.to_bits());
            assert_eq!(a.cuts, b.cuts);
        }
    }

    #[test]
    fn flat_floor_is_merged() {
        let (m, _) = slot();
        let s = run(&m, 20.0, 0.1, 2);
        // 400 x 300 columns would be 240000 triangles on the top alone.
        assert!(
            s.mesh.indices.len() / 3 < 40_000,
            "{}",
            s.mesh.indices.len() / 3
        );
    }

    #[test]
    fn automatic_grid_reports_resolution() {
        let (m, removed) = slot();
        let s = simulate(
            &stock(),
            &m,
            20.0,
            &Options {
                grid_mm: None,
                threads: 2,
            },
        )
        .unwrap();
        let r = s.resolution.unwrap();
        assert!(r > 0.0 && r < 0.2, "{r}");
        assert!((V0 - removed - s.remaining_volume).abs() < removed * 1e-3);
        check_mesh(&s);
    }

    fn fingerprint(s: &Solid) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |v: u64| {
            h = (h ^ v).wrapping_mul(0x100_0000_01b3);
        };
        for v in &s.mesh.positions {
            eat(v.to_bits());
        }
        for v in &s.mesh.indices {
            eat(*v as u64);
        }
        eat(s.remaining_volume.to_bits());
        eat(s.cuts as u64);
        for l in &s.limitations {
            for b in l.bytes() {
                eat(b as u64);
            }
        }
        h
    }

    /// The flat path must not change: fingerprint recorded before the shaped engine was added.
    #[test]
    fn flat_output_is_frozen() {
        let mut m = Vec::new();
        for k in 0..300 {
            let a = k as f64 * 0.31;
            let b = a + 0.31;
            m.push(seg(
                [
                    20.0 + 12.0 * a.cos(),
                    15.0 + 9.0 * (1.3 * a).sin(),
                    5.0 + (k % 7) as f64 * 0.3,
                ],
                [
                    20.0 + 12.0 * b.cos(),
                    15.0 + 9.0 * (1.3 * b).sin(),
                    5.0 + ((k + 1) % 7) as f64 * 0.3,
                ],
                1.0 + (k % 3) as f64 * 0.25,
            ));
        }
        m.push(seg([5.0, 5.0, 9.0], [5.0, 5.0, 2.0], 2.0));
        let a = run(&m, 20.0, 0.1, 2);
        let b = run(&m, 3.0, 0.2, 1);
        println!("FP {:016x} {:016x}", fingerprint(&a), fingerprint(&b));
        assert_eq!(fingerprint(&a), FP_A);
        assert_eq!(fingerprint(&b), FP_B);
    }

    // ---- shaped cutters -------------------------------------------------------------------

    fn cut(tip: Tip, diameter: f64, flute: f64) -> Cutter {
        Cutter {
            tip,
            diameter,
            flute,
        }
    }

    fn run_tools(
        moves: &[Segment],
        cutters: &[Cutter],
        ids: &[u16],
        grid: f64,
        threads: usize,
    ) -> Solid {
        let shank: Vec<f64> = cutters.iter().map(|c| c.radius()).collect();
        simulate_tools(
            &stock(),
            moves,
            cutters,
            &shank,
            ids,
            &Options {
                grid_mm: Some(grid),
                threads,
            },
        )
        .unwrap()
    }

    /// Relative volume error against a closed form removal, printed and returned.
    fn rel_err(name: &str, grid: f64, s: &Solid, removed: f64) -> f64 {
        check_mesh(s);
        let e = ((V0 - removed - s.remaining_volume) / removed).abs();
        println!("{name} grid {grid}: relative error {e:.3e} of {removed:.3} mm3");
        e
    }

    const GRIDS: [f64; 3] = [0.2, 0.1, 0.05];

    fn check_convergence(name: &str, e: &[f64]) {
        let ratio = e[0] / e[2].max(1e-18);
        println!(
            "{name}: error {:.2e} -> {:.2e} -> {:.2e}, ratio coarse/fine {ratio:.1}",
            e[0], e[1], e[2]
        );
        assert!(e[2] < e[0], "{name} {e:?}");
        assert!(e[2] < 5e-3, "{name} {e:?}");
    }

    /// Volume of a revolved void under the surface `top - h(r)`, by midpoint quadrature.
    fn revolved_void(c: &Cutter, depth: f64) -> f64 {
        let n = 400_000;
        let edge = c.radius();
        let dr = edge / n as f64;
        let mut v = 0.0;
        for k in 0..n {
            let r = (k as f64 + 0.5) * dr;
            let d = depth - c.height(r).unwrap();
            if d > 0.0 {
                v += 2.0 * PI * r * d * dr;
            }
        }
        v
    }

    fn segment_area(r: f64, h: f64) -> f64 {
        r * r * ((r - h) / r).acos() - (r - h) * (2.0 * r * h - h * h).sqrt()
    }

    #[test]
    fn ball_plunge_cap() {
        let c = cut(Tip::Ball, 6.0, 20.0);
        let m = [seg([20.2, 14.9, 10.0], [20.2, 14.9, 8.0], 0.1)];
        let (r, h) = (3.0, 2.0);
        let removed = PI * h * h * (3.0 * r - h) / 3.0;
        let e: Vec<f64> = GRIDS
            .iter()
            .map(|g| {
                rel_err(
                    "ball plunge",
                    *g,
                    &run_tools(&m, &[c], &[0], *g, 2),
                    removed,
                )
            })
            .collect();
        check_convergence("ball plunge", &e);
        assert!(e[2] < 2e-3);
    }

    #[test]
    fn ball_groove() {
        let c = cut(Tip::Ball, 6.0, 20.0);
        let m = [seg([10.3, 15.137, 8.0], [30.6, 15.137, 8.0], 0.1)];
        let (r, h, len) = (3.0, 2.0, 30.6 - 10.3);
        let removed = segment_area(r, h) * len + PI * h * h * (3.0 * r - h) / 3.0;
        let e: Vec<f64> = GRIDS
            .iter()
            .map(|g| {
                rel_err(
                    "ball groove",
                    *g,
                    &run_tools(&m, &[c], &[0], *g, 2),
                    removed,
                )
            })
            .collect();
        check_convergence("ball groove", &e);
        assert!(e[2] < 2e-3);
    }

    #[test]
    fn vee_groove() {
        let angle: f64 = 30.0;
        let c = cut(
            Tip::Vee {
                tip_radius: 0.0,
                angle,
            },
            6.0,
            20.0,
        );
        let m = [seg([10.3, 15.137, 8.0], [30.6, 15.137, 8.0], 0.1)];
        let (d, len) = (2.0, 30.6 - 10.3);
        let t = angle.to_radians().tan();
        // Triangular section, plus two half cones at the ends (one full cone).
        let removed = d * d * t * len + PI * (d * t) * (d * t) * d / 3.0;
        let e: Vec<f64> = GRIDS
            .iter()
            .map(|g| rel_err("vee groove", *g, &run_tools(&m, &[c], &[0], *g, 2), removed))
            .collect();
        check_convergence("vee groove", &e);
        assert!(e[2] < 2e-3);
    }

    #[test]
    fn tapered_ball_plunge() {
        let (a, ang): (f64, f64) = (0.8, 4.5);
        let c = cut(
            Tip::TaperedBall {
                tip_radius: a,
                angle: ang,
            },
            6.0,
            25.0,
        );
        let depth = 3.0;
        let m = [seg([20.2, 14.9, 10.0], [20.2, 14.9, 10.0 - depth], 0.1)];
        let (s, co) = ang.to_radians().sin_cos();
        let join = a * co;
        let hj = a * (1.0 - s);
        let slope = co / s;
        let rs = join + (depth - hj) / slope;
        // Sphere cap part (r <= join), then the cone frustum.
        let cap = PI * join * join * depth
            - (PI * a * a * a * co * co - 2.0 * PI / 3.0 * a * a * a * (1.0 - s * s * s));
        let cone = PI * (rs * rs - join * join) * depth
            - (PI * hj * (rs * rs - join * join)
                + 2.0
                    * PI
                    * slope
                    * ((rs.powi(3) - join.powi(3)) / 3.0 - join * (rs * rs - join * join) / 2.0));
        let removed = cap + cone;
        let quad = revolved_void(&c, depth);
        println!("tapered closed form {removed:.5} vs quadrature {quad:.5}");
        assert!((removed - quad).abs() < 1e-4 * removed);
        let e: Vec<f64> = GRIDS
            .iter()
            .map(|g| {
                rel_err(
                    "tapered plunge",
                    *g,
                    &run_tools(&m, &[c], &[0], *g, 2),
                    removed,
                )
            })
            .collect();
        check_convergence("tapered plunge", &e);
        assert!(e[2] < 2e-3);
    }

    #[test]
    fn bull_plunge() {
        let c = cut(Tip::Bull(1.0), 6.0, 20.0);
        let depth = 0.7;
        let m = [seg([20.2, 14.9, 10.0], [20.2, 14.9, 10.0 - depth], 0.1)];
        let removed = revolved_void(&c, depth);
        // Closed form: flat disc r <= 2 plus the torus part.
        let (flat, cr) = (2.0f64, 1.0f64);
        let rs = flat + (cr * cr - (cr - depth).powi(2)).sqrt();
        assert!(rs > flat);
        let e: Vec<f64> = GRIDS
            .iter()
            .map(|g| {
                rel_err(
                    "bull plunge",
                    *g,
                    &run_tools(&m, &[c], &[0], *g, 2),
                    removed,
                )
            })
            .collect();
        check_convergence("bull plunge", &e);
        assert!(e[2] < 2e-3);
    }

    /// Brute force: lowest surface at points on a fine grid by sampling the cutter positions.
    fn brute_removed(
        from: [f64; 3],
        to: [f64; 3],
        c: &Cutter,
        top: f64,
        pg: f64,
        steps: usize,
    ) -> f64 {
        let r = c.radius();
        let (x0, x1) = (from[0].min(to[0]) - r, from[0].max(to[0]) + r);
        let (y0, y1) = (from[1].min(to[1]) - r, from[1].max(to[1]) + r);
        let (nx, ny) = (((x1 - x0) / pg) as usize, ((y1 - y0) / pg) as usize);
        let mut total = 0.0;
        for j in 0..ny {
            let qy = y0 + (j as f64 + 0.5) * pg;
            for i in 0..nx {
                let qx = x0 + (i as f64 + 0.5) * pg;
                let mut best = f64::INFINITY;
                for k in 0..=steps {
                    let t = k as f64 / steps as f64;
                    let (cx, cy, cz) = (
                        from[0] + (to[0] - from[0]) * t,
                        from[1] + (to[1] - from[1]) * t,
                        from[2] + (to[2] - from[2]) * t,
                    );
                    let d = ((qx - cx).powi(2) + (qy - cy).powi(2)).sqrt();
                    if let Some(h) = c.height(d) {
                        best = best.min(cz + h);
                    }
                }
                if best < top {
                    total += (top - best) * pg * pg;
                }
            }
        }
        total
    }

    #[test]
    fn sloped_moves_against_brute_force() {
        let cases = [
            (Tip::Ball, [10.0, 15.0, 9.5], [25.0, 17.0, 6.0]),
            (Tip::Ball, [25.0, 12.0, 6.5], [12.0, 18.0, 9.0]),
            (Tip::Bull(1.0), [10.0, 15.0, 9.2], [25.0, 16.0, 6.2]),
            (
                Tip::TaperedBall {
                    tip_radius: 0.8,
                    angle: 4.5,
                },
                [10.0, 15.0, 9.0],
                [24.0, 16.0, 7.0],
            ),
            (
                Tip::Vee {
                    tip_radius: 0.0,
                    angle: 30.0,
                },
                [10.0, 15.0, 9.0],
                [24.0, 16.0, 7.0],
            ),
        ];
        for (tip, from, to) in cases {
            let c = cut(tip, 4.0, 25.0);
            let brute = brute_removed(from, to, &c, 10.0, 0.05, 1500);
            let m = [seg(from, to, 0.1)];
            let mut errs = Vec::new();
            for g in GRIDS {
                let s = run_tools(&m, &[c], &[0], g, 2);
                check_mesh(&s);
                let e = ((V0 - s.remaining_volume) - brute).abs() / brute;
                println!("sloped {tip:?} grid {g}: relative difference to brute force {e:.3e} of {brute:.3}");
                errs.push(e);
            }
            assert!(errs[2] < 5e-3, "{tip:?} {errs:?}");
        }
    }

    #[test]
    fn ball_closed_form_matches_generic_minimiser() {
        let mut seed = 99u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let c = cut(Tip::Ball, 5.0, 20.0);
        let sh = Shape::new(c);
        let mut worst: f64 = 0.0;
        for _ in 0..4000 {
            let from = [rnd() * 10.0, rnd() * 10.0, rnd() * 5.0];
            let to = [rnd() * 10.0, rnd() * 10.0, rnd() * 5.0];
            let p = Prep::new(&seg(from, to, 2.5));
            if p.plunge {
                continue;
            }
            let (qx, qy) = (rnd() * 10.0, rnd() * 10.0);
            let (rx, ry) = (p.x0 - qx, p.y0 - qy);
            let rv = rx * p.dx + ry * p.dy;
            let disc = 4.0 * rv * rv - 4.0 * p.l2 * (rx * rx + ry * ry - p.r2);
            if disc < 0.0 {
                continue;
            }
            let sq = disc.sqrt();
            let t1 = ((-2.0 * rv - sq) / (2.0 * p.l2)).max(0.0);
            let t2 = ((-2.0 * rv + sq) / (2.0 * p.l2)).min(1.0);
            if t1 > t2 {
                continue;
            }
            let value = |t: f64| {
                let (ex, ey) = (rx + t * p.dx, ry + t * p.dy);
                p.z0 + (p.z1 - p.z0) * t + sh.h((ex * ex + ey * ey).sqrt())
            };
            let a = value(p.ball_min(rx, ry, -rv / p.l2, t1, t2, &sh));
            let b = value(p.convex_min(rx, ry, t1, t2, &sh));
            worst = worst.max((a - b).abs());
        }
        println!("ball closed form vs bisection: worst value difference {worst:.2e} mm");
        assert!(worst < 1e-7, "{worst}");
    }

    #[test]
    fn different_cutters_on_different_segments() {
        let ball = cut(Tip::Ball, 6.0, 20.0);
        let vee = cut(
            Tip::Vee {
                tip_radius: 0.0,
                angle: 30.0,
            },
            6.0,
            20.0,
        );
        let flat = cut(Tip::Flat, 4.0, 20.0);
        let m = [
            seg([8.0, 8.0, 10.0], [8.0, 8.0, 8.0], 9.0),
            seg([20.0, 8.0, 10.0], [20.0, 8.0, 8.0], 9.0),
            seg([32.0, 8.0, 10.0], [32.0, 8.0, 8.0], 9.0),
            seg([8.0, 22.0, 8.0], [14.0, 22.0, 8.0], 9.0),
        ];
        let ids = [0u16, 1, 2, 1];
        let t30 = 30.0f64.to_radians().tan();
        let ball_removed = PI * 4.0 * (9.0 - 2.0) / 3.0;
        let vee_removed = PI * (2.0 * t30).powi(2) * 2.0 / 3.0;
        let flat_removed = PI * 4.0 * 2.0;
        let vee_groove = 4.0 * t30 * 6.0 + vee_removed;
        let removed = ball_removed + vee_removed + flat_removed + vee_groove;
        for g in [0.1, 0.05] {
            let s = run_tools(&m, &[ball, vee, flat], &ids, g, 3);
            let e = rel_err("mixed tools", g, &s, removed);
            assert!(e < 3e-3, "{e}");
            assert_eq!(s.cuts, 4);
            assert!(s.limitations.iter().any(|t| t.contains("ball nose")
                && t.contains("vee")
                && t.contains("flat endmill")));
            assert!(s
                .limitations
                .iter()
                .any(|t| t.contains("shank") && t.contains("cylinder")));
            assert!(s
                .limitations
                .iter()
                .any(|t| t.contains("Undercuts are not represented")));
        }
    }

    #[test]
    fn flute_limit_with_shaped_tool() {
        let c = cut(Tip::Ball, 6.0, 3.5);
        let m = [seg([20.0, 15.0, 0.0], [20.0, 15.0, 0.0], 0.1)];
        let s = run_tools(&m, &[c], &[0], 0.2, 1);
        check_mesh(&s);
        assert!((s.remaining_volume - V0).abs() < 1e-6);
        assert!(s
            .limitations
            .iter()
            .any(|t| t.contains("flute") && t.contains("column cuts")));
        // Steps that stay inside the flute reach cut without blocking.
        let steps: Vec<Segment> = [8.0, 7.0]
            .iter()
            .map(|z| seg([20.0, 15.0, *z], [20.0, 15.0, *z], 0.1))
            .collect();
        let s = run_tools(&steps, &[c], &[0, 0], 0.1, 1);
        check_mesh(&s);
        assert!(!s.limitations.iter().any(|t| t.contains("column cuts")));
        assert!(s.remaining_volume < V0 - 50.0);
        // A deeper plunge than the flute reaches is blocked where material hangs above it.
        let steps: Vec<Segment> = [8.0, 4.0]
            .iter()
            .map(|z| seg([20.0, 15.0, *z], [20.0, 15.0, *z], 0.1))
            .collect();
        let s = run_tools(&steps, &[c], &[0, 0], 0.1, 1);
        check_mesh(&s);
        assert!(s.limitations.iter().any(|t| t.contains("column cuts")));
    }

    #[test]
    fn all_flat_tools_equal_simulate() {
        let mut m = Vec::new();
        for k in 0..300usize {
            let a = k as f64 * 0.31;
            let b = a + 0.31;
            m.push(seg(
                [
                    20.0 + 12.0 * a.cos(),
                    15.0 + 9.0 * (1.3 * a).sin(),
                    5.0 + (k % 7) as f64 * 0.3,
                ],
                [
                    20.0 + 12.0 * b.cos(),
                    15.0 + 9.0 * (1.3 * b).sin(),
                    5.0 + ((k + 1) % 7) as f64 * 0.3,
                ],
                1.0 + (k % 3) as f64 * 0.25,
            ));
        }
        let cutters = [
            cut(Tip::Flat, 2.0, 20.0),
            cut(Tip::Flat, 2.5, 20.0),
            cut(Tip::Flat, 3.0, 20.0),
        ];
        let ids: Vec<u16> = (0..m.len()).map(|k| (k % 3) as u16).collect();
        let a = run(&m, 20.0, 0.1, 2);
        let b = run_tools(&m, &cutters, &ids, 0.1, 2);
        let rel = (a.remaining_volume - b.remaining_volume).abs() / a.remaining_volume;
        println!("all flat tools vs simulate: relative volume difference {rel:.2e}");
        assert!(rel < 1e-12);
        assert_eq!(a.mesh, b.mesh);
        assert_eq!(a.cuts, b.cuts);
    }

    #[test]
    fn tools_are_deterministic_for_any_thread_count() {
        let cutters = [
            cut(Tip::Ball, 3.0, 20.0),
            cut(
                Tip::Vee {
                    tip_radius: 0.2,
                    angle: 30.0,
                },
                4.0,
                20.0,
            ),
            cut(Tip::Bull(0.5), 4.0, 20.0),
            cut(
                Tip::TaperedBall {
                    tip_radius: 0.5,
                    angle: 3.0,
                },
                4.0,
                20.0,
            ),
            cut(Tip::Flat, 3.0, 20.0),
        ];
        let mut m = Vec::new();
        for k in 0..400usize {
            let a = k as f64 * 0.37;
            let b = a + 0.37;
            m.push(seg(
                [
                    20.0 + 15.0 * a.cos(),
                    15.0 + 10.0 * (1.3 * a).sin(),
                    5.0 + (k % 5) as f64 * 0.4,
                ],
                [
                    20.0 + 15.0 * b.cos(),
                    15.0 + 10.0 * (1.3 * b).sin(),
                    5.0 + ((k + 1) % 5) as f64 * 0.4,
                ],
                1.0,
            ));
        }
        let ids: Vec<u16> = (0..m.len()).map(|k| (k / 7 % 5) as u16).collect();
        let a = run_tools(&m, &cutters, &ids, 0.1, 1);
        check_mesh(&a);
        for t in [2, 3, 8] {
            let b = run_tools(&m, &cutters, &ids, 0.1, t);
            assert_eq!(a.mesh, b.mesh);
            assert_eq!(a.remaining_volume.to_bits(), b.remaining_volume.to_bits());
            assert_eq!(a.cuts, b.cuts);
        }
    }

    #[test]
    fn tool_input_is_validated() {
        let ball = cut(Tip::Ball, 6.0, 20.0);
        let m = [seg([5.0, 5.0, 8.0], [9.0, 5.0, 8.0], 1.0)];
        let o = Options {
            grid_mm: Some(0.5),
            threads: 1,
        };
        let st = stock();
        assert!(simulate_tools(&st, &m, &[ball], &[3.0], &[], &o).is_err());
        assert!(simulate_tools(&st, &m, &[ball], &[3.0], &[1], &o).is_err());
        assert!(simulate_tools(&st, &m, &[ball], &[], &[0], &o).is_err());
        assert!(simulate_tools(&st, &m, &[ball], &[f64::NAN], &[0], &o).is_err());
        assert!(simulate_tools(&st, &m, &[ball], &[-1.0], &[0], &o).is_err());
        for bad in [
            cut(Tip::Ball, f64::NAN, 20.0),
            cut(Tip::Ball, 6.0, 0.0),
            cut(Tip::Ball, 6.0, f64::INFINITY),
            cut(Tip::Bull(0.0), 6.0, 20.0),
            cut(Tip::Bull(4.0), 6.0, 20.0),
            cut(
                Tip::Vee {
                    tip_radius: 0.0,
                    angle: 95.0,
                },
                6.0,
                20.0,
            ),
            cut(
                Tip::TaperedBall {
                    tip_radius: 3.5,
                    angle: 4.0,
                },
                6.0,
                20.0,
            ),
        ] {
            assert!(
                simulate_tools(&st, &m, &[bad], &[1.0], &[0], &o).is_err(),
                "{bad:?}"
            );
        }
        let mut odd = m.to_vec();
        odd.push(seg([f64::NAN, 0.0, 0.0], [1.0, 1.0, 1.0], 1.0));
        let s = simulate_tools(&st, &odd, &[ball], &[3.0], &[0, 0], &o).unwrap();
        assert!(s.limitations.iter().any(|t| t.contains("ignored")));
    }

    #[test]
    fn shaped_profile_matches_cutter_height() {
        let tips = [
            Tip::Ball,
            Tip::Bull(1.0),
            Tip::TaperedBall {
                tip_radius: 0.8,
                angle: 4.5,
            },
            Tip::Vee {
                tip_radius: 0.3,
                angle: 30.0,
            },
        ];
        for tip in tips {
            let c = cut(tip, 6.0, 25.0);
            let sh = Shape::new(c);
            for k in 0..=300 {
                let r = 3.0 * k as f64 / 300.0;
                assert!((sh.h(r) - c.height(r).unwrap()).abs() < 1e-12);
                // The slope lies between the one sided differences (kinks allowed).
                let e = 1e-6;
                if r > 0.01 && r < 2.9 {
                    let fl = (c.height(r).unwrap() - c.height(r - e).unwrap()) / e;
                    let fr = (c.height(r + e).unwrap() - c.height(r).unwrap()) / e;
                    let (lo, hi) = (fl.min(fr), fl.max(fr));
                    let d = sh.dh(r);
                    assert!(
                        d >= lo - 1e-3 * (1.0 + lo.abs()) && d <= hi + 1e-3 * (1.0 + hi.abs()),
                        "{tip:?} r={r}"
                    );
                }
            }
        }
    }

    /// Run with `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing_shaped_many_segments() {
        let st = BoxStock {
            min: [0.0, 0.0, -3.0],
            max: [100.0, 100.0, 0.0],
        };
        let ball = cut(Tip::Ball, 3.0, 20.0);
        // Raster finishing over a gentle 3D surface in 0.25 mm steps, 0.3 mm stepover.
        let surf = |x: f64, y: f64| -1.2 + 0.6 * (x * 0.15).sin() * (y * 0.11).cos();
        let mut m = Vec::new();
        let mut y = 5.0;
        let mut dir = 1.0;
        'rows: loop {
            let mut x = if dir > 0.0 { 5.0 } else { 95.0 };
            for _ in 0..360 {
                let nx = x + dir * 0.25;
                m.push(seg([x, y, surf(x, y)], [nx, y, surf(nx, y)], 1.5));
                x = nx;
                if m.len() >= 100_000 {
                    break 'rows;
                }
            }
            y += 0.3;
            dir = -dir;
            if y > 95.0 {
                break;
            }
        }
        for threads in [1, 2, 4] {
            let t = std::time::Instant::now();
            let s = simulate_tools(
                &st,
                &m,
                &[ball],
                &[1.5],
                &vec![0u16; m.len()],
                &Options {
                    grid_mm: None,
                    threads,
                },
            )
            .unwrap();
            println!(
                "ball {} segments, {threads} threads: {:?}, resolution {:?}, {} triangles",
                m.len(),
                t.elapsed(),
                s.resolution,
                s.mesh.indices.len() / 3
            );
        }
    }

    /// Run with `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing_many_segments() {
        let st = BoxStock {
            min: [0.0, 0.0, -3.0],
            max: [300.0, 300.0, 0.0],
        };
        let mut m = Vec::new();
        let (mut x, mut y) = (25.0, 25.0);
        let mut seed = 12345u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        for k in 0..200_000 {
            let (nx, ny) = (
                (x + (rnd() - 0.5) * 0.5).clamp(5.0, 295.0),
                (y + (rnd() - 0.5) * 0.5).clamp(5.0, 295.0),
            );
            m.push(seg([x, y, -0.45], [nx, ny, -0.45], 1.5));
            if k % 997 == 0 {
                x = 25.0 + rnd() * 250.0;
                y = 25.0 + rnd() * 250.0;
            } else {
                x = nx;
                y = ny;
            }
        }
        for threads in [1, 2] {
            let t = std::time::Instant::now();
            let s = simulate(
                &st,
                &m,
                20.0,
                &Options {
                    grid_mm: None,
                    threads,
                },
            )
            .unwrap();
            println!(
                "{} segments, {threads} threads: {:?}, resolution {:?}, {} triangles, cuts {}",
                m.len(),
                t.elapsed(),
                s.resolution,
                s.mesh.indices.len() / 3,
                s.cuts
            );
            assert!(s.mesh.is_closed());
        }
    }

    /// Real program: `out/chess/chessboard/chessboard.nc` with a 1/8 inch cutter.
    #[test]
    #[ignore]
    fn timing_chessboard_program() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../out/chess/chessboard/chessboard.nc"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            println!("chessboard.nc not present, skipped");
            return;
        };
        let mut moves = Vec::new();
        let (mut at, mut rapid) = ([0.0, 0.0, 6.0], true);
        for (n, line) in text.lines().enumerate() {
            if line.starts_with('(') {
                continue;
            }
            let mut to = at;
            let mut motion = false;
            for word in line.split_whitespace() {
                match word {
                    "G0" => (rapid, motion) = (true, true),
                    "G1" => (rapid, motion) = (false, true),
                    _ => {
                        if let (Some(c), Ok(v)) = (word.chars().next(), word[1..].parse::<f64>()) {
                            match c {
                                'X' => to[0] = v,
                                'Y' => to[1] = v,
                                'Z' => to[2] = v,
                                _ => {}
                            }
                        }
                    }
                }
            }
            if motion || to != at {
                moves.push(Segment {
                    line: n as u64 + 1,
                    rapid,
                    from: at,
                    to,
                    a0: 0.0,
                    a1: 0.0,
                    radius: 1.5875,
                });
                at = to;
            }
        }
        let st = BoxStock {
            min: [-5.0, -5.0, -2.0],
            max: [105.0, 105.0, 0.0],
        };
        for threads in [1, 2] {
            let t = std::time::Instant::now();
            let s = simulate(
                &st,
                &moves,
                20.0,
                &Options {
                    grid_mm: None,
                    threads,
                },
            )
            .unwrap();
            println!(
                "chessboard {} moves, {threads} threads: {:?}, resolution {:?}, {} triangles, cuts {}, volume {:.1}",
                moves.len(), t.elapsed(), s.resolution, s.mesh.indices.len() / 3, s.cuts, s.remaining_volume
            );
            assert!(s.mesh.is_closed());
        }
    }
}
