//! Limit and process checks that need no stock: Z travel at the stated stickout, axis travel with the
//! G54 offset, feed against the axis limits, A beyond one turn.
use crate::groups::{Groups, Hit, Sev, Spec};
use crate::model::Job;
use crate::trace::Seg;
use serde_json::Value;

pub struct Limits {
    pub feed: [Option<f64>; 4],
    pub travel: [Option<[f64; 2]>; 4],
    pub g54: Option<[f64; 4]>,
    /// A shorter travel the manual states (X: 1222 against the 1250 set in the controller).
    pub manual: [Option<[f64; 2]>; 4],
}

const AX: [&str; 4] = ["X", "Y", "Z", "A"];

impl Limits {
    pub fn parse(v: Option<&Value>) -> Limits {
        let mut l = Limits { feed: [None; 4], travel: [None; 4], g54: None, manual: [None; 4] };
        let Some(v) = v.filter(|v| v.is_object()) else { return l };
        for (i, a) in AX.iter().enumerate() {
            l.feed[i] = v.get("feed").and_then(|f| f.get(a)).and_then(Value::as_f64).filter(|f| *f > 0.0);
            l.manual[i] = v.get("manual").and_then(|t| t.get(a)).and_then(Value::as_array).and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?]));
            l.travel[i] = v.get("travel").and_then(|t| t.get(a)).and_then(Value::as_array).and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?]));
        }
        l.g54 = v.get("g54").and_then(|g| {
            let mut o = [0.0; 4];
            for (i, a) in AX.iter().enumerate() {
                o[i] = g.get(a).and_then(Value::as_f64).unwrap_or(0.0);
            }
            g.is_object().then_some(o)
        });
        l
    }
}

pub struct Outcome {
    pub groups: Groups,
    pub not_checked: Vec<(String, String)>,
    pub checked: Vec<String>,
    pub notes: Vec<String>,
}

fn spec<'a>(code: &'a str, sev: Sev, tool: u32) -> Spec<'a> {
    Spec { code, sev, part: None, target: None, estimated: false, tool }
}

/// `table_z`: the table in work coordinates (stock bottom, or the floor under the A axis).
pub fn check(job: &Job, limits: &Limits, segs: &[Seg], table_z: f64, rotary: bool) -> Outcome {
    let mut o = Outcome { groups: Groups::default(), not_checked: vec![], checked: vec![], notes: vec![] };
    let have_travel = limits.travel.iter().any(Option::is_some);
    if have_travel && limits.g54.is_none() {
        o.not_checked.push(("X, Y, Z and A positions against the travel limits".into(), "the G54 work offset is not given (limits.g54); it is not guessed. The total span of the program on each axis is still checked against the travel".into()));
    }
    if limits.feed.iter().all(Option::is_none) {
        o.not_checked.push(("feed against the axis limits".into(), "limits.feed not given".into()));
    }
    if !have_travel {
        o.not_checked.push(("X, Y, Z and A travel limits".into(), "limits.travel not given".into()));
    }
    let z_reach = job.z_reach;
    if z_reach.is_none() {
        let why = if limits.travel[2].is_some() {
            "the height of the collet nut with Z at its top is not known; how far the program goes up and down in all is checked against the Z travel"
        } else {
            "geometry z.nut_to_table_at_top and z.travel not given"
        };
        o.not_checked.push(("Z travel at the stated stickout".into(), why.into()));
    }
    let mut mixed = 0usize;
    let mut turns = 0usize;
    let (mut lo, mut hi) = ([f64::INFINITY; 4], [f64::NEG_INFINITY; 4]);
    let mut span_hit = [false; 4];
    for seg in segs {
        let tool_key = if seg.tool == 0 && job.tools.contains_key(&1) { 1 } else { seg.tool };
        let Some(Ok(tool)) = job.tools.get(&tool_key) else { continue };
        let t = seg.tool;
        for p in [seg.from, seg.to] {
            if let Some((top, travel)) = z_reach {
                let tip_top = table_z + top - tool.stickout;
                let hit = |me: &mut Groups, code: &str, d: f64| me.add(&spec(code, Sev::Limit, t), seg.mv as u64, Hit { line: seg.line, point: p, depth: d });
                if p.z > tip_top + 1e-6 {
                    hit(&mut o.groups, "z_travel_top", p.z - tip_top);
                }
                if p.z < tip_top - travel - 1e-6 {
                    hit(&mut o.groups, "z_travel_bottom", tip_top - travel - p.z);
                }
            }
            if limits.g54.is_none() {
                let v = [p.x, p.y, p.z, p.a];
                for i in 0..4 {
                    lo[i] = lo[i].min(v[i]);
                    hi[i] = hi[i].max(v[i]);
                    if let (Some(t01), false) = (limits.travel[i], span_hit[i]) {
                        let span = hi[i] - lo[i];
                        let len = t01[1] - t01[0];
                        let manual = limits.manual[i].map(|m| m[1] - m[0]);
                        if span > len + 1e-6 {
                            span_hit[i] = true;
                            let code = ["x_span", "y_span", "z_span", "a_span"][i];
                            o.groups.add(&spec(code, Sev::Limit, t), seg.mv as u64, Hit { line: seg.line, point: p, depth: span - len });
                        } else if manual.is_some_and(|m| span > m + 1e-6) {
                            span_hit[i] = true;
                            let code = ["x_span_manual", "y_span_manual", "z_span_manual", "a_span_manual"][i];
                            o.groups.add(&spec(code, Sev::Limit, t), seg.mv as u64, Hit { line: seg.line, point: p, depth: span - manual.unwrap() });
                        }
                    }
                }
            }
            if let Some(g) = limits.g54 {
                let v = [p.x, p.y, p.z, p.a];
                for i in 0..4 {
                    if let Some(t01) = limits.travel[i] {
                        let m = v[i] + g[i];
                        let code = ["x_limit", "y_limit", "z_limit", "a_limit"][i];
                        let d = (t01[0] - m).max(m - t01[1]);
                        if d > 1e-6 {
                            o.groups.add(&spec(code, Sev::Limit, t), seg.mv as u64, Hit { line: seg.line, point: p, depth: d });
                        } else if let Some(mn) = limits.manual[i] {
                            let dm = (mn[0] - m).max(m - mn[1]);
                            if dm > 1e-6 {
                                let code = ["x_manual_limit", "y_manual_limit", "z_manual_limit", "a_manual_limit"][i];
                                o.groups.add(&spec(code, Sev::Limit, t), seg.mv as u64, Hit { line: seg.line, point: p, depth: dm });
                            }
                        }
                    }
                }
            }
        }
        // a single move that winds more than one turn
        if (seg.to.a - seg.from.a).abs() > 360.0 + 1e-9 && !seg.arc {
            turns += 1;
        }
        // feed against the axis limits (a feed move only; mixed linear and A moves are counted, not judged)
        if !seg.rapid {
            if let Some(f) = seg.feed {
                let d = [seg.to.x - seg.from.x, seg.to.y - seg.from.y, seg.to.z - seg.from.z, seg.to.a - seg.from.a];
                let lin = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if d[3].abs() > 1e-9 && lin > 1e-9 {
                    // a combined move: F is the feed along X, Y, Z and A together, a degree as a millimetre (timed at the
                    // controller on 2026-12-26)
                    let whole = lin.hypot(d[3]);
                    mixed += 1;
                    let mut allowed = f64::INFINITY;
                    for i in 0..3 {
                        if let (Some(m), true) = (limits.feed[i], d[i].abs() > 1e-12) {
                            allowed = allowed.min(m * whole / d[i].abs());
                        }
                    }
                    if let Some(m) = limits.feed[3] {
                        allowed = allowed.min(m * whole / d[3].abs());
                    }
                    if f > allowed + 1e-6 {
                        o.groups.add(&spec("feed_over_limit", Sev::Process, t), seg.mv as u64, Hit { line: seg.line, point: seg.to, depth: f - allowed });
                    }
                } else if lin > 1e-9 {
                    let mut allowed = f64::INFINITY;
                    for i in 0..3 {
                        if let (Some(m), true) = (limits.feed[i], d[i].abs() > 1e-12) {
                            allowed = allowed.min(m * lin / d[i].abs());
                        }
                    }
                    if f > allowed + 1e-6 {
                        o.groups.add(&spec("feed_over_limit", Sev::Process, t), seg.mv as u64, Hit { line: seg.line, point: seg.to, depth: f - allowed });
                    }
                } else if d[3].abs() > 1e-9 {
                    if let Some(m) = limits.feed[3] {
                        if f > m + 1e-6 {
                            o.groups.add(&spec("feed_over_limit", Sev::Process, t), seg.mv as u64, Hit { line: seg.line, point: seg.to, depth: f - m });
                        }
                    }
                }
            }
        }
    }
    if mixed > 0 {
        o.notes.push(format!("{mixed} moves turn A and move X, Y or Z together: F is read as the feed along all of them together, a degree counted as a millimetre, as timed at the controller on 2026-12-26; the rate of every axis that follows from it is checked against its feed limit"));
    }
    if turns > 0 {
        o.notes.push(format!("{turns} moves turn A more than one turn (continuous rotation; not a finding, only a position outside the stated A range is)"));
    }
    if z_reach.is_some() {
        o.checked.push("Z travel at the stated stickout".into());
    }
    let _ = rotary;
    o
}
