//! Whole-file scan: codes, tools, feeds, extents. Reads the program even when the tracer stops.
use crate::arcs::{arc_points, r_center, ArcOut, PyErr, Res, RADIUS_TOL_MM, R_STEP_SLACK};
use crate::parse::Program;
use crate::pyfmt::{int_02d, py_repr_str};
use serde_json::Value;
use std::collections::HashSet;

pub const INCH_MM: f64 = 25.4;

const MODELED_G: [f64; 31] = [
    0.0, 1.0, 2.0, 3.0, 4.0, 17.0, 18.0, 19.0, 20.0, 21.0, 28.0, 40.0, 53.0, 54.0, 55.0, 56.0,
    57.0, 58.0, 59.0, 80.0, 81.0, 83.0, 90.0, 91.0, 92.0, 93.0, 94.0, 98.0, 99.0, 0.0, 0.0,
];
const MODELED_M: [i64; 11] = [0, 1, 2, 3, 5, 6, 8, 9, 30, 98, 99];

pub const HANDLED: &str = "locally handled";
pub const DOCUMENTED: &str = "documented but locally unmodeled";
pub const UNLISTED: &str = "unlisted in local snapshot";

/// The two lookup sets of docs/gcodes.json, built once.
#[derive(Default)]
pub struct IndexSets {
    local: HashSet<String>,
    documented: HashSet<String>,
}

fn set_of(v: Option<&Value>) -> Res<HashSet<String>> {
    let mut out = HashSet::new();
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => {}
        Some(Value::Array(a)) => {
            for item in a {
                match item {
                    Value::String(s) => {
                        out.insert(s.clone());
                    }
                    Value::Array(_) | Value::Object(_) => {
                        return Err(PyErr::other("unhashable type in gcodes index"))
                    }
                    _ => {}
                }
            }
        }
        Some(Value::String(s)) => {
            for c in s.chars() {
                out.insert(c.to_string());
            }
        }
        Some(Value::Object(m)) => {
            out.extend(m.keys().cloned());
        }
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => {}
        Some(_) => return Err(PyErr::other("gcodes index list is not iterable")),
    }
    Ok(out)
}

impl IndexSets {
    pub fn from_json(index: &Value) -> Res<Self> {
        let Value::Object(m) = index else {
            return Err(PyErr::other("gcodes index is not an object"));
        };
        Ok(IndexSets {
            documented: &set_of(m.get("documented_but_blocked"))? | &set_of(m.get("v6_codes"))?,
            local: set_of(m.get("local_subset"))?,
        })
    }

    fn modeled_g(value: f64) -> bool {
        MODELED_G[..29].contains(&value)
    }

    /// The reference `_classify`.
    pub fn classify(&self, code: &str) -> &'static str {
        if let Some(rest) = code.strip_prefix('M') {
            if digits_with_one_dot(rest) {
                if let Ok(value) = rest.parse::<f64>() {
                    if value == value.trunc() && value.abs() < 1e18 {
                        let n = value as i64;
                        if MODELED_M.contains(&n) {
                            return HANDLED;
                        }
                    }
                }
            }
        }
        if let Some(rest) = code.strip_prefix('G') {
            if digits_with_one_dot(rest) {
                if let Ok(value) = rest.parse::<f64>() {
                    let padded = if value == value.trunc() {
                        format!("G{}", int_02d(value))
                    } else {
                        code.to_string()
                    };
                    if Self::modeled_g(value)
                        || value == 38.2
                        || value == 38.6
                        || self.local.contains(&padded)
                        || self.local.contains(code)
                    {
                        return HANDLED;
                    }
                    if self.documented.contains(&padded) || self.documented.contains(code) {
                        return DOCUMENTED;
                    }
                }
            }
        }
        if self.local.contains(code) {
            return HANDLED;
        }
        if self.documented.contains(code) {
            return DOCUMENTED;
        }
        if matches!(code, "N" | "MSG" | "T" | "F" | "S" | "R" | "A") {
            return HANDLED;
        }
        UNLISTED
    }
}

/// Python `s.replace(".", "", 1).isdigit()` for the ASCII strings the labels contain.
fn digits_with_one_dot(s: &str) -> bool {
    let mut seen_dot = false;
    let mut digits = 0;
    for c in s.chars() {
        if c == '.' && !seen_dot {
            seen_dot = true;
        } else if c.is_ascii_digit() {
            digits += 1;
        } else {
            return false;
        }
    }
    digits > 0
}

/// The reference `_code_label` for a G or M word.
pub fn code_label(letter: u8, raw: &str, value: f64) -> String {
    let l = letter as char;
    if letter == b'G' && raw.contains('.') {
        return format!("G{raw}");
    }
    if value == value.trunc() {
        format!("{l}{}", int_02d(value))
    } else {
        format!("{l}{raw}")
    }
}

pub struct CodeRec {
    pub code: String,
    pub line: u32,
    pub class: &'static str,
}

/// G10, G30 and G38.x move the tool or the work origin to a place the review does not model.
/// Every other code leaves the programmed pose as it is, even when the tracer stops on it.
fn loses_pose(code: f64) -> bool {
    code == 10.0 || code == 30.0 || code.floor() == 38.0
}

pub enum Unparsed {
    Semicolon(u32),
    Syntax(u32, String),
    InvalidNumber(u32),
    RArc(u32),
    ArcNotExpanded(u32),
    /// G53 words are machine coordinates and stay out of the extents (D-006).
    MachineFrame(u32),
    /// A G91 move from a start that is not known stays out of the extents (D-005).
    IncrementalUnknown(u32),
    /// G92 words declare a coordinate; they are not moves (D-010).
    G92Declared(u32),
    /// An absolute word on an axis whose G92 offset is unknown stays out of the extents (D-010).
    G92Unknown(u32),
}

pub struct Insight {
    pub extents: [Option<(f64, f64)>; 3],
    pub units: Option<Units>,
    pub tools: Vec<f64>,
    pub feeds_native: Vec<f64>,
    /// Each feed with the units in force where it was read (D-002).
    pub feeds_by_unit: Vec<(f64, Option<Units>)>,
    pub spindle_s: Vec<f64>,
    pub codes: Vec<CodeRec>,
    pub unparsed: Vec<Unparsed>,
    pub saw_r: bool,
    pub saw_a: bool,
    pub rapids: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Units {
    Inch,
    Mm,
}

fn norm(v: f64) -> u64 {
    if v == 0.0 {
        0
    } else {
        v.to_bits()
    }
}

fn push_extent(e: &mut Option<(f64, f64)>, v: f64) {
    match e {
        None => *e = Some((v, v)),
        Some((lo, hi)) => {
            if v < *lo {
                *lo = v;
            }
            if v > *hi {
                *hi = v;
            }
        }
    }
}

const PLANE: [[usize; 5]; 3] = [[0, 1, 2, 4, 5], [0, 2, 1, 4, 6], [1, 2, 0, 5, 6]];

pub fn run(prog: &Program, index: &IndexSets, compat: bool) -> Res<Insight> {
    let mut ins = Insight {
        extents: [None; 3],
        units: None,
        tools: Vec::new(),
        feeds_native: Vec::new(),
        feeds_by_unit: Vec::new(),
        spindle_s: Vec::new(),
        codes: Vec::new(),
        unparsed: Vec::new(),
        saw_r: false,
        saw_a: false,
        rapids: 0,
    };
    let mut seen_codes: HashSet<String> = HashSet::new();
    let mut fast: HashSet<(u8, u64)> = HashSet::new();
    let mut seen_tools: HashSet<u64> = HashSet::new();
    let mut seen_feeds: HashSet<u64> = HashSet::new();
    let mut seen_feed_units: HashSet<(u64, u8)> = HashSet::new();
    let mut seen_rpm: HashSet<u64> = HashSet::new();
    // Pose in millimetres. Inch words are converted when they are read (D-003).
    let mut pos: [Option<f64>; 3] = [None; 3];
    let mut motion: Option<u8> = None;
    let mut plane = 17u8;
    let mut absolute: Option<bool> = None;
    // G92 offsets in mm (pose - stated, D-010). `off_known` is false for an axis whose pose was
    // unknown when G92 named it.
    let mut off = [0.0f64; 3];
    let mut off_known = [true; 3];
    let mut arc = ArcOut::default();
    let mut line_feeds: Vec<f64> = Vec::new();

    for (idx, block) in prog.blocks.iter().enumerate() {
        let n = idx as u32 + 1;
        if block.semicolon() {
            ins.unparsed.push(Unparsed::Semicolon(n));
        }
        if block.percent() || (block.empty() && !block.has_leftover()) {
            continue;
        }
        if block.msg() {
            add_code(&mut ins, &mut seen_codes, index, "MSG".to_string(), n);
            continue;
        }
        if block.has_n() && !seen_codes.contains("N") {
            seen_codes.insert("N".to_string());
            ins.codes.push(CodeRec {
                code: "N".into(),
                line: n,
                class: HANDLED,
            });
        }
        if block.has_leftover() {
            ins.unparsed
                .push(Unparsed::Syntax(n, py_repr_str(prog.leftover(block))));
        }
        // X Y Z A I J K R
        let mut parsed = [0.0f64; 8];
        let mut present = 0u16;
        let mut last_motion: Option<u8> = None;
        let mut g53 = false;
        let mut g92 = false;
        let mut g921 = false;
        let mut g28 = false;
        let mut lost = false;
        line_feeds.clear();
        // G210 of V6: its X, Y, Z are the size of a grid and its S is no spindle speed. G38.3 to G38.5 state machine
        // coordinates.
        let has_code = |code: f64| prog.block_words(block).iter().any(|w| w.letter == b'G' && w.value == code);
        let grid = has_code(210.0);
        let foreign = grid || [38.3, 38.4, 38.5].into_iter().any(has_code);
        for w in prog.block_words(block) {
            let value = w.value;
            if (foreign && b"XYZAIJKR".contains(&w.letter)) || (grid && b"SF".contains(&w.letter)) {
                continue;
            }
            if !value.is_finite() {
                ins.unparsed.push(Unparsed::InvalidNumber(n));
                continue;
            }
            match w.letter {
                b'G' | b'M' => {
                    let raw = prog.raw(w);
                    let dotted = raw.contains('.');
                    if dotted || !fast.contains(&(w.letter, norm(value))) {
                        if !dotted {
                            fast.insert((w.letter, norm(value)));
                        }
                        add_code(
                            &mut ins,
                            &mut seen_codes,
                            index,
                            code_label(w.letter, raw, value),
                            n,
                        );
                    }
                    if w.letter == b'G' {
                        lost |= loses_pose(value);
                    } else if value == 98.0 {
                        // The subprogram can leave the tool anywhere.
                        lost = true;
                    }
                    if w.letter == b'G' {
                        if value == 0.0 {
                            ins.rapids += 1;
                        }
                        if value == 20.0 {
                            ins.units = Some(Units::Inch);
                        } else if value == 21.0 {
                            ins.units = Some(Units::Mm);
                        } else if value == 17.0 || value == 18.0 || value == 19.0 {
                            plane = value as u8;
                        } else if value == 90.0 {
                            absolute = Some(true);
                        } else if value == 91.0 {
                            absolute = Some(false);
                        } else if value == 53.0 {
                            g53 = true;
                        } else if value == 28.0 {
                            g28 = true;
                        } else if value == 92.0 {
                            g92 = true;
                        } else if (value - 92.1).abs() < 1e-9 && !compat {
                            g921 = true;
                        }
                        if value == 0.0 || value == 1.0 || value == 2.0 || value == 3.0 {
                            last_motion = Some(value as u8);
                        } else if !compat && (value == 73.0 || (80.0..=89.0).contains(&value)) {
                            // R of a canned cycle is the retract plane, not an arc radius (D-023).
                            last_motion = Some(80);
                        }
                    }
                }
                b'T' => {
                    if seen_tools.insert(norm(value)) {
                        ins.tools.push(value);
                    }
                }
                b'F' => {
                    if seen_feeds.insert(norm(value)) {
                        ins.feeds_native.push(value);
                    }
                    line_feeds.push(value);
                }
                b'S' => {
                    if seen_rpm.insert(norm(value)) {
                        ins.spindle_s.push(value);
                    }
                }
                b'X' | b'Y' | b'Z' | b'A' | b'I' | b'J' | b'K' | b'R' => {
                    let k = match w.letter {
                        b'X' => 0,
                        b'Y' => 1,
                        b'Z' => 2,
                        b'A' => 3,
                        b'I' => 4,
                        b'J' => 5,
                        b'K' => 6,
                        _ => 7,
                    };
                    parsed[k] = value;
                    present |= 1 << k;
                    if k == 3 {
                        ins.saw_a = true;
                    }
                    if k == 7 {
                        ins.saw_r = true;
                        if !seen_codes.contains("R") {
                            seen_codes.insert("R".to_string());
                            ins.codes.push(CodeRec {
                                code: "R".into(),
                                line: n,
                                class: HANDLED,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        // The units in force at the end of the line apply to every word on it.
        let inch = ins.units == Some(Units::Inch);
        let unit_scale = if inch { INCH_MM } else { 1.0 };
        // Compat keeps the reference's native-unit pose and scales only the extents.
        let (scale, ext_scale) = if compat {
            (1.0, unit_scale)
        } else {
            (unit_scale, 1.0)
        };
        for f in &line_feeds {
            let unit_key = match ins.units {
                None => 0u8,
                Some(Units::Mm) => 1,
                Some(Units::Inch) => 2,
            };
            if !compat && seen_feed_units.insert((norm(*f), unit_key)) {
                ins.feeds_by_unit.push((*f, ins.units));
            }
        }
        if let Some(m) = last_motion {
            motion = Some(m);
        }
        let has = |k: usize| present & (1 << k) != 0;
        if g53 && !compat {
            // Machine coordinates are another frame than the program coordinates (D-006).
            if present & 0b111 != 0 {
                ins.unparsed.push(Unparsed::MachineFrame(n));
            }
            // The work pose of the named axes is unknown afterwards, as in the tracer.
            for (k, p) in pos.iter_mut().enumerate() {
                if has(k) {
                    *p = None;
                }
            }
            continue;
        }
        if g921 {
            off = [0.0; 3];
            off_known = [true; 3];
        }
        if g92 && !compat {
            // The pose stays where it is; the offset maps the stated coordinate onto it.
            if present & 0b111 != 0 {
                ins.unparsed.push(Unparsed::G92Declared(n));
            }
            for k in 0..3 {
                if has(k) {
                    match pos[k] {
                        Some(p) => {
                            off[k] = p - parsed[k] * scale;
                            off_known[k] = true;
                        }
                        None => off_known[k] = false,
                    }
                }
            }
            continue;
        }
        let incremental = !compat && absolute == Some(false);
        let mut dest = pos;
        let mut unknown_start = false;
        let mut unknown_frame = false;
        for k in 0..3 {
            if !has(k) {
                continue;
            }
            if incremental {
                match pos[k] {
                    Some(p) => dest[k] = Some(p + parsed[k] * scale),
                    None => unknown_start = true,
                }
            } else if compat {
                dest[k] = Some(parsed[k] * scale);
            } else if off_known[k] {
                dest[k] = Some(parsed[k] * scale + off[k]);
            } else {
                // Frame not established: the word is not placed (D-010).
                unknown_frame = true;
                continue;
            }
            if let Some(d) = dest[k] {
                push_extent(&mut ins.extents[k], d * ext_scale);
            }
        }
        if unknown_start {
            ins.unparsed.push(Unparsed::IncrementalUnknown(n));
        }
        if unknown_frame {
            ins.unparsed.push(Unparsed::G92Unknown(n));
        }
        if g28 && !compat {
            // The words are the intermediate move (already in the extents). Afterwards the
            // named axes, or all of them, are at home: unknown work pose (as in the tracer).
            let any = (0..3).any(has);
            pos = dest;
            for (k, p) in pos.iter_mut().enumerate() {
                if has(k) || !any {
                    *p = None;
                }
            }
            continue;
        }
        let [u, v, wi, iu, iv] = if plane == 18 && !compat {
            // Right-handed plane: Z then X, offsets K then I (D-013).
            [2, 0, 1, 6, 4]
        } else {
            PLANE[(plane - 17) as usize]
        };
        if matches!(motion, Some(2) | Some(3))
            && pos.iter().all(|p| p.is_some())
            && (has(iu) || has(iv) || has(7))
        {
            let p = |k: usize| pos[k].unwrap_or(0.0);
            let d = |k: usize| dest[k].unwrap_or(0.0);
            let start = (p(u), p(v));
            let end = (d(u), d(v));
            let clockwise = motion == Some(2);
            let attempt: Res<()> = (|| {
                let (i_off, j_off) = if has(7) && !has(iu) && !has(iv) {
                    let (cx, cy) = r_center(start, end, parsed[7] * scale, clockwise)?;
                    (cx - start.0, cy - start.1)
                } else {
                    (
                        if has(iu) { parsed[iu] * scale } else { 0.0 },
                        if has(iv) { parsed[iv] * scale } else { 0.0 },
                    )
                };
                arc_points(
                    start,
                    end,
                    i_off,
                    j_off,
                    clockwise,
                    p(wi),
                    d(wi),
                    // Program-unit tolerance in mm space, as in the reference (O-1).
                    RADIUS_TOL_MM * scale,
                    compat,
                    if compat {
                        0.0
                    } else if has(7) {
                        R_STEP_SLACK
                    } else {
                        1e-9
                    },
                    &mut arc,
                )?;
                if has(7) && arc.sweep.abs() > 90.0f64.to_radians() + 1e-6 {
                    ins.unparsed.push(Unparsed::RArc(n));
                }
                for pt in arc.extrema(compat) {
                    let mut mapped = [0.0f64; 3];
                    mapped[u] = pt.0 * ext_scale;
                    mapped[v] = pt.1 * ext_scale;
                    mapped[wi] = pt.2 * ext_scale;
                    for (k, m) in mapped.iter().enumerate() {
                        push_extent(&mut ins.extents[k], *m);
                    }
                }
                Ok(())
            })();
            match attempt {
                Ok(()) => {}
                Err(e) if e.value => ins.unparsed.push(Unparsed::ArcNotExpanded(n)),
                Err(e) => return Err(e),
            }
        } else if !compat && matches!(motion, Some(2) | Some(3)) && (has(iu) || has(iv) || has(7)) {
            // The start pose is not fully known: the extents of this arc could not be
            // computed, so say so (D-005).
            ins.unparsed.push(Unparsed::ArcNotExpanded(n));
            if has(7) && !has(iu) && !has(iv) {
                // The sweep of an R-word arc depends only on the chord and R, so it is known
                // when the two plane axes are, whatever the helix axis is (D-005).
                let chord = if incremental {
                    Some((
                        if has(u) { parsed[u] * scale } else { 0.0 },
                        if has(v) { parsed[v] * scale } else { 0.0 },
                    ))
                } else if let (Some(pu), Some(pv), Some(du), Some(dv)) =
                    (pos[u], pos[v], dest[u], dest[v])
                {
                    Some((du - pu, dv - pv))
                } else {
                    None
                };
                if chord.is_none() && parsed[7] < 0.0 {
                    // Negative R asks for the arc longer than 180 degrees, wherever it starts.
                    ins.unparsed.push(Unparsed::RArc(n));
                }
                if let Some((du, dv)) = chord {
                    let cw = motion == Some(2);
                    if let Ok((cx, cy)) = r_center((0.0, 0.0), (du, dv), parsed[7] * scale, cw) {
                        if let Ok((_, _, _, _, sw)) = crate::arcs::sweep(
                            (0.0, 0.0),
                            (du, dv),
                            cx,
                            cy,
                            cw,
                            RADIUS_TOL_MM * scale,
                        ) {
                            if sw.abs() > 90.0f64.to_radians() + 1e-6 {
                                ins.unparsed.push(Unparsed::RArc(n));
                            }
                        }
                    }
                }
            }
        }
        // After G10, G30, G38.x or M98 the axes are unknown until absolute words establish them (D-006).
        pos = if lost && !compat { [None; 3] } else { dest };
    }
    Ok(ins)
}

fn add_code(
    ins: &mut Insight,
    seen: &mut HashSet<String>,
    index: &IndexSets,
    label: String,
    n: u32,
) {
    if !seen.contains(&label) {
        seen.insert(label.clone());
        let class = index.classify(&label);
        ins.codes.push(CodeRec {
            code: label,
            line: n,
            class,
        });
    }
}
