//! The tool sequence: rough by levels, semi-finish, finish and rest machining, with indexed
//! passes where the centerline cannot reach.
use crate::bins::Bins;
use crate::dropc::{rot, Index};
use crate::follow::{twist, Way};
use crate::input::{Follow, Mode, Req};
use crate::par::pmap;
use crate::reach::{reach_cont, reach_way, sample_mesh, Cfg, Sample};
use crate::tool::Prof;
use crate::trace::{join, pieces, trim, Env, Pt, Seg};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Instant;

#[derive(Clone, Copy)]
struct Row {
    tool: usize,
    rapid: bool,
    x: f64,
    y: f64,
    z: f64,
    a: f64,
    feed: f64,
}

/// Height above the estimated stock top where the approach rapid stops.
const APPROACH: f64 = 1.5;

/// How the tool gets from the end of one run to the start of the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Travel {
    /// Feed up to clearance, rapid over, feed down.
    Retract,
    /// Feed across at this height, which clears the part and the remaining stock.
    Link(f64),
}

/// What the travel choice may look at: the cutter against the part and the stock left.
pub struct StockState<'a> {
    pub env: &'a Env<'a>,
    pub bins: &'a Bins,
    pub z_clear: f64,
    pub k: usize,
}

struct Out {
    rows: Vec<Row>,
    ops: Vec<(usize, String, usize, usize, f64)>,
    z_clear: f64,
    feed: f64,
    plunge: f64,
    cut_len: f64,
    entries: Vec<(f64, f64)>, // (depth, allowed)
    shank_stock: usize,
    link_count: usize,
    /// Rows at the end that are the retract (a link replaces them).
    retract_rows: usize,
    /// Rotary stock radius (None for planar), stock top and the tool's clearance.
    rot_r: Option<f64>,
    top0: f64,
    clearance: f64,
    /// Ramp entry of the current tool: (slope, length), and the stock x range for lead-ins.
    ramp: Option<(f64, f64)>,
    x_lim: (f64, f64),
    ramps: usize,
    ramp_fallbacks: usize,
    limit_hits: Vec<(usize, f64)>,
    /// Rows that turn with the part start at the A nearest to where the last one ended, without unwinding.
    near: bool,
}

impl Out {
    fn last_a(&self) -> f64 {
        self.rows.last().map_or(0.0, |r| r.a)
    }

    /// `top` gives the estimated stock height above a point: the tool rapids down to just above
    /// it and feeds from there, instead of feeding through the air above the stock.
    /// Lowest height a rapid may drop to above (x, y): the stock envelope plus the clearance.
    fn safe_z(&self, y: f64) -> f64 {
        let env = self.rot_r.map_or(self.top0, |r| (r * r - y * y).max(0.0).sqrt());
        env + self.clearance
    }

    /// Zigzag down along the start of the run (or along x when the run has no length in x, y)
    /// so that no move drops more than `slope` per mm of x, y path. The ramp never goes below the
    /// cutter surface, and ends at the first point at its depth. False when no ramp fits.
    #[allow(clippy::too_many_arguments)]
    fn ramp_in(&mut self, tool: usize, pts: &[Pt], zstart: f64, slope: f64, len: f64, f: f64, surf: &dyn Fn(&Pt) -> Option<f64>) -> bool {
        let first = pts[0];
        let h = zstart - first.z;
        let mut path: Vec<(Pt, f64)> = vec![(first, first.z)];
        let mut s = 0.0;
        for q in &pts[1..] {
            let p = path.last().unwrap().0;
            s += (q.x - p.x).hypot(q.y - p.y);
            path.push((*q, q.z));
            if s >= len {
                break;
            }
        }
        let own = if s >= 1.0 { (h / (slope * s)).ceil() as usize } else { usize::MAX };
        if own > 24 {
            let mut found = None;
            for dir in [1.0, -1.0] {
                let end = first.x + dir * len;
                if end < self.x_lim.0 || end > self.x_lim.1 {
                    continue;
                }
                let n = (len / 0.2).ceil() as usize;
                let pts: Vec<Pt> = (0..=n).map(|i| Pt { x: first.x + dir * len * i as f64 / n as f64, ..first }).collect();
                let zs: Option<Vec<f64>> = pts.iter().map(surf).collect();
                // The surface between samples can rise: each floor is the highest of its neighbours.
                let line = zs.map(|zs| {
                    (0..=n)
                        .map(|i| {
                            let hi = zs[i.saturating_sub(1)..=(i + 1).min(n)].iter().fold(first.z, |m, z| m.max(*z));
                            (pts[i], if i == 0 { first.z } else { hi })
                        })
                        .collect::<Vec<_>>()
                });
                if line.is_some() {
                    found = line;
                    break;
                }
            }
            match found {
                Some(l) => {
                    path = l;
                    s = len;
                }
                None if own > 80 => return false,
                None => {}
            }
        }
        let mut cum = vec![0.0];
        for i in 1..path.len() {
            let (p, q) = (path[i - 1].0, path[i].0);
            cum.push(cum[i - 1] + (q.x - p.x).hypot(q.y - p.y));
        }
        let total = cum[cum.len() - 1].max(1e-9);
        let _ = s;
        let mut n = (h / (slope * total)).ceil().max(2.0) as usize;
        n += n % 2;
        if n > 80 {
            return false;
        }
        for j in 0..n {
            for m in 0..path.len() {
                if m == 0 {
                    continue;
                }
                let i = if j % 2 == 0 { m } else { path.len() - 1 - m };
                let along = if j % 2 == 0 { cum[i] } else { total - cum[i] };
                let zl = zstart - h * (j as f64 * total + along) / (n as f64 * total);
                let (p, floor) = path[i];
                self.rows.push(Row { tool, rapid: false, x: p.x, y: p.y, z: zl.max(floor), a: p.a, feed: f });
            }
        }
        true
    }

    fn run(
        &mut self,
        tool: usize,
        mut pts: Vec<Pt>,
        entry: Option<(f64, f64)>,
        travel: &dyn Fn(&Row, &Pt) -> Travel,
        top: &dyn Fn(&Pt) -> Option<f64>,
        surf: &dyn Fn(&Pt) -> Option<f64>,
    ) {
        if pts.len() < 2 {
            return;
        }
        // A stays within one turn when the run allows it; longer runs are unwrapped.
        let (mn, mx) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, p| (m.0.min(p.a), m.1.max(p.a)));
        let shift = if mx - mn <= 360.0 + 1e-6 && !self.near {
            -360.0 * (mn / 360.0 + 1e-9).floor()
        } else {
            360.0 * ((self.last_a() - pts[0].a) / 360.0).round()
        };
        for p in &mut pts {
            p.a += shift;
        }
        if let Some(e) = entry {
            self.entries.push(e);
        }
        let zc = self.z_clear;
        let (f, pl) = (self.feed, self.plunge);
        let first = pts[0];
        let n = self.rows.len();
        let rr = self.retract_rows;
        // Runs are extended one point past the mask, where the stock top is unknown: look at the
        // neighbour too.
        let approach = |p: &Pt, q: &Pt| match (top(p), top(q)) {
            (Some(a), Some(b)) => (a.max(b) + APPROACH).max(p.z).min(zc),
            (Some(t), None) | (None, Some(t)) => (t + APPROACH).max(p.z).min(zc),
            (None, None) => zc,
        };
        // A short link at a height checked against the part and the remaining stock
        // replaces the retract to clearance and the plunge back down.
        let tr = if rr > 0 && n > rr && self.rows[n - 1].tool == tool {
            travel(&self.rows[n - 1 - rr], &first)
        } else {
            Travel::Retract
        };
        if let Travel::Link(zl) = tr {
            self.rows.truncate(n - rr);
            let b = self.rows[n - rr - 1];
            self.rows.push(Row { tool, rapid: false, x: b.x, y: b.y, z: zl, a: b.a, feed: f });
            self.rows.push(Row { tool, rapid: false, x: first.x, y: first.y, z: zl, a: first.a, feed: f });
            self.link_count += 1;
        } else {
            self.rows.push(Row { tool, rapid: true, x: first.x, y: first.y, z: zc, a: first.a, feed: 0.0 });
            // Rapid down only to the stock envelope plus the clearance, which cannot be below
            // the stock; the estimate of what is left is only trusted at cutting feed.
            let zs = self.safe_z(first.y);
            if zs < zc - 1e-6 {
                self.rows.push(Row { tool, rapid: true, x: first.x, y: first.y, z: zs, a: first.a, feed: 0.0 });
            }
            let za = approach(&first, &pts[1]).min(zs);
            if za < zs - 1e-6 {
                self.rows.push(Row { tool, rapid: false, x: first.x, y: first.y, z: za, a: first.a, feed: f });
            }
        }
        let zstart = self.rows.last().map_or(first.z, |r| r.z);
        let ramped = match self.ramp {
            Some((slope, len)) if zstart - first.z > 0.02 => {
                let ok = self.ramp_in(tool, &pts, zstart, slope, len, f, surf);
                if ok {
                    self.ramps += 1;
                } else {
                    self.ramp_fallbacks += 1;
                }
                ok
            }
            _ => false,
        };
        if !ramped {
            self.rows.push(Row { tool, rapid: false, x: first.x, y: first.y, z: first.z, a: first.a, feed: pl });
        }
        let mut prev = first;
        for p in &pts[1..] {
            self.rows.push(Row { tool, rapid: false, x: p.x, y: p.y, z: p.z, a: p.a, feed: f });
            self.cut_len += (p.x - prev.x).hypot(p.y - prev.y).hypot(p.z - prev.z);
            prev = *p;
        }
        let zs = self.safe_z(prev.y);
        let ze = approach(&prev, &pts[pts.len() - 2]).min(zs);
        let mut r = 0;
        if ze < zs - 1e-6 {
            self.rows.push(Row { tool, rapid: false, x: prev.x, y: prev.y, z: ze, a: prev.a, feed: f });
            r += 1;
        }
        if zs < zc - 1e-6 {
            self.rows.push(Row { tool, rapid: false, x: prev.x, y: prev.y, z: zs, a: prev.a, feed: f });
            self.rows.push(Row { tool, rapid: true, x: prev.x, y: prev.y, z: zc, a: prev.a, feed: 0.0 });
            r += 2;
        } else {
            self.rows.push(Row { tool, rapid: false, x: prev.x, y: prev.y, z: zc, a: prev.a, feed: f });
            r += 1;
        }
        self.retract_rows = r;
    }
}

/// tan(70 degrees): the steepest slope that drives the stepover.
const STEEP: f64 = 2.7475;

/// Estimated run time and A travel of the rows `start..end`, from the programmed feeds and the
/// axis limits (rapids move at the limits).
fn estimate(rows: &[Row], start: usize, end: usize, lim: &[f64; 4], feed_per_deg: f64) -> (f64, f64, bool) {
    let (mut secs, mut a_deg, mut complete) = (0.0, 0.0, true);
    for i in start.max(1)..end {
        let (p, q) = (&rows[i - 1], &rows[i]);
        let d = [(q.x - p.x).abs(), (q.y - p.y).abs(), (q.z - p.z).abs(), (q.a - p.a).abs()];
        a_deg += d[3];
        let mut t: f64 = 0.0;
        for k in 0..4 {
            if lim[k].is_finite() {
                t = t.max(d[k] / lim[k]);
            }
        }
        if !q.rapid {
            let len = d[0].hypot(d[1]).hypot(d[2]).hypot(d[3] * feed_per_deg);
            t = t.max(len / q.feed.max(1e-9));
        } else if lim.iter().any(|l| !l.is_finite()) {
            complete = false;
        }
        secs += t * 60.0;
    }
    (secs, a_deg, complete)
}

pub struct Plan<'a> {
    req: &'a Req,
    ix: &'a Index,
    floor: f64,
    top0: f64,
    /// Clearance height per tool.
    z_clears: Vec<f64>,
    arc_per_deg: f64,
}

/// The path at a level: heights raised to the level, with a point where the surface crosses it.
fn clamp_run(run: &[Pt], l: f64) -> Vec<Pt> {
    let mut out = Vec::with_capacity(run.len() + 8);
    for (i, p) in run.iter().enumerate() {
        if i > 0 {
            let q = &run[i - 1];
            if (q.zc - l) * (p.zc - l) < 0.0 {
                let t = (l - q.zc) / (p.zc - q.zc);
                out.push(Pt { x: q.x + t * (p.x - q.x), y: q.y + t * (p.y - q.y), z: l, a: q.a + t * (p.a - q.a), zc: l });
            }
        }
        let np = Pt { z: l.max(p.zc), ..*p };
        // Points of a flat stretch on a straight line add nothing.
        if np.z == l && out.len() >= 2 {
            let (b, a) = (out[out.len() - 1], out[out.len() - 2]);
            if a.z == l && b.z == l {
                let v = |u: &Pt, w: &Pt| [w.x - u.x, w.y - u.y, (w.a - u.a) * 0.01];
                let (v1, v2) = (v(&a, &b), v(&b, &np));
                let c = [v1[1] * v2[2] - v1[2] * v2[1], v1[2] * v2[0] - v1[0] * v2[2], v1[0] * v2[1] - v1[1] * v2[0]];
                let cm = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
                let n1 = (v1[0] * v1[0] + v1[1] * v1[1] + v1[2] * v1[2]).sqrt();
                let n2 = (v2[0] * v2[0] + v2[1] * v2[1] + v2[2] * v2[2]).sqrt();
                if cm <= 1e-9 * n1 * n2 && v1[0] * v2[0] + v1[1] * v2[1] + v1[2] * v2[2] > 0.0 {
                    out.pop();
                }
            }
        }
        out.push(np);
    }
    out
}

struct State {
    res: Vec<f64>,
    top: Vec<f64>,
    best: Vec<f64>,
    kind: Vec<u8>,
    /// 1-based avoid region that kept a tool off the sample.
    region: Vec<u32>,
}

fn dedup(v: &mut Vec<String>, s: String) {
    if !v.contains(&s) {
        v.push(s);
    }
}

/// The plan, and for a part that twists the fastest of them: rings, rows at fixed angles, or rows that turn with it.
/// Nothing else decides, so the way with all axes at once is used exactly where it pays.
pub fn run(req: &Req, ix: &Index) -> Result<Value, String> {
    let (mut usual, mut left) = plan(req, ix, req.opt.rows_first, None)?;
    if req.mode != Mode::Rotary || req.opt.follow == Follow::Off {
        return Ok(usual);
    }
    let (_, area) = sample_mesh(&req.mesh, 1, req.mode);
    let (samples, _) = sample_mesh(&req.mesh, ((area / 0.4) as usize).clamp(3000, 80_000), req.mode);
    let Some(way) = twist(&samples, req.opt.index_step) else { return Ok(usual) };
    let minutes = |v: &Value| v["stats"]["est_run_seconds"].as_f64().unwrap_or(f64::INFINITY) / 60.0;
    // As good a part: at most half a percent of the surface more is left with wood on it.
    let slack = 0.005 * area;
    if !req.opt.strategy_given {
        let (rows, rows_left) = plan(req, ix, true, None)?;
        if rows_left <= left + slack && minutes(&rows) < 0.9 * minutes(&usual) {
            (usual, left) = (rows, rows_left);
        }
    }
    let (mut follow, follow_left) = plan(req, ix, req.opt.rows_first, Some(&way))?;
    let (t, tf) = (minutes(&usual), minutes(&follow));
    let complete = follow_left <= left + slack;
    let forced = req.opt.follow == Follow::Always;
    let known = req.opt.max_feed[3].is_finite();
    let chosen = forced || known && complete && tf < 0.9 * t;
    let (low, high) = (samples.iter().map(|s| s.p[0]).fold(f64::INFINITY, f64::min), samples.iter().map(|s| s.p[0]).fold(f64::NEG_INFINITY, f64::max));
    let note = json!({
        "chosen": if chosen { "follow" } else { "usual" },
        "why": if forced { "options.follow asks for it" }
            else if chosen { "the part twists, and rows that turn with it are faster" }
            else if !known { "the speed limit of A is not given, so the times cannot be compared" }
            else if !complete { "rows that turn with the part leave more wood" }
            else { "rows that turn with the part save less than a tenth of the time" },
        "usual_minutes": t, "follow_minutes": tf, "usual_left_mm2": left, "follow_left_mm2": follow_left,
        "part_turns_deg": (way.a(high) - way.a(low)).abs(),
    });
    let best = if chosen { &mut follow } else { &mut usual };
    best["stats"]["four_axis"] = note;
    if let (true, Some(l)) = (chosen, best["limitations"].as_array_mut()) {
        l.push(format!("the part twists: the rows turn with it, so X, Y, Z and A move together (about {tf:.0} min of motion, {t:.0} min the usual way)").into());
    }
    Ok(if chosen { follow } else { usual })
}

/// One plan, and the area in mm2 that still has more than the tolerance on it. `follow`: how the part twists.
fn plan(req: &Req, ix: &Index, rows_first: bool, follow: Option<&Way>) -> Result<(Value, f64), String> {
    let t_start = Instant::now();
    let rotary = req.mode == Mode::Rotary;
    let plan = Plan {
        req,
        ix,
        floor: if rotary { 0.0 } else { req.stock[2] },
        top0: if rotary { req.stock[4] } else { req.stock[5] },
        z_clears: req.opt.clearance.iter().map(|c| if rotary { req.stock[4] } else { req.stock[5] } + c).collect(),
        arc_per_deg: if rotary { req.stock[4].to_radians() } else { 0.0 },
    };
    let (area_est, _) = sample_mesh(&req.mesh, 1, req.mode);
    let _ = area_est;
    let (_, total_area) = sample_mesh(&req.mesh, 1, req.mode);
    let count = ((total_area / 0.4) as usize).clamp(3000, 80_000);
    let (mut samples, _) = sample_mesh(&req.mesh, count, req.mode);
    if !rotary {
        // Faces that look down are inside the stock or under the part: no tool reaches them.
        samples.retain(|s| s.n[2] > 1e-9);
    }
    let n = samples.len();
    let mut st = State {
        res: vec![f64::INFINITY; n],
        top: vec![plan.top0; n],
        best: vec![f64::INFINITY; n],
        kind: vec![0; n],
        region: vec![0; n],
    };
    let mut out = Out {
        rows: Vec::new(),
        ops: Vec::new(),
        z_clear: plan.z_clears[0],
        feed: req.opt.feed[0],
        plunge: req.opt.plunge[0],
        cut_len: 0.0,
        entries: Vec::new(),
        shank_stock: 0,
        link_count: 0,
        retract_rows: 0,
        rot_r: if rotary { Some(req.stock[4]) } else { None },
        top0: plan.top0,
        clearance: req.opt.clearance[0],
        ramp: None,
        x_lim: (req.stock[0], req.stock[3]),
        ramps: 0,
        ramp_fallbacks: 0,
        limit_hits: vec![(0, 0.0); req.opt.limits.len()],
        near: false,
    };
    let mut notes: Vec<String> = Vec::new();
    let mut tool_stats = Vec::new();
    let mut angles_used: Vec<Value> = Vec::new();
    let opt = &req.opt;
    for (k, tool) in req.tools.iter().enumerate() {
        let t0 = Instant::now();
        out.z_clear = plan.z_clears[k];
        out.feed = opt.feed[k];
        out.plunge = opt.plunge[k];
        out.clearance = opt.clearance[k];
        out.ramp = opt.entry_ramp[k].then_some((opt.ramp_slope * 0.95, opt.ramp_length));
        let a_k = opt.allowance[k];
        let prof = Prof::new(tool, a_k)?;
        for nt in &prof.notes {
            dedup(&mut notes, format!("tool {}: {nt}", k + 1));
        }
        let need: Vec<usize> = (0..n).filter(|j| st.res[*j] > a_k + opt.tol).collect();
        if need.is_empty() {
            tool_stats.push(json!({"tool": k + 1, "skipped": "nothing left above the tolerance"}));
            continue;
        }
        let stepover = opt.stepover[k].unwrap_or(0.4 * tool.diameter);
        let tr = std::env::var_os("CARVE_TRACE").is_some();
        let cfgs = pmap(need.len(), opt.threads, |i| reach_cont(ix, &prof, &samples[need[i]], req.mode));
        if tr {
            eprintln!("tool {k}: reach {:.2}s", t0.elapsed().as_secs_f64());
        }
        let mut covered: Vec<(usize, Cfg)> = Vec::new();
        for (i, c) in need.iter().zip(&cfgs) {
            match c {
                Some(c) => {
                    let w = if rotary { c.a } else { c.cy };
                    if let Some(r) = plan.avoided(k, c.cx, w) {
                        st.kind[*i] = 5;
                        st.region[*i] = r as u32 + 1;
                        continue;
                    }
                    let left = c.left();
                    if left < st.best[*i] {
                        st.best[*i] = left;
                    }
                    if left <= opt.tol {
                        covered.push((*i, *c));
                    } else if st.kind[*i] != 4 {
                        st.kind[*i] = if c.shank { 2 } else { 3 };
                    }
                }
                None => {
                    if st.kind[*i] == 0 {
                        st.kind[*i] = 1;
                    }
                }
            }
        }
        let levels_first = a_k > 0.0 || k == 0;
        let mut counters: (usize, usize, Vec<Value>) = (0, 0, Vec::new());
        let name_base = if k == 0 { "rough" } else if a_k > 0.0 { "semi-finish" } else { "rest rough" };
        // Rows along X at fixed A first: they need almost no A travel. What they do not reach
        // well enough is left to the continuous rotary passes.
        if rotary && (rows_first || follow.is_some()) && opt.max_row_angles > 0 {
            // Rows that turn with the part keep a side level; what leans more than half a right angle is another side.
            let nz_min = if follow.is_some() { 0.7 } else if a_k == 0.0 { 0.5 } else { 0.3 };
            let fixed = Way::fixed(0.0);
            let groups = plan.choose_angles(&prof, &samples, &need, nz_min, opt.max_row_angles, follow.unwrap_or(&fixed));
            let groups: Vec<_> = groups.into_iter().map(|(a, m)| (a, plan.drop_avoided(k, &mut st, m))).collect();
            for (_, members) in &groups {
                for (j, c) in members {
                    if c.left() < st.best[*j] {
                        st.best[*j] = c.left();
                    }
                }
            }
            let start = out.rows.len();
            plan.run_groups(&mut out, &mut st, &samples, k, &prof, groups, stepover, name_base, &mut counters)?;
            if follow.is_some() && out.rows.len() > start {
                // What no side counted as its own can still have been cut in passing: hold it against the moves.
                let open: Vec<usize> = need.iter().copied().filter(|j| st.res[*j] > a_k + opt.tol).collect();
                for (j, left) in open.iter().zip(left_by(&out.rows[start..], &prof, &samples, &open, opt.threads)) {
                    if left.is_finite() {
                        st.res[*j] = st.res[*j].min(a_k + left);
                        st.best[*j] = st.best[*j].min(left);
                        let nr = samples[*j].n[1].hypot(samples[*j].n[2]).max(0.25);
                        st.top[*j] = st.top[*j].min(samples[*j].level + (a_k + left) / nr);
                    }
                }
            }
            covered.retain(|(j, _)| st.res[*j] > a_k + opt.tol);
            if tr {
                let area: f64 = covered.iter().map(|(j, _)| samples[*j].w).sum();
                eprintln!("tool {k}: {area:.0} mm2 left after the rows, {:?}", covered.iter().step_by(1 + covered.len() / 12).map(|(j, c)| (samples[*j].p.map(|v| v.round()), samples[*j].n.map(|v| (v * 100.0).round() / 100.0), c.a.round())).collect::<Vec<_>>());
            }
        }
        let rest = k > 0 && need.len() < n;
        let mut op_rows = 0usize;
        let mut cont_ops = 0usize;
        if !covered.is_empty() {
            let mut bins = plan.stamp_cont(&covered, &samples, &st, &prof, stepover, levels_first);
            let pad = bins.half_cell();
            bins.clear_where(|x, w| plan.avoided_pad(k, x, w, pad).is_some());
            let thick = covered
                .iter()
                .map(|(j, _)| st.top[*j] - samples[*j].level)
                .fold(0.0, f64::max);
            let rough = a_k > 0.0 || thick > opt.stepdown[k] + opt.tol;
            if tr {
                eprintln!("tool {k}: stamped {:.2}s", t0.elapsed().as_secs_f64());
            }
            let suffix = if rotary { " (centerline)" } else { "" };
            let pre = if rest { "rest " } else { "" };
            let mut mark = |out: &mut Out, start: usize, name: &str| {
                if out.rows.len() > start {
                    out.ops.push((k, format!("{pre}{name}{suffix}"), start, out.rows.len(), opt.rpm[k]));
                    op_rows += out.rows.len() - start;
                    cont_ops += 1;
                }
            };
            if rough {
                let start = out.rows.len();
                plan.levels_cont(&mut out, k, &prof, &bins, &covered, stepover, a_k)?;
                mark(&mut out, start, name_base);
            }
            if tr {
                eprintln!("tool {k}: levels {:.2}s", t0.elapsed().as_secs_f64());
            }
            if a_k == 0.0 {
                let start = out.rows.len();
                plan.finish_cont(&mut out, k, &prof, &bins, stepover.max(0.0), (!rough).then_some(opt.stepdown[k]))?;
                mark(&mut out, start, "finish");
            }
            if tr {
                eprintln!("tool {k}: finish {:.2}s", t0.elapsed().as_secs_f64());
            }
            for (j, c) in &covered {
                let new_top = samples[*j].level
                    + c.lift.max(0.0)
                    + if a_k > 0.0 { a_k / c.nz.max(0.25) + opt.stepdown[k] } else { 0.0 };
                st.top[*j] = st.top[*j].min(new_top);
                st.res[*j] = st.res[*j].min(a_k + c.left());
            }
        }
        // Indexed passes for what the centerline could not reach.
        if rotary && opt.max_angles > 0 {
            let cov: BTreeSet<usize> = covered.iter().map(|c| c.0).collect();
            let unc: Vec<usize> = need
                .iter()
                .copied()
                .filter(|j| st.res[*j] > a_k + opt.tol && !cov.contains(j))
                .collect();
            if !unc.is_empty() {
                let groups = plan.choose_angles(&prof, &samples, &unc, 0.0, opt.max_angles, &Way::fixed(0.0));
                let groups: Vec<_> = groups.into_iter().map(|(a, m)| (a, plan.drop_avoided(k, &mut st, m))).collect();
                plan.run_groups(&mut out, &mut st, &samples, k, &prof, groups, stepover, name_base, &mut counters)?;
            }
        }
        let (op_rows, indexed) = (op_rows + counters.0, counters.1);
        angles_used.append(&mut counters.2);
        tool_stats.push(json!({
            "tool": k + 1, "need_samples": need.len(), "centerline_samples": covered.len(),
            "centerline_ops": cont_ops, "indexed_passes": indexed, "rows": op_rows,
            "stepover_mm": stepover, "stepover_given": opt.stepover[k].is_some(),
            "seconds": t0.elapsed().as_secs_f64(),
        }));
    }
    // Limitations.
    let mut limitations = notes;
    let bad: Vec<usize> = (0..n).filter(|j| st.best[*j] > opt.tol).collect();
    let unreachable_area: f64 = bad.iter().map(|j| samples[*j].w).sum();
    let clusters = cluster(&samples, &bad, &st, rotary);
    for c in &clusters {
        limitations.push(c.text.clone());
    }
    let mut region_left = 0.0;
    for (ri, r) in opt.avoid.iter().enumerate() {
        let hit: Vec<usize> = (0..n).filter(|j| st.region[*j] == ri as u32 + 1 && st.res[*j] > opt.tol).collect();
        if !hit.is_empty() {
            let area: f64 = hit.iter().map(|j| samples[*j].w).sum();
            let left = hit.iter().map(|j| st.res[*j]).fold(0.0, f64::max);
            region_left += area;
            limitations.push(format!(
                "avoid region {} ({}): {} mm2 left uncut (up to {:.2} mm of stock) because the tool would work inside x {:.1}..{:.1}, {} {:.1}..{:.1}",
                ri + 1,
                if r.reason.is_empty() { "no reason given" } else { &r.reason },
                area.round(),
                left,
                r.x.0, r.x.1,
                if rotary { "A" } else { "y" },
                r.w.0, r.w.1
            ));
        }
    }
    for (i, r) in opt.limits.iter().enumerate() {
        let (n, d) = out.limit_hits[i];
        if n > 0 {
            limitations.push(format!(
                "region limit {} ({}): {} points raised by up to {:.2} mm to keep {:.2} mm depth in x {:.1}..{:.1}, {} {:.1}..{:.1}; the stock above stays uncut",
                i + 1,
                if r.reason.is_empty() { "no reason given" } else { &r.reason },
                n,
                d,
                r.max_depth.unwrap_or(0.0),
                r.x.0, r.x.1,
                if rotary { "A" } else { "y" },
                r.w.0, r.w.1
            ));
        }
    }
    if out.ramp_fallbacks > 0 {
        limitations.push(format!("{} run starts could not be ramped (no room for a lead-in) and plunge instead", out.ramp_fallbacks));
    }
    if !out.entries.is_empty() {
        let over: Vec<&(f64, f64)> = out.entries.iter().filter(|e| e.0 > e.1 + opt.tol).collect();
        if !over.is_empty() {
            let worst = over.iter().map(|e| e.0).fold(0.0, f64::max);
            limitations.push(format!(
                "{} run starts plunge deeper than the stepdown of their tool (deepest {:.2} mm): the depth is estimated from the stock left by earlier tools",
                over.len(), worst
            ));
        }
    }
    if out.shank_stock > 0 {
        limitations.push(format!(
            "{} cutting points may touch uncut stock with the shank above the flute",
            out.shank_stock
        ));
    }
    limitations.push("synthetic simulation: nothing here authorizes machining".into());
    if opt.cap_a_feed && opt.max_feed[3].is_finite() {
        // F is read as the feed along X, Y, Z and A together, a degree as a millimetre; A must stay inside its limit.
        let lim = opt.max_feed[3];
        for i in 1..out.rows.len() {
            if out.rows[i].rapid {
                continue;
            }
            let (p, q) = (&out.rows[i - 1], &out.rows[i]);
            let da = (q.a - p.a).abs();
            if da < 1e-9 {
                continue;
            }
            let lin = (q.x - p.x).hypot(q.y - p.y).hypot(q.z - p.z);
            let allowed = lim * lin.hypot(da) / da;
            if out.rows[i].feed > allowed {
                out.rows[i].feed = allowed.max(1.0);
            }
        }
    }
    let tool_no = |k: usize| {
        let v = &req.tools[k].number;
        if v.is_number() { v.clone() } else { json!(k + 1) }
    };
    let path: Vec<Value> = out
        .rows
        .iter()
        .map(|r| {
            json!([tool_no(r.tool), r.rapid, r.x, r.y, r.z, r.a, if r.rapid { Value::Null } else { json!(r.feed) }])
        })
        .collect();
    let arc_per_deg = if matches!(req.mode, Mode::Rotary) { req.stock[4].to_radians() } else { 0.0 };
    // How the controller reads F when A turns: a degree counts as a millimetre. Timed on 2026-12-26 with
    // examples/four-axis/timing.nc.
    let feed_per_deg = 1.0;
    let ops: Vec<Value> = out
        .ops
        .iter()
        .enumerate()
        .map(|(oi, o)| {
            let (secs, a_deg, complete) = estimate(&out.rows, o.2, o.3, &opt.max_feed, feed_per_deg);
            json!({"tool": tool_no(o.0), "name": o.1, "start": o.2, "end": o.3, "spindle_rpm": o.4,
                   "id": oi, "rows": [o.2, o.3], "est_seconds": secs, "a_travel_deg": a_deg, "a_turns": a_deg / 360.0,
                   "est_complete": complete})
        })
        .collect();
    let total_secs: f64 = ops.iter().filter_map(|o| o["est_seconds"].as_f64()).sum();
    let a_max = out.rows.iter().fold(0.0f64, |m, r| m.max(r.a.abs()));
    if a_max > 360.0 + 1e-6 {
        limitations.push(format!(
            "A runs continuously to {:.0} deg ({:.0} turns) although the axis may be set to 0-360; how the controller handles that is unverified",
            a_max, a_max / 360.0
        ));
    }
    if opt.max_feed[3].is_finite() {
        let a_secs: f64 = ops.iter().filter_map(|o| o["a_travel_deg"].as_f64()).sum::<f64>() / opt.max_feed[3] * 60.0;
        if a_secs > 600.0 {
            limitations.push(format!(
                "A travel needs at least {:.0} min at the A feed limit of {} deg/min",
                a_secs / 60.0, opt.max_feed[3]
            ));
        }
    }
    // Rounding to the machine step: half a step per axis, reported apart from tolerance_mm.
    let step_round = if opt.step.iter().any(|s| *s > 0.0) {
        let h = |i: usize| 0.5 * opt.step[i];
        let a_mm = h(3) * arc_per_deg;
        let err = h(0).hypot(h(1)).hypot(h(2)).hypot(a_mm);
        if err > opt.tol {
            limitations.push(format!(
                "machine step rounding can move a point by up to {err:.3} mm, more than tolerance_mm {}",
                opt.tol
            ));
        }
        json!({"max_error_mm": err, "a_at_stock_radius_mm": a_mm, "exceeds_tolerance": err > opt.tol})
    } else {
        Value::Null
    };
    let left: f64 = (0..n).filter(|j| st.res[*j] > opt.tol).map(|j| samples[j].w).sum();
    Ok((json!({
        "path": path,
        "ops": ops,
        "stats": {
            "rows": out.rows.len(), "cut_length_mm": out.cut_len,
            "samples": n, "surface_area_mm2": total_area,
            "unreachable_area_mm2": unreachable_area, "avoid_region_left_mm2": region_left, "ramp_entries": out.ramps, "ramp_fallbacks": out.ramp_fallbacks, "region_limit_points": out.limit_hits.iter().map(|h| h.0).sum::<usize>(),
            "tools": tool_stats, "indexed": angles_used,
            "seconds": t_start.elapsed().as_secs_f64(),
            "est_run_seconds": total_secs, "step_rounding": step_round,
            "a_max_deg": a_max, "axis_limits_given": opt.max_feed.iter().any(|l| l.is_finite()),
            "tolerance_mm": opt.tol, "threads": opt.threads,
            "stepover_default": "0.4 x cutting diameter when options.stepover_mm is absent",
        },
        "limitations": limitations,
    }), left))
}

/// The wood that the cutting moves of `rows` leave on each sample beyond the allowance: its distance to the nearest
/// place of the cutter. Infinite where the cutter never comes near.
fn left_by(rows: &[Row], prof: &Prof, samples: &[Sample], ids: &[usize], threads: usize) -> Vec<f64> {
    const CELL: f64 = 2.0;
    let near = prof.rcut + 1.0;
    let lo = rows.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
    let hi = rows.iter().map(|r| r.x).fold(f64::NEG_INFINITY, f64::max);
    let cell = |x: f64| ((x - lo) / CELL).floor() as i64;
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); cell(hi) as usize + 1];
    for i in 1..rows.len() {
        if !rows[i].rapid {
            let (p, q) = (rows[i - 1].x, rows[i].x);
            for c in cell(p.min(q))..=cell(p.max(q)) {
                at[c as usize].push(i);
            }
        }
    }
    pmap(ids.len(), threads, |i| {
        let s = &samples[ids[i]];
        let mut best = f64::INFINITY;
        for c in cell(s.p[0] - near).max(0)..=cell(s.p[0] + near).min(at.len() as i64 - 1) {
            for &m in &at[c as usize] {
                let (p, q) = (&rows[m - 1], &rows[m]);
                let long = (q.x - p.x).abs().max((q.y - p.y).abs()).max((q.a - p.a).abs().to_radians() * s.level);
                let n = (long / 0.25).ceil().max(1.0) as usize;
                for e in 0..=n {
                    let t = e as f64 / n as f64;
                    let x = p.x + t * (q.x - p.x);
                    if (x - s.p[0]).abs() > near {
                        continue;
                    }
                    let (sn, cs) = (p.a + t * (q.a - p.a)).to_radians().sin_cos();
                    let w = rot(s.p, sn, cs);
                    let r = (w[0] - x).hypot(w[1] - p.y - t * (q.y - p.y));
                    let up = w[2] - (p.z + t * (q.z - p.z));
                    if r <= near && up > -1.0 {
                        best = best.min(prof.gap(r, up + prof.shift));
                    }
                }
            }
        }
        best.max(0.0)
    })
}

struct Cluster {
    text: String,
}

fn cluster(samples: &[Sample], bad: &[usize], st: &State, rotary: bool) -> Vec<Cluster> {
    use std::collections::HashMap;
    let key = |s: &Sample| -> (i64, i64) {
        let w = if rotary { s.p[1].atan2(s.p[2]).to_degrees() / 10.0 } else { s.p[1] / 2.0 };
        ((s.p[0] / 2.0).floor() as i64, w.floor() as i64)
    };
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for j in bad {
        cells.entry(key(&samples[*j])).or_default().push(*j);
    }
    let keys: Vec<(i64, i64)> = {
        let mut k: Vec<_> = cells.keys().copied().collect();
        k.sort_unstable();
        k
    };
    let wrap = if rotary { 36 } else { i64::MAX };
    let mut seen: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut out = Vec::new();
    for start in keys {
        if seen.contains(&start) {
            continue;
        }
        let mut stack = vec![start];
        seen.insert(start);
        let mut members: Vec<usize> = Vec::new();
        while let Some(c) = stack.pop() {
            members.extend(&cells[&c]);
            for dx in -1..=1 {
                for dw in -1..=1 {
                    let mut n = (c.0 + dx, c.1 + dw);
                    if rotary {
                        n.1 = n.1.rem_euclid(wrap);
                    }
                    if cells.contains_key(&n) && seen.insert(n) {
                        stack.push(n);
                    }
                }
            }
        }
        let area: f64 = members.iter().map(|j| samples[*j].w).sum();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let mut kinds = [0usize; 6];
        for j in &members {
            for k in 0..3 {
                lo[k] = lo[k].min(samples[*j].p[k]);
                hi[k] = hi[k].max(samples[*j].p[k]);
            }
            kinds[st.kind[*j] as usize] += 1;
        }
        let size = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        let why = match (0..6).max_by_key(|k| kinds[*k]).unwrap_or(0) {
            1 => "undercut or facing away from the centerline",
            2 => "shank or holder contact above the flute",
            3 => "feature or corner smaller than the tool allows",
            4 => "not reached by the chosen index angles",
            5 => "inside an avoid region of the tool",
            _ => "not reached",
        };
        let ang = if rotary {
            let a: Vec<f64> = members.iter().map(|j| samples[*j].p[1].atan2(samples[*j].p[2]).to_degrees()).collect();
            format!(
                ", angle {:.0}..{:.0} deg",
                a.iter().cloned().fold(f64::INFINITY, f64::min),
                a.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
            )
        } else {
            String::new()
        };
        out.push((area, Cluster {
            text: format!(
                "unreachable ({why}): x {:.1}..{:.1} mm{ang}, size {:.1} mm, {:.1} mm2",
                lo[0], hi[0], size, area
            ),
        }));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|c| c.1).collect()
}

impl Plan<'_> {
    fn env<'b>(&'b self, prof: &'b Prof, rotary_w: bool) -> Env<'b> {
        Env {
            ix: self.ix,
            prof,
            floor: self.floor,
            // Tools that leave an allowance may deviate by a quarter of it.
            tol: self.req.opt.tol.max(0.25 * prof.shift),
            threads: self.req.opt.threads,
            rotary_w,
            way: None,
            arc_per_deg: if rotary_w { self.arc_per_deg } else { 0.0 },
        }
    }

    /// The avoid region of tool `k` that holds the tool axis at (x, w), if any. `w` is A in
    /// degrees (rotary, wrapping) or y.
    fn avoided(&self, k: usize, x: f64, w: f64) -> Option<usize> {
        self.avoided_pad(k, x, w, (0.0, 0.0))
    }

    /// As `avoided`, for a cell of half size `pad`: any overlap counts.
    fn avoided_pad(&self, k: usize, x: f64, w: f64, pad: (f64, f64)) -> Option<usize> {
        self.region_at(&self.req.opt.avoid, k, x, w, pad)
    }

    /// The first region of `list` for tool `k` that holds (x, w), grown by the cell `pad` and by
    /// the region's own `pad` (the reach of the holder, nut and plate beyond the tool axis).
    fn region_at(&self, list: &[crate::input::Region], k: usize, x: f64, w: f64, pad: (f64, f64)) -> Option<usize> {
        let rotary = self.rotary();
        list.iter().position(|r| {
            let (px, pw) = (pad.0 + r.pad.0, pad.1 + r.pad.1);
            r.tool.is_none_or(|t| t == k)
                && x >= r.x.0 - px
                && x <= r.x.1 + px
                && if rotary {
                    r.w.1 - r.w.0 >= 360.0 - 1e-9 || {
                        let span = (r.w.1 - r.w.0).rem_euclid(360.0) + 2.0 * pw;
                        (w - r.w.0 + pw).rem_euclid(360.0) <= span + 1e-9
                    }
                } else {
                    w >= r.w.0 - pw && w <= r.w.1 + pw
                }
        })
    }

    /// Keep tool `k` out of its avoid regions: members there are left uncut (and listed).
    fn drop_avoided(&self, k: usize, st: &mut State, members: Vec<(usize, Cfg)>) -> Vec<(usize, Cfg)> {
        if self.req.opt.avoid.is_empty() {
            return members;
        }
        let rotary = self.rotary();
        members
            .into_iter()
            .filter(|(j, c)| {
                let w = if rotary { c.a } else { c.cy };
                match self.avoided(k, c.cx, w) {
                    Some(r) => {
                        st.kind[*j] = 5;
                        st.region[*j] = r as u32 + 1;
                        false
                    }
                    None => true,
                }
            })
            .collect()
    }

    fn rotary(&self) -> bool {
        self.req.mode == Mode::Rotary
    }

    fn stamp_cont(
        &self,
        covered: &[(usize, Cfg)],
        samples: &[Sample],
        st: &State,
        prof: &Prof,
        stepover: f64,
        rough: bool,
    ) -> Bins {
        let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut w0, mut w1) = (f64::INFINITY, f64::NEG_INFINITY);
        for (_, c) in covered {
            x0 = x0.min(c.cx);
            x1 = x1.max(c.cx);
            w0 = w0.min(c.cy);
            w1 = w1.max(c.cy);
        }
        let pad = prof.rcut + 1.0;
        let rd = if rough { prof.rcut + 0.5 * stepover } else { 0.6 + 0.5 * stepover.min(1.0) };
        let mut bins = if self.rotary() {
            Bins::new(x0 - pad, x1 + pad, 0.0, 360.0, 0.5, 2.0, true)
        } else {
            Bins::new(x0 - pad, x1 + pad, w0 - pad, w1 + pad, 0.5, 0.5, false)
        };
        for (j, c) in covered {
            let top = st.top[*j];
            if self.rotary() {
                let rho = samples[*j].level.max(1.0);
                let rw = (rd / rho).to_degrees().min(90.0);
                bins.stamp(c.cx, c.a.rem_euclid(360.0), rd, rw, top);
            } else {
                bins.stamp(c.cx, c.cy, rd, rd, top);
            }
        }
        bins
    }


    /// Run the indexed passes of `groups`: levels where stock is left, then finishing rows.
    #[allow(clippy::too_many_arguments)]
    fn run_groups(
        &self,
        out: &mut Out,
        st: &mut State,
        samples: &[Sample],
        k: usize,
        prof: &Prof,
        groups: Vec<(Way, Vec<(usize, Cfg)>)>,
        stepover: f64,
        name_base: &str,
        counters: &mut (usize, usize, Vec<Value>),
    ) -> Result<(), String> {
        let opt = &self.req.opt;
        let a_k = opt.allowance[k];
                for (way, members) in groups {
                    let a = way.a0;
                    out.near = way.turns();
                    for (j, c) in &members {
                        if c.left() < st.best[*j] {
                            st.best[*j] = c.left();
                        }
                        st.kind[*j] = 4;
                    }
                    let mut bins = self.stamp_index(&members, samples, st, prof, stepover, a_k > 0.0, &way);
                    let pad = bins.half_cell();
                    bins.clear_where(|x, _| self.avoided_pad(k, x, way.a(x), pad).is_some());
                    let thick = members.iter().map(|(j, _)| st.top[*j] - samples[*j].level).fold(0.0, f64::max);
                    let mut mark = |out: &mut Out, start: usize, name: &str| {
                        if out.rows.len() > start {
                            out.ops.push((k, if way.turns() { format!("{name} (follow A={a:.1})") } else { format!("{name} (indexed A={a:.1})") }, start, out.rows.len(), self.req.opt.rpm[k]));
                            counters.0 += out.rows.len() - start;
                            counters.1 += 1;
                            counters.2.push(json!({"tool": k + 1, "a_deg": a, "samples": members.len(), "op": name}));
                        }
                    };
                    if a_k > 0.0 || thick > self.req.opt.stepdown[k] + self.req.opt.tol {
                        let start = out.rows.len();
                        self.levels_rows(out, k, prof, &bins, &way, stepover, a_k, &members)?;
                        mark(out, start, name_base);
                    }
                    if a_k == 0.0 {
                        let start = out.rows.len();
                        self.finish_rows(out, k, prof, &bins, &way, (!(a_k > 0.0 || thick > self.req.opt.stepdown[k] + self.req.opt.tol)).then_some(self.req.opt.stepdown[k]))?;
                        mark(out, start, "finish");
                    }
                    for (j, c) in &members {
                        let new_top = samples[*j].level
                            + c.lift.max(0.0)
                            + if a_k > 0.0 { a_k / c.nz.max(0.25) + self.req.opt.stepdown[k] } else { 0.0 };
                        st.top[*j] = st.top[*j].min(new_top);
                        st.res[*j] = st.res[*j].min(a_k + c.left());
                    }
                }
        out.near = false;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn stamp_index(
        &self,
        members: &[(usize, Cfg)],
        samples: &[Sample],
        st: &State,
        prof: &Prof,
        stepover: f64,
        rough: bool,
        way: &Way,
    ) -> Bins {
        let beside = |c: &Cfg| c.cy - way.side(c.cx);
        let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for (_, c) in members {
            x0 = x0.min(c.cx);
            x1 = x1.max(c.cx);
            y0 = y0.min(beside(c));
            y1 = y1.max(beside(c));
        }
        let pad = prof.rcut + 1.0;
        let rd = if rough { prof.rcut + 0.5 * stepover } else { 0.6 + 0.5 * stepover.min(1.0) };
        let mut bins = Bins::new(x0 - pad, x1 + pad, y0 - pad, y1 + pad, 0.5, 0.5, false);
        for (j, c) in members {
            let top = c.zp + (st.top[*j] - samples[*j].level).max(0.0);
            bins.stamp(c.cx, beside(c), rd, rd, top);
        }
        bins
    }

    /// Greedy choice of index angles by the area they reach, and who is reached at each.
    fn choose_angles(
        &self,
        prof: &Prof,
        samples: &[Sample],
        unc: &[usize],
        nz_min: f64,
        max_angles: usize,
        way: &Way,
    ) -> Vec<(Way, Vec<(usize, Cfg)>)> {
        let opt = &self.req.opt;
        let step = opt.index_step;
        let nang = (360.0 / step).floor() as usize;
        let stride = (unc.len() / 3000).max(1);
        let sub: Vec<usize> = unc.iter().copied().step_by(stride).collect();
        // What a sample is worth at an angle: 0 when it is not reached. A side is best cut when it is level.
        let reach: Vec<Vec<f64>> = pmap(nang, opt.threads, |ai| {
            let w = way.from(ai as f64 * step);
            sub.iter()
                .map(|j| reach_way(self.ix, prof, &samples[*j], &w)
                    .filter(|c| c.left() <= opt.tol && c.nz >= nz_min && c.cy.abs() <= opt.y_limit)
                    .map_or(0.0, |c| if way.turns() { c.nz.powi(4) } else { 1.0 }))
                .collect()
        });
        let mut done = vec![false; sub.len()];
        let mut chosen: Vec<f64> = Vec::new();
        let total: f64 = sub.iter().map(|j| samples[*j].w).sum();
        for _ in 0..max_angles {
            let mut best = (0.0, usize::MAX);
            for (ai, r) in reach.iter().enumerate() {
                let gain: f64 = r
                    .iter()
                    .enumerate()
                    .filter(|(i, worth)| **worth > 0.0 && !done[*i])
                    .map(|(i, worth)| samples[sub[i]].w * worth)
                    .sum();
                if gain > best.0 + 1e-12 {
                    best = (gain, ai);
                }
            }
            if best.1 == usize::MAX || best.0 < (0.01 * total).max(3.0) {
                break;
            }
            for (i, worth) in reach[best.1].iter().enumerate() {
                if *worth > 0.0 {
                    done[i] = true;
                }
            }
            chosen.push(best.1 as f64 * step);
        }
        chosen.sort_by(f64::total_cmp);
        // Assign every sample to the first chosen angle that reaches it.
        let cfgs: Vec<Vec<Option<Cfg>>> = pmap(chosen.len(), opt.threads, |ci| {
            unc.iter().map(|j| reach_way(self.ix, prof, &samples[*j], &way.from(chosen[ci]))).collect()
        });
        let mut groups: Vec<(Way, Vec<(usize, Cfg)>)> = chosen.iter().map(|a| (way.from(*a), Vec::new())).collect();
        for (i, j) in unc.iter().enumerate() {
            let pick = (0..chosen.len())
                .filter_map(|ci| cfgs[ci][i].filter(|c| c.left() <= opt.tol && c.nz >= nz_min && c.cy.abs() <= opt.y_limit).map(|c| (ci, c)))
                .max_by(|a, b| a.1.nz.total_cmp(&b.1.nz));
            if let Some((ci, c)) = pick {
                groups[ci].1.push((*j, c));
            }
        }
        groups.retain(|g| !g.1.is_empty());
        groups
            .into_iter()
            .map(|(w, m)| (w.beside(&m.iter().map(|(j, c)| (c.cx, c.cy, samples[*j].w)).collect::<Vec<_>>()), m))
            .collect()
    }

    /// Segments of a set of lines. Rows (planar and indexed) run along x at y = c and snake;
    /// rings run round A at x = c, always the same way, and A keeps counting up.
    fn segs(&self, lines: &[Line], rings: bool, way: &Way, reverse: bool) -> Vec<Seg> {
        let order: Vec<usize> = if reverse { (0..lines.len()).rev().collect() } else { (0..lines.len()).collect() };
        let mut segs: Vec<Seg> = Vec::new();
        let mut end: Option<(f64, f64, f64)> = None; // (s, c, a) where the last line ended
        for (k, li) in order.iter().enumerate() {
            let line = &lines[*li];
            // Rings alternate direction, so A stays within one turn.
            let backward = k % 2 == 1;
            let mk = |s0: f64, s1: f64| {
                if rings {
                    Seg { p0: [line.c, 0.0, s0], p1: [line.c, 0.0, s1], brk: false }
                } else {
                    Seg { p0: [s0, line.c + way.side(s0), way.a(s0)], p1: [s1, line.c + way.side(s1), way.a(s1)], brk: false }
                }
            };
            let mut ivs = line.iv.clone();
            if backward {
                ivs.reverse();
            }
            for (s0, s1) in ivs {
                let seg = if backward { mk(s1, s0) } else { mk(s0, s1) };
                if let Some((es, ec, ea)) = end {
                    // Link to the previous line when it ended where this one starts.
                    let (ss, sa) = if rings { (seg.p0[2], seg.p0[2]) } else { (seg.p0[0], 0.0) };
                                        if (es - ss).abs() < 1e-9 {
                        let from = if rings { [ec, 0.0, seg.p0[2]] } else { [es, ec + way.side(es), ea] };
                        let to = if rings { [line.c, 0.0, sa] } else { [es, line.c + way.side(es), ea] };
                        segs.push(Seg { p0: from, p1: to, brk: false });
                    } else {
                        segs.push(Seg { p0: seg.p0, p1: seg.p0, brk: true });
                    }
                }
                end = Some(if rings {
                    (if backward { s0 } else { s1 }, line.c, 0.0)
                } else {
                    (if backward { s0 } else { s1 }, line.c, way.a(if backward { s0 } else { s1 }))
                });
                // One straight piece from bend to bend.
                let (from, to) = if backward { (s1, s0) } else { (s0, s1) };
                let mut at = from;
                for x in if rings { Vec::new() } else { way.bends(from, to) } {
                    segs.push(mk(at, x));
                    at = x;
                }
                segs.push(if at == from { seg } else { mk(at, to) });
            }
        }
        segs
    }

    fn lines_const(&self, c0: f64, c1: f64, pitch: f64, s0: f64, s1: f64) -> Vec<Line> {
        let n = (((c1 - c0) / pitch).ceil() as usize).max(1);
        (0..=n)
            .map(|i| Line { c: c0 + (c1 - c0) * i as f64 / n as f64, iv: vec![(s0, s1)] })
            .collect()
    }

    fn levels_list(&self, top: f64, low: f64, stepdown: f64) -> Vec<f64> {
        let mut v = Vec::new();
        let mut l = top;
        while l > low + 1e-9 {
            l = (l - stepdown).max(low);
            v.push(l);
            if v.len() > 5000 {
                break;
            }
        }
        v
    }


    #[allow(clippy::too_many_arguments)]
    fn levels_cont(
        &self,
        out: &mut Out,
        k: usize,
        prof: &Prof,
        bins: &Bins,
        covered: &[(usize, Cfg)],
        stepover: f64,
        _a_k: f64,
    ) -> Result<(), String> {
        let Some((xa, xb)) = bins.x_range() else { return Ok(()) };
        let low = covered.iter().map(|(_, c)| c.z_tan).fold(f64::INFINITY, f64::min).max(self.floor);
        let levels = self.levels_list(bins.max_top(), low, self.req.opt.stepdown[k]);
        let rotary = self.rotary();
        let env = self.env(prof, rotary);
        let mut lprev = bins.max_top();
        // The surface heights along the lines do not depend on the level: evaluate them once
        // per direction and clamp them to each level afterwards.
        let mut cache: [Option<Vec<Vec<Pt>>>; 2] = [None, None];
        for (m, l) in levels.iter().enumerate() {
            let runs0 = cache[m % 2].get_or_insert_with(|| {
                let segs = if rotary {
                    self.segs(&self.lines_const(xa, xb, stepover, 0.0, 360.0), true, &Way::fixed(0.0), m % 2 == 1)
                } else {
                    let (ya, yb) = bins.w_range().unwrap_or((0.0, 0.0));
                    self.segs(&self.lines_const(ya, yb, stepover, xa, xb), false, &Way::fixed(0.0), m % 2 == 1)
                };
                join(pieces(&env, bins, &segs, None))
            });
            let runs: Vec<Vec<Pt>> = runs0.iter().map(|r| clamp_run(r, *l)).collect();
            let lp = lprev;
            for run in runs {
                for r in trim(run, true, |p| {
                    p.zc < lp - 1e-6 && bins.top_at(p.x, env.w(p.x, p.y, p.a)).is_some_and(|t| t > *l + 1e-6)
                }) {
                    self.shank_check(out, prof, bins, &env, &r);
                    self.emit(out, k, &env, bins, r, None, lp);
                }
            }
            lprev = *l;
        }
        Ok(())
    }

    /// The one place that chooses between a retract and a link. A safe-travel function with the
    /// same inputs can replace it.
    fn travel(&self, st: &StockState, b: &Row, p: &Pt) -> Travel {
        let (env, bins) = (st.env, st.bins);
        let d = (p.x - b.x).hypot(env.w(p.x, p.y, p.a) - env.w(b.x, b.y, b.a));
        let dist = if env.rotary_w {
            let da = (p.a - b.a - 360.0 * ((p.a - b.a) / 360.0).round()).abs();
            (p.x - b.x).hypot(da * env.arc_per_deg)
        } else {
            d
        };
        if dist > 4.0 * env.prof.rcut.max(0.5) {
            return Travel::Retract;
        }
        let a1 = b.a + 360.0 * ((p.a - b.a) / 360.0).round();
        let n = (dist / 0.1).ceil().max(1.0) as usize;
        let mut z = b.z.max(p.z);
        let mut prev: Option<f64> = None;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let (x, y, a) = (b.x + (p.x - b.x) * t, b.y + (p.y - b.y) * t, b.a + (a1 - b.a) * t);
            if self.avoided(st.k, x, if self.rotary() { a } else { y }).is_some() {
                return Travel::Retract;
            }
            let v = env.zc(x, y, a);
            // The surface can rise between samples: add the step to the higher one.
            z = z.max(v).max(prev.map_or(v, |q| q.max(v) + (v - q).abs()));
            prev = Some(v);
            if let Some(top) = bins.top_at(x, env.w(x, y, a)) {
                z = z.max(top);
            }
        }
        let zl = z + 0.3;
        if zl < st.z_clear - 0.5 {
            Travel::Link(zl)
        } else {
            Travel::Retract
        }
    }

    /// Post a run: points inside an avoid region of the tool are cut out of it first.
    #[allow(clippy::too_many_arguments)]
    fn emit(&self, out: &mut Out, k: usize, env: &Env, bins: &Bins, run: Vec<Pt>, entry: Option<(f64, f64)>, cap: f64) {
        let rotary = self.rotary();
        let wof = |p: &Pt| if rotary { p.a } else { p.y };
        let pieces = if self.req.opt.avoid.is_empty() {
            vec![run]
        } else {
            trim(run, false, |p| self.avoided(k, p.x, wof(p)).is_none())
        };
        for mut r in pieces {
            // A depth limit raises the tip: never a gouge, but the stock above it stays.
            for p in &mut r {
                if let Some(i) = self.region_at(&self.req.opt.limits, k, p.x, wof(p), (0.0, 0.0)) {
                    if let Some(d) = self.req.opt.limits[i].max_depth {
                        let top = out.rot_r.map_or(out.top0, |rr| (rr * rr - p.y * p.y).max(0.0).sqrt());
                        let floor = top - d;
                        if p.z < floor {
                            out.limit_hits[i].0 += 1;
                            out.limit_hits[i].1 = out.limit_hits[i].1.max(floor - p.z);
                            p.z = floor;
                        }
                    }
                }
            }
            out.run(
                k,
                r,
                entry,
                &|b, p| self.travel(&StockState { env, bins, z_clear: self.z_clears[k], k }, b, p),
                &|p| bins.top_at(p.x, env.w(p.x, p.y, p.a)).map(|t| t.min(cap)),
                &|p| if self.avoided(k, p.x, wof(p)).is_some() { None } else { Some(env.zc(p.x, p.y, p.a)) },
            );
        }
    }

    fn shank_check(&self, out: &mut Out, prof: &Prof, bins: &Bins, env: &Env, run: &[Pt]) {
        for p in run {
            if let Some(t) = bins.top_at(p.x, env.w(p.x, p.y, p.a)) {
                if t > p.z + prof.flute + 1e-6 {
                    out.shank_stock += 1;
                }
            }
        }
    }

    fn finish_cont(&self, out: &mut Out, k: usize, prof: &Prof, bins: &Bins, _step: f64, stepdown: Option<f64>) -> Result<(), String> {
        let Some((xa, xb)) = bins.x_range() else { return Ok(()) };
        let rotary = self.rotary();
        let env = self.env(prof, rotary);
        let segs = if rotary {
            self.segs(&self.lines_adaptive(&env, bins, true, &Way::fixed(0.0), (0.0, 360.0), (xa, xb)), true, &Way::fixed(0.0), false)
        } else {
            let (ya, yb) = bins.w_range().unwrap_or((0.0, 0.0));
            self.segs(&self.lines_adaptive(&env, bins, false, &Way::fixed(0.0), (xa, xb), (ya, yb)), false, &Way::fixed(0.0), false)
        };
        for run in join(pieces(&env, bins, &segs, None)) {
            // Nothing to cut where the cutter finds no surface.
            for r in trim(run, false, |p| p.zc > self.floor + 1e-9) {
                self.finish_run(out, k, prof, bins, &env, r, stepdown);
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_run(&self, out: &mut Out, k: usize, prof: &Prof, bins: &Bins, env: &Env, run: Vec<Pt>, stepdown: Option<f64>) {
        let Some(first) = run.first() else { return };
        // After the tool's own level passes at most one stepdown of stock is left above the
        // surface, so only tools without them have entries to check.
        let entry = stepdown.and_then(|sd| {
            bins.top_at(first.x, env.w(first.x, first.y, first.a)).map(|t| ((t - first.z).max(0.0), sd))
        });
        self.shank_check(out, prof, bins, env, &run);
        self.emit(out, k, env, bins, run, entry, f64::INFINITY);
    }

    #[allow(clippy::too_many_arguments)]
    fn levels_rows(
        &self,
        out: &mut Out,
        k: usize,
        prof: &Prof,
        bins: &Bins,
        way: &Way,
        stepover: f64,
        _a_k: f64,
        members: &[(usize, Cfg)],
    ) -> Result<(), String> {
        let (Some((xa, xb)), Some((ya, yb))) = (bins.x_range(), bins.w_range()) else { return Ok(()) };
        let low = members.iter().map(|(_, c)| c.z_tan).fold(f64::INFINITY, f64::min).max(self.floor);
        let top = bins.max_top();
        let levels = self.levels_list(top, low, self.req.opt.stepdown[k]);
        let env = Env { way: Some(way), ..self.env(prof, false) };
        let lines = self.lines_const(ya, yb, stepover, xa, xb);
        let mut lprev = top;
        let mut cache: [Option<Vec<Vec<Pt>>>; 2] = [None, None];
        for (m, l) in levels.iter().enumerate() {
            let runs0 = cache[m % 2].get_or_insert_with(|| {
                let segs = self.segs(&lines, false, way, m % 2 == 1);
                join(pieces(&env, bins, &segs, None))
            });
            let lp = lprev;
            for run in runs0.iter().map(|r| clamp_run(r, *l)) {
                for r in trim(run, true, |p| p.zc < lp - 1e-6 && bins.top_at(p.x, env.w(p.x, p.y, p.a)).is_some_and(|t| t > *l + 1e-6)) {
                    self.shank_check(out, prof, bins, &env, &r);
                    self.emit(out, k, &env, bins, r, None, lp);
                }
            }
            lprev = *l;
        }
        Ok(())
    }

    fn finish_rows(&self, out: &mut Out, k: usize, prof: &Prof, bins: &Bins, way: &Way, stepdown: Option<f64>) -> Result<(), String> {
        let Some((xa, xb)) = bins.x_range() else { return Ok(()) };
        let env = Env { way: Some(way), ..self.env(prof, false) };
        let Some((ya, yb)) = bins.w_range() else { return Ok(()) };
        let segs = self.segs(&self.lines_adaptive(&env, bins, false, way, (xa, xb), (ya, yb)), false, way, false);
        for run in join(pieces(&env, bins, &segs, None)) {
            // Nothing to cut where the cutter finds no surface.
            for r in trim(run, false, |p| p.zc > self.floor + 1e-9) {
                self.finish_run(out, k, prof, bins, &env, r, stepdown);
            }
        }
        Ok(())
    }

    /// Pitch from the cutter-location slope across the passes and the scallop height.
    fn pitch(&self, prof: &Prof, slope: f64) -> f64 {
        let s = self.req.opt.scallop.max(0.25 * prof.shift);
        // Surfaces steeper than about 70 degrees belong to waterline passes, which this
        // planner does not generate; their pitch is capped and the scallop reported.
        let slope = slope.min(STEEP);
        let p = if prof.flat {
            prof.rcut.min(s / slope.max(1e-3))
        } else {
            prof.surface_step(s) / (1.0 + slope * slope).sqrt()
        };
        p.clamp(0.02, prof.rcut.max(0.05))
    }

    /// Lines for finishing. The base spacing follows the flat parts; extra lines are added
    /// halfway, and only along the stretches where the slope across the lines asks for them.
    fn lines_adaptive(&self, env: &Env, bins: &Bins, rings: bool, way: &Way, s_rng: (f64, f64), c_rng: (f64, f64)) -> Vec<Line> {
        let (c0, c1) = c_rng;
        let nc = (((c1 - c0) / 0.1).ceil() as usize).clamp(1, 8000);
        let dc = (c1 - c0) / nc as f64;
        let (s0, s1) = if rings { (0.0, 360.0) } else { s_rng };
        let ns = if rings { 180 } else { (((s1 - s0) / 0.5).ceil() as usize).clamp(1, 800) };
        let ds = (s1 - s0) / ns as f64;
        let at = |i: usize, j: usize| {
            let s = s0 + ds * (i as f64 + 0.5);
            let c = c0 + dc * j as f64;
            if rings { (c, 0.0, s) } else { (s, c + way.side(s), way.a(s)) }
        };
        let z: Vec<Vec<f64>> = pmap(nc + 1, env.threads, |j| {
            (0..ns)
                .map(|i| {
                    let (x, y, a) = at(i, j);
                    if bins.on(x, env.w(x, y, a)) { env.zc(x, y, a) } else { f64::NAN }
                })
                .collect()
        });
        let q: Vec<Vec<f64>> = (0..nc)
            .map(|j| {
                (0..ns)
                    .map(|i| {
                        let (z0, z1) = (z[j][i], z[j + 1][i]);
                        if z0.is_finite() && z1.is_finite() {
                            let slope = ((z1 - z0) / dc).abs();
                            // Past the edge of a side that is followed lies the next side, with rows of its own.
                            if way.turns() && slope > 1.0 { f64::INFINITY } else { self.pitch(env.prof, slope) }
                        } else {
                            f64::INFINITY
                        }
                    })
                    .collect()
            })
            .collect();
        let p0 = 0.9 * self.pitch(env.prof, 0.0);
        let pmin = 0.03;
        let mut lines = self.lines_const(c0, c1, p0, s0, s1);
        let n_base = lines.len();
        let mut stack: Vec<(f64, f64, Vec<bool>)> = (0..n_base - 1)
            .map(|k| (lines[k].c, lines[k + 1].c, vec![true; ns]))
            .collect();
        while let Some((ca, cb, act)) = stack.pop() {
            let g = cb - ca;
            if g <= 2.0 * pmin {
                continue;
            }
            let ja = (((ca - c0) / dc).floor() as usize).min(nc - 1);
            let jb = (((cb - c0) / dc).ceil() as usize).clamp(ja + 1, nc);
            let need: Vec<bool> = (0..ns).map(|i| act[i] && (ja..jb).any(|j| q[j][i] < g)).collect();
            if !need.iter().any(|b| *b) {
                continue;
            }
            let wide: Vec<bool> = (0..ns)
                .map(|i| (i.saturating_sub(1)..=(i + 1).min(ns - 1)).any(|k| need[k]))
                .collect();
            let cm = 0.5 * (ca + cb);
            let mut iv: Vec<(f64, f64)> = Vec::new();
            let mut i = 0;
            while i < ns {
                if !wide[i] {
                    i += 1;
                    continue;
                }
                let st = i;
                while i < ns && wide[i] {
                    i += 1;
                }
                let (a, b) = (s0 + ds * st as f64, s0 + ds * i as f64);
                match iv.last_mut() {
                    Some(l) if a - l.1 <= 2.0 * ds => l.1 = b,
                    _ => iv.push((a, b)),
                }
            }
            lines.push(Line { c: cm, iv });
            stack.push((ca, cm, wide.clone()));
            stack.push((cm, cb, wide));
        }
        lines.sort_by(|a, b| a.c.total_cmp(&b.c));
        if std::env::var_os("CARVE_TRACE").is_some() {
            let len: f64 = lines.iter().flat_map(|l| l.iv.iter()).map(|i| i.1 - i.0).sum();
            eprintln!("lines {} (base {}) total s-length {len:.1} p0 {p0:.3}", lines.len(), n_base);
        }
        lines
    }
}

struct Line {
    c: f64,
    iv: Vec<(f64, f64)>,
}
