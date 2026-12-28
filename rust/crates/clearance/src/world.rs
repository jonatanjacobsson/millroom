//! The stock as it is at one moment, the tools and the protected bodies, and the checks on them.
use crate::body::Body;
use crate::grid::{Grid, Hit, PartPose, Pose3, Search};
use crate::part::Part;
use millroom_geom::material;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub a: f64,
}

impl Pose {
    fn lerp(self, o: Pose, t: f64) -> Pose {
        Pose {
            x: self.x + (o.x - self.x) * t,
            y: self.y + (o.y - self.y) * t,
            z: self.z + (o.z - self.z) * t,
            a: self.a + (o.a - self.a) * t,
        }
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"x": r6(self.x), "y": r6(self.y), "z": r6(self.z), "a": r6(self.a)})
    }
    fn p3(self) -> Pose3 {
        Pose3 {
            p: material([self.x, self.y, self.z], self.a),
            u: material([0.0, 0.0, 1.0], self.a),
        }
    }
}

pub fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

pub struct Tool {
    pub number: i64,
    pub parts: Vec<Part>,
    pub not_checked: Vec<String>,
    pub notes: Vec<String>,
}

impl Tool {
    fn reach(&self) -> (f64, f64) {
        let r = self.parts.iter().map(|p| p.rmax()).fold(0.0, f64::max);
        let z = self.parts.iter().map(|p| p.zmax()).fold(0.0, f64::max);
        (r, z)
    }
    fn sag(&self) -> f64 {
        self.parts.iter().map(|p| p.sag).fold(0.0, f64::max)
    }
}

pub struct Move {
    pub line: u64,
    pub rapid: bool,
    pub tool: i64,
    pub to: Pose,
    /// Points on the way, for arcs.
    pub via: Vec<Pose>,
}

#[derive(Clone)]
pub struct Options {
    pub margin: f64,
    pub sample_step: f64,
    /// Distances up to this far past the margin are searched and reported.
    pub track: f64,
    pub models: Vec<String>,
    /// Rapid feed of X, Y, Z in mm/min and A in degrees/min.
    pub rapid_feed: Option<[f64; 4]>,
    pub max_findings: usize,
    pub budget: u32,
}

pub struct World {
    pub stock: Grid,
    pub protected: Vec<Body>,
    pub tools: BTreeMap<i64, Tool>,
    pub opt: Options,
    pub poses: u64,
    pub truncated: u64,
}

#[derive(Clone, Copy, Default)]
struct Acc {
    seen: bool,
    first: Option<Hit>,
    best: Option<Hit>,
    at: Option<Pose>,
}

impl Acc {
    fn add(&mut self, hit: Option<Hit>, pose: Pose) {
        if !self.seen {
            self.seen = true;
            self.first = hit;
        }
        if let Some(h) = hit {
            if self.best.is_none_or(|b| h.lb < b.lb) {
                self.best = Some(h);
                self.at = Some(pose);
            }
        }
    }
}

pub struct Finding {
    pub line: u64,
    pub tool: i64,
    pub part: &'static str,
    pub kind: &'static str,
    pub target: String,
    pub rapid: bool,
    pub model: String,
    pub at: Pose,
    pub centre: [f64; 3],
    pub gap_lb: f64,
    pub gap_est: f64,
}

#[derive(Clone)]
pub struct Closest {
    pub gap_lb: f64,
    pub gap_est: f64,
    pub part: &'static str,
    pub target: String,
    pub line: u64,
    pub at: Pose,
    pub rapid: bool,
}

#[derive(Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub total: usize,
    pub closest: BTreeMap<i64, Closest>,
    pub poses: u64,
    pub moves: usize,
    pub not_checked: Vec<String>,
}

impl World {
    pub fn error_budget(&self, tool: Option<i64>) -> (f64, f64, f64) {
        let half = 0.5 * 3f64.sqrt() * self.stock.cell;
        let sag = self
            .tools
            .values()
            .filter(|t| tool.is_none_or(|n| n == t.number))
            .map(|t| t.sag())
            .fold(0.0, f64::max);
        (half, sag, self.opt.sample_step / 2.0)
    }

    fn prune(&self) -> f64 {
        let (h, s, p) = self.error_budget(None);
        self.opt.margin + h + s + p + self.opt.track
    }

    fn target_name(&self, t: usize) -> String {
        if t == 0 {
            "stock".into()
        } else {
            self.protected[t - 1].name.clone()
        }
    }

    pub fn samples(&self, tool: &Tool, poly: &[Pose]) -> Vec<Pose> {
        let (rmax, zmax) = tool.reach();
        let mut out = Vec::new();
        for (k, w) in poly.windows(2).enumerate() {
            let (p, q) = (w[0], w[1]);
            let len = ((q.x - p.x).powi(2) + (q.y - p.y).powi(2) + (q.z - p.z).powi(2)).sqrt();
            let ry = p.y.abs().max(q.y.abs()) + rmax;
            let rz = p.z.abs().max(q.z.abs()) + zmax;
            let rot = ry.hypot(rz) * (q.a - p.a).abs().to_radians();
            let n = ((len.max(rot)) / self.opt.sample_step).ceil().max(1.0) as usize;
            for i in usize::from(k > 0)..=n {
                out.push(p.lerp(q, i as f64 / n as f64));
            }
        }
        if out.is_empty() {
            if let Some(p) = poly.first() {
                out.push(*p);
            }
        }
        out
    }

    fn eval(&self, tool: &Tool, pose: Pose, skip_flute: bool, accs: &mut [Acc]) -> u64 {
        let nt = 1 + self.protected.len();
        let p3 = pose.p3();
        let prune = self.prune();
        let mut trunc = 0;
        for (pi, part) in tool.parts.iter().enumerate() {
            let pp = PartPose::new(part, p3);
            if !(skip_flute && part.cutting) {
                let mut s = Search::new(prune, self.opt.budget);
                self.stock.nearest(&pp, &mut s);
                trunc += u64::from(s.truncated);
                accs[pi * nt].add(s.best, pose);
            }
            for (bi, body) in self.protected.iter().enumerate() {
                let mut s = Search::new(prune, self.opt.budget);
                body.nearest(&pp, &mut s);
                trunc += u64::from(s.truncated);
                accs[pi * nt + 1 + bi].add(s.best, pose);
            }
        }
        trunc
    }

    /// The straight line and the dog-leg paths a rapid may take.
    pub fn rapid_paths(&self, p: Pose, q: Pose) -> Vec<(String, Vec<Pose>)> {
        let mut out: Vec<(String, Vec<Pose>)> = Vec::new();
        for m in &self.opt.models {
            let poly: Option<Vec<Pose>> = match m.as_str() {
                "straight" => Some(vec![p, q]),
                "z_first" => Some(vec![p, Pose { z: q.z, ..p }, q]),
                "z_last" => Some(vec![p, Pose { z: p.z, ..q }, q]),
                "x_then_y" => Some(vec![
                    p,
                    Pose { x: q.x, ..p },
                    Pose {
                        x: q.x,
                        y: q.y,
                        ..p
                    },
                    q,
                ]),
                "y_then_x" => Some(vec![
                    p,
                    Pose { y: q.y, ..p },
                    Pose {
                        x: q.x,
                        y: q.y,
                        ..p
                    },
                    q,
                ]),
                "independent" => self.opt.rapid_feed.map(|v| independent(p, q, v)),
                _ => None,
            };
            if let Some(mut poly) = poly {
                poly.dedup();
                if poly.len() == 1 {
                    poly.push(poly[0]);
                }
                if !out.iter().any(|(_, o)| *o == poly) {
                    out.push((m.clone(), poly));
                }
            }
        }
        out
    }

    /// Follow a program in order, with the material left at each moment.
    pub fn check(&mut self, start: Option<Pose>, moves: &[Move]) -> Result<Report, String> {
        let mut rep = Report {
            moves: moves.len(),
            ..Report::default()
        };
        let mut at = start;
        if start.is_none() {
            rep.not_checked
                .push("start pose unknown: the first move is not swept".into());
        }
        let nt = 1 + self.protected.len();
        // The last pose the flutes were applied at, and whether the previous move was a feed.
        let mut last_cut: Option<(i64, Pose3)> = None;
        let mut prev_feed_end: Option<(i64, Pose)> = None;
        for mv in moves {
            let tool = self.tools.get(&mv.tool).ok_or(format!(
                "line {}: tool T{} has no assembly",
                mv.line, mv.tool
            ))?;
            let Some(from) = at else {
                at = Some(mv.to);
                continue;
            };
            let mut legs = vec![from];
            legs.extend(mv.via.iter().copied());
            legs.push(mv.to);
            let paths: Vec<(String, Vec<Pose>)> = if mv.rapid {
                self.rapid_paths(from, mv.to)
            } else {
                vec![("feed".into(), legs)]
            };
            for (model, poly) in paths {
                let mut accs = vec![Acc::default(); tool.parts.len() * nt];
                let samples = self.samples(tool, &poly);
                let mut trunc = 0;
                let chained = !mv.rapid && prev_feed_end == Some((mv.tool, from));
                let mut done = 0u64;
                for (i, pose) in samples.iter().enumerate() {
                    if i == 0 && chained {
                        continue;
                    }
                    done += 1;
                    trunc += self.eval(tool, *pose, !mv.rapid, &mut accs);
                    if !mv.rapid {
                        // Cut after the check: the part of the tool above the flutes must clear
                        // what the flutes have left. Poses closer than half a cell to the last
                        // cut leave the same cells, so they are skipped.
                        let p3 = pose.p3();
                        let (_, zt) = tool.reach();
                        let near = last_cut.is_some_and(|(n, q)| {
                            n == mv.tool
                                && (0..3).all(|k| (q.p[k] - p3.p[k]).abs() < self.stock.cell / 2.0)
                                && (0..3)
                                    .all(|k| (q.u[k] - p3.u[k]).abs() * zt < self.stock.cell / 2.0)
                        });
                        if !near {
                            if let Some(fl) = tool.parts.iter().find(|p| p.cutting) {
                                let pp = PartPose::new(fl, p3);
                                let _ = self.stock.cut(&pp);
                                last_cut = Some((mv.tool, p3));
                            }
                        }
                    }
                }
                rep.poses += done;
                self.truncated += trunc;
                self.judge(tool, mv, &model, &accs, &mut rep);
            }
            at = Some(mv.to);
            prev_feed_end = (!mv.rapid).then_some((mv.tool, mv.to));
        }
        self.poses += rep.poses;
        Ok(rep)
    }

    fn judge(&self, tool: &Tool, mv: &Move, model: &str, accs: &[Acc], rep: &mut Report) {
        let nt = 1 + self.protected.len();
        let samp = self.opt.sample_step / 2.0;
        for (pi, part) in tool.parts.iter().enumerate() {
            for t in 0..nt {
                let a = &accs[pi * nt + t];
                let (Some(best), Some(at)) = (a.best, a.at) else {
                    continue;
                };
                let lb = best.lb - samp;
                let worse = a
                    .first
                    .is_none_or(|f| best.lb < f.lb - self.stock.cell / 2.0);
                let flagged = if t == 0 {
                    if mv.rapid {
                        lb < self.opt.margin && worse
                    } else {
                        !part.cutting && lb < self.opt.margin
                    }
                } else {
                    lb < self.opt.margin
                };
                let counts = t > 0 || mv.rapid && worse || !mv.rapid && !part.cutting;
                if counts {
                    let better = rep.closest.get(&tool.number).is_none_or(|c| lb < c.gap_lb);
                    if better {
                        rep.closest.insert(
                            tool.number,
                            Closest {
                                gap_lb: lb,
                                gap_est: best.est,
                                part: part.name,
                                target: self.target_name(t),
                                line: mv.line,
                                at,
                                rapid: mv.rapid,
                            },
                        );
                    }
                }
                if flagged {
                    rep.total += 1;
                    if rep.findings.len() < self.opt.max_findings {
                        rep.findings.push(Finding {
                            line: mv.line,
                            tool: tool.number,
                            part: part.name,
                            kind: if best.est + best.half < 0.0 {
                                "collision"
                            } else if lb < 0.0 {
                                "contact_not_excluded"
                            } else {
                                "within_margin"
                            },
                            target: self.target_name(t),
                            rapid: mv.rapid,
                            model: model.to_string(),
                            at,
                            centre: best.centre,
                            gap_lb: lb,
                            gap_est: best.est,
                        });
                    }
                }
            }
        }
    }

    /// Are all parts at least the margin away from the stock and the protected bodies along
    /// this path? With `exempt`, a path that gets no closer than half a cell below where it
    /// started is allowed, so that a tool can leave its own cut. Returns the smallest bound and
    /// where it is.
    pub fn path_clear(
        &self,
        tool: &Tool,
        poly: &[Pose],
        exempt: bool,
    ) -> (bool, f64, Option<Pose>) {
        let nt = 1 + self.protected.len();
        let mut accs = vec![Acc::default(); tool.parts.len() * nt];
        for pose in self.samples(tool, poly) {
            self.eval(tool, pose, false, &mut accs);
        }
        let samp = self.opt.sample_step / 2.0;
        let mut ok = true;
        let mut worst = f64::INFINITY;
        let mut at = None;
        for a in &accs {
            if let (Some(b), Some(p)) = (a.best, a.at) {
                let lb = b.lb - samp;
                if lb < worst {
                    worst = lb;
                    at = Some(p);
                }
                let worse = !exempt || a.first.is_none_or(|f| b.lb < f.lb - self.stock.cell / 2.0);
                if lb < self.opt.margin && worse {
                    ok = false;
                }
            }
        }
        (ok, worst, at)
    }

    pub fn tool(&self, n: i64) -> Result<&Tool, String> {
        self.tools
            .get(&n)
            .ok_or(format!("tool T{n} has no assembly"))
    }

    fn level_clear(&self, tool: &Tool, z: f64, p: Pose, q: Pose) -> bool {
        let (p, q) = (Pose { z, ..p }, Pose { z, ..q });
        self.rapid_paths(p, q)
            .iter()
            .all(|(_, poly)| self.path_clear(tool, poly, false).0)
    }

    /// Lowest tip height at which the tool can travel from p to q (X, Y, A of the poses; their
    /// Z is ignored) with every part at least the margin from the material now in the stock.
    /// Searches z in [lo, hi]. The test is bisected; heights above the answer are then checked
    /// to be clear as well, so a roof over the path is not missed up to `hi`.
    pub fn safe_height(
        &self,
        tool: i64,
        p: Pose,
        q: Pose,
        lo: f64,
        hi: f64,
    ) -> Result<f64, String> {
        let tool = self.tool(tool)?;
        if !self.level_clear(tool, hi, p, q) {
            return Err(format!("not clear even at z {hi}"));
        }
        if self.level_clear(tool, lo, p, q) {
            return Ok(lo);
        }
        let (mut a, mut b) = (lo, hi);
        while b - a > self.stock.cell / 8.0 {
            let m = (a + b) / 2.0;
            if self.level_clear(tool, m, p, q) {
                b = m;
            } else {
                a = m;
            }
        }
        // Verify the heights above, to the top of the range, at a pitch of four cells (1 mm at least).
        let mut z = b;
        let mut bad = None;
        while z <= hi {
            if !self.level_clear(tool, z, p, q) {
                bad = Some(z);
            }
            z += self.stock.cell;
        }
        match bad {
            Some(z) if z >= hi - self.stock.cell => {
                Err("blocked up to the top of the range".into())
            }
            Some(z) => Ok(z + self.stock.cell),
            None => Ok(b),
        }
    }

    /// A route from `from` to `to`: straight if that is clear, else up to the safe height,
    /// across and down. Every leg is checked, all rapid path models included.
    pub fn route(&self, tool_no: i64, from: Pose, to: Pose, zhi: f64) -> Result<Vec<Pose>, String> {
        let tool = self.tool(tool_no)?;
        // Only a straight lift out of the starting position may begin inside the margin: the
        // tool leaving its own cut. Every other leg must keep the margin everywhere.
        let leg_ok = |s: &[Pose], first: bool| {
            let lift =
                first && s[1].z > s[0].z && (s[1].x, s[1].y, s[1].a) == (s[0].x, s[0].y, s[0].a);
            self.rapid_paths(s[0], s[1])
                .iter()
                .all(|(_, poly)| self.path_clear(tool, poly, lift).0)
        };
        let direct = vec![from, to];
        if leg_ok(&direct, true) {
            return Ok(direct);
        }
        let lo = from.z.min(to.z);
        let zs = self.safe_height(tool_no, from, to, lo, zhi)?;
        let up = Pose { z: zs, ..from };
        let down = Pose { z: zs, ..to };
        let mut w = vec![from];
        if (zs - from.z).abs() > 1e-9 {
            w.push(up);
        }
        w.push(down);
        if (zs - to.z).abs() > 1e-9 {
            w.push(to);
        }
        for (k, s) in w.windows(2).enumerate() {
            if !leg_ok(s, k == 0) {
                return Err(format!("leg {} of the route is not clear", k + 1));
            }
        }
        Ok(w)
    }

    /// Apply a feed move to the stock without checking it, for a generator that builds a path.
    pub fn cut_move(&mut self, tool: i64, poly: &[Pose]) -> Result<(), String> {
        let samples = {
            let t = self.tool(tool)?;
            self.samples(t, poly)
        };
        let t = self.tool(tool)?;
        let Some(fl) = t.parts.iter().find(|p| p.cutting).cloned() else {
            return Err("tool has no cutting part".into());
        };
        for pose in samples {
            let pp = PartPose::new(&fl, pose.p3());
            let _ = self.stock.cut(&pp);
        }
        Ok(())
    }
}

/// Every axis runs at its own rapid rate and stops when it arrives.
fn independent(p: Pose, q: Pose, v: [f64; 4]) -> Vec<Pose> {
    let d = [q.x - p.x, q.y - p.y, q.z - p.z, q.a - p.a];
    let t: Vec<f64> = (0..4)
        .map(|i| if d[i] == 0.0 { 0.0 } else { d[i].abs() / v[i] })
        .collect();
    let mut times: Vec<f64> = t.iter().copied().filter(|x| *x > 0.0).collect();
    times.sort_by(|a, b| a.total_cmp(b));
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let at = |time: f64| {
        let f = |i: usize, o: f64| {
            if d[i] == 0.0 {
                o
            } else {
                o + d[i] * (time / t[i]).min(1.0)
            }
        };
        Pose {
            x: f(0, p.x),
            y: f(1, p.y),
            z: f(2, p.z),
            a: f(3, p.a),
        }
    };
    let mut out = vec![p];
    for time in times {
        out.push(at(time));
    }
    if out.len() == 1 {
        out.push(q);
    }
    out
}
