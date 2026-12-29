//! The dialect tracer. Findings and moves follow the reference order.
use crate::arcs::{arc_points, r_center, ArcOut, PyErr, Res, RADIUS_TOL_MM, R_STEP_SLACK};
use crate::insight::{code_label, IndexSets, Units, INCH_MM};
use crate::out::Json;
use crate::parse::{parse_program, Block, Program};
use crate::pose::Pose;
use crate::profile::Profile;
use crate::pyfmt::{format_g, py_float_repr, py_repr_str};
use std::borrow::Cow;
use std::path::{Path, PathBuf};

const MAX_SUB_DEPTH: usize = 8;
const MAX_SUB_REPEAT: i64 = 100;
/// Work limits that stop runaway nesting. The reference would run for hours here.
const MAX_BLOCKS_RUN: u64 = 200_000_000;
const MAX_MOVES: u64 = 20_000_000;

/// (u, v, w, iu, iv) letters for G17, G18, G19.
const PLANE: [[u8; 5]; 3] = [*b"XYZIJ", *b"XZYIK", *b"YZXJK"];

fn ax(letter: u8) -> u8 {
    letter - b'X'
}

#[derive(Default)]
pub struct Words {
    v: [f64; 26],
    mask: u32,
}

impl Words {
    pub fn has(&self, l: u8) -> bool {
        self.mask & (1 << (l - b'A')) != 0
    }
    pub fn get(&self, l: u8) -> Option<f64> {
        if self.has(l) {
            Some(self.v[(l - b'A') as usize])
        } else {
            None
        }
    }
    fn val(&self, l: u8) -> f64 {
        self.v[(l - b'A') as usize]
    }
    fn set(&mut self, l: u8, value: f64) {
        self.v[(l - b'A') as usize] = value;
        self.mask |= 1 << (l - b'A');
    }
    fn any_linear(&self) -> bool {
        b"XYZA".iter().any(|l| self.has(*l))
    }
}

pub struct Issue {
    pub label: u32,
    pub line: u32,
    pub msg: Cow<'static, str>,
}

pub struct Label {
    pub name: String,
    pub json: String,
}

/// The travel of A in the controller since V6 (docs/axis-limits.json): a larger one froze its screen.
const A_TRAVEL: f64 = 36000.0;

pub struct Tracer<'a> {
    compat: bool,
    profile: &'a Profile,
    index: &'a IndexSets,
    pub issues: Vec<Issue>,
    pub moves: Json,
    pub move_count: u64,
    pub any_xyz: bool,
    n: u32,
    pub labels: Vec<Label>,
    pub label: usize,
    pub units: Option<Units>,
    absolute: Option<bool>,
    plane: Option<u8>,
    work: Option<u8>,
    feed_mode: Option<u8>,
    motion: Option<u8>,
    feed: Option<f64>,
    rpm: Option<f64>,
    spindle: bool,
    pub ended: bool,
    cycle: Option<u8>,
    retract: u8,
    cycle_r: Option<f64>,
    cycle_z: Option<f64>,
    cycle_q: Option<f64>,
    initial_z: Option<f64>,
    tool: Option<f64>,
    pub pos: Pose,
    g92: [f64; 4],
    /// False for an axis whose G92 offset could not be formed (pose unknown), D-010.
    g92_known: [bool; 4],
    /// A G92 offset is in force (D-019).
    g92_active: bool,
    plane_noted: [bool; 2],
    pub stopped: bool,
    pub stop_line: Option<u32>,
    pub last_position: Option<Pose>,
    seen_units: bool,
    seen_distance: bool,
    seen_plane: bool,
    seen_work: bool,
    seen_a_inch: bool,
    seen_a_far: bool,
    f_g28: bool,
    f_g53: bool,
    f_g92: bool,
    f_m98: bool,
    f_m99: bool,
    probe: Option<f64>,
    /// G54.1 or G210 on this line: both take their words themselves.
    f_g541: bool,
    f_g210: bool,
    blocks_run: u64,
    block_issues: usize,
    arc: ArcOut,
    scratch: Vec<Pose>,
}

/// `work` for G54.1: which one is said in the finding.
const EXTENDED: u8 = 154;

fn label_entry(name: &str) -> Label {
    let mut j = Json::default();
    j.string(name);
    Label {
        name: name.to_string(),
        json: String::from_utf8(j.buf).unwrap_or_default(),
    }
}

/// Python `Path(x).name` for a POSIX path.
pub fn posix_name(path: &str) -> String {
    path.split('/')
        .rfind(|c| !c.is_empty() && *c != ".")
        .unwrap_or("")
        .to_string()
}

impl<'a> Tracer<'a> {
    pub fn new(profile: &'a Profile, index: &'a IndexSets, label: &str, compat: bool) -> Self {
        Tracer {
            compat,
            profile,
            index,
            issues: Vec::new(),
            moves: Json::default(),
            move_count: 0,
            any_xyz: false,
            n: 0,
            labels: vec![label_entry(label)],
            label: 0,
            units: None,
            absolute: None,
            plane: None,
            work: None,
            feed_mode: None,
            motion: None,
            feed: None,
            rpm: None,
            spindle: false,
            ended: false,
            cycle: None,
            retract: 98,
            cycle_r: None,
            cycle_z: None,
            cycle_q: None,
            initial_z: None,
            tool: None,
            pos: Pose::default(),
            g92: [0.0; 4],
            g92_known: [true; 4],
            g92_active: false,
            plane_noted: [false; 2],
            stopped: false,
            stop_line: None,
            last_position: None,
            seen_units: false,
            seen_distance: false,
            seen_plane: false,
            seen_work: false,
            seen_a_inch: false,
            seen_a_far: false,
            f_g28: false,
            f_g53: false,
            f_g92: false,
            f_m98: false,
            f_m99: false,
            probe: None,
            f_g541: false,
            f_g210: false,
            blocks_run: 0,
            block_issues: 0,
            arc: ArcOut::default(),
            scratch: Vec::new(),
        }
    }

    /// Record a finding. The same finding on the same block is kept once (D-007).
    fn issue(&mut self, msg: impl Into<Cow<'static, str>>) {
        let msg: Cow<'static, str> = msg.into();
        let (label, line) = (self.label as u32, self.n);
        if !self.compat
            && self.issues[self.block_issues..]
                .iter()
                .any(|i| i.label == label && i.line == line && i.msg == msg)
        {
            return;
        }
        self.issues.push(Issue { label, line, msg });
    }

    fn stop(&mut self, msg: impl Into<Cow<'static, str>>) {
        let msg: Cow<'static, str> = msg.into();
        if msg.contains("trace stops") {
            self.issue(msg);
        } else {
            self.issue(format!("{msg}, trace stops"));
        }
        self.stopped = true;
        self.stop_line = Some(self.n);
        self.last_position = if self.pos.is_empty() {
            None
        } else {
            Some(self.pos)
        };
    }

    fn mm(&self, axis: u8, v: f64) -> f64 {
        if axis == 3 || self.units != Some(Units::Inch) {
            v
        } else {
            v * INCH_MM
        }
    }

    fn feed_mm(&self) -> Option<f64> {
        self.feed.map(|f| {
            // Under G93 F is one over minutes, which has no unit of length.
            if self.units == Some(Units::Inch) && self.feed_mode != Some(93) {
                f * INCH_MM
            } else {
                f
            }
        })
    }

    pub fn to_mm_pose(&self, p: &Pose) -> Pose {
        let mut out = Pose::default();
        for (a, v) in p.iter() {
            out.set(a, self.mm(a, v));
        }
        out
    }

    fn write_pose(&mut self, p: &Pose) {
        self.moves.byte(b'{');
        let mut first = true;
        for (a, v) in p.iter() {
            if !first {
                self.moves.byte(b',');
            }
            first = false;
            self.moves.byte(b'"');
            self.moves.byte(crate::pose::AX[a as usize] as u8);
            self.moves.raw("\":");
            let mmv = self.mm(a, v);
            self.moves.f64(mmv);
        }
        self.moves.byte(b'}');
    }

    fn begin_move(&mut self, rapid: bool) {
        if self.move_count > 0 {
            self.moves.byte(b',');
        }
        self.move_count += 1;
        self.moves.raw("{\"line\":");
        self.moves.uint(self.n as u64);
        self.moves.raw(",\"rapid\":");
        self.moves.boolean(rapid);
    }

    fn end_move_common(&mut self, feed: Option<f64>) {
        self.moves.raw(",\"feed\":");
        self.moves.opt_f64(feed);
        if feed.is_some() && self.feed_mode == Some(93) {
            self.moves.raw(",\"inverse\":true");
        }
        self.moves.raw(",\"file\":");
        let label = std::mem::take(&mut self.labels[self.label].json);
        self.moves.raw(&label);
        self.labels[self.label].json = label;
    }

    /// `path` carries (u, v, w, points) for arcs; `extra` is the trailing JSON member.
    fn record_move(
        &mut self,
        dest: &Pose,
        rapid: bool,
        path: Option<(u8, u8, u8)>,
        extra: Extra,
    ) -> Res<()> {
        if self.move_count >= MAX_MOVES {
            return Err(PyErr::other("too many moves for the review core"));
        }
        self.begin_move(rapid);
        self.moves.raw(",\"end\":");
        self.write_pose(dest);
        let feed = if rapid { None } else { self.feed_mm() };
        self.end_move_common(feed);
        if dest.has_xyz() {
            self.any_xyz = true;
        }
        if let Some((u, v, w)) = path {
            self.moves.raw(",\"path\":[");
            let pts = std::mem::take(&mut self.arc.path);
            for (k, (a, b, c)) in pts.iter().enumerate() {
                if k > 0 {
                    self.moves.byte(b',');
                }
                let mut pt = *dest;
                pt.set(u, *a);
                pt.set(v, *b);
                pt.set(w, *c);
                self.write_pose(&pt);
            }
            self.arc.path = pts;
            self.moves.byte(b']');
        }
        match extra {
            Extra::None => {}
            Extra::Frame(f) => {
                self.moves.raw(",\"frame\":");
                self.moves.string(f);
            }
            Extra::Arc {
                clockwise,
                plane,
                i,
                j,
                r,
                radius,
                sweep_deg,
            } => {
                self.moves.raw(",\"arc\":{\"clockwise\":");
                self.moves.boolean(clockwise);
                self.moves.raw(",\"plane\":\"G");
                self.moves.uint(plane as u64);
                self.moves.raw("\",\"i\":");
                self.moves.opt_f64(i);
                self.moves.raw(",\"j\":");
                self.moves.opt_f64(j);
                self.moves.raw(",\"r\":");
                self.moves.opt_f64(r);
                self.moves.raw(",\"radius\":");
                self.moves.f64(radius);
                self.moves.raw(",\"sweep_deg\":");
                self.moves.f64(sweep_deg);
                self.moves.byte(b'}');
            }
        }
        self.moves.byte(b'}');
        self.pos.update(dest);
        self.last_position = Some(self.pos);
        Ok(())
    }

    fn resolve_dest(&self, words: &Words) -> Res<Pose> {
        let mut dest = self.pos;
        for (a, l) in [(0u8, b'X'), (1, b'Y'), (2, b'Z'), (3, b'A')] {
            if !words.has(l) {
                continue;
            }
            let value = words.val(l);
            if self.absolute == Some(false) {
                match dest.get(a) {
                    None => {
                        return Err(PyErr::value(format!(
                            "incremental {} from unknown position",
                            l as char
                        )))
                    }
                    Some(cur) => dest.set(a, cur + value),
                }
            } else if self.compat {
                dest.set(a, value - self.g92[a as usize]);
            } else if self.g92_known[a as usize] {
                // G54 frame: program coordinate plus the G92 offset (D-010).
                dest.set(a, value + self.g92[a as usize]);
            } else {
                dest.remove(a);
            }
        }
        Ok(dest)
    }

    /// How much of F goes to X, Y and Z and how much to A when a line turns A. The controller reads F along all of
    /// them together, a degree as a millimetre. None: A stands still, or it cannot be told, and F counts as it is.
    fn feed_shares(&self, dest: &Pose) -> Option<(f64, f64)> {
        if self.units == Some(Units::Inch) {
            return None;
        }
        let mut d = [0.0; 4];
        for (a, to) in dest.iter() {
            d[a as usize] = to - self.pos.get(a)?;
        }
        let line = d[0].hypot(d[1]).hypot(d[2]);
        let turn = d[3].abs();
        let all = line.hypot(turn);
        (turn > 1e-9).then(|| (line / all, turn / all))
    }

    fn check_profile(&mut self, points: &[Pose], rapid: bool, plunging: bool, shares: Option<(f64, f64)>) {
        let prof = self.profile;
        let feed = self.feed_mm();
        if !rapid {
            let bad = !self.spindle || feed.is_none_or(|f| f == 0.0 || f <= 0.0);
            if bad && (self.cycle.is_none() || !self.compat) {
                self.issue("feed requires M3 and positive F");
            }
            // Without a limit of its own A counts like X and Y, as before.
            let (line, turn) = shares.filter(|_| prof.max_a_feed.is_some()).unwrap_or((1.0, 0.0));
            let slack = if turn > 0.0 { 1e-6 } else { 0.0 };
            for (limit, name, applies, share) in [
                (prof.max_feed, "max_feed_mm_min exceeded", true, line),
                (prof.max_plunge, "max_plunge_mm_min exceeded", plunging, line),
                (prof.max_a_feed, "max_a_feed_deg_min exceeded", turn > 0.0, turn),
            ] {
                if let (true, Some(f), Some(l)) = (applies, feed, limit) {
                    if f != 0.0 && self.feed_mode != Some(93) && f * share > l + slack {
                        self.issue(name);
                    }
                }
            }
        }
        let prev_z = self.pos.get(2).map(|z| self.mm(2, z));
        for point in points {
            if rapid {
                if let Some(clear) = prof.clear {
                    let z = point.get(2).map(|z| self.mm(2, z));
                    if z.is_some_and(|z| z < clear) {
                        self.issue("rapid below clearance (clearance_z_mm)");
                    }
                    if let (Some(pz), Some(_)) = (prev_z, z) {
                        if pz < clear {
                            let moved = [0u8, 1].iter().any(|&a| {
                                point.get(a).is_some_and(|v| {
                                    (self.mm(a, v) - self.mm(a, self.pos.get(a).unwrap_or(0.0)))
                                        .abs()
                                        > 1e-9
                                })
                            });
                            if moved {
                                self.issue("rapid below clearance (clearance_z_mm)");
                            }
                        }
                    }
                }
            }
            if let (true, Some(bounds)) = (matches!(self.work, None | Some(54)), prof.bounds) {
                for (a, name) in [
                    (
                        0u8,
                        "X outside tool-center bounds (g54_tool_center_bounds_mm)",
                    ),
                    (
                        1,
                        "Y outside tool-center bounds (g54_tool_center_bounds_mm)",
                    ),
                    (
                        2,
                        "Z outside tool-center bounds (g54_tool_center_bounds_mm)",
                    ),
                ] {
                    if let Some(v) = point.get(a) {
                        let v = self.mm(a, v);
                        let (lo, hi) = bounds[a as usize];
                        if !(lo <= v && v <= hi) {
                            self.issue(name);
                        }
                    }
                }
            }
            if let Some(lowest) = prof.lowest {
                let z = point.get(2).map(|z| self.mm(2, z)).unwrap_or(f64::INFINITY);
                if z < lowest {
                    self.issue("too deep (lowest_tip_z_mm)");
                }
            }
        }
    }

    fn linear_move(&mut self, dest: &Pose, rapid: bool) -> Res<()> {
        if dest.is_empty() {
            return Ok(());
        }
        let plunging = match dest.get(2) {
            Some(z) => z < self.pos.get(2).unwrap_or(f64::INFINITY),
            None => false,
        };
        let shares = self.feed_shares(dest);
        self.check_profile(std::slice::from_ref(dest), rapid, plunging, shares);
        self.record_move(dest, rapid, None, Extra::None)
    }

    fn arc_move(&mut self, words: &Words, dest: &Pose) -> Res<()> {
        let plane = self.plane.unwrap_or(17);
        if !self.compat && (plane == 18 || plane == 19) && !self.plane_noted[(plane - 18) as usize]
        {
            self.plane_noted[(plane - 18) as usize] = true;
            self.issue(if plane == 18 {
                "G18 arc direction follows the Fusion MASSO post; MASSO does not document it"
            } else {
                "G19 arc direction is not documented by MASSO"
            });
        }
        let [ul, vl, wl, iul, ivl] = if plane == 18 && !self.compat {
            // Right-handed plane: Z then X, offsets K then I (D-013).
            *b"ZXYKI"
        } else {
            PLANE[(plane - 17) as usize]
        };
        let (u, v, w) = (ax(ul), ax(vl), ax(wl));
        let (Some(pu), Some(pv), Some(pw)) = (self.pos.get(u), self.pos.get(v), self.pos.get(w))
        else {
            self.stop("arc from unknown position");
            return Ok(());
        };
        let start = (pu, pv);
        let end_u = dest.get(u).unwrap_or(pu);
        let end_v = dest.get(v).unwrap_or(pv);
        let helix_to = dest.get(w).unwrap_or(pw);
        let clockwise = self.motion == Some(2);
        let attempt: Res<Option<(f64, f64)>> = (|| {
            if words.has(b'R') && !words.has(iul) && !words.has(ivl) {
                if words.val(b'R') < 0.0 {
                    return Ok(None);
                }
                let (cx, cy) = r_center(start, (end_u, end_v), words.val(b'R'), clockwise)?;
                Ok(Some((cx - start.0, cy - start.1)))
            } else if words.has(iul) || words.has(ivl) {
                Ok(Some((
                    words.get(iul).unwrap_or(0.0),
                    words.get(ivl).unwrap_or(0.0),
                )))
            } else {
                Err(PyErr::other(
                    "arc requires relative center offsets or R, trace stops",
                ))
            }
        })();
        let (i_off, j_off) = match attempt {
            Ok(Some(c)) => c,
            Ok(None) => {
                self.stop("R-word negative radius locally unmodeled; MASSO documents sweeps of at most 90 degrees");
                return Ok(());
            }
            Err(e) if e.value => {
                self.stop(e.msg);
                return Ok(());
            }
            Err(e) if e.msg.ends_with("trace stops") => {
                self.stop(e.msg);
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let mut arc = std::mem::take(&mut self.arc);
        // The tolerance stays in program units, as in the reference (open question O-1).
        let tol = RADIUS_TOL_MM;
        let r = arc_points(
            start,
            (end_u, end_v),
            i_off,
            j_off,
            clockwise,
            pw,
            helix_to,
            tol,
            true,
            if self.compat {
                0.0
            } else if words.has(b'R') && !words.has(iul) && !words.has(ivl) {
                R_STEP_SLACK
            } else {
                1e-9
            },
            &mut arc,
        );
        self.arc = arc;
        match r {
            Ok(()) => {}
            Err(e) if e.value => {
                self.stop(e.msg);
                return Ok(());
            }
            Err(e) => return Err(e),
        }
        if !self.compat && self.units == Some(Units::Inch) {
            // The tolerance is 0.02 program units; in an inch program that is 0.508 mm.
            let cx = start.0 + i_off;
            let cy = start.1 + j_off;
            let r0 = (start.0 - cx).hypot(start.1 - cy);
            let r1 = (end_u - cx).hypot(end_v - cy);
            let diff_mm = (r0 - r1).abs() * INCH_MM;
            if diff_mm > RADIUS_TOL_MM {
                self.issue(format!(
                    "arc endpoint radii differ by {} mm",
                    format_g(diff_mm)
                ));
            }
        }
        let sweep = self.arc.sweep;
        if sweep.abs() < 1e-12 {
            self.stop("degenerate arc");
            return Ok(());
        }
        if words.has(b'R') && sweep.abs() > 90.0f64.to_radians() + 1e-6 {
            self.stop("R-word arc sweep exceeds MASSO 90 degree limit");
            return Ok(());
        }
        let mut pts = std::mem::take(&mut self.scratch);
        pts.clear();
        let mut plunging = false;
        for (a, b, c) in self.arc.extrema(self.compat) {
            let mut pt = self.pos;
            pt.set(u, *a);
            pt.set(v, *b);
            pt.set(w, *c);
            if *c < pw - 1e-12 {
                plunging = true;
            }
            pts.push(pt);
        }
        self.check_profile(&pts, false, plunging, None);
        self.scratch = pts;
        let mut dest_full = self.pos;
        dest_full.set(u, end_u);
        dest_full.set(v, end_v);
        dest_full.set(w, helix_to);
        for a in 0..4u8 {
            if let Some(val) = dest.get(a) {
                dest_full.set(a, val);
            }
        }
        // Lengths in the report are millimetres (D-012). The reference left i, j, r and
        // radius in program units and listed the K offset of G19 as j.
        let sc = if !self.compat && self.units == Some(Units::Inch) {
            INCH_MM
        } else {
            1.0
        };
        let (i_val, j_val) = if self.compat {
            (
                if plane != 19 { Some(i_off) } else { None },
                if plane != 18 { Some(j_off) } else { None },
            )
        } else {
            let off = |letter: u8| {
                if iul == letter {
                    Some(i_off)
                } else if ivl == letter {
                    Some(j_off)
                } else {
                    None
                }
            };
            (off(b'I'), off(b'J'))
        };
        let extra = Extra::Arc {
            clockwise,
            plane,
            i: i_val.map(|v| v * sc),
            j: j_val.map(|v| v * sc),
            r: words.get(b'R').map(|v| v * sc),
            radius: self.arc.radius * sc,
            sweep_deg: sweep.to_degrees(),
        };
        self.record_move(&dest_full, false, Some((u, v, w)), extra)
    }

    fn cycle_move(&mut self, words: &Words) -> Res<()> {
        if !self.compat && self.absolute == Some(false) && (words.has(b'Z') || words.has(b'R')) {
            // MASSO documents G91 only for programmed positions (D-017).
            self.stop(
                "G91 canned cycle Z and R reference is not documented by MASSO; hole depth unknown",
            );
            return Ok(());
        }
        let dest = self.resolve_dest(words)?;
        if words.has(b'R') {
            let r = words.val(b'R');
            self.cycle_r = if self.absolute == Some(false) {
                Some(self.pos.get(2).unwrap_or(0.0) + r)
            } else if self.compat {
                Some(r)
            } else if self.g92_known[2] {
                Some(r + self.g92[2])
            } else {
                None
            };
        }
        if words.has(b'Z') {
            let z = words.val(b'Z');
            self.cycle_z = if self.absolute == Some(false) {
                Some(self.pos.get(2).unwrap_or(0.0) + z)
            } else if self.compat {
                Some(z - self.g92[2])
            } else if self.g92_known[2] {
                Some(z + self.g92[2])
            } else {
                None
            };
        }
        if words.has(b'Q') {
            self.cycle_q = Some(words.val(b'Q'));
        }
        let repeats = match words.get(b'K') {
            Some(k) if k == k.trunc() && k > 0.0 => k as i64,
            _ => 1,
        };
        let (Some(cycle_z), Some(cycle_r)) = (self.cycle_z, self.cycle_r) else {
            self.stop("canned cycle requires R and Z");
            return Ok(());
        };
        if !dest.contains(0) && !dest.contains(1) && !self.pos.contains(0) {
            self.stop("canned cycle from unknown XY");
            return Ok(());
        }
        let mut xy = Pose::default();
        for a in 0..2u8 {
            if let Some(v) = dest.get(a) {
                xy.set(a, v);
            }
        }
        if xy.is_empty() && !(self.pos.contains(0) && self.pos.contains(1)) {
            self.stop("canned cycle from unknown XY");
            return Ok(());
        }
        let mut target = self.pos;
        target.update(&xy);
        if self.initial_z.is_none() {
            self.initial_z = Some(self.pos.get(2).unwrap_or(cycle_r));
        }
        for _ in 0..repeats {
            let mut rapid_xy = target;
            if let Some(z) = self.pos.get(2) {
                rapid_xy.set(2, z);
            }
            self.linear_move(&rapid_xy, true)?;
            let mut at_r = target;
            at_r.set(2, cycle_r);
            self.linear_move(&at_r, true)?;
            if self.cycle == Some(81) {
                let mut bottom = target;
                bottom.set(2, cycle_z);
                self.linear_move(&bottom, false)?;
            } else if self.cycle == Some(83) {
                let q = self.cycle_q;
                let q = match q {
                    Some(q) if q != 0.0 && q > 0.0 => q,
                    _ => {
                        self.stop("G83 requires positive Q peck depth");
                        return Ok(());
                    }
                };
                let mut depth = cycle_r;
                let direction: f64 = if cycle_z < cycle_r { -1.0 } else { 1.0 };
                let mut guard = 0;
                while (direction < 0.0 && depth > cycle_z + 1e-9)
                    || (direction > 0.0 && depth < cycle_z - 1e-9)
                {
                    guard += 1;
                    if guard > 1000 {
                        self.stop("G83 peck count exceeded");
                        return Ok(());
                    }
                    depth += direction * q;
                    if direction < 0.0 {
                        if cycle_z > depth {
                            depth = cycle_z;
                        }
                    } else if cycle_z < depth {
                        depth = cycle_z;
                    }
                    let mut peck = target;
                    peck.set(2, depth);
                    self.linear_move(&peck, false)?;
                    if (depth - cycle_z).abs() > 1e-9 {
                        let mut back = target;
                        back.set(2, cycle_r);
                        self.linear_move(&back, true)?;
                        self.linear_move(&peck, true)?;
                    }
                }
            }
            let retract_z = if self.retract == 99 {
                cycle_r
            } else {
                self.initial_z.unwrap_or(cycle_r)
            };
            let mut done = target;
            done.set(2, retract_z);
            self.linear_move(&done, true)?;
        }
        Ok(())
    }

    fn apply_g(&mut self, value: f64, raw: &str) {
        if value == 0.0 || value == 1.0 || value == 2.0 || value == 3.0 {
            self.motion = Some(value as u8);
            self.cycle = None;
            return;
        }
        if value == 17.0 || value == 18.0 || value == 19.0 {
            self.plane = Some(value as u8);
            return;
        }
        if value == 20.0 {
            self.switch_units(Units::Inch);
            return;
        }
        if value == 21.0 {
            self.switch_units(Units::Mm);
            return;
        }
        if value == 90.0 {
            self.absolute = Some(true);
            return;
        }
        if value == 91.0 {
            self.absolute = Some(false);
            return;
        }
        if (54.0..=59.0).contains(&value) && value == value.trunc() {
            self.work = Some(value as u8);
            let msg = match value as u8 {
                55 => "G55 work offset recorded; G54 bounds are not applied",
                56 => "G56 work offset recorded; G54 bounds are not applied",
                57 => "G57 work offset recorded; G54 bounds are not applied",
                58 => "G58 work offset recorded; G54 bounds are not applied",
                59 => "G59 work offset recorded; G54 bounds are not applied",
                _ => return,
            };
            self.issue(msg);
            return;
        }
        if value == 93.0 {
            self.feed_mode = Some(93);
            self.issue("G93 inverse time recorded; feed is not mm/min");
            return;
        }
        if value == 94.0 {
            self.feed_mode = Some(94);
            return;
        }
        if value == 98.0 {
            self.retract = 98;
            return;
        }
        if value == 99.0 {
            self.retract = 99;
            return;
        }
        if value == 40.0 {
            return;
        }
        if value == 80.0 {
            self.cycle = None;
            return;
        }
        if value == 81.0 || value == 83.0 {
            self.cycle = Some(value as u8);
            self.motion = None;
            return;
        }
        if value == 4.0 {
            return;
        }
        if value == 28.0 {
            self.issue("G28 machine home recorded; home pose unknown");
            self.f_g28 = true;
            return;
        }
        if value == 53.0 {
            self.f_g53 = true;
            return;
        }
        if value == 92.0 {
            self.f_g92 = true;
            return;
        }
        if (value - 92.1).abs() < 1e-9 && !self.compat {
            self.g92 = [0.0; 4];
            self.g92_known = [true; 4];
            self.g92_active = false;
            self.issue("G92.1 cancels the temporary offset");
            return;
        }
        if value == 38.2 || value == 38.6 {
            self.probe = Some(value);
            return;
        }
        if value == 210.0 || value == 38.3 || value == 38.4 || value == 38.5 {
            let label = code_label(b'G', raw, value);
            if !self.profile.v6 {
                self.stop(format!("unsupported {label} (new in V6 software, which the machine profile does not state)"));
            } else if value == 210.0 {
                self.f_g210 = true;
            } else {
                // Its target is in machine coordinates, so it is no move in the frame of the program.
                self.stop(format!("{label} probe contact position unknown"));
            }
            return;
        }
        if value == 54.1 && self.profile.v6 {
            self.f_g541 = true;
            return;
        }
        if value == 10.0 || value == 41.0 || value == 42.0 || value == 73.0 || value == 82.0 {
            let label = code_label(b'G', raw, value);
            self.stop(format!("unsupported {label}"));
            return;
        }
        if value == 49.0 {
            self.issue("G49 unlisted in local snapshot; tool-length cancel recorded");
            return;
        }
        if value == 43.0 {
            self.issue(
                "G43 unlisted in local snapshot; tool length offset not applied, programmed Z kept",
            );
            return;
        }
        if value == 64.0 {
            self.issue("G64 unlisted in local snapshot; path blending not modeled");
            return;
        }
        if (value - 91.1).abs() < 1e-9 {
            self.issue("G91.1 unlisted in local snapshot; local arcs already use relative IJK");
            return;
        }
        let label = code_label(b'G', raw, value);
        let klass = self.index.classify(&label);
        self.stop(format!("unsupported {label} ({klass})"));
    }

    /// G210 of V6: probe a grid, turn a saved surface map on, or off.
    fn surface_map(&mut self, words: &Words, count: usize) {
        let p = words.get(b'P').unwrap_or(0.0);
        let alone = count == 1 + usize::from(words.has(b'P'));
        if p < 0.0 || p > 999.0 || p != p.trunc() {
            self.stop("G210 map number must be 0 to 999");
        } else if alone && p > 0.0 {
            self.issue(format!("G210 turns surface map {p} on; Z follows a map that is not known here"));
        } else if !alone && p > 0.0 && b"XYZIJKDSVF".iter().all(|w| words.has(*w)) && count == 12 {
            self.stop("G210 surface probing is not modeled");
        } else if !alone {
            self.stop("G210 needs P alone, or P X Y Z I J K D S V F and nothing else on the line");
        }
    }

    /// G54.1 P1 to P100. False when the trace stops.
    fn extended_offset(&mut self, words: &Words, m_list: &[f64]) -> bool {
        match words.get(b'P') {
            Some(p) if (1.0..=100.0).contains(&p) && p == p.trunc() && !m_list.contains(&98.0) => {
                self.work = Some(EXTENDED);
                self.issue(format!("G54.1 P{p} work offset recorded; G54 bounds are not applied"));
                true
            }
            _ => {
                self.stop("G54.1 needs its own P1 to P100");
                false
            }
        }
    }

    /// On V6 the A axis of the workshop counts as a line in mm, 360 mm a turn, so an inch program may turn it 25.4 times.
    fn turned_a(&mut self, words: &Words) {
        if self.profile.v6 && !self.seen_a_inch && self.units == Some(Units::Inch) && words.has(b'A') {
            self.issue("A in an inch program: the controller has A in mm, 1 mm for 1 degree, and may turn it 25.4 times as far. Use G21");
            self.seen_a_inch = true;
        }
    }

    /// G20/G21. Poses are kept in the units in force, so a change converts them (D-004).
    fn switch_units(&mut self, new: Units) {
        let old = self.units;
        self.units = Some(new);
        let Some(old) = old else { return };
        if self.compat {
            return;
        }
        if old == new {
            return;
        }
        let k = if new == Units::Inch {
            1.0 / INCH_MM
        } else {
            INCH_MM
        };
        let conv = |p: &mut Pose| {
            for a in 0..3u8 {
                if let Some(v) = p.get(a) {
                    p.set(a, v * k);
                }
            }
        };
        let known = !self.pos.is_empty();
        conv(&mut self.pos);
        if let Some(p) = self.last_position.as_mut() {
            conv(p);
        }
        for g in self.g92.iter_mut().take(3) {
            *g *= k;
        }
        for v in [
            &mut self.cycle_r,
            &mut self.cycle_z,
            &mut self.cycle_q,
            &mut self.initial_z,
        ] {
            if let Some(x) = v.as_mut() {
                *x *= k;
            }
        }
        if known {
            self.issue(if new == Units::Inch {
                "G20 changes units after motion; known pose converted to inch"
            } else {
                "G21 changes units after motion; known pose converted to mm"
            });
        }
    }

    fn apply_m(&mut self, value: f64, words: &Words) {
        let is_int = value == value.trunc();
        let code = if is_int { Some(value as i64) } else { None };
        match code {
            Some(3) => {
                self.spindle = true;
                return;
            }
            Some(5) => {
                self.spindle = false;
                return;
            }
            Some(0) => {
                self.issue("M00 pause recorded; operator Cycle Start is not authorized here");
                return;
            }
            Some(1) => {
                self.issue("M01 pause recorded; operator Cycle Start is not authorized here");
                return;
            }
            Some(8) | Some(9) => return,
            Some(6) => {
                match words.get(b'T').or(self.tool) {
                    None => self.issue("M06 without a preceding or same-block T word"),
                    Some(t) => {
                        self.tool = Some(t);
                        self.issue(format!(
                            "M06 tool change to T{}; length offset and installed tool unverified",
                            format_g(t)
                        ));
                    }
                }
                return;
            }
            Some(2) | Some(30) => {
                if self.spindle {
                    self.issue("spindle still commanded on");
                }
                if self.g92_active {
                    self.issue(
                        "G92 offset still active at program end; MASSO keeps it until G92.1",
                    );
                }
                self.ended = true;
                return;
            }
            Some(99) => {
                self.f_m99 = true;
                return;
            }
            Some(98) => {
                self.f_m98 = true;
                return;
            }
            _ => {}
        }
        let shown = match code {
            Some(c) => c.to_string(),
            None => py_float_repr(value),
        };
        self.stop(format!("unsupported M{shown}"));
    }

    fn set_label(&mut self, name: &str) -> usize {
        if let Some(i) = self.labels.iter().position(|l| l.name == name) {
            return i;
        }
        self.labels.push(label_entry(name));
        self.labels.len() - 1
    }

    fn follow_sub(&mut self, words: &Words, source_dir: &Option<PathBuf>, depth: usize) -> Res<()> {
        let Some(p) = words.get(b'P') else {
            self.stop("M98 requires P subprogram number");
            return Ok(());
        };
        if depth >= MAX_SUB_DEPTH {
            self.stop("subprogram depth exceeded");
            return Ok(());
        }
        let Some(dir) = source_dir else {
            self.stop("M98 subprogram not followed; sibling file context missing");
            return Ok(());
        };
        if p != p.trunc() {
            self.stop("M98 P must be an integer filename");
            return Ok(());
        }
        let number = p as i64;
        let repeats = words.get(b'L').map(|l| l as i64).unwrap_or(1);
        if !(1..=MAX_SUB_REPEAT).contains(&repeats) {
            self.stop("M98 L repeat out of local range");
            return Ok(());
        }
        let mut candidate: Option<(PathBuf, String)> = None;
        for name in [
            format!("{number}.nc"),
            format!("{number}.NC"),
            format!("{number}.cnc"),
        ] {
            let path = dir.join(&name);
            if let Ok(meta) = std::fs::symlink_metadata(&path) {
                if meta.file_type().is_file() {
                    candidate = Some((path, name));
                    break;
                }
            }
        }
        let Some((path, name)) = candidate else {
            self.stop(format!("M98 P{number} sibling file missing"));
            return Ok(());
        };
        let bytes = std::fs::read(&path).map_err(|e| PyErr::other(e.to_string()))?;
        let body = bytes
            .strip_prefix(&[0xef, 0xbb, 0xbf][..])
            .unwrap_or(&bytes);
        let text = std::str::from_utf8(body).map_err(|e| {
            if self.compat {
                PyErr::other(format!("'utf-8' codec can't decode: {e}"))
            } else {
                PyErr::other(format!(
                    "subprogram {name} (M98 P{number}) is not valid UTF-8: invalid byte at offset {}",
                    e.valid_up_to()
                ))
            }
        })?;
        let sub = parse_program(text, self.compat).map_err(PyErr::other)?;
        let parent = Some(
            path.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| dir.clone()),
        );
        let saved = self.label;
        for _ in 0..repeats {
            self.label = self.set_label(&name);
            let ended_before = self.ended;
            self.ended = false;
            self.f_m99 = false;
            let outer = self.block_issues;
            self.run_lines(&sub, &parent, depth + 1, true)?;
            self.block_issues = outer;
            if self.stopped {
                self.label = saved;
                return Ok(());
            }
            if !self.f_m99 && !self.ended {
                self.issue(format!("{name} ended without M99"));
            }
            self.ended = ended_before;
            self.f_m99 = false;
        }
        self.label = saved;
        Ok(())
    }

    fn run_block(
        &mut self,
        prog: &Program,
        block: &Block,
        source_dir: &Option<PathBuf>,
        depth: usize,
        sub: bool,
    ) -> Res<()> {
        if block.nested() {
            self.block_issues = self.issues.len();
            self.issue("nested parentheses are not allowed by MASSO");
        }
        if block.percent() || block.msg() || (block.empty() && !block.has_leftover()) {
            return Ok(());
        }
        self.blocks_run += 1;
        if !block.nested() {
            self.block_issues = self.issues.len();
        }
        if self.blocks_run > MAX_BLOCKS_RUN {
            return Err(PyErr::other("too many blocks for the review core"));
        }
        if self.ended && !sub {
            self.issue("content after program end");
            self.stopped = true;
            return Ok(());
        }
        if block.has_leftover() {
            let text = py_repr_str(prog.leftover(block));
            self.stop(format!("unparsed syntax {text}"));
            return Ok(());
        }
        let mut words = Words::default();
        let mut g_list: Vec<(f64, usize)> = Vec::new();
        let mut m_list: Vec<f64> = Vec::new();
        self.f_g28 = false;
        self.f_g53 = false;
        self.f_g92 = false;
        self.f_m98 = false;
        self.f_m99 = false;
        self.probe = None;
        self.f_g541 = false;
        self.f_g210 = false;
        let bw = prog.block_words(block);
        let grid = self.profile.v6 && bw.iter().any(|w| w.letter == b'G' && w.value == 210.0);
        for (k, w) in bw.iter().enumerate() {
            if !w.value.is_finite() || w.len > 14 {
                self.stop("invalid number");
                return Ok(());
            }
            match w.letter {
                b'G' => {
                    g_list.push((w.value, k));
                    continue;
                }
                b'M' => {
                    m_list.push(w.value);
                    continue;
                }
                _ => {}
            }
            if !b"XYZAFSIJKRPQHLT".contains(&w.letter) && !(grid && b"DV".contains(&w.letter)) {
                self.stop(format!("unsupported {}", w.letter as char));
                return Ok(());
            }
            if words.has(w.letter) {
                self.stop(format!("duplicate/conflicting {}", w.letter as char));
                return Ok(());
            }
            words.set(w.letter, w.value);
        }
        let motions = g_list
            .iter()
            .filter(|(v, _)| *v == 0.0 || *v == 1.0 || *v == 2.0 || *v == 3.0)
            .count();
        if motions > 1 {
            self.stop("duplicate/conflicting motion");
            return Ok(());
        }
        if m_list.len() > 1 {
            self.stop("duplicate/conflicting M");
            return Ok(());
        }
        for (value, k) in &g_list {
            self.apply_g(*value, prog.raw(&bw[*k]));
            if self.stopped {
                return Ok(());
            }
        }
        if self.f_g210 {
            // X, Y, Z, S and V are words of G210 here: no move and no spindle speed.
            self.surface_map(&words, bw.len());
            return Ok(());
        }
        if self.f_g541 && !self.extended_offset(&words, &m_list) {
            return Ok(());
        }
        if let Some(t) = words.get(b'T') {
            self.tool = Some(t);
        }
        if let Some(f) = words.get(b'F') {
            if f <= 0.0 {
                self.issue("nonpositive feed");
            }
            self.feed = Some(f);
        }
        if let Some(s) = words.get(b'S') {
            if s < 0.0 || (s > 0.0 && s != s.trunc()) {
                self.issue("invalid RPM");
            }
            self.rpm = Some(s);
        }
        if let Some(m) = m_list.first() {
            self.apply_m(*m, &words);
            if self.stopped {
                return Ok(());
            }
        }
        if self.spindle {
            match self.rpm {
                None => self.issue("missing spindle speed"),
                Some(0.0) => self.issue("spindle commanded on with S0"),
                Some(r) => {
                    if let Some((lo, hi)) = self.profile.rpm {
                        if !(lo <= r && r <= hi) {
                            self.issue("RPM outside setup");
                        }
                    }
                }
            }
        }
        if self.f_m99 {
            if !sub {
                self.issue("M99 in the main program recorded; rewind is not simulated");
                self.ended = true;
            }
            return Ok(());
        }
        if self.f_m98 {
            return self.follow_sub(&words, source_dir, depth);
        }
        if let Some(p) = self.probe {
            let name = if p == 38.2 { "38.2" } else { "38.6" };
            self.issue(format!(
                "G{name} probe recorded; contact position unknown, programmed target kept as search limit"
            ));
            let dest = if words.any_linear() {
                self.resolve_dest(&words)?
            } else {
                self.pos
            };
            if !dest.is_empty() {
                self.record_move(&dest, false, None, Extra::None)?;
            }
            self.stop(format!("G{name} probe hit pose unknown"));
            return Ok(());
        }
        if self.f_g92 {
            if self.pos.is_empty() {
                self.stop("G92 from unknown position");
                return Ok(());
            }
            let mut unknown: Vec<char> = Vec::new();
            for (a, l) in [(0u8, b'X'), (1, b'Y'), (2, b'Z'), (3, b'A')] {
                if let Some(w) = words.get(l) {
                    if self.compat {
                        self.g92[a as usize] =
                            self.pos.get(a).unwrap_or(0.0) + self.g92[a as usize] - w;
                        self.pos.set(a, w);
                    } else if let Some(p) = self.pos.get(a) {
                        // The pose stays in the G54 frame; the offset maps the new
                        // program coordinate onto it (D-010).
                        self.g92[a as usize] = p - w;
                        self.g92_known[a as usize] = true;
                    } else {
                        self.g92_known[a as usize] = false;
                        unknown.push(l as char);
                    }
                }
            }
            if !unknown.is_empty() {
                let list: String = unknown.iter().collect();
                self.issue(format!(
                    "G92 {list} from unknown position; offset not invented, axis unknown until it is established"
                ));
            }
            if !self.compat {
                self.g92_active = true;
            }
            self.issue("G92 temporary offset applied to the known pose");
            return Ok(());
        }
        let axes_present = words.any_linear();
        if !self.compat && self.absolute != Some(false) && !self.f_g53 {
            let mut lost = String::new();
            for (a, l) in [(0usize, 'X'), (1, 'Y'), (2, 'Z'), (3, 'A')] {
                if words.has(l as u8) && !self.g92_known[a] {
                    lost.push(l);
                }
            }
            if !lost.is_empty() {
                self.issue(format!(
                    "G92 offset of {lost} unknown; absolute {lost} not placed in the G54 frame"
                ));
            }
        }
        self.turned_a(&words);
        if self.f_g53 {
            self.issue("G53 machine coordinates recorded; work transform unknown");
            let mut dest = Pose::default();
            for (a, l) in [(0u8, b'X'), (1, b'Y'), (2, b'Z'), (3, b'A')] {
                if let Some(w) = words.get(l) {
                    dest.set(a, w);
                    self.pos.remove(a);
                }
            }
            if !dest.is_empty() {
                self.begin_move(true);
                self.moves.raw(",\"end\":{},\"machine\":");
                self.write_pose(&dest);
                self.end_move_common(None);
                self.moves.raw(",\"frame\":\"G53\"}");
            }
            return Ok(());
        }
        if self.f_g28 {
            if axes_present {
                match self.resolve_dest(&words) {
                    Ok(dest) => {
                        self.record_move(&dest, true, None, Extra::Frame("G28-intermediate"))?
                    }
                    Err(e) if e.value => {
                        self.issue(format!("{}; G28 intermediate pose incomplete", e.msg))
                    }
                    Err(e) => return Err(e),
                }
            }
            let mut any = false;
            for (a, l) in [(0u8, b'X'), (1, b'Y'), (2, b'Z'), (3, b'A')] {
                if words.has(l) {
                    any = true;
                    self.pos.remove(a);
                }
            }
            if !any {
                for a in 0..4u8 {
                    self.pos.remove(a);
                }
            }
            self.issue("G28 home pose unknown; later absolute words can re-establish axes");
            return Ok(());
        }
        if self.cycle.is_some() && (axes_present || words.has(b'R') || words.has(b'Z')) {
            match self.cycle_move(&words) {
                Ok(()) => {}
                Err(e) if e.value => self.stop(e.msg),
                Err(e) => return Err(e),
            }
            return Ok(());
        }
        if !axes_present && !b"IJKR".iter().any(|l| words.has(*l)) {
            return Ok(());
        }
        if self.units.is_none() && !self.seen_units {
            self.issue("units unset before motion; G20/G21 missing");
            self.seen_units = true;
        }
        if self.absolute.is_none() && !self.seen_distance {
            self.issue("G90/G91 unset before motion");
            self.seen_distance = true;
        }
        if self.plane.is_none() && !self.seen_plane {
            self.issue("G17/G18/G19 unset before motion");
            self.seen_plane = true;
        }
        if self.work.is_none() && !self.seen_work {
            self.issue("work offset unset before motion");
            self.seen_work = true;
        }
        if self.motion.is_none() && self.cycle.is_none() {
            self.stop("explicit initial motion missing");
            return Ok(());
        }
        let dest = match self.resolve_dest(&words) {
            Ok(d) => d,
            Err(e) if e.value => {
                self.stop(e.msg);
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        if let Some(a) = dest.get(3).filter(|a| self.profile.v6 && !self.seen_a_far && a.abs() > A_TRAVEL) {
            self.issue(format!("A {a} is outside the A travel of the controller, -{A_TRAVEL} to {A_TRAVEL}; the A work offset is not counted"));
            self.seen_a_far = true;
        }
        if matches!(self.motion, Some(2) | Some(3)) {
            return self.arc_move(&words, &dest);
        }
        let rapid = self.motion == Some(0);
        self.linear_move(&dest, rapid)
    }

    pub fn run_lines(
        &mut self,
        prog: &Program,
        source_dir: &Option<PathBuf>,
        depth: usize,
        sub: bool,
    ) -> Res<()> {
        for (idx, block) in prog.blocks.iter().enumerate() {
            if self.stopped {
                return Ok(());
            }
            self.n = idx as u32 + 1;
            self.run_block(prog, block, source_dir, depth, sub)?;
            if self.ended && !sub {
                for (j, later) in prog.blocks.iter().enumerate().skip(idx + 1) {
                    if later.blank() {
                        continue;
                    }
                    self.n = j as u32 + 1;
                    self.issue("content after M30");
                    break;
                }
                return Ok(());
            }
        }
        Ok(())
    }
}

pub enum Extra {
    None,
    Frame(&'static str),
    Arc {
        clockwise: bool,
        plane: u8,
        i: Option<f64>,
        j: Option<f64>,
        r: Option<f64>,
        radius: f64,
        sweep_deg: f64,
    },
}
