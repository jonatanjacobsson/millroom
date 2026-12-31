//! The operations. X and Y as the job states them, Z0 is the top of the board.
use crate::adaptive;
use crate::figures::corners;
use crate::flat::*;
use crate::middle::Net;
use crate::post::{show, stepover, Cut, Out, RAMP};
use crate::tabs::{Held, Posted};
use millroom_cutters::{cutter, resolve, speeds};
use millroom_geom::{Cutter, Tip};
use serde_json::Value;

#[path = "finish.rs"]
pub mod finish;

/// Room beside the board where the cutter goes down in the air.
const ROOM: f64 = 2.0;
/// Wood that a flat cutter leaves in front of the slope of a V cutter.
const BEFORE_WALL: f64 = 0.2;
const MAX_LINES: usize = 900_000;
/// Wood that a tab leaves along the outline when nothing is stated.
const TAB_WIDTH: f64 = 8.0;

pub const KINDS: [&str; 10] = ["surface", "contour", "area", "vcarve", "engrave", "edge", "groove", "keyhole", "drill", "inlay"];

struct Op<'a> {
    v: &'a Value,
    tool: &'a Value,
    at: &'a str,
    c: Cutter,
    /// Cuts at its centre: may go straight down.
    centre: bool,
    stock: Option<[f64; 6]>,
    /// Parts of other operations, which a lead must not touch.
    others: &'a [Shape],
    /// The tabs that were placed.
    held: std::cell::RefCell<Vec<Held>>,
}

pub fn post(kind: &str, v: &Value, tool: &Value, at: &str, stock: Option<[f64; 6]>, others: &[Shape]) -> Result<String, String> {
    posted(kind, v, tool, at, stock, others).map(|p| p.0)
}

/// The program, and the tabs that it leaves.
pub fn posted(kind: &str, v: &Value, tool: &Value, at: &str, stock: Option<[f64; 6]>, others: &[Shape]) -> Result<Posted, String> {
    let t = resolve(tool)?;
    let c = cutter(&t)?;
    let o = Op { v, tool: &t, at, c, centre: t["center_cut"] == true || c.pointed(), stock, others, held: Default::default() };
    if o.c.undercut() && !matches!(kind, "groove" | "keyhole") {
        return Err(format!("{at}: this cutter is wider at the bottom. Use it for a groove or a keyhole"));
    }
    if !matches!(o.c.tip, Tip::Profile(_)) && matches!(kind, "groove" | "keyhole") {
        return Err(format!("{at}: a {kind} needs a dovetail, T-slot or keyhole cutter"));
    }
    if finish::stated(v, at)?.is_some() && !matches!(kind, "contour" | "area" | "inlay") {
        return Err(format!("{at}.finish works with contour, area and an inlay with straight walls, not with {kind}"));
    }
    let source = match kind {
        "surface" => o.surface(),
        "contour" => o.contour(),
        "area" => o.area(),
        "vcarve" => o.vcarve(),
        "engrave" => o.engrave(),
        "edge" => o.edge(),
        "groove" => o.groove(),
        "keyhole" => o.keyhole(),
        "drill" => o.drill(),
        "inlay" => o.inlay(),
        _ => Err(format!("{at}.kind is unknown · {kind}")),
    }?;
    Ok((source, o.held.take()))
}

/// A closed path by length.
pub(crate) struct Loop {
    p: Ring,
    s: Vec<f64>,
}

impl Loop {
    pub(crate) fn new(mut p: Ring) -> Loop {
        // a ring smaller than that keeps its points: without length there is no way around it
        if p.iter().any(|q| dist(*q, p[0]) >= 0.02) {
            p.dedup_by(|b, a| dist(*a, *b) < 0.02);
        }
        while p.len() > 3 && dist(p[0], p[p.len() - 1]) < 0.02 {
            p.pop();
        }
        let mut s = vec![0.0];
        for i in 0..p.len() {
            s.push(s[i] + dist(p[i], p[(i + 1) % p.len()]));
        }
        Loop { p, s }
    }

    pub(crate) fn length(&self) -> f64 {
        self.s[self.p.len()]
    }

    pub(crate) fn point(&self, s: f64) -> P2 {
        let s = s.rem_euclid(self.length());
        let i = self.s.partition_point(|x| *x <= s).clamp(1, self.p.len()) - 1;
        let (a, b) = (self.p[i], self.p[(i + 1) % self.p.len()]);
        let t = (s - self.s[i]) / (self.s[i + 1] - self.s[i]).max(1e-12);
        [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
    }

    /// Places to come in, best first: the middle of a long straight side shows least, a corner most.
    fn quiet(&self) -> Vec<f64> {
        let mut sides: Vec<usize> = (0..self.p.len()).filter(|i| self.s[i + 1] - self.s[*i] > 2.0).collect();
        sides.sort_by(|a, b| (self.s[b + 1] - self.s[*b]).total_cmp(&(self.s[a + 1] - self.s[*a])));
        sides.truncate(24);
        let mut places: Vec<f64> = [0.5, 0.3, 0.7, 0.15, 0.85].iter().flat_map(|t| sides.iter().map(|i| self.s[*i] + t * (self.s[i + 1] - self.s[*i])).collect::<Vec<_>>()).collect();
        places.extend((0..64).map(|i| (i as f64 + 0.5) * self.length() / 64.0));
        places
    }

    /// The stretch from length `a` to `b`, less than a lap.
    pub(crate) fn piece(&self, a: f64, b: f64) -> Ring {
        let l = self.length();
        let mut on: Vec<f64> = (-1..=1).flat_map(|k| self.s[..self.p.len()].iter().map(move |s| s + f64::from(k) * l)).filter(|s| *s > a && *s < b).collect();
        on.insert(0, a);
        on.push(b);
        on.into_iter().map(|s| self.point(s)).collect()
    }

    /// Feeds from length `a` to `b` with `z` at every corner and at the lengths in `stops` (within a lap).
    fn run(&self, out: &mut Out, a: f64, b: f64, stops: &[f64], z: impl Fn(f64) -> f64) {
        let l = self.length();
        let laps = (a / l).floor() as i64..=(b / l).floor() as i64;
        let placed = |list: &[f64]| -> Vec<f64> {
            let mut o: Vec<f64> = laps.clone().flat_map(|k| list.iter().map(move |s| s + k as f64 * l)).filter(|s| *s > a + 1e-6 && *s < b - 1e-6).collect();
            o.sort_by(f64::total_cmp);
            o.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
            o
        };
        let mut at = placed(stops);
        at.push(b);
        // a corner next to a stop would give a step too short for the rounding of the program
        let corners = placed(&self.s[..self.p.len()]);
        let near = |s: f64| {
            let i = at.partition_point(|x| *x < s);
            at.get(i).is_some_and(|x| x - s < 0.03) || i > 0 && s - at[i - 1] < 0.03
        };
        let corners: Vec<f64> = corners.into_iter().filter(|s| !near(*s)).collect();
        at.extend(corners);
        at.sort_by(f64::total_cmp);
        for s in at {
            let p = self.point(s);
            let h = z(s);
            // the two sides of the step at a tab that is not reached yet
            if s < b && out.at().is_some_and(|q| dist([q[0], q[1]], p) < 0.01 && (q[2] - h).abs() < 0.01) {
                continue;
            }
            out.to([p[0], p[1], h]);
        }
    }
}

/// Holding tabs along a loop.
struct Tabs {
    top: f64,
    /// Middle and half width.
    at: Vec<(f64, f64)>,
    /// Length of the way down after a tab; short for a cutter that may go straight down.
    down: f64,
    lap: f64,
    /// A way down is not followed further than this.
    far: f64,
    /// Play at the start of a tab. Without it the rounding of a length on a later lap can miss the step up, and the
    /// cutter climbs evenly through half the tab instead. Kept at 0 without a finishing pass, so that programs stay
    /// as they were.
    early: f64,
}

impl Tabs {
    fn floor(&self, s: f64) -> f64 {
        let mut z = f64::NEG_INFINITY;
        for (m, half) in &self.at {
            let d = (s - (m - half) + self.early).rem_euclid(self.lap) - self.early;
            if d <= 2.0 * half + 1e-6 {
                return self.top;
            }
            let past = d - 2.0 * half;
            if past < self.far {
                z = z.max(self.top - past / self.down);
            }
        }
        z
    }
}

fn turned(mut r: Ring, clockwise: bool) -> Ring {
    if (area(&r) < 0.0) != clockwise {
        r.reverse();
    }
    r
}

/// The rings along some outlines: holes before the outside, so that a part is freed last.
fn in_order(paths: Vec<Shape>, outside: bool) -> Vec<Ring> {
    let mut rings: Vec<(bool, Ring)> = vec![];
    for s in paths {
        for (i, ring) in s.into_iter().enumerate() {
            rings.push((i == 0, ring));
        }
    }
    rings.sort_by(|a, b| a.0.cmp(&b.0).then(area(&a.1).abs().total_cmp(&area(&b.1).abs())));
    // climb cutting: the wood that stays lies to the right... of a clockwise path around a part
    rings.into_iter().map(|(outer, ring)| turned(ring, outer == outside)).collect()
}

/// Starts the ring at its point nearest to `p`.
fn nearest(r: &Ring, p: P2) -> (Ring, f64) {
    let mut best = (f64::INFINITY, 0, r[0]);
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0] * d[0] + d[1] * d[1];
        let t = if l > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
        let q = [a[0] + t * d[0], a[1] + t * d[1]];
        if dist(p, q) < best.0 {
            best = (dist(p, q), i, q);
        }
    }
    let (d, i, q) = best;
    let mut out = vec![q];
    out.extend((1..=r.len()).map(|k| r[(i + k) % r.len()]).filter(|x| dist(*x, q) > 1e-6));
    (out, d)
}

impl Op<'_> {
    fn fail<T>(&self, text: impl std::fmt::Display) -> Result<T, String> {
        Err(format!("{}{text}", self.at))
    }

    /// A way down after a tab longer than 60 mm never happens: tabs are low. With a finishing pass it is
    /// followed to its end, on a short outline too.
    fn far(&self, lap: f64) -> f64 {
        if self.v.get("finish").is_none_or(|f| f.is_null() || *f == false) { 60.0_f64.min(lap / 2.0) } else { lap }
    }

    fn early(&self) -> f64 {
        if self.v.get("finish").is_none_or(|f| f.is_null() || *f == false) { 0.0 } else { 1e-6 }
    }

    /// Height over the last floor where the cutter may arrive straight down: a round or pointed tip has left
    /// some wood there.
    fn rest(&self) -> f64 {
        if self.c.reach(0.0) > 0.5 * self.c.radius() { 0.0 } else { 0.5 }
    }

    fn board(&self) -> Result<[f64; 6], String> {
        self.stock.ok_or(format!("{} needs the stock box of the job", self.at))
    }

    fn small(&self, out: &Out) -> Result<(), String> {
        if out.count() > MAX_LINES { self.fail(" gives too long a program: larger stepover or stepdown") } else { Ok(()) }
    }

    /// What is cut must lie on the board; only the cutter may go outside.
    fn on_board(&self, b: [f64; 4]) -> Result<(), String> {
        let Some(s) = self.stock else { return Ok(()) };
        if b[0] < s[0] - 1e-3 || b[1] < s[1] - 1e-3 || b[2] > s[3] + 1e-3 || b[3] > s[4] + 1e-3 {
            return self.fail(format!(
                " lies outside the board · X{} to {}, Y{} to {}",
                show(b[0]), show(b[2]), show(b[1]), show(b[3])
            ));
        }
        Ok(())
    }

    /// Planing: rows over the whole board, turning outside it.
    fn surface(&self) -> Result<String, String> {
        let s = self.board()?;
        let cut = Cut::read(self.v, self.at, None)?;
        let r = self.c.radius();
        let over = stepover(self.v, self.at, 2.0 * self.c.reach(0.0).max(0.05 * r))?;
        let flat = self.c.reach(0.0);
        if flat < 0.5 * r {
            return self.fail(": planing needs a cutter with a flat end");
        }
        // the outer rows reach past the edge; along the longer side there are fewer turns
        let long = usize::from(s[4] - s[1] > s[3] - s[0]);
        let across = 1 - long;
        let (lo, hi) = (s[across] + flat - over.min(flat), s[across + 3] - flat + over.min(flat));
        let n = ((hi - lo).max(0.0) / over).ceil() as usize;
        let ends = [s[long] - r - ROOM, s[long + 3] + r + ROOM];
        let at = |a: f64, c: f64, z: f64| if long == 0 { [a, c, z] } else { [c, a, z] };
        let mut out = Out::new(cut);
        for z in cut.levels(0.0) {
            let p = at(ends[0], lo, 0.0);
            out.over([p[0], p[1]]);
            out.rise(z.max(1.0));
            for i in 0..=n {
                let c = if n == 0 { (lo + hi) / 2.0 } else { lo + (hi - lo) * i as f64 / n as f64 };
                out.to(at(ends[i % 2], c, z));
                out.to(at(ends[1 - i % 2], c, z));
            }
            self.small(&out)?;
        }
        out.end()
    }

    /// Down along the loop and once around at the full depth, level after level without lifting.
    fn around(&self, out: &mut Out, ring: Ring, levels: &[f64], from: f64, tabs: Option<(f64, Vec<(f64, f64)>)>) {
        let l = Loop::new(ring);
        let lap = l.length();
        let p = l.point(0.0);
        if out.at().is_none_or(|q| dist([q[0], q[1]], p) > 1e-3 || q[2] > from + 1e-6) {
            out.over(p);
        }
        let down = if self.centre { 1e9 } else { RAMP };
        let tabs = tabs.map(|(top, at)| Tabs { top, at, down: 1.0 / down.min(1e6), lap, far: self.far(lap), early: self.early() });
        let stops = self.stops(&tabs, levels, lap);
        let floor = |s: f64| tabs.as_ref().map_or(f64::NEG_INFINITY, |t| t.floor(s));
        out.to([p[0], p[1], from]);
        let (mut s, mut z0) = (0.0, from);
        for z in levels {
            let ramp = (z0 - z) / RAMP;
            let mut own = stops.clone();
            own.push((s + ramp).rem_euclid(lap));
            let start = s;
            l.run(out, s, s + ramp + lap, &own, |x| (z0 - (x - start) * RAMP).max(*z).max(floor(x)));
            s += ramp + lap;
            z0 = *z;
        }
    }

    /// Lengths along the lap where the height changes at the tabs.
    fn stops(&self, tabs: &Option<Tabs>, levels: &[f64], lap: f64) -> Vec<f64> {
        let mut stops = vec![];
        if let Some(t) = tabs {
            for (m, half) in &t.at {
                let e = 1e-3;
                stops.extend([m - half - e, m - half, m + half, m + half + e].map(|s| s.rem_euclid(lap)));
                if !self.centre {
                    let deepest = levels.last().copied().unwrap_or(0.0);
                    stops.push((m + half + (t.top - deepest).max(0.0) / RAMP).rem_euclid(lap));
                }
            }
        }
        stops
    }

    /// `lead`: true for the radius of the cutter, or a radius in mm.
    fn lead(&self, r: f64) -> Result<Option<f64>, String> {
        match self.v.get("lead") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(None),
            Some(Value::Bool(true)) => Ok(Some(r)),
            Some(n) => n.as_f64().filter(|n| *n >= 0.5 && *n <= 100.0).map(Some).ok_or(format!("{}.lead must be true, false or a radius from 0.5 to 100 mm", self.at)),
        }
    }

    /// Like `around`, but the cutter goes down beside the outline, in the wood that is left over, and meets the
    /// outline and leaves it along a quarter of a circle. Gives the two arcs, None when there is no room for them.
    fn led(&self, out: &mut Out, ring: &Ring, levels: &[f64], tabs: Option<(f64, Vec<(f64, f64)>)>, lead: f64, own: &[Shape], r: f64) -> Option<(Vec<P2>, Vec<P2>)> {
        let l = Loop::new(ring.clone());
        let lap = l.length();
        let deepest = levels.last().copied().unwrap_or(0.0);
        let tabs = tabs.map(|(top, at)| Tabs { top, at, down: if self.centre { 1e-6 } else { 1.0 / RAMP }, lap, far: self.far(lap), early: self.early() });
        let places = l.quiet();
        let arcs = |s: f64, q: f64| {
            let i = l.s.partition_point(|x| *x <= s).clamp(1, l.p.len()) - 1;
            let (a, b) = (l.p[i], l.p[(i + 1) % l.p.len()]);
            let n = dist(a, b).max(1e-9);
            let t = [(b[0] - a[0]) / n, (b[1] - a[1]) / n];
            let p = l.point(s);
            // the wood that is left over is on the left of the path
            let c = [p[0] - q * t[1], p[1] + q * t[0]];
            let on = |a: f64| [c[0] + q * (a.sin() * t[0] + a.cos() * t[1]), c[1] + q * (a.sin() * t[1] - a.cos() * t[0])];
            let quarter = |from: f64| (0..=12).map(|k| on((from + k as f64 / 12.0) * std::f64::consts::FRAC_PI_2)).collect::<Vec<P2>>();
            (quarter(-1.0), quarter(0.0), c)
        };
        let mut q = lead;
        let found = loop {
            let fits = |s: &f64| {
                if tabs.as_ref().is_some_and(|t| t.floor(*s) > deepest + 1e-6 || t.at.iter().any(|(m, half)| {
                    let d = (s - m).rem_euclid(lap);
                    d.min(lap - d) < half + q
                })) {
                    return false;
                }
                let (a, b, c) = arcs(*s, q);
                let clear = |p: &P2| to_edge(*p, own) >= r - 0.02 && !inside(*p, self.others) && to_edge(*p, self.others) >= r;
                a.iter().chain(&b).all(clear) && clear(&c)
            };
            if let Some(s) = places.iter().copied().find(fits) {
                break Some(s);
            }
            q /= 2.0;
            if q < 0.5 {
                break None;
            }
        };
        let s0 = found?;
        let (a, b, _) = arcs(s0, q);
        let stops = self.stops(&tabs, levels, lap);
        let floor = |s: f64| tabs.as_ref().map_or(f64::NEG_INFINITY, |t| t.floor(s));
        out.over(a[0]);
        let mut top = 0.0;
        for z in levels {
            let line: Vec<[f64; 3]> = a.iter().map(|p| [p[0], p[1], *z]).collect();
            out.to([a[0][0], a[0][1], top]);
            if !self.centre {
                // only over the first half, where it does not touch the part yet
                self.slope_in(out, &line, top, q * std::f64::consts::FRAC_PI_4);
            }
            line.iter().for_each(|p| out.to(*p));
            l.run(out, s0, s0 + lap, &stops, |x| floor(x).max(*z));
            b.iter().for_each(|p| out.to([p[0], p[1], *z]));
            if *z > deepest {
                out.to([a[0][0], a[0][1], *z]);
            }
            top = *z;
        }
        Some((a, b))
    }

    fn tabs(&self, ring: &Ring, r: f64, cut: &Cut) -> Result<Option<(f64, Vec<(f64, f64)>)>, String> {
        let (v, at) = (self.v, self.at);
        let wanted = match v.get("tabs") {
            None | Some(Value::Null) | Some(Value::Bool(true)) => None,
            Some(Value::Bool(false)) => return Ok(None),
            Some(n) => Some(n.as_u64().filter(|n| *n <= 200).ok_or(format!("{at}.tabs must be true, false or a number"))? as usize),
        };
        let width = opt(v, "tab_width", at)?.unwrap_or(TAB_WIDTH);
        let height = opt(v, "tab_height", at)?.unwrap_or(2.5);
        if !(width > 0.0 && height > 0.0) {
            return self.fail(".tab_width and tab_height must be above 0");
        }
        let bottom = self.stock.map_or(-cut.depth, |s| s[2] - s[5]);
        let top = bottom + height;
        if -cut.depth >= top - 1e-9 || wanted == Some(0) {
            return Ok(None); // the board holds together by itself
        }
        let l = Loop::new(ring.clone());
        let (lap, half) = (l.length(), width / 2.0 + r);
        // one on the middle of every long straight side, else evenly
        let mut sides: Vec<(f64, f64)> = (0..l.p.len()).map(|i| (l.s[i + 1] - l.s[i], (l.s[i + 1] + l.s[i]) / 2.0)).filter(|s| s.0 > 2.0 * half + 4.0).collect();
        sides.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut mids: Vec<f64> = match wanted {
            None if (3..=12).contains(&sides.len()) => {
                let more = |(len, mid): &(f64, f64)| {
                    let n = (len / 250.0).ceil();
                    (0..n as usize).map(|k| mid - len / 2.0 + len * (k as f64 + 0.5) / n).collect::<Vec<_>>()
                };
                sides.iter().flat_map(more).collect()
            }
            _ => {
                let n = wanted.unwrap_or(((lap / 150.0).ceil() as usize).max(3));
                (0..n).map(|i| (i as f64 + 0.5) * lap / n as f64).collect()
            }
        };
        mids.sort_by(f64::total_cmp);
        if mids.len() as f64 * 2.0 * half > 0.9 * lap {
            return self.fail(": the tabs take up the whole outline. Use fewer or narrower tabs");
        }
        let placed: Vec<(f64, f64)> = mids.into_iter().map(|m| (m, half)).collect();
        self.held.borrow_mut().push(Held { ring: ring.clone(), r, top, bottom, floor: -cut.depth, at: placed.clone() });
        Ok(Some((top, placed)))
    }

    /// Along an outline: outside, inside or on it.
    fn contour(&self) -> Result<String, String> {
        let cut = Cut::read(self.v, self.at, None)?;
        let own = shapes(self.v, self.at)?;
        if self.v["side"] == "on" && self.v.get("corners").is_some_and(|c| !c.is_null()) {
            return self.fail(".corners needs side outside or inside");
        }
        let own = if self.v["side"] == "on" { own } else { corners(self.v, self.at, own, self.c.reach(cut.depth), self.v["side"] == "inside")? };
        self.outline(&own, cut)
    }

    fn outline(&self, shapes: &[Shape], cut: Cut) -> Result<String, String> {
        self.on_board(bounds(shapes))?;
        let r = self.c.reach(cut.depth);
        let side = self.v.get("side").and_then(Value::as_str).unwrap_or("outside");
        let d = match side {
            "outside" => r,
            "inside" => -r,
            "on" => 0.0,
            _ => return self.fail(".side must be outside, inside or on"),
        };
        let lead = self.lead(r)?;
        if lead.is_some() && side == "on" {
            return self.fail(".lead needs side outside or inside: on the line there is no side to come in from");
        }
        if let Some(f) = self.finish(r, cut.depth)? {
            if side == "on" {
                return self.fail(".finish needs side outside or inside: on the line there is no wall to finish");
            }
            return self.outline_finished(shapes, cut, d, f, lead);
        }
        let paths = offset(shapes, d);
        if paths.is_empty() {
            return self.fail(format!(": the cutter, {} mm wide there, does not fit inside", show(2.0 * r)));
        }
        let mut out = Out::new(cut);
        let rings = in_order(paths, d >= 0.0);
        let mut without_lead = 0;
        let all = rings.len();
        for ring in rings {
            let tabs = self.tabs(&ring, r, &cut)?;
            if let Some(q) = lead {
                if self.led(&mut out, &ring, &cut.levels(0.0), tabs.clone(), q, shapes, r).is_some() {
                    self.small(&out)?;
                    continue;
                }
                without_lead += 1;
            }
            self.around(&mut out, ring, &cut.levels(0.0), 0.0, tabs);
            self.small(&out)?;
        }
        if without_lead == all && lead.is_some() {
            return self.fail(".lead: there is no room beside the outline to come in from. Take it away, or use fewer tabs or a thinner cutter");
        }
        if without_lead > 0 {
            out.note(&format!("{without_lead} OF {all} OUTLINES HAVE NO ROOM FOR A LEAD"));
        }
        out.end()
    }

    /// Clears a shape down to a flat floor, from the middle outwards.
    fn area(&self) -> Result<String, String> {
        let cut = Cut::read(self.v, self.at, None)?;
        self.cleared(&corners(self.v, self.at, shapes(self.v, self.at)?, self.c.reach(cut.depth), true)?, cut)
    }

    fn cleared(&self, shapes: &[Shape], cut: Cut) -> Result<String, String> {
        self.on_board(bounds(shapes))?;
        let r = self.c.reach(cut.depth);
        let over = stepover(self.v, self.at, 2.0 * r)?;
        let mut out = Out::new(cut);
        let finish = self.finish(r, cut.depth)?;
        let adaptive = self.adaptive()?;
        if adaptive && finish.is_some() {
            return self.fail(".finish does not go with strategy adaptive: the finishing lap needs rings before it. Leave one of them out");
        }
        let through = self.stock.is_some_and(|s| cut.depth >= s[5] - s[2] - 1e-6);
        if finish.is_some() && through && shapes.iter().any(|s| s.len() > 1) {
            return self.fail(".finish: the pieces inside would be loose before their finishing lap. Cut them out with contour, or leave finish away");
        }
        // with a finishing pass the clearing stays off the walls, and does not need to know of it
        let mut limit = offset(shapes, -(r + finish.unwrap_or(0.0)));
        if finish.is_some() {
            limit.retain(|s| finish::worth(&s[0], r));
        }
        if adaptive {
            self.adapt(&mut out, &limit, r, over, &cut.levels(0.0))?;
        } else {
            self.clear(&mut out, &limit, over, &cut.levels(0.0), 0.0)?;
        }
        if let Some(f) = finish {
            self.walls(&mut out, shapes, &limit, f, over, cut)?;
        }
        if out.at().is_none() {
            return self.fail(format!(": the cutter, {} mm wide, does not fit inside", show(2.0 * r)));
        }
        out.end()
    }

    /// Only `area` has the choice.
    fn adaptive(&self) -> Result<bool, String> {
        match self.v.get("strategy").filter(|s| !s.is_null() && self.v["kind"] == "area") {
            None => Ok(false),
            Some(s) if s == "rings" => Ok(false),
            Some(s) if s == "adaptive" => Ok(true),
            _ => self.fail(".strategy must be rings or adaptive"),
        }
    }

    fn adapt(&self, out: &mut Out, limit: &[Shape], r: f64, over: f64, levels: &[f64]) -> Result<(), String> {
        let flat = self.c.reach(0.0);
        if !matches!(self.c.tip, Tip::Flat | Tip::Bull(_)) || flat < 0.5 * self.c.radius() {
            return self.fail(".strategy adaptive needs a flat cutter, or a bull cutter that is flat over half its width. Leave strategy out for this one");
        }
        if over > 2.0 * r * adaptive::WIDEST + 1e-9 {
            return self.fail(format!(".stepover must be at most half the cutter, {} mm, with strategy adaptive", show(2.0 * r * adaptive::WIDEST)));
        }
        let job = adaptive::Job { r, flat, over, levels, slot: self.slot_step()?, rest: self.rest(), max_lines: MAX_LINES };
        adaptive::clear(&job, out, limit, &mut |out, ring, levels, from| self.around(out, ring, levels, from, None)).or_else(|e| self.fail(e))
    }

    /// The start value for a cut in the full width of this cutter. The wood is not known here, so it is the least of all.
    fn slot_step(&self) -> Result<f64, String> {
        let mut least = f64::INFINITY;
        for wood in ["softwood", "hardwood", "plywood", "mdf", "hdpe", "acrylic"] {
            least = least.min(speeds(self.tool, &self.c, wood)?["stepdown"].as_f64().unwrap_or(1.0));
        }
        Ok(least.max(0.05))
    }

    /// Rings from `limit` (where the middle of the cutter may be) inwards.
    fn clear(&self, out: &mut Out, limit: &[Shape], over: f64, levels: &[f64], from: f64) -> Result<(), String> {
        for part in limit {
            let mut rings: Vec<Ring> = vec![];
            let mut now = vec![part.clone()];
            while !now.is_empty() {
                rings.extend(now.iter().flatten().map(|r| turned(r.clone(), area(r) < 0.0)));
                if rings.len() > 20_000 {
                    return self.fail(".stepover gives too many rings");
                }
                now = offset(&now, -over);
            }
            rings.reverse();
            // the smallest ring would have the cutter turn on the spot all the way down: the next one out takes
            // that wood as well when it is near enough
            let reach = self.c.reach(0.0);
            while rings.len() > 1 {
                let lap = Loop::new(rings[0].clone()).length();
                let near = 0.95 * reach - lap / std::f64::consts::TAU;
                let covers = |p: &P2, r: &Ring| inside(*p, &[vec![r.clone()]]) && to_edge(*p, &[vec![r.clone()]]) < near;
                if lap > std::f64::consts::PI * reach || !rings[0].iter().all(|p| rings[1..].iter().any(|r| covers(p, r))) {
                    break;
                }
                rings.remove(0);
            }
            let mut before = from;
            let mut ends: Vec<P2> = vec![]; // where the cutter came to its depth and went once around
            for z in levels {
                let start = if before < 0.0 { before + self.rest() } else { before };
                let mut left: Vec<&Ring> = rings.iter().collect();
                while !left.is_empty() {
                    // the innermost ring left, or one next to where the cutter is
                    let here = out.at().filter(|q| (q[2] - z).abs() < 1e-6).map(|q| [q[0], q[1]]);
                    let near = here.and_then(|h| {
                        left.iter().enumerate().map(|(i, r)| (nearest(r, h), i)).min_by(|a, b| a.0 .1.total_cmp(&b.0 .1)).filter(|((_, d), _)| *d <= 1.05 * over)
                    });
                    if let Some(((ring, _), i)) = near {
                        left.remove(i);
                        out.to([ring[0][0], ring[0][1], *z]);
                        let l = Loop::new(ring);
                        l.run(out, 0.0, l.length(), &[], |_| *z);
                    } else {
                        // the next level goes down where this one ended: there the wood is known to be gone
                        let ring = left.remove(0);
                        let begin = ends.iter().map(|q| (nearest(ring, *q), *q)).find(|((_, d), _)| *d < 1e-3);
                        let ring = begin.map_or_else(|| ring.clone(), |((mut r, _), q)| {
                            r[0] = q;
                            r
                        });
                        self.around(out, ring, &[*z], start, None);
                        ends.extend(out.at().map(|q| [q[0], q[1]]));
                    }
                    self.small(out)?;
                }
                before = *z;
            }
        }
        Ok(())
    }

    /// Follows lines given with their own depth, in passes of `step`. `free` tells how low the cutter may be at a
    /// place 0.1 mm around without cutting more than the finished shape: over a short way it then stays down.
    fn follow(&self, out: &mut Out, lines: &[Vec<[f64; 3]>], cut: &Cut, free: &dyn Fn(P2) -> f64) -> Result<(), String> {
        let deepest = lines.iter().flatten().map(|p| p[2]).fold(0.0, f64::min);
        let n = (-deepest / cut.step - 1e-9).ceil().max(1.0) as usize;
        for k in 1..=n {
            let (limit, before) = (-(k as f64) * cut.step, -(k as f64 - 1.0) * cut.step);
            for line in lines {
                if line.iter().all(|p| p[2] >= before - 1e-9) && k > 1 {
                    continue;
                }
                let line: Vec<[f64; 3]> = line.iter().map(|p| [p[0], p[1], p[2].max(limit)]).collect();
                let a = line[0];
                let here = out.at().is_some_and(|q| dist([q[0], q[1]], [a[0], a[1]]) < 2e-3 && q[2] <= a[2] + 1e-3);
                if !here && !self.stay_down(out, a, limit, free) {
                    out.over([a[0], a[1]]);
                    let length: f64 = line.windows(2).map(|w| dist([w[0][0], w[0][1]], [w[1][0], w[1][1]])).sum();
                    let top = if before < 0.0 { (before + self.rest()).max(a[2]) } else { before.max(a[2]) };
                    let drop = top - a[2];
                    if drop > 0.05 && !self.centre && length > 0.5 {
                        self.slope_in(out, &line, top, length);
                    }
                }
                for p in &line {
                    out.to(*p);
                }
                self.small(out)?;
            }
        }
        Ok(())
    }

    /// From the end of one line to the start of the next inside the shape, only as high as its walls ask for.
    fn stay_down(&self, out: &mut Out, a: [f64; 3], limit: f64, free: &dyn Fn(P2) -> f64) -> bool {
        const FAR: f64 = 30.0;
        let Some(q) = out.at().filter(|q| q[2] < 0.0) else { return false };
        let (from, to) = ([q[0], q[1]], [a[0], a[1]]);
        let way = dist(from, to);
        if way > FAR {
            return false;
        }
        let n = (way / 0.2).ceil().max(1.0) as usize;
        let mut z = limit;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            z = z.max(free([from[0] + t * (to[0] - from[0]), from[1] + t * (to[1] - from[1])]) + 0.02);
            if z > -0.1 {
                return false;
            }
        }
        // a cutter that does not cut at its centre needs its slope
        if !self.centre && z - a[2] > 0.05 {
            return false;
        }
        out.to([q[0], q[1], z.max(q[2])]);
        out.to([to[0], to[1], z.max(q[2])]);
        true
    }

    /// Down to the start of a line on a slope, forth and back along it.
    fn slope_in(&self, out: &mut Out, line: &[[f64; 3]], top: f64, length: f64) {
        out.to([line[0][0], line[0][1], top]);
        let reach = ((top - line[0][2]) / RAMP / 2.0).min(length);
        let mut z = top;
        while z > line[0][2] + 1e-6 {
            let mut path = vec![line[0]];
            let mut s = 0.0;
            for w in line.windows(2) {
                let l = dist([w[0][0], w[0][1]], [w[1][0], w[1][1]]);
                if s + l >= reach {
                    let t = (reach - s) / l;
                    path.push([0, 1, 2].map(|k| w[0][k] + t * (w[1][k] - w[0][k])));
                    break;
                }
                s += l;
                path.push(w[1]);
            }
            let back: Vec<_> = path.iter().rev().copied().collect();
            for w in path.windows(2).chain(back.windows(2)) {
                z -= RAMP * dist([w[0][0], w[0][1]], [w[1][0], w[1][1]]);
                out.to([w[1][0], w[1][1], z.max(w[1][2])]);
            }
        }
    }

    /// Letters and drawings with a V cutter: as deep as the shape is wide.
    fn vcarve(&self) -> Result<String, String> {
        let Tip::Vee { tip_radius, angle } = self.c.tip else {
            return self.fail(": V-carving needs a V or engraving cutter");
        };
        let shapes = shapes(self.v, self.at)?;
        self.on_board(bounds(&shapes))?;
        let full = (self.c.radius() - tip_radius) / angle.to_radians().tan();
        let mut cut = Cut::read(self.v, self.at, Some(full))?;
        cut.depth = cut.depth.min(full);
        self.carve(&shapes, cut, 0.0)
    }

    /// Takes away the shapes with a V cutter. Its slope meets their outline at the depth `start`.
    fn carve(&self, shapes: &[Shape], cut: Cut, start: f64) -> Result<String, String> {
        let Tip::Vee { tip_radius, angle } = self.c.tip else { return self.fail(": this needs a V cutter") };
        let k = angle.to_radians().tan();
        let wide = tip_radius + (cut.depth - start) * k;
        let mut lines: Vec<Vec<[f64; 3]>> = vec![];
        for shape in shapes {
            for line in Net::new(std::slice::from_ref(shape), true)?.lines() {
                // where the shape is wider than the cutter reaches, the rings below take over
                let mut part: Vec<[f64; 3]> = vec![];
                let mut prev: Option<[f64; 3]> = None;
                for p in line {
                    if let Some(q) = prev.filter(|q| (q[2] > wide) != (p[2] > wide)) {
                        let t = (wide - q[2]) / (p[2] - q[2]);
                        part.push([0, 1, 2].map(|i| q[i] + t * (p[i] - q[i])));
                    }
                    if p[2] <= wide {
                        part.push(p);
                    } else if !part.is_empty() {
                        lines.push(std::mem::take(&mut part));
                    }
                    prev = Some(p);
                }
                if !part.is_empty() {
                    lines.push(part);
                }
            }
        }
        for l in &mut lines {
            for p in l.iter_mut() {
                p[2] = -(start + (p[2] - tip_radius).max(0.0) / k);
            }
            *l = simplify(l, 0.01);
        }
        lines.retain(|l| l.iter().any(|p| p[2] < -0.02));
        let mut out = Out::new(cut);
        let free = |p: P2| if inside(p, shapes) { -(start + ((to_edge(p, shapes) - tip_radius - 0.1) / k).max(0.0)) } else { 0.0 };
        self.follow(&mut out, &order(lines), &cut, &free)?;
        let mut floor = offset(shapes, -wide);
        if !floor.is_empty() && floor.iter().any(|s| area(&s[0]).abs() > 0.01) {
            let over = opt(self.v, "stepover", self.at)?.filter(|s| *s > 0.0).unwrap_or((2.0 * tip_radius).max(0.4));
            if let Some(d) = opt(self.v, "cleared_by", self.at)? {
                if d <= 0.0 {
                    return self.fail(".cleared_by must be above 0, the width of the flat cutter that went before");
                }
                // what the flat cutter took already, and a little over its edge
                let gone = offset(&offset(shapes, -((cut.depth - start) * k + BEFORE_WALL + d / 2.0)), d / 2.0);
                floor = without(&floor, &offset(&gone, -(tip_radius + 0.3)));
            }
            self.clear(&mut out, &floor, over, &cut.levels(0.0), 0.0)?;
        }
        out.end()
    }

    /// An outline that this cutter can follow on both sides: its corners get the radius `r`.
    fn rounded(shapes: &[Shape], r: f64) -> Vec<Shape> {
        let turn = |s: &[Shape], r: f64| offset(&offset(s, r), -r);
        let mut s = shapes.to_vec();
        for _ in 0..2 {
            s = turn(&turn(&s, -r), r);
        }
        s
    }

    /// A pocket, or the piece of other wood that is glued into it. Both jobs state the same outline and depth.
    fn inlay(&self) -> Result<String, String> {
        let own = shapes(self.v, self.at)?;
        let mut cut = Cut::read(self.v, self.at, None)?;
        let depth = cut.depth;
        let number = |k: &str, normal: f64| -> Result<f64, String> {
            opt(self.v, k, self.at)?.map_or(Ok(normal), |n| if n >= 0.0 { Ok(n) } else { self.fail(format!(".{k} must not be below 0")) })
        };
        let plug = match self.v["part"].as_str() {
            Some("pocket") => false,
            Some("plug") => true,
            _ => return self.fail(".part must be pocket or plug: one job for each, on its own board"),
        };
        let gap = number("glue_gap", 0.5)?;
        if gap >= depth {
            return self.fail(".glue_gap must be less than the depth of the pocket");
        }
        let vee = match (self.c.tip, opt(self.v, "vee_angle", self.at)?) {
            (Tip::Vee { angle, .. }, _) => Some(angle.to_radians().tan()),
            (_, Some(a)) if a > 5.0 && a < 170.0 => Some((a / 2.0).to_radians().tan()),
            (_, Some(_)) => return self.fail(".vee_angle is the whole angle of the V cutter, in degrees"),
            _ => None,
        };
        let Some(k) = vee else {
            // straight walls: one cutter radius in every corner of both pieces
            let r = self.c.reach(depth);
            let corner = number("corner_radius", r)?;
            if corner < r - 1e-6 {
                return self.fail(format!(".corner_radius must be at least the radius of the cutter, {} mm", show(r)));
            }
            let both = Self::rounded(&own, corner + 0.01);
            if both.is_empty() {
                return self.fail(format!(": the outline is narrower than {} mm everywhere", show(2.0 * corner)));
            }
            if !plug {
                return self.cleared(&both, cut);
            }
            let s = self.board()?;
            let thick = s[5] - s[2];
            if thick < depth - gap {
                return self.fail(format!(": the board of the plug is thinner than the pocket less the glue gap, {} mm", show(depth - gap)));
            }
            cut.depth = thick + number("breakthrough", 0.0)?;
            return self.outline(&offset(&both, -number("fit", 0.1)?), cut);
        };
        if finish::stated(self.v, self.at)?.is_some() {
            return self.fail(".finish is for an inlay with straight walls: here the V cutter cuts the walls");
        }
        let pointed = matches!(self.c.tip, Tip::Vee { .. });
        let (tip, full) = match self.c.tip {
            Tip::Vee { tip_radius, .. } => (tip_radius, (self.c.radius() - tip_radius) / k),
            _ => (0.0, f64::INFINITY),
        };
        let b = bounds(&own);
        // a blunt tip leaves its radius in the corners of either piece: the other one gives way there
        let own = match tip {
            t if t <= 0.02 => own,
            t if plug => common(&own, &offset(&offset(&own, -t), t)),
            t => union(own.iter().chain(&offset(&offset(&own, t), -t)).flatten().cloned().collect()),
        };
        let (shape, start) = if plug {
            let start = depth - gap;
            let above = number("proud", 1.5)?;
            if above < 0.2 {
                return self.fail(".proud must be at least 0.2 mm: the two boards need room between them for the saw or plane");
            }
            cut.depth = start + above;
            let s = self.board()?;
            if cut.depth >= s[5] - s[2] - 0.5 {
                return self.fail(format!(": the plug is cut {} mm deep, which needs a thicker board", show(cut.depth)));
            }
            // it is turned over into the pocket, so it is cut as in a mirror
            let turned_over: Vec<Shape> = own.iter().map(|s| s.iter().map(|r| r.iter().rev().map(|p| [b[0] + b[2] - p[0], p[1]]).collect()).collect()).collect();
            let least = above * k + tip.max(if pointed { 0.0 } else { self.c.radius() });
            let margin = number("margin", (2.0 * self.c.radius()).max(least + 1.0))?;
            if margin < least {
                return self.fail(format!(".margin must be at least {} mm for this cutter", show(least)));
            }
            let field = rect([b[0] - margin, b[1] - margin, b[2] + margin, b[3] + margin]);
            (without(&[field], &offset(&turned_over, -number("fit", 0.0)?)), start)
        } else {
            (own, 0.0)
        };
        if pointed {
            if cut.depth > full + 1e-6 {
                return self.fail(format!(": the V cutter reaches {} mm, this needs {} mm. Take a wider V cutter or a shallower pocket", show(full), show(cut.depth)));
            }
            let b = bounds(&shape);
            let out = start * k;
            self.on_board([b[0] - out, b[1] - out, b[2] + out, b[3] + out])?;
            return self.carve(&shape, cut, start);
        }
        // the flat cutter takes the wide places first and stays off the slopes
        self.cleared(&offset(&shape, -((cut.depth - start) * k + BEFORE_WALL)), cut).map_err(|e| {
            if e.contains("does not fit") { format!("{e}: leave this step out, the V cutter does it all") } else { e }
        })
    }

    /// Lines of one depth: single-line letters, or the points given.
    fn engrave(&self) -> Result<String, String> {
        let cut = Cut::read(self.v, self.at, None)?;
        let v = self.v;
        let mut lines: Vec<Vec<[f64; 3]>> = vec![];
        if v.get("points").is_some_and(|p| !p.is_null()) {
            let mut p = points(v, self.at)?;
            if v["closed"] == true {
                p.push(p[0]);
            }
            lines.push(p.iter().map(|p| [p[0], p[1], -cut.depth]).collect());
        } else if v.get("dxf").is_some_and(|d| !d.is_null()) {
            // as drawn, open lines too
            for mut l in crate::dxf::lines(v, self.at)? {
                turn(v, self.at, &mut l)?;
                lines.push(l.iter().map(|p| [p[0], p[1], -cut.depth]).collect());
            }
        } else {
            let shapes = shapes(v, self.at)?;
            let outline = v.get("style").and_then(Value::as_str).unwrap_or(if v.get("text").is_some() { "line" } else { "outline" });
            match outline {
                "outline" => {
                    for r in shapes.iter().flatten() {
                        lines.push(r.iter().chain(r.first()).map(|p| [p[0], p[1], -cut.depth]).collect());
                    }
                }
                "line" => {
                    for s in &shapes {
                        let mut net = Net::new(std::slice::from_ref(s), false)?;
                        net.prune();
                        let mut own = net.lines();
                        if own.is_empty() {
                            own = Net::new(std::slice::from_ref(s), false)?.lines(); // a dot
                            own.truncate(1);
                        }
                        lines.extend(own.iter().map(|l| simplify(&l.iter().map(|p| [p[0], p[1], -cut.depth]).collect::<Vec<_>>(), 0.02)));
                    }
                }
                _ => return self.fail(".style must be line or outline"),
            }
        }
        let b = lines.iter().flatten().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        });
        self.on_board(b)?;
        let mut out = Out::new(cut);
        self.follow(&mut out, &order(lines), &cut, &|_| 0.0)?;
        out.end()
    }

    /// A shaped edge: roundover, cove, ogee, chamfer. The narrow end of the cutter follows the outline.
    fn edge(&self) -> Result<String, String> {
        let shapes = shapes(self.v, self.at)?;
        self.on_board(bounds(&shapes))?;
        let c = &self.c;
        let (pilot, full, first) = match c.tip {
            Tip::Profile(p) => {
                // the plain part at the tip cuts no profile
                let plain = p.windows(2).take_while(|w| (w[1][0] - w[0][0]).abs() < 1e-9).last().map_or(0.0, |w| w[1][1]);
                (p[0][0], c.height(c.radius()).unwrap_or(c.flute), plain)
            }
            Tip::Vee { tip_radius, angle } => {
                let size = above(self.v, "size", self.at)?;
                // the point runs a little below the chamfer, where the cutter has some speed
                let below = 0.5;
                let k = angle.to_radians().tan();
                let pilot = tip_radius + below * k;
                if pilot + size > c.radius() + 1e-6 {
                    return self.fail(format!(".size is too large for this cutter: at most {} mm", show(c.radius() - pilot)));
                }
                (pilot, below + size / k, below)
            }
            _ => return self.fail(": an edge profile needs a roundover, cove, ogee, chamfer or V cutter"),
        };
        let mut cut = Cut::read(self.v, self.at, Some(full))?;
        if matches!(c.tip, Tip::Vee { .. }) {
            cut.depth = full;
        }
        if cut.depth <= first {
            return self.fail(format!(".depth must be more than {} mm, or the shaped part does not touch the wood", show(first)));
        }
        let inside = match self.v.get("side").and_then(Value::as_str).unwrap_or("outside") {
            "outside" => false,
            "inside" => true,
            _ => return self.fail(".side must be outside or inside"),
        };
        let paths = offset(&shapes, if inside { -pilot } else { pilot });
        if paths.is_empty() {
            return self.fail(": the tip of the cutter does not fit inside");
        }
        let mut out = Out::new(cut);
        for (i, ring) in paths.into_iter().flat_map(|s| s.into_iter().enumerate()) {
            let ring = turned(ring, (i == 0) != inside);
            let l = Loop::new(ring);
            // in from the air beside the board where there is some, else down in the slot along the outline
            let start = self.stock.and_then(|s| {
                let far = c.radius() + ROOM;
                let outside = |p: P2| p[0] < s[0] - far + pilot.min(0.0) || p[0] > s[3] + far || p[1] < s[1] - far || p[1] > s[4] + far;
                (0..l.p.len()).find_map(|k| {
                    let m = (l.s[k] + l.s[k + 1]) / 2.0;
                    let (a, b) = (l.p[k], l.p[(k + 1) % l.p.len()]);
                    let n = dist(a, b);
                    // left of a clockwise path is away from the part
                    let away = [-(b[1] - a[1]) / n, (b[0] - a[0]) / n];
                    let p = l.point(m);
                    let q = [p[0] + away[0] * (far + 0.01), p[1] + away[1] * (far + 0.01)];
                    (!inside && i == 0 && outside(q)).then_some((m, q))
                })
            });
            let (s0, away) = start.map_or((0.0, None), |(s, q)| (s, Some(q)));
            let p = l.point(s0);
            out.over(away.unwrap_or(p));
            for z in cut.levels(first) {
                if let Some(q) = away {
                    out.to([q[0], q[1], z]);
                }
                out.to([p[0], p[1], z]);
                l.run(&mut out, s0, s0 + l.length(), &[], |_| z);
                if let Some(q) = away {
                    out.to([q[0], q[1], z]);
                }
            }
            self.small(&out)?;
        }
        out.end()
    }

    /// A groove that is wider at the bottom. The cutter comes in through the edge of the board.
    fn groove(&self) -> Result<String, String> {
        let s = self.board()?;
        let cut = Cut::read(self.v, self.at, None)?;
        let mut p = points(self.v, self.at)?;
        if p.len() < 2 {
            return self.fail(".points needs at least a start and an end");
        }
        let r = self.c.radius();
        let edge = |q: P2| q[0] <= s[0] + 1e-3 || q[0] >= s[3] - 1e-3 || q[1] <= s[1] + 1e-3 || q[1] >= s[4] - 1e-3;
        let beyond = |q: P2| {
            let far = r + ROOM;
            q[0] <= s[0] - far || q[0] >= s[3] + far || q[1] <= s[1] - far || q[1] >= s[4] + far
        };
        if !edge(p[0]) {
            p.reverse();
        }
        if !edge(p[0]) {
            return self.fail(": this cutter is wider at the bottom and must come in through the edge of the board. Start or end the groove at an edge");
        }
        let out_from = |a: P2, b: P2| {
            let l = dist(a, b).max(1e-9);
            let u = [(a[0] - b[0]) / l, (a[1] - b[1]) / l];
            (0..20_000).map(|i| [a[0] + u[0] * i as f64 * 0.5, a[1] + u[1] * i as f64 * 0.5]).find(|q| beyond(*q))
        };
        let far = format!("{}: the groove must leave the board at its start", self.at);
        let first = out_from(p[0], p[1]).ok_or(far)?;
        let n = p.len();
        let through = edge(p[n - 1]);
        if through {
            let last = out_from(p[n - 1], p[n - 2]).ok_or(format!("{}: the groove must leave the board at its end", self.at))?;
            p.push(last);
        }
        p.insert(0, first);
        let width = opt(self.v, "width", self.at)?.unwrap_or(2.0 * r);
        if width < 2.0 * r - 1e-6 {
            return self.fail(format!(".width is less than the cutter, {} mm", show(2.0 * r)));
        }
        let side = (width - 2.0 * r) / 2.0;
        let mut lanes = vec![0.0];
        if side > 1e-6 {
            if p.len() != 3 && !(p.len() == 4 && through) || n != 2 {
                return self.fail(".width works for a straight groove");
            }
            // not wider than the neck leaves free on each lane
            let step = (0.5 * self.c.neck(0.0, cut.depth)).max(0.2);
            let k = (side / step).ceil() as usize;
            for i in 1..=k {
                let d = side * i as f64 / k as f64;
                lanes.extend([d, -d]);
            }
        }
        let l = dist(p[0], p[1]).max(1e-9);
        let normal = [-(p[1][1] - p[0][1]) / l, (p[1][0] - p[0][0]) / l];
        let z = -cut.depth;
        let mut out = Out::new(cut);
        for d in lanes {
            let lane: Vec<P2> = p.iter().map(|q| [q[0] + d * normal[0], q[1] + d * normal[1]]).collect();
            out.over(lane[0]);
            for q in &lane {
                out.to([q[0], q[1], z]);
            }
            if !through {
                // back the same way: it cannot be lifted inside the board
                for q in lane.iter().rev() {
                    out.to([q[0], q[1], z]);
                }
            }
        }
        out.end()
    }

    /// Down at the round end, along the slot, back, and up through the same hole.
    fn keyhole(&self) -> Result<String, String> {
        let cut = Cut::read(self.v, self.at, None)?;
        let (x, y) = (need(self.v, "x", self.at)?, need(self.v, "y", self.at)?);
        let length = above(self.v, "length", self.at)?;
        let (s, c) = opt(self.v, "angle", self.at)?.unwrap_or(90.0).to_radians().sin_cos();
        let end = [x + length * c, y + length * s];
        let r = self.c.radius();
        self.on_board([x.min(end[0]) - r, y.min(end[1]) - r, x.max(end[0]) + r, y.max(end[1]) + r])?;
        if !self.centre {
            return self.fail(": the keyhole cutter goes straight down. State tool.center_cut true if it cuts at its centre");
        }
        let z = -cut.depth;
        let mut out = Out::new(cut);
        out.over([x, y]);
        out.to([x, y, z]);
        out.to([end[0], end[1], z]);
        out.to([x, y, z]);
        out.end()
    }

    fn drill(&self) -> Result<String, String> {
        let cut = Cut::read(self.v, self.at, None)?;
        let holes = if self.v.get("points").is_some_and(|p| !p.is_null()) {
            points(self.v, self.at)?
        } else {
            vec![[need(self.v, "x", self.at)?, need(self.v, "y", self.at)?]]
        };
        let r = self.c.radius();
        let mut out = Out::new(cut);
        for h in holes {
            self.on_board([h[0] - r, h[1] - r, h[0] + r, h[1] + r])?;
            out.over(h);
            out.rise(1.0_f64.min(cut.clearance));
            let mut last = 0.0;
            for z in cut.levels(0.0) {
                if last < 0.0 {
                    out.rise(1.0_f64.min(cut.clearance)); // up to clear the chips
                    out.rise(last);
                }
                out.to([h[0], h[1], z]);
                last = z;
            }
            self.small(&out)?;
        }
        out.end()
    }
}

/// Nearest next, keeping lines together that follow on each other.
fn order(mut lines: Vec<Vec<[f64; 3]>>) -> Vec<Vec<[f64; 3]>> {
    let mut out: Vec<Vec<[f64; 3]>> = vec![];
    if lines.len() > 20_000 {
        return lines;
    }
    while !lines.is_empty() {
        let here = out.last().and_then(|l| l.last()).map_or([0.0, 0.0], |p| [p[0], p[1]]);
        let mut best = (f64::INFINITY, 0, false);
        for (i, l) in lines.iter().enumerate() {
            let (a, b) = (l[0], l[l.len() - 1]);
            let da = dist(here, [a[0], a[1]]);
            // turned round only when it follows on directly, or when that end is the shallow one
            let db = dist(here, [b[0], b[1]]) + if b[2] > a[2] + 0.05 { 0.0 } else { 0.1 };
            if da < best.0 {
                best = (da, i, false);
            }
            if db < best.0 {
                best = (db, i, true);
            }
        }
        let mut l = lines.swap_remove(best.1);
        if best.2 {
            l.reverse();
        }
        out.push(l);
    }
    out
}
