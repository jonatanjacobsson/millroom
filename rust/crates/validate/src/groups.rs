//! Findings grouped by code and tool, with exact counts and line ranges. Nothing is sampled.
use crate::trace::{Lines, P};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Sev {
    Collision,
    Margin,
    Limit,
    Process,
}

impl Sev {
    pub fn name(self) -> &'static str {
        match self {
            Sev::Collision => "collision",
            Sev::Margin => "margin",
            Sev::Limit => "limit",
            Sev::Process => "process",
        }
    }
}

#[derive(Clone)]
pub struct Hit {
    pub line: u32,
    pub point: P,
    pub depth: f64,
}

pub struct Group {
    pub code: String,
    pub sev: Sev,
    pub part: Option<&'static str>,
    pub target: Option<String>,
    pub estimated: bool,
    pub tool: u32,
    pub count: u64,
    pub lines: Vec<[u32; 2]>,
    pub first: Hit,
    pub worst: Hit,
    last_move: u64,
}

#[derive(Default)]
pub struct Groups {
    map: BTreeMap<(String, u32), usize>,
    list: Vec<Group>,
    /// Group last used per hash of its key: a long contact hits the same few groups millions of times.
    recent: Vec<usize>,
}

const RECENT: usize = 1024;

impl Group {
    fn is(&self, s: &Spec) -> bool {
        self.code == s.code && self.tool == s.tool && self.sev == s.sev && self.target.as_deref().unwrap_or("") == s.target.unwrap_or("")
    }
}

pub struct Spec<'a> {
    pub code: &'a str,
    pub sev: Sev,
    pub part: Option<&'static str>,
    pub target: Option<&'a str>,
    pub estimated: bool,
    pub tool: u32,
}

impl Groups {
    /// Record one hit of a move (`move_id` counts a move once however many poses hit).
    pub fn add(&mut self, s: &Spec, move_id: u64, hit: Hit) {
        let slot = self.slot(s);
        let known = self.recent.get(slot).and_then(|i| self.list.get(*i)).is_some_and(|g| g.is(s));
        if !known {
            let list = &mut self.list;
            let at = *self.map.entry((format!("{}|{}|{}", s.code, s.target.unwrap_or(""), s.sev.name()), s.tool)).or_insert_with(|| {
                list.push(Group {
                    code: s.code.to_string(),
                    sev: s.sev,
                    part: s.part,
                    target: s.target.map(str::to_string),
                    estimated: s.estimated,
                    tool: s.tool,
                    count: 0,
                    lines: vec![],
                    first: hit.clone(),
                    worst: hit.clone(),
                    last_move: u64::MAX,
                });
                list.len() - 1
            });
            self.recent.resize(RECENT, usize::MAX);
            self.recent[slot] = at;
        }
        let g = &mut self.list[self.recent[slot]];
        if g.last_move != move_id {
            g.last_move = move_id;
            g.count += 1;
            match g.lines.last_mut() {
                Some(r) if hit.line >= r[0] && hit.line <= r[1] + 1 => r[1] = r[1].max(hit.line),
                _ => g.lines.push([hit.line, hit.line]),
            }
        }
        if hit.depth > g.worst.depth {
            g.worst = hit;
        }
    }

    fn slot(&self, s: &Spec) -> usize {
        let bytes = s.code.bytes().chain(s.target.unwrap_or("").bytes()).chain([s.sev as u8, s.tool as u8]);
        bytes.fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) as usize % RECENT
    }

    /// Put a source line into an existing group as its first line (the line a person has to fix, for
    /// example the T word of an undefined tool). Without such a group one is made.
    pub fn prepend_line(&mut self, s: &Spec, hit: Hit) {
        let key = (format!("{}|{}|{}", s.code, s.target.unwrap_or(""), s.sev.name()), s.tool);
        let Some(at) = self.map.get(&key) else {
            self.add(s, u64::MAX - hit.line as u64, hit);
            return;
        };
        let g = &mut self.list[*at];
        g.lines.push([hit.line, hit.line]);
        if hit.line <= g.first.line {
            g.first = hit.clone();
            g.worst = hit;
        }
    }

    /// Add the groups of another walk (different codes; a shared key keeps both counts).
    pub fn merge(&mut self, other: Groups) {
        let mut list: Vec<Option<Group>> = other.list.into_iter().map(Some).collect();
        for (k, at) in other.map {
            self.list.push(list[at].take().unwrap());
            self.map.insert(k, self.list.len() - 1);
        }
        self.recent.clear();
    }

    /// Add what the next part of the same walk found. A move lies in one part only.
    pub fn append(&mut self, other: Groups) {
        let mut list: Vec<Option<Group>> = other.list.into_iter().map(Some).collect();
        for (k, at) in other.map {
            let g = list[at].take().unwrap();
            let Some(own) = self.map.get(&k) else {
                self.list.push(g);
                self.map.insert(k, self.list.len() - 1);
                continue;
            };
            let own = &mut self.list[*own];
            own.count += g.count;
            own.lines.extend(g.lines);
            own.last_move = g.last_move;
            if g.worst.depth > own.worst.depth {
                own.worst = g.worst;
            }
        }
    }

    pub fn finish(self) -> Vec<Group> {
        let mut list: Vec<Option<Group>> = self.list.into_iter().map(Some).collect();
        let mut v: Vec<Group> = self.map.into_values().map(|at| list[at].take().unwrap()).collect();
        for g in &mut v {
            // moves may revisit lines (subprograms, loops): sort and merge the ranges
            g.lines.sort_unstable();
            let mut m: Vec<[u32; 2]> = Vec::with_capacity(g.lines.len());
            for r in g.lines.drain(..) {
                match m.last_mut() {
                    Some(l) if r[0] <= l[1] + 1 => l[1] = l[1].max(r[1]),
                    _ => m.push(r),
                }
            }
            g.lines = m;
        }
        v.sort_by(|a, b| (a.sev, a.first.line, &a.code).cmp(&(b.sev, b.first.line, &b.code)));
        v
    }
}

fn pt(p: &P) -> Value {
    json!([r6(p.x), r6(p.y), r6(p.z), r6(p.a)])
}

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

pub fn fix(g: &Group) -> Value {
    let depth = g.worst.depth;
    let (action, value, unit, user, text): (&str, Option<f64>, &str, bool, String) = match g.code.as_str() {
        "flute_stock_rapid" => ("retract_before_rapid", None, "", false, "Retract above the stock before the rapid move, or make the move a feed move.".into()),
        c if c.starts_with("flute_") && c.ends_with("_fixture") => ("avoid_region", None, "", true, "The cutter reaches a fixture: keep the toolpath out of that region or move the fixture.".into()),
        c if c.ends_with("_table") => ("ask_breakthrough", None, "", true, "The tool goes below the table: state breakthrough_allowance_mm for a through cut or raise the depth.".into()),
        "z_plate_stock" | "z_plate_fixture" => ("raise_plate", None, "", true, "The Z plate (fixed height above the table) reaches this part: raise the plate (plate_height_mm), use a lower part, or avoid the region.".into()),
        c if c.ends_with("_fixture") || c.ends_with("_protected") => ("move_fixture", None, "", true, "This part of the tool assembly reaches a fixture: move the fixture, use a longer tool or avoid the region.".into()),
        "undercut_lift" => ("exit_sideways", None, "", false, "The cutter is wider at the bottom than the opening above it and cannot be lifted here. Move out through the edge of the board, or back to the hole it came down in, before going up.".into()),
        "bearing_stock" => ("rough_first", None, "", false, "The bearing at the tip does not cut: cut the outline with a straight cutter first, at least as deep as the bearing goes.".into()),
        "neck_stock" => ("slot_first", None, "", false, "The neck above the head does not cut: mill a straight slot along the same path first, wider than the neck.".into()),
        c if c.ends_with("_stock") => ("increase_stickout", Some(((depth + 1.0) * 10.0).ceil() / 10.0), "mm", true, "The shank or router reaches the remaining stock: a longer stickout or a longer tool keeps it clear; or reduce the depth.".into()),
        "plunge_too_deep" => ("ramp_entry", None, "", false, "A tool that does not cut at its centre must ramp into the stock (at most 0.125 mm of drop per mm of run, about 7 degrees) instead of dropping in; or pick a centre-cutting tool.".into()),
        "engagement_over_flute" => ("longer_tool", None, "", true, "The cut is deeper than the flute: use a tool with a longer flute or cut shallower.".into()),
        "feed_over_limit" => ("reduce_feed", None, "", false, "Reduce the feed to the axis limit.".into()),
        c if c.ends_with("_manual_limit") || c.ends_with("_span_manual") => ("avoid_region", None, "", true, "Past the travel the manual states (X 1222 mm) but inside the 1250 mm set in the controller: the owner decides which one is true.".into()),
        c if c.ends_with("_limit") || c.starts_with("z_travel") => ("avoid_region", None, "", true, "The program goes past a travel limit: move the work offset or the part, or change the stickout.".into()),
        c if c.ends_with("_span") => ("avoid_region", None, "", true, "The program moves farther on this axis than the machine travels, whatever the work offset is.".into()),
        "tool_undefined" => ("define_tool", None, "", true, "Define the tool number in the job (diameter, flute, stickout).".into()),
        "spindle_off_in_cut" => ("none", None, "", false, "Start the spindle before the cut.".into()),
        _ => ("none", None, "", true, "Decide how to change the program or the setup.".into()),
    };
    json!({"action": action, "value": value, "unit": unit, "needs_user": user, "text": text})
}

pub fn to_json(g: &Group, id: usize, source: &str, lines: &Lines) -> Value {
    let nc = |h: &Hit| lines.text(source, h.line).to_string();
    json!({
        "id": format!("g{}", id + 1),
        "kind": g.sev.name(),
        "code": g.code,
        "severity": g.sev.name(),
        "part": g.part,
        "target": g.target,
        "estimated": g.estimated,
        "count": g.count,
        "unit": "moves",
        "lines": g.lines,
        "tool": g.tool,
        "worst": {"line": g.worst.line, "nc": nc(&g.worst), "point": pt(&g.worst.point), "depth_mm": r6(g.worst.depth)},
        "first": {"line": g.first.line, "nc": nc(&g.first), "point": pt(&g.first.point)},
        "fix": fix(g),
    })
}
