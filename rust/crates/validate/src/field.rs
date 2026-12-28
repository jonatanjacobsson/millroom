//! Remaining stock of a planar job as a height map (3-axis from above: material is solid from the stock
//! bottom to H(x, y)). Cells hold the highest remaining stock point of the cell, so the map is a superset
//! of the real stock; a cut removes only cells that lie wholly inside the cutter. A 4x4 max pyramid makes
//! "is anything higher than z under this footprint" a cheap query.
use millroom_geom::Cutter;

pub const NONE: f32 = -1.0e30;
const F: usize = 4; // pyramid factor per level

#[derive(Clone)]
pub struct Field {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub cy: f64,
    pub nx: usize,
    pub ny: usize,
    h: Vec<f32>,
    levels: Vec<Level>,
}

#[derive(Clone)]
struct Level {
    nx: usize,
    ny: usize,
    v: Vec<f32>,
}

pub fn up(v: f64) -> f32 {
    let f = v as f32;
    if (f as f64) < v {
        f32::from_bits(if f >= 0.0 { f.to_bits() + 1 } else { f.to_bits() - 1 })
    } else {
        f
    }
}

fn down(v: f64) -> f32 {
    -up(-v)
}

impl Field {
    /// Stock footprint [x0, y0, x1, y1] with its top at `top`.
    pub fn new(foot: [f64; 4], top: f64, cell: f64) -> Field {
        let nx = (((foot[2] - foot[0]) / cell).ceil() as usize).max(1);
        let ny = (((foot[3] - foot[1]) / cell).ceil() as usize).max(1);
        Field::with_cells(foot[0], foot[1], cell, cell, nx, ny, |_| top)
    }

    /// A grid with its own cell sizes (rotary: x in mm, the second axis in radians).
    pub fn with_cells(x0: f64, y0: f64, cell: f64, cy: f64, nx: usize, ny: usize, top: impl Fn(usize) -> f64) -> Field {
        // top gives the height of a whole row, by its place along the second axis
        let mut f = Field { x0, y0, cell, cy, nx, ny, h: (0..ny).flat_map(|y| std::iter::repeat_n(up(top(y)), nx)).collect(), levels: vec![] };
        // cells that only partly lie in the footprint keep the stock top (superset); the grid starts at x0, y0
        let (mut lx, mut ly) = (nx, ny);
        let mut below = 0usize;
        while lx > F || ly > F {
            let (px, py) = (lx.div_ceil(F), ly.div_ceil(F));
            let mut v = vec![NONE; px * py];
            for y in 0..ly {
                for x in 0..lx {
                    let s = if below == 0 { f.h[y * lx + x] } else { f.levels[below - 1].v[y * lx + x] };
                    let d = &mut v[(y / F) * px + x / F];
                    if s > *d {
                        *d = s;
                    }
                }
            }
            f.levels.push(Level { nx: px, ny: py, v });
            below += 1;
            lx = px;
            ly = py;
        }
        f
    }

    /// Volume taken out of the map since it was made (mm3): planar, cells down from `top0` (not below `floor`);
    /// radial, the ring areas between the start radius `top0` and the radius left.
    pub fn removed(&self, top0: f64, floor: f64, radial: bool) -> f64 {
        let mut v = 0.0f64;
        for h in &self.h {
            let h = (*h as f64).max(floor);
            v += if radial { (top0 * top0 - h * h).max(0.0) / 2.0 } else { (top0 - h).max(0.0) };
        }
        v * self.cell * self.cy
    }

    pub fn cells(&self) -> usize {
        self.nx * self.ny
    }

    fn top_max(&self) -> f32 {
        match self.levels.last() {
            Some(l) => l.v.iter().copied().fold(NONE, f32::max),
            None => self.h.iter().copied().fold(NONE, f32::max),
        }
    }

    /// Highest remaining stock anywhere.
    pub fn global_max(&self) -> f64 {
        self.top_max() as f64
    }

    fn range(&self, lo: f64, hi: f64, o: f64, n: usize, cs: f64) -> Option<(usize, usize)> {
        let a = ((lo - o) / cs).floor();
        let b = ((hi - o) / cs).floor();
        if b < 0.0 || a >= n as f64 {
            return None;
        }
        Some((a.max(0.0) as usize, (b as usize).min(n - 1)))
    }

    /// Highest cell value under the rectangle (cells that touch it). `floor`: values at or below it do not
    /// matter; the answer is `floor` then.
    pub fn max_rect(&self, r: [f64; 4], floor: f64) -> f64 {
        let Some((ax, bx)) = self.range(r[0], r[2], self.x0, self.nx, self.cell) else { return floor };
        let Some((ay, by)) = self.range(r[1], r[3], self.y0, self.ny, self.cy) else { return floor };
        self.highest([ax, bx, ay, by], None, floor)
    }

    /// Highest cell value under the disc (cells whose box touches it).
    pub fn max_disc(&self, c: [f64; 2], radius: f64, floor: f64) -> f64 {
        let Some((ax, bx)) = self.range(c[0] - radius, c[0] + radius, self.x0, self.nx, self.cell) else { return floor };
        let Some((ay, by)) = self.range(c[1] - radius, c[1] + radius, self.y0, self.ny, self.cy) else { return floor };
        self.highest([ax, bx, ay, by], Some((c, radius)), floor)
    }

    /// Highest cell of a window (inclusive), of a disc in it if given.
    fn highest(&self, win: [usize; 4], disc: Option<([f64; 2], f64)>, floor: f64) -> f64 {
        let [ax, bx, ay, by] = win;
        let start = down(floor);
        let mut best = start;
        // Begin where a few blocks cover the window.
        let (mut lv, mut span) = (0, 1);
        while lv < self.levels.len() && (bx / span - ax / span > 1 || by / span - ay / span > 1) {
            lv += 1;
            span *= F;
        }
        for y in ay / span..=by / span {
            for x in ax / span..=bx / span {
                self.descend(lv, span, x, y, &mut best, win, disc);
            }
        }
        if best > start { best as f64 } else { floor }
    }

    /// Recursive max query over block (bx, by) of level `lv`, `span` cells wide. Level 0 is the cells.
    #[allow(clippy::too_many_arguments)]
    fn descend(&self, lv: usize, span: usize, bx: usize, by: usize, best: &mut f32, win: [usize; 4], disc: Option<([f64; 2], f64)>) {
        let v = match lv {
            0 => self.h[by * self.nx + bx],
            _ => {
                let l = &self.levels[lv - 1];
                l.v[by * l.nx + bx]
            }
        };
        if v <= *best {
            return;
        }
        let (cx0, cy0) = (bx * span, by * span);
        let (cx1, cy1) = ((cx0 + span - 1).min(self.nx - 1), (cy0 + span - 1).min(self.ny - 1));
        if let Some((c, r)) = disc {
            let (x0, y0) = (self.x0 + cx0 as f64 * self.cell, self.y0 + cy0 as f64 * self.cy);
            let (x1, y1) = (self.x0 + (cx1 + 1) as f64 * self.cell, self.y0 + (cy1 + 1) as f64 * self.cy);
            let dx = (x0 - c[0]).max(0.0).max(c[0] - x1);
            let dy = (y0 - c[1]).max(0.0).max(c[1] - y1);
            if dx * dx + dy * dy > r * r {
                return;
            }
        }
        if lv == 0 {
            *best = v;
            return;
        }
        let [ax, bxm, ay, bym] = win;
        let part = span / F;
        for y in cy0.max(ay) / part..=cy1.min(bym) / part {
            for x in cx0.max(ax) / part..=cx1.min(bxm) / part {
                self.descend(lv - 1, part, x, y, best, win, disc);
            }
        }
    }

    /// Remove the cells the cutter covers wholly: top becomes the cutter surface at the cell's far corner.
    pub fn cut(&mut self, c: [f64; 2], tip_z: f64, cutter: &Cutter) -> bool {
        let r = cutter.radius();
        let under = cutter.undercut();
        let Some((ax, bx)) = self.range(c[0] - r, c[0] + r, self.x0, self.nx, self.cell) else { return false };
        let Some((ay, by)) = self.range(c[1] - r, c[1] + r, self.y0, self.ny, self.cy) else { return false };
        // Nearly every cell under the cutter was cut by the pose before. The first level of the pyramid tells which
        // blocks still hold something above the lowest point of the cutter over them.
        let (nx, ny) = (self.nx, self.ny);
        let (x0, y0, cell, cy) = (self.x0, self.y0, self.cell, self.cy);
        let reach = |i: usize, o: f64, size: f64, at: f64| {
            let (lo, hi) = (o + i as f64 * size - at, o + (i + 1) as f64 * size - at);
            lo.abs().max(hi.abs())
        };
        let mut touched = false;
        for py in ay / F..=by / F {
            let rows = (py * F).max(ay)..=(py * F + F - 1).min(by);
            let fy_min = rows.clone().map(|i| reach(i, y0, cy, c[1])).fold(f64::INFINITY, f64::min);
            for px in ax / F..=bx / F {
                let columns = (px * F).max(ax)..=(px * F + F - 1).min(bx);
                if let Some(l) = self.levels.first() {
                    let top = l.v[py * l.nx + px];
                    if top <= up(tip_z) {
                        continue;
                    }
                    let fx_min = columns.clone().map(|i| reach(i, x0, cell, c[0])).fold(f64::INFINITY, f64::min);
                    match cutter.height((fx_min * fx_min + fy_min * fy_min).sqrt()) {
                        // The margin covers rounding where a tapered tip joins its cone.
                        Some(g) if up(tip_z + g - 1e-9) < top => {}
                        _ => continue,
                    }
                }
                let mut hit = false;
                for iy in rows.clone() {
                    let fy = reach(iy, y0, cy, c[1]);
                    for ix in columns.clone() {
                        let h = &mut self.h[iy * nx + ix];
                        if up(tip_z) >= *h {
                            continue;
                        }
                        let fx = reach(ix, x0, cell, c[0]);
                        let far = (fx * fx + fy * fy).sqrt();
                        let g = if under { cutter.opens(far, *h as f64 - tip_z) } else { cutter.height(far) };
                        let Some(g) = g else { continue };
                        let top = up(tip_z + g);
                        if top < *h {
                            *h = top;
                            hit = true;
                        }
                    }
                }
                if hit {
                    touched = true;
                    self.settle(px, py, nx, ny);
                }
            }
        }
        touched
    }

    /// Takes a lowered block of cells up through the pyramid, as far as it changes anything.
    fn settle(&mut self, mut px: usize, mut py: usize, mut lx: usize, mut ly: usize) {
        for lv in 0..self.levels.len() {
            let (below, rest) = self.levels.split_at_mut(lv);
            let from = below.last().map_or(&self.h, |l| &l.v);
            let mut m = NONE;
            for y in py * F..(py * F + F).min(ly) {
                for v in &from[y * lx + px * F..y * lx + (px * F + F).min(lx)] {
                    m = m.max(*v);
                }
            }
            let l = &mut rest[0];
            let old = &mut l.v[py * l.nx + px];
            if *old == m {
                return;
            }
            *old = m;
            (lx, ly) = (l.nx, l.ny);
            (px, py) = (px / F, py / F);
        }
    }

    fn refresh(&mut self, ax: usize, bx: usize, ay: usize, by: usize) {
        let (mut ax, mut bx, mut ay, mut by) = (ax, bx, ay, by);
        for lv in 0..self.levels.len() {
            let (pax, pbx, pay, pby) = (ax / F, bx / F, ay / F, by / F);
            let (lx, ly) = if lv == 0 { (self.nx, self.ny) } else { (self.levels[lv - 1].nx, self.levels[lv - 1].ny) };
            for py in pay..=pby {
                for px in pax..=pbx {
                    let mut m = NONE;
                    for y in (py * F)..((py * F + F).min(ly)) {
                        for x in (px * F)..((px * F + F).min(lx)) {
                            let s = if lv == 0 { self.h[y * lx + x] } else { self.levels[lv - 1].v[y * lx + x] };
                            if s > m {
                                m = s;
                            }
                        }
                    }
                    let l = &mut self.levels[lv];
                    l.v[py * l.nx + px] = m;
                }
            }
            ax = pax;
            bx = pbx;
            ay = pay;
            by = pby;
        }
    }

    /// Wood above the wide part of an undercut cutter: how deep it holds the cutter when that goes up. 0 when free.
    pub fn trapped(&self, c: [f64; 2], tip_z: f64, cutter: &Cutter) -> f64 {
        let r = cutter.radius();
        let Some((ax, bx)) = self.range(c[0] - r, c[0] + r, self.x0, self.nx, self.cell) else { return 0.0 };
        let Some((ay, by)) = self.range(c[1] - r, c[1] + r, self.y0, self.ny, self.cy) else { return 0.0 };
        let far = |lo: f64, size: f64, i: usize, at: f64| (lo + i as f64 * size - at).abs().max((lo + (i + 1) as f64 * size - at).abs());
        let mut held = 0.0f64;
        for iy in ay..=by {
            let fy = far(self.y0, self.cy, iy, c[1]);
            for ix in ax..=bx {
                let top = self.h[iy * self.nx + ix];
                let d = far(self.x0, self.cell, ix, c[0]).hypot(fy);
                // half a cell in from the edge, so that its own entry hole is free
                if top <= NONE || d > r - 0.5 * self.cell {
                    continue;
                }
                let depth = top as f64 - tip_z;
                if cutter.height(d).is_some_and(|h| depth > h + 1e-6) && cutter.opens(d, depth).is_none() {
                    held = held.max(depth - cutter.height(d).unwrap_or(0.0));
                }
            }
        }
        held
    }

    /// Deepest overlap of a cutter with the stock at a pose: max over cells of top - (tip + surface at the
    /// cell's nearest point), > 0 inside the stock. Used for rapids.
    pub fn flute_overlap(&self, c: [f64; 2], tip_z: f64, cutter: &Cutter, inflate: f64) -> f64 {
        let r = cutter.radius() + inflate;
        let Some((ax, bx)) = self.range(c[0] - r, c[0] + r, self.x0, self.nx, self.cell) else { return f64::NEG_INFINITY };
        let Some((ay, by)) = self.range(c[1] - r, c[1] + r, self.y0, self.ny, self.cy) else { return f64::NEG_INFINITY };
        let mut deepest = f64::NEG_INFINITY;
        for iy in ay..=by {
            let dy = 0.0;
            let _ = dy;
            for ix in ax..=bx {
                let v = self.h[iy * self.nx + ix];
                if v <= NONE {
                    continue;
                }
                // a cell counts when it lies wholly inside the cutter: the same rule as a cut, so the tool
                // can re-enter its own groove; a graze of less than the cell diagonal is not seen
                let (fx, fy) = (
                    (self.x0 + ix as f64 * self.cell - c[0]).abs().max((self.x0 + (ix + 1) as f64 * self.cell - c[0]).abs()),
                    (self.y0 + iy as f64 * self.cy - c[1]).abs().max((self.y0 + (iy + 1) as f64 * self.cy - c[1]).abs()),
                );
                let far = (fx * fx + fy * fy).sqrt();
                if far > r {
                    continue;
                }
                let g = cutter.height(far.min(cutter.radius())).unwrap_or(0.0);
                let d = v as f64 - (tip_z + g);
                if d > deepest {
                    deepest = d;
                }
            }
        }
        deepest
    }
}

impl Field {
    /// Direct access for the rotary walk (cells are (x, angle)).
    pub fn get(&self, ix: usize, iy: usize) -> f32 {
        self.h[iy * self.nx + ix]
    }

    /// All cells, row by row. After a change the pyramid needs `refresh_cells`.
    pub fn cells_mut(&mut self) -> &mut [f32] {
        &mut self.h
    }

    pub fn refresh_cells(&mut self, ax: usize, bx: usize, ay: usize, by: usize) {
        self.refresh(ax, bx, ay, by);
    }

    /// Highest value in the index window (inclusive). `floor` as for max_rect.
    pub fn max_window(&self, ax: usize, bx: usize, ay: usize, by: usize, floor: f64) -> f64 {
        self.highest([ax, bx.min(self.nx - 1), ay, by.min(self.ny - 1)], None, floor)
    }
}
