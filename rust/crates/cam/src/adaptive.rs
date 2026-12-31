//! Clearing with a limited width of cut, so that one pass may be deep.
//!
//! `K` is the area where the middle of the cutter has been, so the wood is gone within one radius of it. It grows in
//! small steps from a hole that is made on a helix until it fills the area where the middle may be. Wood that a
//! place outside `K` meets lies more than a radius from `K`. When a round area of radius `q` around that place's own
//! side lies in `K`, the contact is known in advance: it is a triangle with the sides `r`, `r` and `q`. So each step
//! goes only as far as the contact allows (`Limits`), less where the cut is hollow and the wood wraps around the
//! cutter. What a step adds is cut in climb direction, and the way back leads through `K`.
//! The new cuts are then measured against what the earlier ones really left (`look`), and a step that meets too much
//! wood is made again, shorter there.
//!
//! `Guard` knows nothing of this. It reads the finished program and measures the contact, what is left and
//! what is cut too much. What it does not accept is not posted.
use crate::flat::*;
use crate::post::{show, Out, RAMP};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::f64::consts::{FRAC_PI_2, TAU};

// The lengths, shares and angles here are choices that hold up in simulation. None is a measured limit of a cutter.

/// Where the cut turns on the spot the way goes on in films of this thickness: thinner than what one edge takes in one turn.
const PEEL: f64 = 0.03;
/// Films thinner than this are not cut. The paths themselves are only this exact.
const FILM: f64 = 0.012;
/// Room to the walls, in cutter radii, from which the cutter clears a narrow place in loops.
const LOOPS: f64 = 0.3;
/// Sharp corners reach at most this far out of the round ones, in cutter radii, before they count as a slot.
const CORNER: f64 = 0.7;
/// A step that meets too much wood is tried again, shorter by this share around the place.
const SLOWER: f64 = 0.8;
const TRIES: usize = 5;
/// Distance between two places of a new cut where its contact is measured.
const LOOK: f64 = 0.14;
/// Degrees over the contact of a straight cut from which a step counts as too much. The rest of `MORE` is for the
/// ways in and for the rounding of the program.
const WATCH: f64 = 7.0;
/// Points of outlines that may be worked through, with `EACH` more for every step. This is about a minute.
const WORK: usize = 20_000_000;
const EACH: usize = 3000;

/// The widest stepover, as a share of the cutter.
pub const WIDEST: f64 = 0.5;

pub struct Job<'a> {
    /// Radius of the cutter at the top of the cut, and of the flat part of its end.
    pub r: f64,
    pub flat: f64,
    pub over: f64,
    pub levels: &'a [f64],
    /// Deepest cut in the full width of the cutter.
    pub slot: f64,
    /// Height over the last floor where the cutter may arrive straight down.
    pub rest: f64,
    pub max_lines: usize,
}

type Region = Vec<Shape>;

fn toward(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}

/// Edges in cells, for the nearest one to a place.
struct Near {
    at: P2,
    cell: f64,
    n: [usize; 2],
    first: Vec<u32>,
    list: Vec<u32>,
    edges: Vec<(P2, P2)>,
}

impl Near {
    fn new(shapes: &[Shape], cell: f64) -> Near {
        let mut edges = vec![];
        for r in shapes.iter().flatten() {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                let n = (dist(a, b) / (2.0 * cell)).ceil().max(1.0) as usize;
                edges.extend((0..n).map(|k| (toward(a, b, k as f64 / n as f64), toward(a, b, (k + 1) as f64 / n as f64))));
            }
        }
        Near::of(edges, cell)
    }

    fn of(edges: Vec<(P2, P2)>, cell: f64) -> Near {
        let b = edges.iter().flat_map(|e| [e.0, e.1]).fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        });
        let b = if edges.is_empty() { [0.0; 4] } else { b };
        let n = [((b[2] - b[0]) / cell) as usize + 1, ((b[3] - b[1]) / cell) as usize + 1];
        let mut near = Near { at: [b[0], b[1]], cell, n, first: vec![0; n[0] * n[1] + 1], list: vec![], edges };
        let spans: Vec<[usize; 4]> = near.edges.iter().map(|(a, b)| near.span([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]).unwrap_or([1, 1, 0, 0])).collect();
        for s in &spans {
            for y in s[1]..=s[3] {
                for x in s[0]..=s[2] {
                    near.first[y * n[0] + x + 1] += 1;
                }
            }
        }
        for i in 1..near.first.len() {
            near.first[i] += near.first[i - 1];
        }
        let mut next = near.first.clone();
        near.list = vec![0; near.first[near.first.len() - 1] as usize];
        for (i, s) in spans.iter().enumerate() {
            for y in s[1]..=s[3] {
                for x in s[0]..=s[2] {
                    let k = &mut next[y * n[0] + x];
                    near.list[*k as usize] = i as u32;
                    *k += 1;
                }
            }
        }
        near
    }

    fn span(&self, lo: P2, hi: P2) -> Option<[usize; 4]> {
        let f = |v: f64, k: usize| ((v - self.at[k]) / self.cell).floor();
        let (a, b, c, d) = (f(lo[0], 0), f(lo[1], 1), f(hi[0], 0), f(hi[1], 1));
        if c < 0.0 || d < 0.0 || a >= self.n[0] as f64 || b >= self.n[1] as f64 {
            return None;
        }
        Some([a.max(0.0) as usize, b.max(0.0) as usize, (c as usize).min(self.n[0] - 1), (d as usize).min(self.n[1] - 1)])
    }

    fn each(&self, p: P2, reach: f64, mut f: impl FnMut(P2, P2)) {
        let Some(s) = self.span([p[0] - reach, p[1] - reach], [p[0] + reach, p[1] + reach]) else { return };
        for y in s[1]..=s[3] {
            for x in s[0]..=s[2] {
                let c = y * self.n[0] + x;
                for i in &self.list[self.first[c] as usize..self.first[c + 1] as usize] {
                    let (a, b) = self.edges[*i as usize];
                    f(a, b);
                }
            }
        }
    }

    /// The nearest place on an edge, when it is within `reach`.
    fn nearest(&self, p: P2, reach: f64) -> Option<(f64, P2)> {
        let mut best = (reach, None);
        self.each(p, reach, |a, b| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = d[0] * d[0] + d[1] * d[1];
            let t = if l > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
            let q = toward(a, b, t);
            let g = dist(p, q);
            if g < best.0 {
                best = (g, Some(q));
            }
        });
        best.1.map(|q| (best.0, q))
    }
}

fn done<B>(t: std::thread::ScopedJoinHandle<B>) -> B {
    t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
}

/// `f` of each, by several threads when there are many.
fn shared<A: Sync, B: Send>(list: &[A], f: impl Fn(&A) -> B + Sync) -> Vec<B> {
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    if list.len() < 100 || n < 2 {
        return list.iter().map(f).collect();
    }
    let f = &f;
    std::thread::scope(|s| {
        let parts: Vec<_> = list.chunks(list.len().div_ceil(n)).map(|l| s.spawn(move || l.iter().map(f).collect::<Vec<B>>())).collect();
        parts.into_iter().flat_map(done).collect()
    })
}

/// The points of a ring at most `step` apart. True for its own points.
fn dense(r: &[P2], step: f64) -> Vec<(P2, bool)> {
    let mut out = vec![];
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        let n = (dist(a, b) / step).ceil().max(1.0) as usize;
        out.extend((0..n).map(|k| (toward(a, b, k as f64 / n as f64), k == 0)));
    }
    out
}

/// The line from length `a` to length `b`.
fn piece_of(l: &[P2], a: f64, b: f64) -> Vec<P2> {
    let mut out = vec![];
    let mut s = 0.0;
    for w in l.windows(2) {
        let n = dist(w[0], w[1]).max(1e-9);
        let (u, v) = (((a - s) / n).max(0.0), ((b - s) / n).min(1.0));
        if u < v {
            if out.is_empty() {
                out.push(toward(w[0], w[1], u));
            }
            out.push(toward(w[0], w[1], v));
        }
        s += n;
    }
    out
}

fn tidy(k: Region) -> Region {
    let big = |r: &Ring| r.len() > 2 && area(r).abs() > 1e-4;
    k.into_iter().filter(|s| big(&s[0])).map(|s| s.iter().map(|r| thin(r, 0.003)).filter(big).collect::<Shape>()).filter(|s| !s.is_empty()).collect()
}

/// How far a step may go so that the contact stays within that of a straight cut `over` wide.
#[derive(Clone, Copy)]
struct Limits {
    r: f64,
    over: f64,
    cos: f64,
}

impl Limits {
    /// Where the new edge has the radius `q`.
    fn to(&self, q: f64) -> f64 {
        let r = self.r;
        (q + r - (q * q + r * r + 2.0 * q * r * self.cos).sqrt()).min(self.over).max(PEEL.min(self.over))
    }
}

enum Kind {
    /// Nothing to cut: the wood is gone when the cuts around it are done.
    Air(Shape),
    /// Down on a helix.
    Entry(P2, f64),
    /// Around narrow places in shallow steps.
    Slot(Vec<Ring>),
    /// Along the new edge from one place on the old one to another.
    Run(Vec<P2>),
    /// All around: each point with its foot on the old edge.
    Lap(Vec<(P2, P2, bool)>),
}

struct Piece {
    kind: Kind,
    /// The step of growth that it belongs to, and the part of that step.
    step: usize,
    group: usize,
    needs: Vec<usize>,
}

/// What the machine does at each level.
enum Go {
    Entry(P2, f64),
    Slot(Vec<Ring>),
    Hop(P2),
    Feed(Vec<P2>),
}

#[derive(Default, Clone)]
struct Cell {
    step: usize,
    last: Vec<usize>,
}

/// A step that is not taken yet: the new area, its cuts and the parts that were added.
struct Next {
    k: Region,
    found: Vec<(usize, Kind)>,
    new: Vec<Shape>,
    /// Paths that count as cut, whether the cutter has to go there or not.
    air: Vec<Vec<P2>>,
}

struct Grow<'a> {
    job: &'a Job<'a>,
    limits: Limits,
    part: Region,
    /// `K` after each step.
    k: Vec<Region>,
    pieces: Vec<Piece>,
    groups: Vec<Region>,
    cells: HashMap<(i64, i64), Cell>,
    /// Place in the list of radii that worked last.
    last: usize,
    work: usize,
    cuts: Cuts,
    /// The same without those that are not cut.
    wood: Wood,
    /// What the last step added.
    fresh: Region,
    /// Where the last step had to be shorter.
    slower: Vec<Near>,
}

/// All paths so far, in cells.
struct Cuts {
    cell: f64,
    lines: HashMap<(i64, i64), Vec<(P2, P2)>>,
}

impl Cuts {
    fn add(&mut self, a: P2, b: P2) {
        let n = (dist(a, b) / self.cell).ceil().max(1.0) as usize;
        for k in 0..n {
            let (a, b) = (toward(a, b, k as f64 / n as f64), toward(a, b, (k + 1) as f64 / n as f64));
            let c = |v: f64| (v / self.cell).floor() as i64;
            for y in c(a[1].min(b[1]))..=c(a[1].max(b[1])) {
                for x in c(a[0].min(b[0]))..=c(a[0].max(b[0])) {
                    self.lines.entry((x, y)).or_default().push((a, b));
                }
            }
        }
    }

    /// Distance to the nearest path. Beyond `reach` it is 9.
    fn gap(&self, p: P2, reach: f64) -> f64 {
        for reach in [0.02, reach] {
            let c = |v: f64| (v / self.cell).floor() as i64;
            let mut best = reach;
            for y in c(p[1] - reach)..=c(p[1] + reach) {
                for x in c(p[0] - reach)..=c(p[0] + reach) {
                    for (a, b) in self.lines.get(&(x, y)).into_iter().flatten() {
                        best = best.min(segment_distance(p, *a, *b));
                    }
                }
            }
            if best < reach {
                return best;
            }
        }
        9.0
    }
}

impl Grow<'_> {
    fn now(&self) -> &Region {
        &self.k[self.k.len() - 1]
    }

    fn worked(&mut self, points: usize) -> Result<(), String> {
        self.work += points;
        if self.work > WORK {
            return Err(".strategy: this drawing is too large or has too many points for adaptive clearing with this cutter. Take a larger stepover or cutter, or leave strategy out".into());
        }
        Ok(())
    }

    /// The straight and slightly round parts of the edge move out as far as their own roundness allows.
    fn front(&self, t: &Near, near: &Near, slower: &[Near]) -> Vec<Ring> {
        let (r, over) = (self.limits.r, self.limits.over);
        let step = (0.2 * r).min(0.6);
        let rings: Vec<Vec<P2>> = self.now().iter().flatten().map(|r| dense(r, step).into_iter().map(|p| p.0).collect()).collect();
        let mut out = vec![];
        for p in &rings {
            let n = p.len();
            let mut a = vec![0.0; n];
            let mut normal = vec![[0.0, 0.0]; n];
            let mut rooms = vec![over; n];
            let mut braked = vec![false; n];
            for i in 0..n {
                let (b, c) = (p[(i + n - 1) % n], p[(i + 1) % n]);
                let l = dist(b, c).max(1e-9);
                let v = [(c[1] - b[1]) / l, -(c[0] - b[0]) / l];
                normal[i] = v;
                let room = t.nearest(p[i], over + 0.02).map_or(over + 0.02, |x| x.0);
                rooms[i] = room;
                if room < 0.004 {
                    continue;
                }
                // The rim of the cutter ahead, where the contact may end: some place of the old edge must have it gone.
                let sin = (1.0 - self.limits.cos * self.limits.cos).sqrt();
                let rim = [p[i][0] + r * (self.limits.cos * v[0] - sin * v[1]), p[i][1] + r * (self.limits.cos * v[1] + sin * v[0])];
                let mut far = 0.0f64;
                near.each(rim, r, |x, _| {
                    let w = [rim[0] - x[0], rim[1] - x[1]];
                    let along = w[0] * v[0] + w[1] * v[1];
                    let k = along * along - w[0] * w[0] - w[1] * w[1] + r * r;
                    if k > 0.0 {
                        far = far.max(k.sqrt() - along);
                    }
                });
                a[i] = far.min(over).min(room);
                // fading out, or the edge would get a bend of its own there
                for s in slower {
                    if let Some((d, _)) = s.nearest(p[i], 4.0 * r) {
                        a[i] *= 1.0 - (1.0 - SLOWER) * ((4.0 * r - d) / (2.8 * r)).min(1.0);
                        braked[i] = true;
                    }
                }
            }
            // the least around each place, and then the mean of that: smooth, and nowhere more than allowed
            let w = 2;
            if n > 2 * w + 1 {
                let low: Vec<f64> = (0..n).map(|i| (0..=2 * w).map(|k| a[(i + n + k - w) % n]).fold(f64::INFINITY, f64::min)).collect();
                a = (0..n).map(|i| (0..=2 * w).map(|k| low[(i + n + k - w) % n]).sum::<f64>() / (2 * w + 1) as f64).collect();
            }
            // out only as steeply as the contact has room for, back as steeply as it likes
            let whole = self.limits.cos.acos();
            let rise = |a: f64| (whole - (1.0 - a / r).acos()).clamp(0.03, 0.7).tan();
            for k in 0..2 * n {
                let (i, j) = (k % n, (k + 1) % n);
                a[j] = a[j].min(a[i] + rise(a[i]) * dist(p[i], p[j]));
            }
            for k in (0..2 * n).rev() {
                let (i, j) = (k % n, (k + 1) % n);
                a[i] = a[i].min(a[j] + dist(p[i], p[j]));
            }
            // all the way where next to nothing would be left, by no more than a bend that the contact has room for
            for i in 0..n {
                if a[i] > 0.02 && !braked[i] && rooms[i] < over + 0.02 && rooms[i] - a[i] < (0.1 * over).min((rise(a[i]) + 0.04) * step) {
                    a[i] = rooms[i] + 0.02;
                }
            }
            let mut i = 0;
            while i < n {
                if a[i] < 0.004 && a[(i + 1) % n] < 0.004 {
                    i += 1;
                    continue;
                }
                let mut j = i + 1;
                while j < n && j - i < 100 && a[j % n] >= 0.004 {
                    j += 1;
                }
                let on = |k: usize, d: f64| {
                    let k = k % n;
                    [p[k][0] + d * normal[k][0], p[k][1] + d * normal[k][1]]
                };
                let mut strip: Ring = (i..=j).map(|k| on(k, -0.01)).collect();
                strip.extend((i..=j).rev().map(|k| on(k, a[k % n])));
                out.push(strip);
                i = j;
            }
        }
        out
    }

    /// Steps until nothing is left that a step can take.
    fn all(&mut self, t: &[Shape], radii: &[f64], slow: bool) -> Result<(), String> {
        self.fresh.clear();
        while self.step(t, radii, slow, false)? || self.step(t, radii, slow, true)? {}
        Ok(())
    }

    /// Boxes around what the last step added, with `room` around them: elsewhere nothing has changed since it was
    /// tried. None when that is most of the area.
    fn busy(&self, room: f64) -> Option<Region> {
        let mut boxes: Vec<[f64; 4]> = vec![];
        for (p, _) in self.fresh.iter().flatten().flat_map(|q| dense(q, self.limits.r)) {
            let own = [p[0] - room, p[1] - room, p[0] + room, p[1] + room];
            match boxes.iter_mut().rev().find(|b| b[0] <= own[2] && own[0] <= b[2] && b[1] <= own[3] && own[1] <= b[3]) {
                Some(b) => *b = [b[0].min(own[0]), b[1].min(own[1]), b[2].max(own[2]), b[3].max(own[3])],
                None => boxes.push(own),
            }
        }
        let ring = |b: &[f64; 4]| vec![[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
        let all = bounds(&self.part);
        let busy = union(boxes.iter().map(ring).collect());
        let inner = common(&busy, &[vec![ring(&all)]]);
        (!busy.is_empty() && size(&inner) < 0.7 * (all[2] - all[0]) * (all[3] - all[1])).then_some(busy)
    }

    /// One step within `t`. The largest radius that gets on is taken; `slow` goes on in films.
    fn step(&mut self, t: &[Shape], radii: &[f64], slow: bool, whole: bool) -> Result<bool, String> {
        let (r, over) = (self.limits.r, self.limits.over);
        let points = |s: &[Shape]| s.iter().flatten().map(Vec::len).sum::<usize>();
        let near = Near::new(self.now(), 0.7 * r);
        let wall = Near::new(t, 0.7 * r);
        // only what lies around the moving parts of the edge has to be looked at
        let reach = 2.0 * radii[self.last.saturating_sub(1)].max(r) + 2.0 * over;
        let busy = if whole { None } else { self.busy(reach) };
        let cut_out = |s: &[Shape]| busy.as_ref().map_or_else(|| s.to_vec(), |b| common(s, b));
        let (k, t) = (cut_out(self.now()), &cut_out(t)[..]);
        let all = points(&k) + points(t) + (points(self.now()) + near.edges.len()) / 8;
        self.worked(all * 4 + EACH)?;
        let ahead = |cand: &[Shape], least: f64| -> Vec<Shape> {
            let mut new = without(cand, &k);
            new.retain(|s| {
                let (mut touch, mut far) = (false, 0.0f64);
                for p in s.iter().flatten() {
                    let d = near.nearest(*p, 1.5 * over + 0.1).map_or(1.5 * over + 0.1, |x| x.0);
                    touch |= d < 0.01;
                    far = far.max(d);
                }
                touch && far > least
            });
            new
        };
        if slow {
            let new = ahead(&common(&offset(&k, PEEL.min(over)), t), FILM);
            if new.is_empty() {
                return Ok(false);
            }
            let next = self.build(new, &near, &k, busy.as_ref());
            return Ok(self.add(next));
        }
        let spots = {
            let p: Vec<(P2, P2)> = self.now().iter().flatten().flat_map(|q| dense(q, (0.2 * r).min(0.6))).map(|p| (p.0, p.0)).collect();
            Near::of(p, 0.6 * r)
        };
        let mut slower: Vec<Near> = std::mem::take(&mut self.slower);
        slower.pop();
        for turn in 0..=TRIES {
            self.worked(all * 4)?;
            let scale = SLOWER.powi(turn as i32);
            // the largest radius of these that gets on
            let open = |from: usize, to: usize| {
                (from..to).find_map(|i| {
                    let q = radii[i];
                    let a = self.limits.to(q) * scale;
                    let room = common(&offset(&k, a), t);
                    let found = ahead(&common(&offset(&offset(&room, -q), q), t), (0.25 * a).max(FILM));
                    (!found.is_empty()).then_some((i, found))
                })
            };
            let last = self.last;
            let (front, before, now) = std::thread::scope(|s| {
                let front = s.spawn(|| ahead(&common(&union(self.front(&wall, &spots, &slower)), t), (0.1 * over).max(FILM)));
                let before = s.spawn(|| open(last.saturating_sub(1), last));
                let now = open(last, last + 1);
                (done(front), done(before), now)
            });
            let found = before.or(now).or_else(|| if front.is_empty() { open(last + 1, radii.len()) } else { None });
            let mut new = vec![];
            if let Some((i, found)) = found {
                self.last = i;
                new = found;
            }
            new.extend(front);
            if new.is_empty() {
                return Ok(false);
            }
            let mut next = self.build(new, &near, &k, busy.as_ref());
            let hot = self.look(&mut next);
            if hot.is_empty() || turn == TRIES {
                self.slower = slower;
                return Ok(self.add(next));
            }
            slower.push(Near::of(hot.into_iter().map(|p| (p, p)).collect(), 2.0 * r));
        }
        Ok(true)
    }

    /// Places where the cutter would meet more wood than it should, by the paths that are there already. What cuts
    /// nothing at all is taken out: along the edge of a dent that was free already, and at both ends of a cut.
    fn look(&self, next: &mut Next) -> Vec<P2> {
        let most = self.limits.cos.acos().to_degrees() + WATCH;
        let lines: Vec<Vec<P2>> = next.found.iter().map(|(_, kind)| match kind {
            Kind::Run(l) => l.clone(),
            Kind::Lap(l) => l.iter().map(|p| p.0).chain(l.first().map(|p| p.0)).collect(),
            _ => vec![],
        }).collect();
        // each bit of each line: from where to where it cuts, and the hot places
        let mut bits: Vec<(usize, usize, f64)> = vec![];
        for (n, line) in lines.iter().enumerate() {
            let mut before = 0.0;
            for (i, w) in line.windows(2).enumerate() {
                bits.push((n, i, before));
                before += dist(w[0], w[1]);
            }
        }
        let one = |(n, i, before): &(usize, usize, f64)| {
            let (line, before) = (&lines[*n], *before);
            let (mut from, mut to, mut hot) = (f64::INFINITY, 0.0f64, vec![]);
            let (a, b) = (line[*i], line[i + 1]);
            let l = dist(a, b);
            if l < 1e-9 {
                return (from, to, hot);
            }
            let (t, n) = (heading(a, b), (l / LOOK).ceil() as usize);
            let mut late: VecDeque<(P2, P2)> = line[i.saturating_sub(8)..=*i].windows(2).map(|w| (w[0], w[1])).collect();
            for k in 0..=n {
                let (p, s) = (toward(a, b, k as f64 / n as f64), before + l * k as f64 / n as f64);
                if k > 0 {
                    late.push_back((a, p));
                }
                let c = self.wood.contact(p, t, &late);
                if k > 0 {
                    late.pop_back();
                }
                if c > 2.0 {
                    (from, to) = (from.min(s - LOOK), to.max(s + LOOK));
                }
                if c > most && s > 0.0 {
                    hot.push(p);
                }
            }
            (from, to, hot)
        };
        let all = shared(&bits, one);
        let mut hot = vec![];
        let mut span = vec![(f64::INFINITY, 0.0f64); lines.len()];
        for ((n, _, _), (a, b, h)) in bits.iter().zip(all) {
            span[*n] = (span[*n].0.min(a), span[*n].1.max(b));
            hot.extend(h);
        }
        for ((_, kind), (a, b)) in next.found.iter_mut().zip(span) {
            next.air.push(match kind {
                Kind::Run(l) => std::mem::replace(l, piece_of(l, a, b)),
                Kind::Lap(l) if a > b => std::mem::take(l).into_iter().map(|p| p.0).collect(),
                _ => continue,
            });
        }
        next.found.retain(|(_, k)| !matches!(k, Kind::Run(l) if l.len() < 2) && !matches!(k, Kind::Lap(l) if l.is_empty()));
        hot
    }

    /// `old` is the part of `K` in the boxes `busy`.
    fn build(&self, new: Vec<Shape>, near: &Near, old: &Region, busy: Option<&Region>) -> Next {
        let over = self.limits.over;
        // a hair wider, so that no seam stays between the old and the new
        let new = offset(&union(new.into_iter().flatten().collect()), 0.002);
        let k = union(old.iter().chain(&new).flatten().cloned().collect());
        // where the cutter fits without touching wood counts as well: small holes and dents in the edge are gone
        let q = 0.95 * self.job.flat;
        let k = union(k.iter().chain(&offset(&offset(&k, q), -q)).flatten().cloned().collect());
        let k = if busy.is_some() { union(k.iter().chain(self.now()).flatten().cloned().collect()) } else { k };
        let k = tidy(common(&k, &self.part));
        let new = without(&k, self.now());
        let first = self.groups.len();
        let edges: Vec<Near> = new.iter().map(|s| Near::new(std::slice::from_ref(s), self.limits.r)).collect();
        let fine = (0.2 * self.limits.r).min(0.6);
        let mut found = vec![];
        for ring in k.iter().flatten() {
            let p = dense(ring, fine);
            // from the paths themselves and not from the old edge, or what is not worth a cut would add up
            let gaps: Vec<f64> = shared(&p, |p| if busy.is_some_and(|b| !inside(p.0, b)) { 0.0 } else { self.cuts.gap(p.0, 1.5 * over + 0.1) });
            let gap = |i: usize| gaps[i % p.len()];
            // on an earlier path within this, and deep enough to need a cut of its own from that
            const ON: f64 = 0.004;
            const THIN: f64 = 0.02;
            let group = |q: P2| {
                let far = |n: &Near| n.nearest(q, 0.5).map_or(9.0, |x| x.0);
                first + (0..edges.len()).map(|i| (far(&edges[i]), i)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0, |x| x.1)
            };
            let n = p.len();
            let Some(start) = (0..n).find(|i| gap(*i) <= ON) else {
                let lap: Vec<_> = p.iter().map(|p| (p.0, near.nearest(p.0, 1.5 * over + 0.1).map_or(p.0, |f| f.1), p.1)).collect();
                found.push((group(p[0].0), Kind::Lap(lap)));
                continue;
            };
            let mut i = start;
            while i < start + n {
                if gap(i) <= ON {
                    i += 1;
                    continue;
                }
                let mut j = i;
                while gap(j) > ON {
                    j += 1;
                }
                // from i - 1 to j
                let cut = |on: usize, off: usize| toward(p[on % n].0, p[off % n].0, (ON - gap(on)) / (gap(off) - gap(on)).max(1e-9));
                let deepest = (i..j).max_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(i);
                if gap(deepest) > THIN {
                    let mut line = vec![cut(i - 1 + if i == 0 { n } else { 0 }, i)];
                    line.extend((i..j).filter(|m| p[m % n].1 || *m == deepest).map(|m| p[m % n].0));
                    line.push(cut(j, j - 1));
                    line.dedup_by(|b, a| dist(*a, *b) < 2e-3);
                    found.push((group(p[deepest % n].0), Kind::Run(line)));
                }
                i = j;
            }
        }
        Next { k, found, new, air: vec![] }
    }

    /// Takes the step. False when it added next to nothing, or there would be no end to it.
    fn add(&mut self, next: Next) -> bool {
        let some = !next.found.is_empty();
        let step = self.k.len();
        self.k.push(next.k);
        // not the hairs that rounding leaves along the edge
        let round = |s: &Shape| s.iter().map(|r| (0..r.len()).map(|i| dist(r[i], r[(i + 1) % r.len()])).sum::<f64>()).sum::<f64>();
        self.fresh = next.new.iter().filter(|s| size(std::slice::from_ref(*s)) > 0.004 * round(s)).cloned().collect();
        let (first, now) = (self.groups.len(), self.pieces.len());
        self.groups.extend(next.new.into_iter().map(|s| vec![s]));
        for l in &next.air {
            l.windows(2).for_each(|w| self.cuts.add(w[0], w[1]));
        }
        for (group, kind) in next.found {
            self.piece(group, step, kind);
        }
        self.settle(2 * step, now);
        // parts that no cut belongs to
        let cuts = self.pieces.len();
        for group in first..self.groups.len() {
            if !self.pieces[now..cuts].iter().any(|p| p.group == group) {
                let s = self.groups[group][0].clone();
                self.pieces.push(Piece { kind: Kind::Air(s), step, group, needs: vec![] });
            }
        }
        self.settle(2 * step + 1, cuts);
        some || !self.fresh.is_empty()
    }

    fn piece(&mut self, group: usize, step: usize, kind: Kind) {
        let (cuts, wood) = (&mut self.cuts, &mut self.wood);
        let mut line = |a: P2, b: P2| {
            cuts.add(a, b);
            wood.pass(a, b);
        };
        let mut ring = |r: &[P2]| (0..r.len()).for_each(|i| line(r[i], r[(i + 1) % r.len()]));
        match &kind {
            Kind::Air(_) => {}
            Kind::Entry(c, h) => ring(&circle(*c, *h)),
            Kind::Slot(rings) => rings.iter().for_each(|r| ring(r)),
            Kind::Lap(l) => ring(&l.iter().map(|p| p.0).collect::<Vec<_>>()),
            Kind::Run(l) => l.windows(2).for_each(|w| line(w[0], w[1])),
        }
        self.pieces.push(Piece { kind, step, group, needs: vec![] });
    }

    /// Notes which earlier pieces each piece of this step stands on: all within reach of its cut.
    fn settle(&mut self, step: usize, first: usize) {
        let size = 2.2 * self.limits.r;
        let mut own: Vec<Vec<(i64, i64)>> = vec![];
        for p in &mut self.pieces[first..] {
            let places: Vec<P2> = match &p.kind {
                Kind::Entry(c, _) => vec![*c],
                Kind::Air(rings) | Kind::Slot(rings) => rings.iter().flat_map(|r| dense(r, 0.4 * size)).map(|p| p.0).collect(),
                Kind::Run(l) => l.windows(2).flat_map(|w| {
                    let n = (dist(w[0], w[1]) / (0.4 * size)).ceil().max(1.0) as usize;
                    (0..=n).map(move |k| toward(w[0], w[1], k as f64 / n as f64))
                }).collect(),
                Kind::Lap(l) => l.iter().map(|p| p.0).collect(),
            };
            let mut cells: Vec<(i64, i64)> = places.iter().map(|p| ((p[0] / size).floor() as i64, (p[1] / size).floor() as i64)).collect();
            cells.sort_unstable();
            cells.dedup();
            let mut around: Vec<(i64, i64)> = cells.iter().flat_map(|c| (0..9).map(move |i| (c.0 + i % 3 - 1, c.1 + i / 3 - 1))).collect();
            around.sort_unstable();
            around.dedup();
            p.needs = around.iter().filter_map(|c| self.cells.get(c)).flat_map(|c| c.last.iter().copied()).collect();
            p.needs.sort_unstable();
            p.needs.dedup();
            own.push(cells);
        }
        for (i, cells) in own.into_iter().enumerate() {
            for c in cells {
                let c = self.cells.entry(c).or_default();
                if c.step != step {
                    *c = Cell { step, last: vec![] };
                }
                c.last.push(first + i);
            }
        }
    }

    fn enter(&mut self, at: P2, h: f64) {
        let disc = vec![circle(at, h)];
        let step = self.k.len();
        let k = union(self.now().iter().flatten().cloned().chain(disc.clone()).collect());
        self.k.push(k);
        self.groups.push(vec![disc]);
        let first = self.pieces.len();
        self.piece(self.groups.len() - 1, step, Kind::Entry(at, h));
        self.settle(2 * step, first);
    }

    fn slot(&mut self, thin: Region) {
        let step = self.k.len();
        let k = union(self.now().iter().chain(&thin).flatten().cloned().collect());
        self.k.push(k);
        let first = self.pieces.len();
        for s in thin {
            self.groups.push(vec![s.clone()]);
            self.piece(self.groups.len() - 1, step, Kind::Slot(s.into_iter().map(|r| if r.len() > 2 { r } else { vec![] }).filter(|r| !r.is_empty()).collect()));
        }
        self.settle(2 * step, first);
    }
}

/// The place farthest from the edge.
fn middle(s: &Shape) -> Option<P2> {
    let one = std::slice::from_ref(s);
    let b = bounds(one);
    let (mut lo, mut hi) = (0.0, (b[2] - b[0]).min(b[3] - b[1]) / 2.0);
    let mut best = one.to_vec();
    for _ in 0..24 {
        let m = (lo + hi) / 2.0;
        let o = offset(one, -m);
        if o.is_empty() {
            hi = m;
        } else {
            lo = m;
            best = o;
        }
        if hi - lo < 1e-3 {
            break;
        }
    }
    let r = best.iter().map(|s| &s[0]).max_by(|a, b| area(a).abs().total_cmp(&area(b).abs()))?;
    let c = r.iter().fold([0.0, 0.0], |c, p| [c[0] + p[0] / r.len() as f64, c[1] + p[1] / r.len() as f64]);
    // the last bit may be bent, then its middle lies beside it
    Some(if inside(c, one) && to_edge(c, one) >= lo - 1e-3 { c } else { r[0] })
}

/// Where to go down: in the widest place, and in every other wide place behind a narrower one.
fn seeds(rings: &[Region], part: &Region, r: f64, over: f64) -> Vec<(P2, f64)> {
    let parent: Vec<Vec<usize>> = (0..rings.len())
        .map(|j| if j == 0 { vec![0; rings[0].len()] } else { rings[j].iter().map(|s| rings[j - 1].iter().position(|p| inside(s[0][0], std::slice::from_ref(p))).unwrap_or(0)).collect() })
        .collect();
    let mut ends: Vec<(f64, P2, usize, usize)> = vec![];
    for j in 0..rings.len() {
        for (i, s) in rings[j].iter().enumerate() {
            if j + 1 == rings.len() || !parent[j + 1].contains(&i) {
                if let Some(c) = middle(s) {
                    ends.push((to_edge(c, part), c, j, i));
                }
            }
        }
    }
    ends.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut taken: Vec<Vec<bool>> = rings.iter().map(|r| vec![false; r.len()]).collect();
    let mut out: Vec<(P2, f64)> = vec![];
    for (deep, c, j, i) in ends {
        let (mut j, mut i, mut way) = (j, i, vec![]);
        while !taken[j][i] && j > 0 {
            way.push((j, i));
            i = parent[j][i];
            j -= 1;
        }
        way.push((j, i));
        let joined = taken[j][i];
        if deep >= LOOPS * r && (!joined || deep - (j + 1) as f64 * over > r) {
            out.push((c, deep));
            way.iter().for_each(|(j, i)| taken[*j][*i] = true);
        }
    }
    // no way through in loops: such a place needs its own start
    for s in offset(part, -LOOPS * r) {
        let one = std::slice::from_ref(&s);
        if !out.iter().any(|(c, _)| inside(*c, one)) {
            if let Some(c) = middle(&s) {
                out.push((c, to_edge(c, part)));
            }
        }
    }
    out
}

fn grow<'a>(job: &'a Job<'a>, part: &Shape, share: f64, work: usize) -> Result<Grow<'a>, String> {
    let r = job.r;
    let over = job.over * share;
    let limits = Limits { r, over, cos: 1.0 - over / r };
    let mut g = Grow { job, limits, part: vec![part.clone()], k: vec![vec![]], pieces: vec![], groups: vec![], cells: HashMap::new(), last: 0, work, cuts: Cuts { cell: 0.5 * r, lines: HashMap::new() }, wood: Wood::new(std::slice::from_ref(part), r), fresh: vec![], slower: vec![] };
    let mut rings: Vec<Region> = vec![vec![part.clone()]];
    loop {
        let next = offset(&rings[rings.len() - 1], if rings.len() == 1 { -0.9 * over } else { -over });
        if next.is_empty() {
            break;
        }
        g.worked(next.iter().flatten().map(Vec::len).sum())?;
        rings.push(next);
        if rings.len() > 4000 {
            return Err(".stepover gives too many rings".into());
        }
    }
    let wide = (0.8 * job.flat).min(0.8 * r);
    let starts: Vec<(P2, f64, usize)> = seeds(&rings, &g.part, r, over)
        .into_iter()
        .map(|(c, deep)| {
            let h = wide.min(0.95 * deep);
            (c, h, ((deep - 1.1 * h).max(0.0) / over).floor() as usize)
        })
        .collect();
    let radii: Vec<f64> = [2.0, 1.3, 0.85, 0.55, LOOPS].map(|q| q * r).into();
    let mut live: Vec<P2> = vec![];
    // first all but the last lap along the walls
    for j in (0..rings.len().min(2)).rev() {
        for (c, h, _) in starts.iter().filter(|s| j == 0 || s.2 > 0) {
            if !inside(*c, g.now()) {
                g.enter(*c, *h);
            }
            live.push(*c);
        }
        // only where the cutter has come in
        let t: Region = rings[j].iter().filter(|s| live.iter().any(|c| inside(*c, std::slice::from_ref(s)))).cloned().collect();
        if !t.is_empty() {
            g.last = 0;
            g.all(&t, &radii, false)?;
        }
    }
    // what is too narrow for loops, or a corner too sharp for them
    let part = g.part.clone();
    let left = without(&part, &offset(g.now(), 0.01));
    if !left.is_empty() {
        let near = Near::new(g.now(), r);
        let far = |s: &Shape| s.iter().flat_map(|q| dense(q, 0.2 * r)).any(|p| near.nearest(p.0, CORNER * r).is_none());
        let slots: Region = left.into_iter().filter(|s| size(std::slice::from_ref(s)) > 1e-3 && far(s)).collect();
        if !slots.is_empty() {
            g.slot(common(&offset(&slots, 0.15 * r), &part));
        }
    }
    if g.now().is_empty() {
        g.slot(part.clone());
    }
    let fine: Vec<f64> = [LOOPS, 0.2, 0.13, 0.085, 0.055, 0.035].map(|q| q * r).into();
    g.last = 0;
    g.all(&part, &fine, false)?;
    g.all(&part, &fine, true)?;
    Ok(g)
}

/// Which places are free, by the piece that frees them.
struct Free {
    at: P2,
    cell: f64,
    n: [usize; 2],
    group: Vec<u32>,
    open: Vec<bool>,
    seen: Vec<u32>,
    from: Vec<u32>,
    cost: Vec<f32>,
    turn: u32,
}

impl Free {
    fn new(g: &Grow) -> Free {
        let b = bounds(&g.part);
        let mut cell = g.limits.r / 12.0;
        cell = cell.max(((b[2] - b[0]) * (b[3] - b[1]) / 4e6).sqrt());
        let n = [((b[2] - b[0]) / cell) as usize + 5, ((b[3] - b[1]) / cell) as usize + 5];
        let all = n[0] * n[1];
        let mut f = Free { at: [b[0] - 2.0 * cell, b[1] - 2.0 * cell], cell, n, group: vec![0; all], open: vec![false; g.groups.len() + 1], seen: vec![0; all], from: vec![0; all], cost: vec![0.0; all], turn: 0 };
        for (i, s) in g.groups.iter().enumerate() {
            f.fill(s, i as u32 + 1);
        }
        f
    }

    fn fill(&mut self, s: &[Shape], id: u32) {
        let b = bounds(s);
        let row = |y: f64| ((y - self.at[1]) / self.cell - 0.5).ceil().max(0.0) as usize;
        for y in row(b[1])..row(b[3]).min(self.n[1]) {
            let h = self.at[1] + (y as f64 + 0.5) * self.cell;
            let mut x: Vec<f64> = vec![];
            for r in s.iter().flatten() {
                for i in 0..r.len() {
                    let (a, b) = (r[i], r[(i + 1) % r.len()]);
                    if (a[1] > h) != (b[1] > h) {
                        x.push(a[0] + (h - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            x.sort_by(f64::total_cmp);
            for w in x.chunks_exact(2) {
                let col = |x: f64| (((x - self.at[0]) / self.cell - 0.5).ceil().max(0.0) as usize).min(self.n[0]);
                for c in col(w[0])..col(w[1]) {
                    let g = &mut self.group[y * self.n[0] + c];
                    if *g == 0 {
                        *g = id;
                    }
                }
            }
        }
    }

    fn cell_of(&self, p: P2) -> Option<[usize; 2]> {
        let f = |k: usize| ((p[k] - self.at[k]) / self.cell).floor();
        let (x, y) = (f(0), f(1));
        (x >= 1.0 && y >= 1.0 && x < self.n[0] as f64 - 1.0 && y < self.n[1] as f64 - 1.0).then_some([x as usize, y as usize])
    }

    fn done(&self, i: usize) -> bool {
        self.open[self.group[i] as usize]
    }

    /// Free with all its neighbours.
    fn clear(&self, c: [usize; 2]) -> bool {
        (c[1] - 1..=c[1] + 1).all(|y| (c[0] - 1..=c[0] + 1).all(|x| self.done(y * self.n[0] + x)))
    }

    fn straight(&self, a: P2, b: P2, tight: bool) -> bool {
        let n = (dist(a, b) / (0.5 * self.cell)).ceil().max(1.0) as usize;
        (0..=n).all(|i| self.cell_of(toward(a, b, i as f64 / n as f64)).is_some_and(|c| if tight { self.done(c[1] * self.n[0] + c[0]) } else { self.clear(c) }))
    }

    fn middle_of(&self, c: [usize; 2]) -> P2 {
        [self.at[0] + (c[0] as f64 + 0.5) * self.cell, self.at[1] + (c[1] as f64 + 0.5) * self.cell]
    }

    /// The nearest free cell that a straight way through cut wood leads to.
    fn snap(&self, p: P2) -> Option<[usize; 2]> {
        let c = self.cell_of(p)?;
        let mut best: Option<(f64, [usize; 2])> = None;
        for y in c[1].saturating_sub(4).max(1)..=(c[1] + 4).min(self.n[1] - 2) {
            for x in c[0].saturating_sub(4).max(1)..=(c[0] + 4).min(self.n[0] - 2) {
                let d = dist(p, self.middle_of([x, y]));
                if best.is_none_or(|b| d < b.0) && self.clear([x, y]) {
                    best = Some((d, [x, y]));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// A way from `a` to `b` that is at most `most` long.
    fn way(&mut self, a: P2, b: P2, most: f64) -> Option<Vec<P2>> {
        if dist(a, b) > most {
            return None;
        }
        if self.straight(a, b, false) {
            return Some(vec![a, b]);
        }
        let (s, e) = (self.snap(a)?, self.snap(b)?);
        self.turn += 1;
        let w = self.n[0];
        let goal = e[1] * w + e[0];
        let far = |i: usize| ((i % w) as f64 - e[0] as f64).hypot((i / w) as f64 - e[1] as f64) as f32;
        let mut todo = BinaryHeap::new();
        let begin = s[1] * w + s[0];
        self.seen[begin] = self.turn;
        self.cost[begin] = 0.0;
        self.from[begin] = begin as u32;
        todo.push((Reverse(Order(far(begin))), begin));
        let mut left = 150_000;
        let most = (most / self.cell) as f32;
        while let Some((Reverse(Order(f)), i)) = todo.pop() {
            if i == goal {
                break;
            }
            left -= 1;
            if left == 0 || f > most {
                return None;
            }
            let g = self.cost[i];
            if f > g + far(i) + 1e-3 {
                continue;
            }
            for k in 0..9usize {
                let (dx, dy) = (k % 3, k / 3);
                let c = [i % w + dx - 1, i / w + dy - 1];
                if k == 4 || c[0] == 0 || c[1] == 0 || c[0] + 1 >= w || c[1] + 1 >= self.n[1] || !self.clear(c) {
                    continue;
                }
                let j = c[1] * w + c[0];
                let cost = g + if dx == 1 || dy == 1 { 1.0 } else { std::f32::consts::SQRT_2 };
                if self.seen[j] != self.turn || cost < self.cost[j] - 1e-4 {
                    self.seen[j] = self.turn;
                    self.cost[j] = cost;
                    self.from[j] = i as u32;
                    todo.push((Reverse(Order(cost + far(j))), j));
                }
            }
        }
        if self.seen[goal] != self.turn {
            return None;
        }
        let mut path = vec![b];
        let mut i = goal;
        loop {
            path.push(self.middle_of([i % w, i / w]));
            if i == begin {
                break;
            }
            i = self.from[i] as usize;
        }
        path.push(a);
        path.reverse();
        // pulled tight
        let mut out = vec![path[0], path[1]];
        let mut k = 1;
        while k + 2 < path.len() {
            let mut j = k + 1;
            let mut stride = 1;
            while j + stride + 1 < path.len() && self.straight(path[k], path[j + stride], false) {
                j += stride;
                stride *= 2;
            }
            out.push(path[j]);
            k = j;
        }
        out.push(b);
        out.dedup();
        Some(out)
    }
}

#[derive(PartialEq)]
struct Order(f32);
impl Eq for Order {}
impl PartialOrd for Order {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Order {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0)
    }
}

/// The straight way does not leave the area.
fn stays(part: &Region, a: P2, b: P2) -> bool {
    let n = (dist(a, b) / 0.1).ceil().max(1.0) as usize;
    (0..=n).map(|k| toward(a, b, k as f64 / n as f64)).all(|p| inside(p, part) || to_edge(p, part) < 0.01)
}

/// A quarter turn that leaves the edge at `p`, or arrives there. The cut wood is on the left.
fn quarter(p: P2, t: P2, q: f64, arrive: bool) -> Vec<P2> {
    let c = [p[0] - q * t[1], p[1] + q * t[0]];
    let on = |a: f64| [c[0] + q * (a.sin() * t[0] + a.cos() * t[1]), c[1] + q * (a.sin() * t[1] - a.cos() * t[0])];
    let from = if arrive { -1.0 } else { 0.0 };
    (0..=6).map(|k| on((from + k as f64 / 6.0) * FRAC_PI_2)).collect()
}

fn heading(a: P2, b: P2) -> P2 {
    let l = dist(a, b).max(1e-9);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// The largest quarter turn that stays within `k`.
fn lead(k: &Region, p: P2, t: P2, r: f64, arrive: bool) -> Vec<P2> {
    for q in [0.3, 0.15, 0.08] {
        let l = quarter(p, t, q * r, arrive);
        if l.iter().all(|x| dist(*x, p) < 1e-6 || inside(*x, k) || to_edge(*x, k) < 0.005) {
            return l;
        }
    }
    vec![p]
}

fn route(g: &Grow, hop: f64) -> Vec<Go> {
    let r = g.limits.r;
    let mut free = Free::new(g);
    let n = g.pieces.len();
    let mut waits: Vec<usize> = g.pieces.iter().map(|p| p.needs.len()).collect();
    let mut frees: Vec<Vec<usize>> = vec![vec![]; n];
    for (i, p) in g.pieces.iter().enumerate() {
        p.needs.iter().for_each(|k| frees[*k].push(i));
    }
    let mut parts = vec![0usize; g.groups.len()];
    g.pieces.iter().for_each(|p| parts[p.group] += 1);
    let mut ready: Vec<usize> = (0..n).filter(|i| waits[*i] == 0).collect();
    let mut here: Option<P2> = None;
    let mut out: Vec<Go> = vec![];
    // the lap that has just been closed: its start and how long its way in was
    let mut lap: Option<(P2, f64)> = None;
    let mut open: Option<(usize, usize)> = None;
    // places that the cutter has been at, in cells
    let mut been: HashMap<(i64, i64), Vec<P2>> = HashMap::new();
    let cell = |p: P2| ((p[0] / r).floor() as i64, (p[1] / r).floor() as i64);
    let mut noted = 0;
    while !ready.is_empty() {
        for go in &out[noted..] {
            let lines = match go {
                Go::Entry(c, h) => vec![circle(*c, *h)],
                Go::Feed(p) => vec![p.clone()],
                Go::Slot(rings) => rings.clone(),
                Go::Hop(_) => continue,
            };
            for w in lines.iter().flat_map(|l| l.windows(2)) {
                let n = (dist(w[0], w[1]) / (0.1 * r)).ceil().max(1.0) as usize;
                (0..=n).map(|k| toward(w[0], w[1], k as f64 / n as f64)).for_each(|p| been.entry(cell(p)).or_default().push(p));
            }
        }
        noted = out.len();
        let far = |i: usize| -> f64 {
            let to = match &g.pieces[i].kind {
                Kind::Air(_) => -1.0,
                Kind::Entry(c, _) => here.map_or(0.0, |h| 1e4 + dist(h, *c)),
                Kind::Slot(rings) => here.map_or(0.0, |h| 1e5 + rings.iter().flatten().map(|p| dist(h, *p)).fold(f64::INFINITY, f64::min)),
                Kind::Run(l) => here.map_or(0.0, |h| dist(h, l[0])),
                Kind::Lap(l) => here.map_or(0.0, |h| l.iter().map(|p| dist(h, p.1)).fold(f64::INFINITY, f64::min)),
            };
            if to.is_finite() { to } else { 1e6 }
        };
        let at = (0..ready.len()).min_by(|a, b| far(ready[*a]).total_cmp(&far(ready[*b])).then(ready[*a].cmp(&ready[*b]))).unwrap_or(0);
        let i = ready.swap_remove(at);
        let p = &g.pieces[i];
        let (old, new) = (&g.k[p.step - 1], &g.k[p.step]);
        // the end of a lap that nothing follows on: over its own beginning, and off the edge
        let close = |out: &mut Vec<Go>, here: &mut Option<P2>, open: (usize, usize)| {
            let Kind::Lap(l) = &g.pieces[open.0].kind else { return };
            let n = l.len();
            let long = blend_length(l, g.limits.over);
            let (mut s, mut k, mut path) = (0.0, open.1, vec![l[open.1].0]);
            while s < long {
                let q = l[(k + 1) % n];
                s += dist(l[k % n].0, q.0);
                k += 1;
                if q.2 || s >= long {
                    path.push(q.0);
                }
            }
            let e = path.len() - 1;
            if e > 0 {
                let away = lead(&g.k[g.pieces[open.0].step], path[e], heading(path[e - 1], path[e]), r, false);
                path.extend(away.into_iter().skip(1));
            }
            *here = path.last().copied();
            out.push(Go::Feed(path));
        };
        let link = |out: &mut Vec<Go>, here: Option<P2>, to: &[P2], free: &mut Free| {
            let a = to[0];
            let way = here.and_then(|h| {
                if dist(h, a) < 1e-6 {
                    return Some(vec![]);
                }
                let own = to[to.len() - 1];
                free.way(h, a, hop + dist(h, a).min(hop) * 0.5).or_else(|| (dist(h, own) < 4.0 * r && free.straight(h, a, true) && stays(&g.part, h, a)).then(|| vec![h, a]))
            });
            match way {
                Some(w) => out.push(Go::Feed(w)),
                None => {
                    // down on an earlier path, where the wood is certainly gone, and from there to the cut
                    let c = cell(a);
                    let mut near: Vec<P2> = (0..25).filter_map(|i| been.get(&(c.0 + i % 5 - 2, c.1 + i / 5 - 2))).flatten().copied().collect();
                    near.sort_by(|p, q| dist(*p, a).total_cmp(&dist(*q, a)));
                    let direct = near.iter().find(|p| (dist(**p, a) < 0.1 * r || free.straight(**p, a, true)) && stays(&g.part, **p, a)).map(|p| (*p, vec![*p, a]));
                    // or around a corner, from one of some places that lie apart
                    let bent = || near.iter().step_by((near.len() / 12).max(1)).find_map(|p| free.way(*p, a, 8.0 * r).map(|w| (*p, w)));
                    match direct.or_else(bent) {
                        Some((p, w)) => out.extend([Go::Hop(p), Go::Feed(w)]),
                        None => out.push(Go::Hop(a)),
                    }
                }
            }
        };
        match &p.kind {
            Kind::Air(_) => {}
            Kind::Entry(c, h) => {
                if let Some(o) = open.take() {
                    close(&mut out, &mut here, o);
                }
                out.push(Go::Entry(*c, *h));
                here = Some([c[0] + h, c[1]]);
                lap = here.map(|h| (h, 0.0));
            }
            Kind::Slot(rings) => {
                if let Some(o) = open.take() {
                    close(&mut out, &mut here, o);
                }
                out.push(Go::Slot(rings.clone()));
                here = None;
                lap = None;
            }
            Kind::Run(line) => {
                if let Some(o) = open.take() {
                    close(&mut out, &mut here, o);
                }
                lap = None;
                let mut first = lead(old, line[0], heading(line[0], line[1]), r, true);
                link(&mut out, here, &first, &mut free);
                let e = line.len() - 1;
                first.extend(line.iter().skip(1));
                first.extend(lead(new, line[e], heading(line[e - 1], line[e]), r, false).into_iter().skip(1));
                here = first.last().copied();
                out.push(Go::Feed(first));
            }
            Kind::Lap(l) => {
                let n = l.len();
                let long = blend_length(l, g.limits.over);
                let near = |h: P2| (0..n).min_by(|a, b| dist(h, l[*a].1).total_cmp(&dist(h, l[*b].1))).unwrap_or(0);
                let mut begin = here.map_or(0, near);
                let mut path = vec![];
                // straight on from the lap before, when this one lies around it and its way in is no shorter
                let on = lap.filter(|(p, before)| {
                    let k = near(*p);
                    dist(*p, l[k].1) < 0.5 && long >= 0.95 * before
                });
                if let Some((p, _)) = on {
                    begin = near(p);
                    path.push(p);
                } else {
                    if let Some(o) = open.take() {
                        close(&mut out, &mut here, o);
                        begin = here.map_or(0, near);
                    }
                    let first = lead(old, l[begin].1, heading(l[begin].1, l[(begin + 1) % n].1), r, true);
                    link(&mut out, here, &first, &mut free);
                    path = first;
                    path.pop();
                }
                let mut s = 0.0;
                let mut inwards = vec![l[begin].1];
                let mut k = begin;
                while s < long && k < begin + n {
                    k += 1;
                    let q = l[k % n];
                    s += dist(l[(k - 1) % n].0, q.0);
                    inwards.push(toward(q.1, q.0, (s / long).min(1.0)));
                }
                path.extend(simplify(&inwards, 0.003));
                path.extend((k + 1..begin + n).map(|k| l[k % n]).filter(|p| p.2).map(|p| p.0));
                path.push(l[begin].0);
                here = path.last().copied();
                out.push(Go::Feed(path));
                lap = here.map(|h| (h, long));
                open = Some((i, begin));
            }
        }
        parts[p.group] -= 1;
        if parts[p.group] == 0 {
            free.open[p.group + 1] = true;
        }
        for k in &frees[i] {
            waits[*k] -= 1;
            if waits[*k] == 0 {
                ready.push(*k);
            }
        }
        if ready.is_empty() {
            if let Some(o) = open.take() {
                close(&mut out, &mut here, o);
            }
        }
    }
    out
}

/// A lap moves out from the one before over this length.
fn blend_length(l: &[(P2, P2, bool)], over: f64) -> f64 {
    let lap: f64 = (0..l.len()).map(|i| dist(l[i].0, l[(i + 1) % l.len()].0)).sum();
    (30.0 * over).min(0.9 * lap)
}

/// Down on a helix that ends right of the middle, and once around. No turn goes deeper than a cut in the full width may.
fn helix(out: &mut Out, c: P2, h: f64, from: f64, z: f64, slot: f64) {
    let turns = (from - z).max(0.0) / RAMP.min(slot / TAU / h) / h;
    let step = (2.0 * (1.0 - (CHORD / h).min(0.5)).acos()).min(0.5);
    let on = |a: f64, z: f64| [c[0] + h * a.cos(), c[1] + h * a.sin(), z];
    let p = on(-turns, from);
    out.over([p[0], p[1]]);
    out.to(p);
    let n = (turns / step).ceil() as usize;
    for i in 1..=n {
        let t = i as f64 / n as f64;
        out.to(on(-turns * (1.0 - t), from + t * (z - from)));
    }
    let n = (TAU / step).ceil() as usize;
    for i in 1..=n {
        out.to(on(TAU * i as f64 / n as f64, z));
    }
}

/// Clears `limit`, the area where the middle of the cutter may be.
pub fn clear(job: &Job, out: &mut Out, limit: &[Shape], around: &mut dyn FnMut(&mut Out, Ring, &[f64], f64)) -> Result<(), String> {
    let deepest = job.levels.last().copied().unwrap_or(0.0);
    // up and down again costs as much time as this length of cutting
    let hop = ((out.cut.clearance - deepest) * (1.0 + out.cut.feed / out.cut.plunge.max(1.0))).clamp(4.0 * job.r, 400.0);
    let (mut entries, mut slots) = (0, 0);
    let mut work = 0;
    // moves are seldom longer than 2 mm on average, so this much is known before the work
    if size(limit) / job.over / 2.0 * job.levels.len() as f64 > job.max_lines as f64 {
        return Err(" gives too long a program: larger stepover or stepdown".into());
    }
    // each area by itself, several at a time
    let mut grown: Vec<_> = vec![];
    for some in limit.chunks(8) {
        let new: Vec<_> = std::thread::scope(|s| {
            let all: Vec<_> = some.iter().map(|part| s.spawn(|| grow(job, part, 1.0, work))).collect();
            all.into_iter().map(done).collect()
        });
        work += new.iter().flatten().map(|g| g.work - work).sum::<usize>();
        grown.extend(new);
    }
    for (part, first) in limit.iter().zip(grown) {
        let mut first = Some(first);
        let begin = out.mark();
        let mut said = String::new();
        let mut good = false;
        // what the check does not accept is tried again with a smaller stepover
        for share in [1.0, 0.85, 0.7] {
            out.back(begin);
            let g = match first.take() {
                Some(g) => g?,
                None => {
                    let g = grow(job, part, share, work)?;
                    work = g.work;
                    g
                }
            };
            let go = route(&g, hop);
            let spans = write(job, out, &go, around)?;
            match Guard::new(job, part, begin.1).check(out.since(begin.0), begin.0, &spans) {
                Ok(()) => {
                    entries += go.iter().filter(|g| matches!(g, Go::Entry(..))).count();
                    slots += go.iter().filter(|g| matches!(g, Go::Slot(_))).count();
                    good = true;
                    break;
                }
                Err(e) => said = e,
            }
        }
        if !good {
            // in trials with 1190 shapes the limit could not be held in one of three to four at 5 % of the cutter, in few at 8 and 10 %, and in one from 15 % up
            let other = if job.over < 0.3 * job.r - 1e-9 { format!("a larger stepover, {} mm or more", show(0.3 * job.r)) } else { "a smaller stepover or cutter".into() };
            return Err(format!(".strategy: the check of the finished adaptive path found {said}. Take {other}, or leave strategy out"));
        }
    }
    if entries + slots > 0 {
        let wide = (1.0 - job.over / job.r).acos().to_degrees();
        out.note(&format!("ADAPTIVE: contact at most {:.0} deg, {wide:.0} deg in a straight cut {} mm wide", wide + MORE, show(job.over)));
    }
    if entries > 0 {
        out.note(&format!("NOTE: the way in is a helix in the full width of the cutter, at most {} mm deep per turn", show(job.slot)));
    }
    if slots > 0 {
        out.note(&format!("NOTE: {slots} narrow places are cut in the full width of the cutter, in steps of at most {} mm", show(job.slot)));
    }
    Ok(())
}

/// Writes the program, and tells which of its lines are ways in or slots, for which level and from where down.
fn write(job: &Job, out: &mut Out, go: &[Go], around: &mut dyn FnMut(&mut Out, Ring, &[f64], f64)) -> Result<Vec<Span>, String> {
    let mut spans = vec![];
    let mut before = 0.0;
    for z in job.levels {
        let from = if before < 0.0 { before + job.rest } else { before };
        let n = ((from - z) / job.slot - 1e-9).ceil().max(1.0) as usize;
        let steps: Vec<f64> = (1..=n).map(|i| from + (z - from) * i as f64 / n as f64).collect();
        for step in go {
            let first = if matches!(step, Go::Entry(..) | Go::Slot(_)) { out.mark().0 } else { 0 };
            match step {
                Go::Entry(c, h) => helix(out, *c, *h, from, *z, job.slot),
                Go::Slot(rings) => rings.iter().for_each(|r| around(out, r.clone(), &steps, from)),
                Go::Hop(p) => {
                    out.over(*p);
                    out.to([p[0], p[1], *z]);
                }
                Go::Feed(p) => p.iter().for_each(|p| out.to([p[0], p[1], *z])),
            }
            if matches!(step, Go::Entry(..) | Go::Slot(_)) {
                spans.push(Span { first, end: out.mark().0, z: *z, from, slot: matches!(step, Go::Slot(_)) });
            }
            if out.count() > job.max_lines {
                return Err(" gives too long a program: larger stepover or stepdown".into());
            }
        }
        before = *z;
    }
    Ok(spans)
}

/// Lines that cut in the full width.
struct Span {
    first: usize,
    end: usize,
    z: f64,
    from: f64,
    slot: bool,
}

/// Degrees of contact that are allowed over those of a straight cut with the same stepover.
pub const MORE: f64 = 10.0;
/// The contact counts when it is held over this length of travel. What is shorter is a film or a corner of the path.
const HELD: f64 = 0.15;
/// Distance between two places where it is measured: `LONG`, less than `HELD`, so that no peak is stepped over, and
/// `STEP` from there back and on when it is over the limit.
const STEP: f64 = 0.01;
const LONG: f64 = 0.14;
/// Two peaks with less than this between them count as one.
const DIP: f64 = 0.065;
/// The last bit of the path, that is tested exactly and not in the raster.
const LATE: f64 = 0.5;
/// How far the path may lie outside the area, and how much wood may stay in a corner. The program itself is
/// rounded to arcs within 0.008 mm, the outlines within 0.005 mm and the edge of `K` within 0.003 mm.
const OUTSIDE: f64 = 0.03;
const LEFT: f64 = 0.05;

/// The wood of one level: every pass of the middle, and for each place of a raster which pass came nearest. A place on
/// the rim is measured against those passes themselves, so a thin crest between two of them counts in full.
struct Wood {
    r: f64,
    at: P2,
    cell: f64,
    n: [usize; 2],
    /// Square of the distance to the nearest pass, and which one it is.
    near: Vec<f32>,
    which: Vec<u32>,
    passes: Vec<(P2, P2)>,
    /// Squares of the distances within which, and beyond which, the places around a corner of the raster are gone or not.
    sure: [f32; 2],
    /// Directions from the right of the heading to its left, a degree apart.
    rim: Vec<P2>,
}

impl Wood {
    fn new(part: &[Shape], r: f64) -> Wood {
        let b = bounds(part);
        let edge = 1.3 * r;
        let (w, h) = (b[2] - b[0] + 2.0 * edge, b[3] - b[1] + 2.0 * edge);
        let cell = (r / 10.0).min(0.25).max((w * h / 1.2e7).sqrt());
        let n = [(w / cell) as usize + 2, (h / cell) as usize + 2];
        let rim = (0..=180).map(|i| (i as f64 - 90.0).to_radians().sin_cos().into()).collect();
        let sure = [(r - 1.42 * cell).max(0.0).powi(2) as f32, (r + 1.42 * cell + 1e-3).powi(2) as f32];
        Wood { r, at: [b[0] - edge, b[1] - edge], cell, n, near: vec![f32::MAX; n[0] * n[1]], which: vec![u32::MAX; n[0] * n[1]], passes: vec![], sure, rim }
    }

    fn clear(&mut self) {
        self.near.fill(f32::MAX);
        self.which.fill(u32::MAX);
        self.passes.clear();
    }

    /// The middle passes from `a` to `b`.
    fn pass(&mut self, a: P2, b: P2) {
        let n = (dist(a, b) / (2.0 * self.r)).ceil().max(1.0) as usize;
        (0..n).for_each(|k| self.pass_short(toward(a, b, k as f64 / n as f64), toward(a, b, (k + 1) as f64 / n as f64)));
    }

    fn pass_short(&mut self, a: P2, b: P2) {
        let reach = self.r + 2.0 * self.cell;
        let lo = |k: usize| (((a[k].min(b[k]) - reach - self.at[k]) / self.cell).ceil().max(0.0) as usize).min(self.n[k]);
        let hi = |k: usize| (((a[k].max(b[k]) + reach - self.at[k]) / self.cell).floor().max(-1.0) + 1.0) as usize;
        let d = [(b[0] - a[0]) as f32, (b[1] - a[1]) as f32];
        let l = 1.0 / (d[0] * d[0] + d[1] * d[1]).max(1e-12);
        let own = self.passes.len() as u32;
        self.passes.push((a, b));
        let (first, cell) = (lo(0), self.cell as f32);
        let end = hi(0).min(self.n[0]).max(first);
        let start = (self.at[0] + first as f64 * self.cell - a[0]) as f32;
        for y in lo(1)..hi(1).min(self.n[1]) {
            let v = (self.at[1] + y as f64 * self.cell - a[1]) as f32;
            let row = y * self.n[0] + first..y * self.n[0] + end;
            for (i, (q, by)) in self.near[row.clone()].iter_mut().zip(&mut self.which[row]).enumerate() {
                let u = start + i as f32 * cell;
                let t = ((u * d[0] + v * d[1]) * l).clamp(0.0, 1.0);
                let (u, v) = (t * d[0] - u, t * d[1] - v);
                let g = u * u + v * v;
                if g < *q {
                    (*q, *by) = (g, own);
                }
            }
        }
    }

    /// The cell with `p` in it, by the places at its corners.
    fn corners(&self, p: P2) -> Option<[usize; 4]> {
        let (x, y) = ((p[0] - self.at[0]) / self.cell, (p[1] - self.at[1]) / self.cell);
        if x < 0.0 || y < 0.0 || x >= (self.n[0] - 1) as f64 || y >= (self.n[1] - 1) as f64 {
            return None;
        }
        let k = y as usize * self.n[0] + x as usize;
        Some([k, k + 1, k + self.n[0], k + self.n[0] + 1])
    }

    /// Whether no pass came within a radius of `p`. Only the passes that are the nearest ones around it are asked, and
    /// the ones before and after them, so it may say yes too often but not too seldom.
    fn stands(&self, p: P2) -> bool {
        let Some(four) = self.corners(p) else { return true };
        // no place is farther from a pass than its neighbour by more than what lies between the two
        for k in four {
            let near = self.near[k];
            if near > self.sure[1] {
                return true;
            }
            if near < self.sure[0] {
                return false;
            }
        }
        self.beyond(p, &four, self.r)
    }

    fn beyond(&self, p: P2, four: &[usize; 4], r: f64) -> bool {
        let gone = |i: u32| self.passes.get(i as usize).is_some_and(|(a, b)| segment_distance(p, *a, *b) <= r);
        !four.iter().any(|k| gone(self.which[*k])) && !four.iter().any(|k| gone(self.which[*k].wrapping_sub(1)) || gone(self.which[*k].saturating_add(1)))
    }

    /// The same for another radius.
    fn stands_by(&self, p: P2, r: f64) -> bool {
        self.corners(p).is_none_or(|four| self.beyond(p, &four, r))
    }

    /// Degrees of the rim that lie in wood, with the middle at `c` on its way to `t`. `late` is the last bit of the
    /// path, which is not in the raster yet. The half of the rim behind `c` is where the cutter comes from.
    fn contact(&self, c: P2, t: P2, late: &VecDeque<(P2, P2)>) -> f64 {
        let r = self.r;
        let own = r - 1e-6;
        let wood = |i: usize| {
            let [s, k] = self.rim[i];
            let q = [c[0] + r * (k * t[0] - s * t[1]), c[1] + r * (k * t[1] + s * t[0])];
            self.stands(q) && late.iter().rev().all(|(a, b)| segment_distance(q, *a, *b) > own)
        };
        // every third direction, and all of them where wood begins or ends
        let mut before = wood(0);
        let mut all = usize::from(before);
        for i in (3..self.rim.len()).step_by(3) {
            let now = wood(i);
            all += usize::from(now) + if now == before { 2 * usize::from(now) } else { usize::from(wood(i - 1)) + usize::from(wood(i - 2)) };
            before = now;
        }
        all as f64
    }
}

/// Runs the finished program over the board. It shares no state with what made the path: it reads the text and keeps
/// its own account of the wood.
struct Guard<'a> {
    job: &'a Job<'a>,
    part: &'a Shape,
    walls: Near,
    wood: Wood,
    /// 1 well inside the area, 0 well outside, 2 near its edge.
    kind: Vec<u8>,
    /// The last bit of the path.
    late: VecDeque<(P2, P2)>,
    pos: Option<[f64; 3]>,
}

impl Guard<'_> {
    fn new<'a>(job: &'a Job<'a>, part: &'a Shape, pos: Option<[f64; 3]>) -> Guard<'a> {
        let wood = Wood::new(std::slice::from_ref(part), job.r);
        let (at, cell, n) = (wood.at, wood.cell, wood.n);
        let mut kind = vec![0u8; n[0] * n[1]];
        let to = |v: f64, k: usize| ((v - at[k]) / cell).max(0.0) as usize;
        for y in 0..n[1] {
            let h = at[1] + (y as f64 + 0.5) * cell;
            let mut cross: Vec<f64> = vec![];
            for r in part {
                for i in 0..r.len() {
                    let (a, b) = (r[i], r[(i + 1) % r.len()]);
                    if (a[1] > h) != (b[1] > h) {
                        cross.push(a[0] + (h - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            cross.sort_by(f64::total_cmp);
            for w in cross.chunks_exact(2) {
                kind[y * n[0] + to(w[0], 0)..y * n[0] + to(w[1], 0)].fill(1);
            }
        }
        for (p, _) in part.iter().flat_map(|r| dense(r, 0.5 * cell)) {
            let (x, y) = (to(p[0], 0), to(p[1], 1));
            for j in y.saturating_sub(2)..(y + 3).min(n[1]) {
                kind[j * n[0] + x.saturating_sub(2)..j * n[0] + (x + 3).min(n[0])].fill(2);
            }
        }
        Guard { job, part, walls: Near::new(std::slice::from_ref(part), 0.5 * job.r), wood, kind, late: VecDeque::new(), pos }
    }

    /// The path goes into the raster only when the cutter has gone on a little.
    fn settle(&mut self) {
        let mut long: f64 = self.late.iter().map(|w| dist(w.0, w.1)).sum();
        while let Some(w) = self.late.front().copied() {
            long -= dist(w.0, w.1);
            if long < LATE {
                break;
            }
            self.late.pop_front();
            self.wood.pass(w.0, w.1);
        }
    }

    fn all_cut(&mut self) {
        while let Some(w) = self.late.pop_front() {
            self.wood.pass(w.0, w.1);
        }
    }

    /// In the area, or within `slack` of it.
    fn within(&self, p: P2, slack: f64) -> bool {
        let (x, y) = ((p[0] - self.wood.at[0]) / self.wood.cell, (p[1] - self.wood.at[1]) / self.wood.cell);
        if x < 0.0 || y < 0.0 || x >= self.wood.n[0] as f64 || y >= self.wood.n[1] as f64 {
            return false;
        }
        match self.kind[y as usize * self.wood.n[0] + x as usize] {
            0 => false,
            1 => true,
            _ => slack > 0.0 && self.walls.nearest(p, slack).is_some() || inside(p, std::slice::from_ref(self.part)),
        }
    }

    fn check(mut self, lines: &[String], offset: usize, spans: &[Span]) -> Result<(), String> {
        let most = (1.0 - self.job.over / self.job.r).acos().to_degrees() + MORE;
        let place = |p: P2| format!("near X{} Y{}", show(p[0]), show(p[1]));
        let mut level = 0;
        let mut spans = spans.iter().peekable();
        // depths at which a slot went all around
        let mut flat: Vec<f64> = vec![];
        let (mut long, mut peak, mut dip, mut low) = (0.0, 0.0f64, 0.0, true);
        for (i, line) in lines.iter().enumerate() {
            let i = i + offset;
            let z = self.job.levels[level.min(self.job.levels.len() - 1)];
            while spans.peek().is_some_and(|s| s.end <= i) {
                let s = spans.next().unwrap_or_else(|| unreachable!());
                if s.slot {
                    flat.push(s.from);
                }
                flat.sort_by(|a, b| b.total_cmp(a));
                if flat.windows(2).any(|w| w[0] - w[1] > self.job.slot + 2e-3) {
                    return Err("a slot that is cut too deep at once".into());
                }
                flat.clear();
            }
            let full = spans.peek().filter(|s| s.first <= i).copied();
            let Some(m) = read(line, self.pos) else { continue };
            let (a, b) = (self.pos.unwrap_or(m.to), m.to);
            self.pos = Some(b);
            let (p, q) = ([a[0], a[1]], [b[0], b[1]]);
            if m.rapid || full.is_some() || dist(p, q) < 1e-9 {
                self.all_cut();
            }
            if m.rapid {
                if dist(p, q) > 1e-9 && a[2].min(b[2]) <= 0.0 || b[2] < a[2] && b[2] <= 0.0 {
                    return Err(format!("a rapid move in the wood {}", place(q)));
                }
                (long, peak, low) = (0.0, 0.0, true);
                continue;
            }
            // the next level begins with its first line below this one
            if b[2] < z - 1e-6 && full.is_none_or(|s| s.z < z - 1e-6) {
                level += 1;
                if level >= self.job.levels.len() {
                    return Err(format!("a cut below the floor {}", place(q)));
                }
                self.all_cut();
                self.finished()?;
                self.wood.clear();
            }
            let z = self.job.levels[level];
            if b[2] < z - 1e-6 {
                return Err(format!("a cut below its level {}", place(q)));
            }
            let points = m.points(a);
            if let Some(s) = full {
                let run: f64 = points.windows(2).map(|w| dist(w[0], w[1])).sum();
                if a[2] - b[2] > RAMP * run + 0.01 && b[2] < s.from - 1e-6 {
                    return Err(format!("a way down that is too steep {}{}", place(q), if s.slot { ", in a place hardly wider than the cutter" } else { "" }));
                }
                if (a[2] - b[2]).abs() < 1e-6 && dist(p, q) > 1e-9 {
                    flat.push(b[2]);
                }
                for w in points.windows(2) {
                    if b[2] <= 0.0 && !self.within(w[1], OUTSIDE) {
                        return Err(format!("a path outside the area {}", place(w[1])));
                    }
                    // the arcs join the end of the ramp to the lap on the floor, within 0.008 mm
                    if a[2].max(b[2]) <= z + 0.01 {
                        self.wood.pass(w[0], w[1]);
                    }
                }
                (long, peak, low) = (0.0, 0.0, true);
                continue;
            }
            if dist(p, q) < 1e-9 {
                // straight down: only into a hole, where at most a hair may stand at the very rim
                let hits = |f: f64, over: f64| (0..180).any(|k| {
                    let (s, c) = (k as f64 / 180.0 * TAU).sin_cos();
                    self.wood.stands_by([q[0] + f * c, q[1] + f * s], self.job.r + over)
                });
                let r = self.job.r;
                if b[2] < a[2] && (hits(r, LEFT) || [r - LEFT, 0.6 * r, 0.2 * r].iter().any(|f| hits(*f, 0.0))) {
                    return Err(format!("a move straight down into wood {}", place(q)));
                }
                (long, peak, low) = (0.0, 0.0, true);
                continue;
            }
            if (a[2] - z).abs() > 1e-6 || (b[2] - z).abs() > 1e-6 {
                return Err(format!("a cut at the wrong depth {}", place(q)));
            }
            for w in points.windows(2) {
                let l = dist(w[0], w[1]);
                if l < 1e-9 {
                    continue;
                }
                let t = heading(w[0], w[1]);
                let mut at = 0.0;
                while at < l {
                    let u = toward(w[0], w[1], at / l);
                    // in long steps while the contact is within the limit, and back to short ones where it is not
                    let mut step = if low { LONG } else { STEP };
                    let (v, c) = loop {
                        let next = if at + 1.2 * step > l { l } else { at + step };
                        let v = toward(w[0], w[1], next / l);
                        // one long bit of a straight line and not many short ones, or the raster would take far longer
                        let straight = at > 0.0 && self.late.back().is_some_and(|w| dist(w.0, w.1) < 2.0 * self.job.r);
                        let from = if straight { self.late.pop_back().map_or(u, |w| w.0) } else { u };
                        self.late.push_back((from, v));
                        let c = self.wood.contact(v, t, &self.late);
                        if c > most - 1.0 && next - at > 1.2 * STEP {
                            self.late.pop_back();
                            if straight {
                                self.late.push_back((from, u));
                            }
                            step = STEP;
                            continue;
                        }
                        at = next;
                        break (v, c);
                    };
                    // how far the cutter has gone since the first place over the limit; it may have been over it up to
                    // one step before that and one after. A short dip in between does not end it
                    if peak > 0.0 {
                        long += dist(u, v);
                    }
                    if c > most - 1.0 {
                        (peak, dip) = (c.max(peak), 0.0);
                        if long >= HELD - 2.4 * STEP {
                            return Err(format!("a contact of {peak:.0} degrees {}, where {:.0} are allowed", place(v), most - 1.0));
                        }
                    } else {
                        dip += dist(u, v);
                        if dip >= DIP {
                            (long, peak) = (0.0, 0.0);
                        }
                    }
                    low = peak == 0.0;
                    if !self.within(v, OUTSIDE) {
                        return Err(format!("a path outside the area {}", place(v)));
                    }
                    self.settle();
                }
            }
        }
        if level + 1 < self.job.levels.len() {
            return Err("a level that is not cut".into());
        }
        self.all_cut();
        self.finished()
    }

    /// All of the area must be cut at this level: the floor by the flat part, the walls and corners by the whole cutter.
    fn finished(&self) -> Result<(), String> {
        let r = self.job.r;
        let fail = |p: P2| Err(format!("wood that is left near X{} Y{}", show(p[0]), show(p[1])));
        for y in 0..self.wood.n[1] {
            for x in 0..self.wood.n[0] {
                let k = y * self.wood.n[0] + x;
                let d = self.wood.near[k].sqrt() as f64;
                if d <= self.job.flat {
                    continue;
                }
                let p = [self.wood.at[0] + x as f64 * self.wood.cell, self.wood.at[1] + y as f64 * self.wood.cell];
                let wall = self.walls.nearest(p, r).map_or(r, |w| w.0);
                let within = (d > r && wall < r - LEFT) || self.within(p, 0.0);
                if within && (d > r || wall > LEFT) {
                    return fail(p);
                }
            }
        }
        // along the walls, and around the corners
        for ring in self.part {
            let n = ring.len();
            for i in 0..n {
                let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
                let (u, v) = (heading(a, b), heading(b, c));
                let m = (dist(a, b) / (0.1 * r)).ceil().max(1.0) as usize;
                let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
                let f = if turn > 0.0 { (turn / 0.1).ceil() as usize } else { 0 };
                let start = u[1].atan2(u[0]) - FRAC_PI_2;
                let along = (1..=m).map(|k| (toward(a, b, k as f64 / m as f64), start));
                let round = (1..=f).map(|k| (b, start + turn * k as f64 / f as f64));
                for (p, a) in along.chain(round) {
                    let p = [p[0] + (r - LEFT) * a.cos(), p[1] + (r - LEFT) * a.sin()];
                    if self.wood.stands(p) {
                        return fail(p);
                    }
                }
            }
        }
        Ok(())
    }
}

/// One move of the program.
struct Move {
    rapid: bool,
    to: [f64; 3],
    /// Middle of an arc, and whether it is clockwise.
    arc: Option<(P2, bool)>,
}

/// Reads a line. Lines that do not move are none.
fn read(line: &str, pos: Option<[f64; 3]>) -> Option<Move> {
    let a = pos.unwrap_or([0.0, 0.0, f64::MAX]);
    let (mut to, mut c, mut g) = (a, [a[0], a[1]], None);
    for w in line.split('(').next()?.split_whitespace() {
        let v: f64 = w.get(1..)?.parse().ok()?;
        match w.as_bytes()[0] {
            b'G' if v <= 3.0 => g = Some(v as u8),
            b'X' => to[0] = v,
            b'Y' => to[1] = v,
            b'Z' => to[2] = v,
            b'I' => c[0] += v,
            b'J' => c[1] += v,
            _ => {}
        }
    }
    let g = g?;
    Some(Move { rapid: g == 0, to, arc: (g >= 2).then_some((c, g == 2)) })
}

impl Move {
    /// Places along the way, near enough for straight lines between them.
    fn points(&self, from: [f64; 3]) -> Vec<P2> {
        let (a, b) = ([from[0], from[1]], [self.to[0], self.to[1]]);
        let Some((c, clockwise)) = self.arc else { return vec![a, b] };
        let at = |p: P2| (p[1] - c[1]).atan2(p[0] - c[0]);
        let r = dist(a, c);
        let turn = if clockwise { -(at(a) - at(b)).rem_euclid(TAU) } else { (at(b) - at(a)).rem_euclid(TAU) };
        let n = (turn.abs() / (8.0 * 0.0002 / r).sqrt()).ceil().max(1.0) as usize;
        let mut p: Vec<P2> = (0..n).map(|k| at(a) + turn * k as f64 / n as f64).map(|t| [c[0] + r * t.cos(), c[1] + r * t.sin()]).collect();
        p.push(b);
        p
    }
}
