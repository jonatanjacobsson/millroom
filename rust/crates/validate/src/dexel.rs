//! Exact remaining stock of a round (rotary) job as X lines. The stock turns with A about the X axis, and a
//! line parallel to X stays parallel to X in the machine frame, so a cutter or a tool part meets a line in
//! one interval that follows from the height and the offset of the line alone. Undercuts and cuts off the
//! axis need nothing special: each line keeps its own list of solid intervals.
//!
//! The radial map in `rwalk` is a superset of this stock and does the culling; this model confirms what the
//! map reports (a finding against the stock is kept only when a line really is hit).
use crate::trace::P;
use millroom_geom::{Cutter, Tip};

/// mm. Far above every rounding error here, far below what a pose moves.
const SLACK: f64 = 1e-3;

/// The gap of a line without any stock, and of one that was never cut.
const EMPTY: [f32; 2] = [f32::NEG_INFINITY, f32::INFINITY];
const FULL: [f32; 2] = [f32::INFINITY, f32::NEG_INFINITY];

pub struct Dexel {
    grid: Grid,
    stock: Stock,
    /// The stock while a batch of cuts is taken from it, and that batch.
    busy: Option<std::thread::JoinHandle<(Stock, Vec<Cut>)>>,
    /// Cuts not taken yet. Only a question to the stock needs them, and many at once share the processors.
    waiting: Vec<Cut>,
    /// Threads a batch may use.
    pub threads: usize,
    /// Cuts to wait for before they are taken unasked.
    batch: usize,
    /// Whether cuts are taken at all. Without them a question gets the answer no, and `asked` tells its lines.
    kept: bool,
    asked: Lines,
    /// Lines followed, per row in order.
    rows: Rows,
    /// The same as a set, when it is not all of them.
    only: Option<std::sync::Arc<Lines>>,
    scratch: Vec<u32>,
}

#[derive(Clone, Default)]
struct Stock {
    lines: Vec<Line>,
    /// Per line a stretch without stock, around the last cut. A cut inside it changes nothing.
    gaps: Vec<[f32; 2]>,
}

/// A set of lines, one bit each. Empty until something is in it.
#[derive(Clone, Default)]
pub struct Lines(Vec<u64>);

impl Lines {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn join(&mut self, other: &Lines) {
        self.0.resize(self.0.len().max(other.0.len()), 0);
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a |= b);
    }

    fn put(&mut self, grid: &Grid, area: &Area) {
        self.0.resize((grid.n * grid.n).div_ceil(64), 0);
        for j in area.rows.clone() {
            let Some((k0, k1)) = grid.row(area, j) else { continue };
            for i in j * grid.n + k0..=j * grid.n + k1 {
                self.0[i / 64] |= 1 << (i % 64);
            }
        }
    }

    fn has(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|b| b >> (i % 64) & 1 == 1)
    }
}

/// The solid intervals of a line, in order. Two fit in place: most lines never have more.
#[derive(Clone, Default)]
struct Line {
    few: [[f64; 2]; 2],
    n: usize,
    /// All of them, once there were more than two.
    many: Vec<[f64; 2]>,
}

impl Line {
    fn solid(&self) -> &[[f64; 2]] {
        if self.n <= 2 {
            &self.few[..self.n]
        } else {
            &self.many
        }
    }

    fn put(&mut self, whole: [f64; 2]) {
        self.few[0] = whole;
        self.n = 1;
    }

    /// Take [a, b] out. True when there was any.
    fn remove(&mut self, a: f64, b: f64) -> bool {
        if self.n > 2 {
            return remove(&mut self.many, a, b);
        }
        let mut left = [[0.0; 2]; 4];
        let mut n = 0;
        let mut any = false;
        for s in &self.few[..self.n] {
            if s[1] <= a || s[0] >= b {
                left[n] = *s;
                n += 1;
                continue;
            }
            any = true;
            if s[0] < a {
                left[n] = [s[0], a];
                n += 1;
            }
            if s[1] > b {
                left[n] = [b, s[1]];
                n += 1;
            }
        }
        if any {
            if n > 2 {
                self.many = left[..n].to_vec();
            } else {
                self.few = [left[0], left[1]];
            }
            self.n = n;
        }
        any
    }
}

/// Where the lines are: `n` x `n` of them, `c` apart, over a circle of radius `r`.
#[derive(Clone, Copy)]
struct Grid {
    r: f64,
    c: f64,
    n: usize,
}

/// Cuts taken together.
const BATCH: usize = 4096;
type Rows = std::sync::Arc<Vec<Vec<u32>>>;

const LAZY: usize = 1 << 17;
/// Rows of lines one thread takes at a time.
const ROWS: usize = 8;

/// A cutter at one position of the program.
struct Cut {
    cutter: Cutter,
    bound: Bound,
    p: P,
    /// Sine and cosine of the angle.
    turn: (f64, f64),
    area: Area,
}

/// A rectangle of the machine frame in the turned stock: its corners and the rows of lines it reaches.
struct Area {
    q: [(f64, f64); 4],
    rows: std::ops::Range<usize>,
}

/// Radius of the cutter at height `h` above its tip (the largest radius whose surface lies at or below h).
pub fn rmax(c: &Cutter, h: f64) -> f64 {
    let r = c.radius();
    match c.tip {
        Tip::Flat => r,
        Tip::Ball => {
            if h >= r {
                r
            } else {
                (r * r - (r - h) * (r - h)).max(0.0).sqrt()
            }
        }
        _ => {
            let (mut lo, mut hi) = (0.0, r);
            if c.height(r).is_some_and(|g| g <= h) {
                return r;
            }
            for _ in 0..24 {
                let mid = 0.5 * (lo + hi);
                if c.height(mid).is_some_and(|g| g <= h) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo
        }
    }
}

/// The cutter a little too large: tells what a pose cannot change without the exact search.
pub struct Bound {
    r: f64,
    flute: f64,
    tip: Tip,
    /// Sine and cosine of a tapered tip.
    turn: (f64, f64),
    slack: f64,
}

impl Bound {
    pub fn new(c: &Cutter, slack: f64) -> Bound {
        let angle = if let Tip::TaperedBall { angle, .. } = c.tip { angle } else { 0.0 };
        Bound { r: c.radius(), flute: c.flute, tip: c.tip, turn: angle.to_radians().sin_cos(), slack }
    }

    pub fn tip(&self) -> Tip {
        self.tip
    }

    pub fn slack(&self) -> f64 {
        self.slack
    }

    pub fn top(&self) -> f64 {
        self.flute + self.slack
    }

    /// Square of the largest radius at height `h` above the tip.
    #[inline(always)]
    fn wide2(&self, h: f64) -> f64 {
        match self.tip {
            Tip::Ball => self.ball2(h),
            Tip::TaperedBall { tip_radius, .. } => self.taper2(tip_radius, h),
            _ => self.flat2(),
        }
    }

    #[inline(always)]
    pub fn flat2(&self) -> f64 {
        let r = self.r + self.slack;
        r * r
    }

    #[inline(always)]
    pub fn ball2(&self, h: f64) -> f64 {
        let r = self.r + self.slack;
        let ball = r * r - (r - h) * (r - h);
        let ball = if ball > 0.0 { ball } else { 0.0 } + self.slack * r;
        if h < r { ball } else { r * r }
    }

    #[inline(always)]
    pub fn taper2(&self, t: f64, h: f64) -> f64 {
        let r = self.r + self.slack;
        let (s, c) = self.turn;
        let t = t + self.slack;
        let ball = t * t - (t - h) * (t - h);
        let ball = if ball > 0.0 { ball } else { 0.0 };
        let w = t * c + (h - t * (1.0 - s)) * s / c + self.slack;
        let w = if w < r { w } else { r };
        (if h < t * (1.0 - s) { ball } else { w * w }) + self.slack * r
    }
}

impl Grid {
    fn centre(&self, i: usize) -> f64 {
        -self.r + (i as f64 + 0.5) * self.c
    }

    /// The rectangle [y0, y1] x [z0, z1] of the machine frame at the angle with this sine and cosine.
    fn area(&self, (sa, ca): (f64, f64), [y0, y1, z0, z1]: [f64; 4]) -> Area {
        // machine -> material
        let to = |y: f64, z: f64| (y * ca + z * sa, -y * sa + z * ca);
        let q = [to(y0, z0), to(y1, z0), to(y1, z1), to(y0, z1)];
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in &q {
            lo = lo.min(p.0);
            hi = hi.max(p.0);
        }
        let j0 = (((lo + self.r) / self.c - 0.5).ceil().max(0.0)) as usize;
        let j1f = ((hi + self.r) / self.c - 0.5).floor();
        let end = if j1f < 0.0 { 0 } else { (j1f as usize).min(self.n - 1) + 1 };
        Area { q, rows: j0..end }
    }

    /// First and last line of row `j` inside the area.
    fn row(&self, area: &Area, j: usize) -> Option<(usize, usize)> {
        let q = &area.q;
        let yc = self.centre(j);
        let (mut zlo, mut zhi) = (f64::INFINITY, f64::NEG_INFINITY);
        for e in 0..4 {
            let (p, s) = (q[e], q[(e + 1) % 4]);
            if (p.0 - yc) * (s.0 - yc) <= 0.0 && (p.0 - s.0).abs() > 1e-15 {
                let t = (yc - p.0) / (s.0 - p.0);
                let z = p.1 + t * (s.1 - p.1);
                zlo = zlo.min(z);
                zhi = zhi.max(z);
            } else if (p.0 - s.0).abs() <= 1e-15 && (p.0 - yc).abs() <= 1e-15 {
                zlo = zlo.min(p.1.min(s.1));
                zhi = zhi.max(p.1.max(s.1));
            }
        }
        if zlo > zhi {
            return None;
        }
        let k0 = (((zlo + self.r) / self.c - 0.5).ceil().max(0.0)) as usize;
        let k1f = ((zhi + self.r) / self.c - 0.5).floor();
        if k1f < 0.0 {
            return None;
        }
        let k1 = (k1f as usize).min(self.n - 1);
        (k0 <= k1).then_some((k0, k1))
    }

    /// Position of line `k` of row `j` in the machine frame.
    fn machine(&self, j: usize, k: usize, (sa, ca): (f64, f64)) -> (f64, f64) {
        let (y, z) = (self.centre(j), self.centre(k));
        (y * ca - z * sa, y * sa + z * ca)
    }

    /// Take one cut out of the rows from `from` on that `lines` holds. True when any stock was removed.
    fn cut(&self, cut: &Cut, from: usize, rows: &[Vec<u32>], lines: &mut [Line], gaps: &mut [[f32; 2]], ids: &mut Vec<u32>) -> bool {
        let Cut { cutter: c, bound, p, turn, area } = cut;
        let rc2 = SLACK * c.radius();
        let mut any = false;
        let end = area.rows.end.min(from + lines.len() / self.n);
        for (j, ks) in rows.iter().enumerate().take(end).skip(area.rows.start.max(from)) {
            if ks.is_empty() {
                continue;
            }
            let Some((k0, k1)) = self.row(area, j) else { continue };
            let ks = &ks[ks.partition_point(|k| (*k as usize) < k0)..];
            let y = self.centre(j);
            let (y0, z0) = (y * turn.1 - p.y, y * turn.0 - p.z);
            let first = (j - from) * self.n;
            if ids.len() < self.n {
                ids.resize(self.n, 0);
            }
            let mut n = 0;
            for &k in ks {
                let k = k as usize;
                if k > k1 {
                    break;
                }
                let gap = &gaps[first + k];
                let z = self.centre(k);
                let (dw, h) = (y0 - z * turn.0, z0 + z * turn.1);
                // Squared half length of the cut on this line, and the room on both sides of the axis.
                let half2 = bound.wide2(h + SLACK) - dw * dw + rc2;
                let (left, right) = (p.x - gap[0] as f64 - SLACK, gap[1] as f64 - p.x - SLACK);
                let room = if left < right { left } else { right };
                // Without a branch: which lines pass is hard to foresee.
                ids[n] = k as u32;
                n += ((half2 > 0.0) & ((room < 0.0) | (room * room < half2))) as usize;
            }
            for &k in &ids[..n] {
                let (ly, lz) = self.machine(j, k as usize, *turn);
                let h = lz - p.z;
                if !(0.0..=c.flute).contains(&h) {
                    continue;
                }
                let rm = rmax(c, h);
                let dw = ly - p.y;
                if dw.abs() >= rm {
                    continue;
                }
                let hx = (rm * rm - dw * dw).sqrt();
                let line = &mut lines[first + k as usize];
                any |= line.remove(p.x - hx, p.x + hx);
                let line = line.solid();
                let next = line.partition_point(|s| s[1] <= p.x);
                let left = next.checked_sub(1).map_or(f32::NEG_INFINITY, |n| line[n][1] as f32);
                gaps[first + k as usize] = [left, line.get(next).map_or(f32::INFINITY, |s| s[0] as f32)];
            }
        }
        any
    }
}

impl Stock {
    /// Take these cuts. A line only sees its own cuts, in the order of the program, so the rows can be shared out.
    fn take(&mut self, grid: Grid, rows: &Rows, cuts: &[Cut], threads: usize) {
        let part = ROWS * grid.n;
        let mut parts = self.lines.chunks_mut(part).zip(self.gaps.chunks_mut(part)).enumerate();
        let work = |(i, (lines, gaps)): (usize, (&mut [Line], &mut [[f32; 2]])), ids: &mut Vec<u32>| {
            let own = i * ROWS..((i + 1) * ROWS).min(grid.n);
            if rows[own.clone()].iter().all(Vec::is_empty) {
                return;
            }
            for cut in cuts {
                if cut.area.rows.start < own.end && cut.area.rows.end > own.start {
                    grid.cut(cut, own.start, rows, lines, gaps, ids);
                }
            }
        };
        // Starting threads costs more than a few cuts do.
        if cuts.len() < 64 || threads < 2 {
            let mut ids = vec![];
            return parts.for_each(|p| work(p, &mut ids));
        }
        let parts = std::sync::Mutex::new(&mut parts);
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    let mut ids = vec![];
                    loop {
                        let next = parts.lock().unwrap().next();
                        let Some(p) = next else { break };
                        work(p, &mut ids);
                    }
                });
            }
        });
    }
}

impl Dexel {
    /// Stock of radius `r` between x0 and x1; the line spacing `cell` is widened to keep at most 400 lines a side.
    pub fn new(r: f64, section: &millroom_geom::Section, x0: f64, x1: f64, cell: f64) -> Dexel {
        let c = cell.max(2.0 * r / 400.0);
        let n = ((2.0 * r / c).ceil() as usize).max(1);
        let grid = Grid { r, c, n };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let mut d = Dexel { grid, stock: Stock { lines: vec![Line::default(); n * n], gaps: vec![EMPTY; n * n] }, busy: None, waiting: vec![], threads, batch: BATCH, kept: true, asked: Lines::default(), rows: Rows::default(), only: None, scratch: vec![] };
        let mut rows = vec![vec![]; n];
        for j in 0..n {
            for k in 0..n {
                let (y, z) = (grid.centre(j), grid.centre(k));
                if section.has(y, z, r) {
                    d.stock.lines[j * n + k].put([(x0 + section.from(y, z)).min(x1), x1]);
                    d.stock.gaps[j * n + k] = FULL;
                    rows[j].push(k as u32);
                }
            }
        }
        d.rows = Rows::new(rows);
        d
    }

    /// The stock as it is now, for one thread. It leaves its cuts waiting until it is asked: mostly it never is.
    pub fn copy(&mut self) -> Dexel {
        let stock = if self.kept {
            self.settle();
            self.stock.clone()
        } else {
            Stock::default()
        };
        Dexel { grid: self.grid, stock, busy: None, waiting: vec![], threads: 1, batch: LAZY, kept: self.kept, asked: Lines::default(), rows: self.rows.clone(), only: self.only.clone(), scratch: vec![] }
    }

    /// Take no cuts from here on.
    pub fn leave(&mut self) {
        self.kept = false;
    }

    pub fn asked(&self) -> &Lines {
        &self.asked
    }

    /// Take cuts again, but follow only these lines. No other may be asked for.
    pub fn follow(&mut self, only: &Lines) {
        let n = self.grid.n;
        let rows = self.rows.iter().enumerate().map(|(j, ks)| ks.iter().copied().filter(|k| only.has(j * n + *k as usize)).collect());
        self.rows = Rows::new(rows.collect());
        self.only = Some(std::sync::Arc::new(only.clone()));
        self.kept = true;
    }

    /// Free the memory. Only `asked` stays.
    pub fn forget(&mut self) {
        (self.stock, self.waiting) = (Stock::default(), vec![]);
        self.kept = false;
    }

    pub fn spacing(&self) -> f64 {
        self.grid.c
    }

    /// Remove what the cutter at `p` occupies.
    pub fn cut(&mut self, c: &Cutter, p: P) {
        if !self.kept {
            return;
        }
        let cut = self.at(c, p);
        self.waiting.push(cut);
        if self.waiting.len() < self.batch {
            return;
        }
        if self.threads < 2 {
            return self.settle();
        }
        // The walk goes on while the batch is taken.
        let spare = self.ready();
        let cuts = std::mem::replace(&mut self.waiting, spare);
        let (grid, rows, threads, mut stock) = (self.grid, self.rows.clone(), self.threads, std::mem::take(&mut self.stock));
        self.busy = Some(std::thread::spawn(move || {
            stock.take(grid, &rows, &cuts, threads);
            (stock, cuts)
        }));
    }

    /// The same at once. True when any stock was removed.
    pub fn cut_now(&mut self, c: &Cutter, p: P) -> bool {
        if !self.kept {
            let cut = self.at(c, p);
            self.asked.put(&self.grid, &cut.area);
            return false;
        }
        self.settle();
        let cut = self.at(c, p);
        self.grid.cut(&cut, 0, &self.rows, &mut self.stock.lines, &mut self.stock.gaps, &mut self.scratch)
    }

    fn at(&self, c: &Cutter, p: P) -> Cut {
        let rc = c.radius();
        let a = p.a.to_radians();
        let turn = (a.sin(), a.cos());
        Cut { cutter: *c, bound: Bound::new(c, SLACK), p, turn, area: self.grid.area(turn, [p.y - rc, p.y + rc, p.z, p.z + c.flute]) }
    }

    /// Wait for the batch that is being taken. Returns its list, empty, to use again.
    fn ready(&mut self) -> Vec<Cut> {
        let Some(busy) = self.busy.take() else { return vec![] };
        let (stock, mut cuts) = busy.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
        self.stock = stock;
        cuts.clear();
        cuts
    }

    /// Take all cuts so far.
    fn settle(&mut self) {
        self.ready();
        if !self.waiting.is_empty() {
            self.stock.take(self.grid, &self.rows, &self.waiting, self.threads);
            self.waiting.clear();
        }
    }

    /// Whether the solid `extent(y, z) -> (x0, x1)` shares more than 1e-6 mm along X with the remaining stock, on a
    /// line inside [y0, y1] x [z0, z1] of the machine frame at angle `a` (degrees).
    pub fn touches(&mut self, a_deg: f64, rect: [f64; 4], extent: impl Fn(f64, f64) -> Option<(f64, f64)>) -> bool {
        let a = a_deg.to_radians();
        let turn = (a.sin(), a.cos());
        let area = self.grid.area(turn, rect);
        if !self.kept {
            self.asked.put(&self.grid, &area);
            return false;
        }
        self.settle();
        for j in area.rows.clone() {
            let Some((k0, k1)) = self.grid.row(&area, j) else { continue };
            for k in k0..=k1 {
                // A line that was not followed says nothing: better no answer than a wrong "clear".
                assert!(self.only.as_ref().is_none_or(|only| only.has(j * self.grid.n + k)), "the exact stock was asked for a line it does not follow");
                let line = self.stock.lines[j * self.grid.n + k].solid();
                if line.is_empty() {
                    continue;
                }
                let (ly, lz) = self.grid.machine(j, k, turn);
                if let Some((e0, e1)) = extent(ly, lz) {
                    if line.iter().any(|s| e1.min(s[1]) - e0.max(s[0]) > 1e-6) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Take [a, b] out of the sorted solid intervals of a line.
fn remove(v: &mut Vec<[f64; 2]>, a: f64, b: f64) -> bool {
    let Some(i) = v.iter().position(|s| s[1] > a && s[0] < b) else { return false };
    let last = i + v[i..].iter().take_while(|s| s[0] < b).count() - 1;
    let (left, right) = ([v[i][0], a], [b, v[last][1]]);
    match (left[0] < a, right[1] > b) {
        (true, true) if i == last => {
            v[i] = left;
            v.insert(i + 1, right);
        }
        (true, true) => {
            v[i] = left;
            v[last] = right;
            v.drain(i + 1..last);
        }
        (true, false) => {
            v[i] = left;
            v.drain(i + 1..=last);
        }
        (false, true) => {
            v[last] = right;
            v.drain(i..last);
        }
        (false, false) => {
            v.drain(i..=last);
        }
    }
    true
}
