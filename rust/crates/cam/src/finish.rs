//! The finishing pass. Roughing stays `finish` mm off the wall, then one lap at the exact outline takes that wood.
//!
//! Everything rests on one measure: how far the middle of the cutter is, on its last lap, from where it has been at
//! that depth already. It never takes a wider strip than that. Along a wall it is the allowance itself. Where it is
//! more (a neck that the roughing could not enter, a sharp corner, a corner cleared as a dogbone) the lap would go
//! through fresh wood at the full depth, so that stretch is cut in steps of `stepdown` first.
use super::*;
use std::collections::HashMap;

/// `finish: true`, mm. A rule of thumb for wood: little enough for one lap at the full depth.
const LEAVE: f64 = 0.25;
/// Less is lost in the play of a machine, more is no finishing cut. Rules of thumb, mm.
const LIMITS: [f64; 2] = [0.05, 1.0];
/// Without tabs roughing leaves this much of the board under the part, so that it is not loose before its
/// finishing lap. A rule of thumb, mm; never more than a third of the board.
const SKIN: f64 = 1.0;
/// It is thinner where it would make the last lap deeper than one `stepdown`, but no less than this: such a lap would
/// go around in two levels, the second beside a part that is loose. A rule of thumb, mm.
const LEAST_SKIN: f64 = 0.3;
/// The way back over a stretch is this much higher, mm.
const BACK: f64 = 0.2;
/// Straight down no further than this over a floor that is cut already, mm.
const ROUNDING: f64 = 0.02;
/// How far from a wall the way in and out of the lap may be off, mm.
const NEAR: f64 = 0.01;

/// `finish`: true, or the wood in mm that roughing leaves on the wall.
pub fn stated(v: &Value, at: &str) -> Result<Option<f64>, String> {
    match v.get("finish") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(None),
        Some(Value::Bool(true)) => Ok(Some(LEAVE)),
        Some(n) => n
            .as_f64()
            .filter(|n| (LIMITS[0]..=LIMITS[1]).contains(n))
            .map(Some)
            .ok_or(format!("{at}.finish must be true, false or the wood left for the last lap, {} to {} mm", LIMITS[0], LIMITS[1])),
    }
}

/// Where roughing has had the middle of the cutter.
struct Rough {
    rings: Vec<(Loop, Option<Tabs>)>,
    /// Steps of the rings by the squares they pass.
    grid: HashMap<(i32, i32), Vec<(u32, u32)>>,
    cell: f64,
    /// Its depth, below 0.
    open: f64,
}

struct Spot {
    d: f64,
    q: P2,
    /// The cutter was at the full depth of the roughing there, not over a tab.
    low: bool,
    /// It was lifted over a tab there, not only on its way down after one.
    up: bool,
}

impl Rough {
    fn new(f: f64, open: f64) -> Rough {
        Rough { rings: vec![], grid: HashMap::new(), cell: (2.0 * f).max(1.0), open }
    }

    fn square(&self, p: P2) -> (i32, i32) {
        ((p[0] / self.cell).floor() as i32, (p[1] / self.cell).floor() as i32)
    }

    fn add(&mut self, l: Loop, tabs: Option<Tabs>) {
        let k = self.rings.len() as u32;
        for i in 0..l.p.len() {
            let (a, b) = (l.p[i], l.p[(i + 1) % l.p.len()]);
            let n = (dist(a, b) / self.cell * 4.0).ceil().max(1.0) as usize;
            for j in 0..=n {
                let t = j as f64 / n as f64;
                let list = self.grid.entry(self.square([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])).or_default();
                if list.last() != Some(&(k, i as u32)) {
                    list.push((k, i as u32));
                }
            }
        }
        self.rings.push((l, tabs));
    }

    /// The nearest place, when it is within three quarters of a square.
    fn near(&self, p: P2) -> Option<Spot> {
        let (x, y) = self.square(p);
        let mut best: Option<(f64, P2, u32, f64)> = None;
        for (k, i) in (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y))).filter_map(|c| self.grid.get(&c)).flatten() {
            let l = &self.rings[*k as usize].0;
            let i = *i as usize;
            let (a, b) = (l.p[i], l.p[(i + 1) % l.p.len()]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let t = (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-12)).clamp(0.0, 1.0);
            let q = [a[0] + t * e[0], a[1] + t * e[1]];
            if best.is_none_or(|b| dist(p, q) < b.0) {
                best = Some((dist(p, q), q, *k, l.s[i] + t * (l.s[i + 1] - l.s[i])));
            }
        }
        let (d, q, k, s) = best.filter(|b| b.0 <= 0.75 * self.cell)?;
        let tabs = self.rings[k as usize].1.as_ref();
        let low = tabs.is_none_or(|t| t.floor(s) <= self.open + 1e-6);
        let up = tabs.is_some_and(|t| t.floor(s) >= t.top - 1e-6);
        Some(Spot { d, q, low, up })
    }
}

/// What the finishing of every ring needs to know.
struct Job<'a> {
    shapes: &'a [Shape],
    /// Radius of the cutter at the top of the board, and the wood left on the wall.
    r: f64,
    f: f64,
    cut: Cut,
    lead: Option<f64>,
}

type Way = (Vec<P2>, Vec<P2>);

fn between(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}

/// Lengths along a loop, close enough to miss nothing.
fn samples(l: &Loop) -> Vec<f64> {
    let lap = l.length();
    let n = (lap / 0.2).ceil().clamp(64.0, 100_000.0) as usize;
    let mut s: Vec<f64> = (0..n).map(|i| i as f64 * lap / n as f64).chain(l.s[..l.p.len()].iter().copied()).collect();
    s.sort_by(f64::total_cmp);
    s.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    s
}

/// Stretches of a loop, as first and last sample, where `is` holds. The last one may run past the start.
fn stretches(is: &[bool]) -> Vec<(usize, usize)> {
    let n = is.len();
    let Some(first) = (0..n).find(|i| !is[*i]) else { return vec![(0, n - 1)] };
    let mut out: Vec<(usize, usize)> = vec![];
    for i in first..first + n {
        if is[i % n] {
            match out.last_mut().filter(|o| o.1 + 1 == i) {
                Some(o) => o.1 = i,
                None => out.push((i, i)),
            }
        }
    }
    out
}

/// Where the cutter must be over the tabs: nearer to the wood of a tab than its radius. As middle and half width.
fn lifted(l: &Loop, cores: &[Shape], r: f64) -> Vec<(f64, f64)> {
    let b = l.p.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let mut own = cores.to_vec();
    own.retain(|c| {
        let c = bounds(std::slice::from_ref(c));
        c[0] - r <= b[2] && c[1] - r <= b[3] && c[2] + r >= b[0] && c[3] + r >= b[1]
    });
    let over = |s: f64| {
        let p = l.point(s);
        own.iter().any(|c| inside(p, std::slice::from_ref(c)) || to_edge(p, std::slice::from_ref(c)) < r - 1e-6)
    };
    let at = samples(l);
    let (n, lap) = (at.len(), l.length());
    let is: Vec<bool> = at.iter().map(|s| over(*s)).collect();
    if is.iter().all(|x| *x) {
        return vec![(0.0, lap)];
    }
    let place = |i: isize| at[i.rem_euclid(n as isize) as usize] + i.div_euclid(n as isize) as f64 * lap;
    let edge = |mut free: f64, mut high: f64| {
        for _ in 0..40 {
            let m = (free + high) / 2.0;
            if over(m) { high = m } else { free = m }
        }
        free
    };
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, b) in stretches(&is) {
        let (a, b) = (a as isize, b as isize);
        let (a, b) = (edge(place(a - 1), place(a)), edge(place(b + 1), place(b)));
        out.push(((a + b) / 2.0, (b - a) / 2.0));
    }
    out
}

/// Stretches along a loop, as middle and half width, with those that touch or overlap made one.
fn joined(at: Vec<(f64, f64)>, lap: f64) -> Vec<(f64, f64)> {
    let mut own: Vec<(f64, f64)> = at.iter().map(|(m, h)| ((m - h).rem_euclid(lap), 2.0 * h)).map(|(a, w)| (a, a + w)).collect();
    own.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, b) in own {
        match out.last_mut().filter(|o| a <= o.1 + NEAR) {
            Some(o) => o.1 = o.1.max(b),
            None => out.push((a, b)),
        }
    }
    // the last ones may run past the start
    while out.len() > 1 && out[out.len() - 1].1 >= out[0].0 + lap - NEAR {
        let first = out.remove(0);
        let last = out.len() - 1;
        out[last].1 = out[last].1.max(first.1 + lap);
    }
    out.into_iter().map(|(a, b)| ((a + b) / 2.0, ((b - a) / 2.0).min(lap / 2.0))).collect()
}

/// On a shorter ring the cutter would turn on the spot: that place is cut as one too narrow for roughing.
pub(super) fn worth(ring: &Ring, r: f64) -> bool {
    Loop::new(ring.clone()).length() > 3.0 * r
}

impl Op<'_> {
    /// The wood that roughing leaves, checked against the cutter.
    pub(super) fn finish(&self, r: f64, depth: f64) -> Result<Option<f64>, String> {
        let Some(f) = stated(self.v, self.at)? else { return Ok(None) };
        if f >= r {
            return self.fail(format!(".finish leaves {} mm, which must be less than the radius of the cutter there, {} mm", show(f), show(r)));
        }
        if depth > self.c.flute + 1e-6 {
            return self.fail(format!(".finish takes the whole depth of {} mm in one lap, but this cutter cuts over {} mm only. Take a longer cutter, or leave finish away", show(depth), show(self.c.flute)));
        }
        Ok(Some(f))
    }

    /// The wood of one tab, from the part across everything that is cut away beside it, and as wide as stated
    /// everywhere. `l` is the last lap, which has the waste on its left.
    fn core(&self, l: &Loop, m: f64, width: f64, job: &Job, outside: bool) -> Shape {
        let i = l.s.partition_point(|x| *x <= m).clamp(1, l.p.len()) - 1;
        let (a, b) = (l.p[i], l.p[(i + 1) % l.p.len()]);
        let n = dist(a, b).max(1e-9);
        let t = [(b[0] - a[0]) / n, (b[1] - a[1]) / n];
        let p = l.point(m);
        let on = |x: f64, y: f64| [p[0] + x * t[0] - y * t[1], p[1] + x * t[1] + y * t[0]];
        // at a corner of the part it has to start further in to hold on to it over its whole width
        let holds = |k: &f64| [-0.5, 0.5].iter().all(|x| inside(on(x * width, *k), job.shapes) == outside);
        let root = (0..=12).map(|i| -job.r - 0.01 - f64::from(i) * width / 8.0).find(holds).unwrap_or(-job.r - width / 2.0);
        let (h, end) = (width / 2.0, job.r + job.f);
        vec![vec![on(-h, root), on(h, root), on(h, end), on(-h, end)]]
    }

    /// `outline` with a finishing pass. `d` is the way from the outline to the last lap.
    pub(super) fn outline_finished(&self, job_shapes: &[Shape], cut: Cut, d: f64, f: f64, lead: Option<f64>) -> Result<String, String> {
        let r = d.abs();
        let outside = d > 0.0;
        let rings = in_order(offset(job_shapes, d), outside);
        if rings.is_empty() {
            return self.fail(format!(": the cutter, {} mm wide there, does not fit inside", show(2.0 * r)));
        }
        let job = Job { shapes: job_shapes, r, f, cut, lead };
        // tabs are placed once, on the last lap, as pieces of wood that no lap may touch
        let width = opt(self.v, "tab_width", self.at)?.unwrap_or(TAB_WIDTH);
        let mut top = None;
        let mut cores: Vec<Shape> = vec![];
        for ring in &rings {
            if let Some((t, at)) = self.tabs(ring, r, &cut)? {
                let l = Loop::new(ring.clone());
                top = Some(t);
                cores.extend(at.iter().map(|(m, _)| self.core(&l, *m, width, &job, outside)));
            }
        }
        let held = |l: &Loop| top.map(|t| (t, lifted(l, &cores, r)));
        let others: Vec<Shape> = self.others.iter().chain(&cores).cloned().collect();
        let own = Op { v: self.v, tool: self.tool, at: self.at, c: self.c, centre: self.centre, stock: self.stock, others: &others, held: Default::default() };
        // without tabs the last bit of the board is left to the finishing lap: it holds the part until then
        let thick = self.stock.map_or(cut.depth, |s| s[5] - s[2]);
        let skin = SKIN.min(thick / 3.0);
        let mut open = if top.is_some() { cut.depth } else { cut.depth.min(thick - skin) };
        if top.is_none() && cut.depth >= thick - 1e-9 && cut.depth - open > cut.step + 1e-9 {
            open = cut.depth - cut.step;
            let least = LEAST_SKIN.min(skin);
            if open > thick - least + 1e-9 {
                return self.fail(format!(
                    ".finish: without tabs the last lap frees the part in one pass, which is {} mm deep here with the cut below the board. Use at least that stepdown, less depth, or leave the tabs in",
                    show(cut.depth - thick + least)
                ));
            }
        }
        // a cutter that widens upwards is then not only the allowance off the wall while it roughs
        let more = r - self.c.reach(open);
        if more > f {
            return self.fail(format!(
                ".finish: without tabs roughing stops {} mm short, and this cutter widens so much that the finishing lap would take {} mm of wood instead of {} mm. Leave the tabs in, or take a straight cutter",
                show(cut.depth - open), show(f + more), show(f)
            ));
        }
        let levels = Cut { depth: open, ..cut }.levels(0.0);
        let mut rough = Rough::new(f, -open);
        let mut arcs: Vec<Way> = vec![];
        let mut todo = in_order(offset(job_shapes, d + f.copysign(d)), outside);
        todo.retain(|q| worth(q, r));
        let (mut without_lead, mut all) = (0, 0);
        let mut out = Out::new(cut);
        for ring in &rings {
            let l = Loop::new(ring.clone());
            let on_last = held(&l);
            if on_last.as_ref().is_some_and(|(_, at)| at.iter().map(|t| 2.0 * t.1).sum::<f64>() > 0.98 * l.length()) {
                return self.fail(": the tabs take up the whole outline. Use fewer or narrower tabs");
            }
            // the roughing beside this ring, so that holes are finished before the part is cut out
            let beside = |q: &Ring| {
                let (a, b) = (bounds(&[vec![q.clone()]]), bounds(&[vec![ring.clone()]]));
                let far = 2.0 * f;
                a[0] <= b[2] + far && b[0] <= a[2] + far && a[1] <= b[3] + far && b[1] <= a[3] + far
                    && q.iter().any(|p| to_edge(*p, &[vec![ring.clone()]]) < f + 0.02)
            };
            let (now, later): (Vec<Ring>, Vec<Ring>) = todo.into_iter().partition(beside);
            todo = later;
            if !now.is_empty() && out.at().is_some() {
                out.note("ROUGHING");
            }
            for q in now {
                let ql = Loop::new(q.clone());
                let tabs = held(&ql);
                all += 1;
                let way = lead.and_then(|lead| own.led(&mut out, &q, &levels, tabs.clone(), lead, job_shapes, r + f));
                without_lead += usize::from(lead.is_some() && way.is_none());
                if way.is_none() {
                    self.around(&mut out, q, &levels, 0.0, tabs.clone());
                }
                arcs.extend(way);
                let lap = ql.length();
                rough.add(ql, tabs.map(|(top, at)| Tabs { top, at, down: self.down(), lap, far: self.far(lap), early: self.early() }));
                self.small(&out)?;
            }
            if own.last_lap(&mut out, l, on_last, &rough, &arcs, &job)? == Some(false) {
                (without_lead, all) = (without_lead + usize::from(lead.is_some()), all + 1);
            }
            self.small(&out)?;
        }
        // never refused: without a lead too the last lap draws near from the open kerf
        if without_lead > 0 {
            out.note(&format!("{without_lead} OF {all} OUTLINES HAVE NO ROOM FOR A LEAD"));
        }
        out.end()
    }

    /// Laps along all walls of cleared shapes. `limit` is where the clearing had the middle of the cutter at its
    /// full depth, in whatever way it did that.
    pub(super) fn walls(&self, out: &mut Out, shapes: &[Shape], limit: &[Shape], f: f64, over: f64, cut: Cut) -> Result<(), String> {
        let r = self.c.reach(cut.depth);
        let job = Job { shapes, r, f, cut, lead: None };
        let mut rough = Rough::new(f, -cut.depth);
        limit.iter().flatten().for_each(|ring| rough.add(Loop::new(ring.clone()), None));
        for part in offset(shapes, -r) {
            let own = std::slice::from_ref(&part);
            if !limit.iter().any(|s| s[0].iter().any(|p| inside(*p, own))) {
                // no room for an allowance anywhere in it
                self.narrow(out, part[0][0]);
                self.clear(out, own, over, &cut.levels(0.0), 0.0)?;
                continue;
            }
            for ring in part.into_iter().rev() {
                self.last_lap(out, Loop::new(ring), None, &rough, &[], &job)?;
                self.small(out)?;
            }
        }
        Ok(())
    }

    /// How far over the floor of the open kerf the cutter arrives. A round tip has left some wood on it, so one that
    /// does not cut at its centre goes the last bit on its slope.
    fn above_floor(&self) -> f64 {
        // twice as high as over a cleared floor: in a kerf there is wood closer by
        if self.centre { 0.0 } else { (2.0 * self.rest()).max(ROUNDING) }
    }

    fn narrow(&self, out: &mut Out, p: P2) {
        if out.at().is_none() {
            out.over(p);
        }
        out.note("NOT OPENED BY ROUGHING - CUT TO SIZE IN STEPS");
    }

    /// Length of the way down after a tab, per mm.
    fn down(&self) -> f64 {
        if self.centre { 1e-6 } else { 1.0 / RAMP }
    }

    /// One lap along the finished wall at the full depth, after the places that are still fresh wood. Where roughing
    /// never came near, the ring is cut as without a finishing pass: then whether it had the lead that is wanted.
    fn last_lap(&self, out: &mut Out, l: Loop, held: Option<(f64, Vec<(f64, f64)>)>, rough: &Rough, arcs: &[Way], job: &Job) -> Result<Option<bool>, String> {
        let (lap, cut, open) = (l.length(), &job.cut, rough.open);
        // a square corner takes 1.41 times the allowance
        let most = 1.5 * job.f + 0.02;
        let at = samples(&l);
        let n = at.len();
        let spots: Vec<Option<Spot>> = at.iter().map(|s| rough.near(l.point(*s)).filter(|q| q.d <= most)).collect();
        let tabs = |held: Option<(f64, Vec<(f64, f64)>)>| held.map(|(top, at)| Tabs { top, at, down: self.down(), lap, far: self.far(lap), early: self.early() });
        // beside a tab, or between two that are close, roughing was still lifted: it stays so there, for that wood was
        // never cut at the full depth
        let wide = held.clone().map(|(top, own)| {
            let one = Tabs { top, at: own, down: 1e-6, lap, far: 0.0, early: 0.0 };
            let up: Vec<bool> = (0..n).map(|i| one.floor(at[i]) >= top || spots[i].as_ref().is_some_and(|q| q.up)).collect();
            if up.iter().all(|x| *x) {
                return (top, vec![(0.0, lap)]);
            }
            let step = |i: usize| at[i % n] + (i / n) as f64 * lap;
            let mut own = one.at;
            own.extend(stretches(&up).into_iter().map(|(a, b)| (step(a), step(b))).map(|(a, b)| ((a + b) / 2.0, (b - a) / 2.0)));
            (top, joined(own, lap))
        });
        let tabs = tabs(wide);
        let floor = |s: f64| tabs.as_ref().map_or(f64::NEG_INFINITY, |t| t.floor(s));
        let ready: Vec<bool> = (0..n).map(|i| spots[i].as_ref().is_some_and(|q| q.low) && floor(at[i]) <= open + 1e-6).collect();
        if !ready.iter().any(|x| *x) {
            self.narrow(out, l.p[0]);
            let levels = cut.levels(0.0);
            let led = job.lead.is_some_and(|q| self.led(out, &l.p, &levels, held.clone(), q, job.shapes, job.r).is_some());
            if !led {
                self.around(out, l.p, &levels, 0.0, held);
            }
            return Ok(Some(led));
        }
        let place = |i: usize| at[i % n] + (i / n) as f64 * lap;
        let levels = Cut { depth: -open, ..*cut }.levels(0.0);
        // from a place that is open already to just past the fresh wood
        let mut fresh: Vec<(usize, usize)> = vec![];
        for (a, b) in stretches(&spots.iter().map(Option::is_none).collect::<Vec<_>>()) {
            let mut a = a + n - 1;
            while !ready[a % n] {
                a -= 1;
            }
            // and as far before it as the way down to the full depth takes
            let first = a;
            while a > 0 && ready[(a - 1) % n] && first - a < n / 2 && place(first) - place(a) < self.above_floor() / RAMP {
                a -= 1;
            }
            match fresh.last_mut().filter(|x| x.1 >= a) {
                Some(x) => x.1 = b + n + 1,
                None => fresh.push((a, b + n + 1)),
            }
        }
        if !fresh.is_empty() {
            self.narrow(out, l.point(place(fresh[0].0)));
        }
        let back = Loop::new(l.p.iter().rev().copied().collect());
        // both loops start at a corner; the length of the way back at the first corner of the way out
        let zero = back.s[back.p.len() - 1];
        let above = self.above_floor();
        let back_up = above.max(BACK);
        for (a, b) in fresh {
            let Some(from) = &spots[a % n] else { continue };
            let (a, b) = (place(a), place(b));
            let stops = self.stops(&tabs, &levels, lap);
            let stops_back: Vec<f64> = stops.iter().map(|s| (zero - s).rem_euclid(lap)).collect();
            out.over(from.q);
            out.to([from.q[0], from.q[1], 0.0]);
            for (k, z) in levels.iter().enumerate() {
                let p = l.point(a);
                let top = z.max(open + above);
                let mut own = stops.clone();
                own.push((a + (top - z) / RAMP).rem_euclid(lap));
                out.to([from.q[0], from.q[1], top]);
                out.to([p[0], p[1], top]);
                l.run(out, a, b, &own, |x| (top - (x - a) * RAMP).max(*z).max(floor(x)));
                if k + 1 < levels.len() {
                    // back a little higher, so that it touches nothing
                    let z = z + back_up;
                    let end = l.point(b);
                    out.to([end[0], end[1], floor(b).max(z)]);
                    back.run(out, zero - b, zero - a, &stops_back, |x| (floor(zero - x) + back_up).max(z));
                    out.to([from.q[0], from.q[1], z]);
                }
            }
            self.small(out)?;
        }
        out.note("FINISHING LAP");
        let good = |s: f64, most: f64| rough.near(l.point(s)).filter(|q| q.low && q.d <= most && floor(s) <= open + 1e-6);
        let safe = |p: &P2| to_edge(*p, job.shapes) >= job.r - NEAR;
        let (s0, way_in, way_out) = self.meet(&l, arcs, job, &good, &safe).or_else(|| {
            // straight at the wall, only the allowance away
            let i = (0..n).filter(|i| ready[*i]).min_by(|a, b| {
                let d = |i: usize| spots[i].as_ref().map_or(f64::INFINITY, |q| q.d);
                d(*a).total_cmp(&d(*b))
            })?;
            let (p, q) = (l.point(at[i]), spots[i].as_ref()?.q);
            Some((at[i], vec![q, p], vec![p, q]))
        }).ok_or(format!("{}: no way to the finishing lap was found", self.at))?;
        out.over(way_in[0]);
        out.to([way_in[0][0], way_in[0][1], 0.0]);
        let (mut s, mut z0) = (s0, open + self.above_floor());
        way_in.iter().for_each(|p| out.to([p[0], p[1], z0]));
        for z in cut.levels(-open) {
            let ramp = (z0 - z).max(0.0) / RAMP;
            let mut stops = self.stops(&tabs, &[z], lap);
            stops.push((s + ramp).rem_euclid(lap));
            let start = s;
            l.run(out, s, s + ramp + lap, &stops, |x| (z0 - (x - start) * RAMP).max(z).max(floor(x)));
            s += ramp + lap;
            z0 = z;
        }
        // a part that is loose by now is left at once
        if z0 >= open - 1e-9 {
            let way = if s == s0 + lap { way_out } else { self.off(&l, s, 1.0, job, &good, &safe).unwrap_or_default() };
            way.iter().for_each(|p| out.to([p[0], p[1], open]));
        }
        Ok(None)
    }

    /// How the last lap meets the wall and leaves it: from the open kerf, drawing nearer and nearer, so that no step
    /// is left. On the arc of the lead when roughing had one, else along the wall.
    fn meet(&self, l: &Loop, arcs: &[Way], job: &Job, good: &dyn Fn(f64, f64) -> Option<Spot>, safe: &dyn Fn(&P2) -> bool) -> Option<(f64, Vec<P2>, Vec<P2>)> {
        let most = job.f + 0.03;
        for (a, b) in arcs {
            let p0 = *a.last()?;
            let (near, d) = nearest(&l.p, p0);
            if d > most {
                continue;
            }
            let p = near[0];
            let i = (0..l.p.len()).min_by(|i, j| {
                let d = |i: usize| segment_distance(p, l.p[i], l.p[(i + 1) % l.p.len()]);
                d(*i).total_cmp(&d(*j))
            })?;
            let s0 = l.s[i] + dist(l.p[i], p);
            if good(s0, most).is_none() {
                continue;
            }
            let e = [p[0] - p0[0], p[1] - p0[1]];
            let moved = |list: &[P2], last: bool| -> Vec<P2> {
                let n = (list.len() - 1) as f64;
                list.iter().enumerate().map(|(k, q)| {
                    let t = if last { k as f64 / n } else { 1.0 - k as f64 / n };
                    [q[0] + (1.0 - t * t) * e[0], q[1] + (1.0 - t * t) * e[1]]
                }).collect()
            };
            let (a, b) = (moved(a, false), moved(b, true));
            if a.iter().chain(&b).all(safe) {
                return Some((s0, a, b));
            }
        }
        let places = l.quiet();
        let halves = |s: &f64| Some((*s, self.off(l, *s, -1.0, job, good, safe)?.into_iter().rev().collect(), self.off(l, *s, 1.0, job, good, safe)?));
        places.iter().find_map(halves)
    }

    /// From the wall at `s` to the kerf of the roughing, forwards (1) or backwards (-1) along the lap: slowly at first.
    fn off(&self, l: &Loop, s0: f64, way: f64, job: &Job, good: &dyn Fn(f64, f64) -> Option<Spot>, safe: &dyn Fn(&P2) -> bool) -> Option<Vec<P2>> {
        let mut long = (2.0 * job.r).max(8.0 * job.f).min(l.length() / 4.0);
        for _ in 0..4 {
            let n = (long / 0.25).ceil().clamp(6.0, 40.0) as usize;
            let mut last: Option<P2> = None;
            let points = (0..=n).map(|k| {
                let t = k as f64 / n as f64;
                let s = s0 + way * t * long;
                let q = good(s, job.f + 0.03)?.q;
                if last.is_some_and(|x| dist(x, q) > 3.0 * long / n as f64) {
                    return None;
                }
                last = Some(q);
                Some(between(l.point(s), q, t * t))
            });
            let points: Option<Vec<P2>> = points.collect();
            if let Some(p) = points.filter(|p| p.iter().all(safe)) {
                return Some(p);
            }
            long /= 2.0;
        }
        None
    }
}
