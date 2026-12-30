//! Port of `scripts/sheet.py`: nested outer contours, rounded profiles, tabs and predrill holes.
//! Tool-center paths only. No G41/G42. Isolated synthetic values must stay labeled.
use crate::mill::{comment_text, cut_values, flag, value_at};
use millroom_cam::tabs::Held;
use millroom_py::{get, get_true, item, number, round, str, strip, truthy, type_error, type_name, value, Num, Res};
use regex::{Captures, Regex};
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

fn r(v: f64) -> f64 {
    round(v, 4)
}

/// The value of a decimal digit of any script, as `int()` and `float()` read it.
fn digit(c: char) -> Option<u32> {
    static ND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Nd}$").unwrap());
    if c.is_ascii() {
        return c.to_digit(10);
    }
    let nd = |c: char| ND.is_match(c.encode_utf8(&mut [0; 4]));
    if !nd(c) {
        return None;
    }
    // Every run of decimal digits in Unicode starts at a zero.
    let before = (1..).take_while(|n| char::from_u32(c as u32 - n).is_some_and(nd)).count();
    Some(before as u32 % 10)
}

/// Text of a number with every digit written in ASCII.
pub fn ascii_digits(text: &str) -> String {
    text.chars().map(|c| digit(c).and_then(|d| char::from_digit(d, 10)).unwrap_or(c)).collect()
}

/// `float(text)` of a number found with `\d+(?:\.\d+)?`.
pub fn read_float(text: &str) -> f64 {
    ascii_digits(text).parse().unwrap_or(f64::NAN)
}

/// `float(v)`.
fn to_float(v: &Value) -> Res<f64> {
    match v {
        Value::Number(n) => Ok(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => Ok(f64::from(*b)),
        Value::String(s) => match ascii_digits(strip(s)).parse() {
            Ok(x) => Ok(x),
            Err(_) => value(format!("could not convert string to float: {}", millroom_py::repr_str(s))),
        },
        _ => type_error(format!("float() argument must be a string or a real number, not '{}'", type_name(v))),
    }
}

macro_rules! re {
    ($e:expr) => {{
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&$e.replace(r"\s", r"[\s\x1c-\x1f]")).unwrap());
        &*RE
    }};
}

pub fn parse_length_mm(text: &str, default_unit: &str) -> Option<f64> {
    let raw = strip(text).to_lowercase().replace(',', ".");
    let m = re!(r"(\d+(?:\.\d+)?)\s*(mm|cm|m|millimeter|millimetre|centimeter|centimetre)?").captures(&raw)?;
    let scale = match m.get(2).map_or(default_unit, |u| u.as_str()) {
        "cm" | "centimeter" | "centimetre" => 10.0,
        "m" => 1000.0,
        _ => 1.0,
    };
    Some(r(read_float(&m[1]) * scale))
}

/// Read L×W×H from a brief. Centimetre triples stay labelled as converted mm.
pub fn parse_box_mm(text: &str) -> Value {
    let lower = text.to_lowercase();
    let cm = re!(r"(?:^|[^\p{L}\p{N}_])cm(?:$|[^\p{L}\p{N}_])").is_match(&lower) && !lower.contains("mm");
    let unit = if cm { "cm" } else { "mm" };
    let size = |m: &Captures, i: usize, unit_at: usize| {
        let scale = if m.get(unit_at).map_or(unit, |u| u.as_str()) == "cm" { 10.0 } else { 1.0 };
        r(read_float(&m[i]) * scale)
    };
    let triple = re!(
        r"(\d+(?:\.\d+)?)\s*(?:cm|mm)?\s*[x×]\s*(\d+(?:\.\d+)?)\s*(?:cm|mm)?\s*[x×]\s*(\d+(?:\.\d+)?)\s*(cm|mm)?"
    );
    if let Some(m) = triple.captures(&lower) {
        return json!({"length": size(&m, 1, 4), "width": size(&m, 2, 4), "height": size(&m, 3, 4), "from_brief": true});
    }
    let one = |before: &Regex, after: &Regex| {
        before.captures(&lower).or_else(|| after.captures(&lower)).map(|m| size(&m, 1, 2))
    };
    let length = one(
        re!(r"(\d+(?:\.\d+)?)\s*(cm|mm)?\s*(?:lång|lang|long|length|längd|langd)"),
        re!(r"(?:lång|lang|length|längd)\s*(\d+(?:\.\d+)?)\s*(cm|mm)?"),
    );
    let width = one(
        re!(r"(\d+(?:\.\d+)?)\s*(cm|mm)?\s*(?:bred|wide|width|bredd)"),
        re!(r"(?:bred|width|bredd)\s*(\d+(?:\.\d+)?)\s*(cm|mm)?"),
    );
    let height = one(
        re!(r"(\d+(?:\.\d+)?)\s*(cm|mm)?\s*(?:djup|deep|depth|hög|high|height|höjd)"),
        re!(r"(?:djup|depth|höjd|height)\s*(\d+(?:\.\d+)?)\s*(cm|mm)?"),
    );
    let found = length.is_some() || width.is_some() || height.is_some();
    json!({"length": length, "width": width, "height": height, "from_brief": found})
}

fn has_any(lower: &str, words: &[&str]) -> bool {
    words.iter().any(|w| lower.contains(w))
}

pub fn wants_toolbox(text: &str) -> bool {
    const WORDS: [&str; 16] = [
        "verktygsväska", "verktygsvaska", "verktygslåda", "verktygslada", "toolbox", "tool box", "tool-box", "låda",
        "lada", "väska", "vaska", "castor", "handtag", "handle", "gable", "gavel",
    ];
    let lower = text.to_lowercase();
    has_any(&lower, &WORDS) || lower.contains("gavlar")
}

pub fn wants_sheet(text: &str) -> bool {
    const WORDS: [&str; 15] = [
        "plywood", "skiva", "sheet", "nested", "nest", "ytterkontur", "outer contour", "holding tab", "tabs", "brygg",
        "förborr", "forborr", "predrill", "one sheet", "en skiva",
    ];
    wants_toolbox(text) || has_any(&text.to_lowercase(), &WORDS)
}

struct Emitter {
    clearance: f64,
    feed: f64,
    plunge: f64,
    x: f64,
    y: f64,
    lines: Vec<String>,
}

impl Emitter {
    fn new(clearance: Num, feed: Num, plunge: Num, lines: Vec<String>) -> Self {
        Emitter { clearance: r(clearance.f()), feed: r(feed.f()), plunge: r(plunge.f()), x: 0.0, y: 0.0, lines }
    }

    fn rapid_xy(&mut self, (x, y): Point) {
        (self.x, self.y) = (r(x), r(y));
        self.lines.push(format!("G0 X{} Y{}", Num::F(self.x), Num::F(self.y)));
    }

    fn retract(&mut self) {
        self.lines.push(format!("G0 Z{}", Num::F(self.clearance)));
    }

    fn feed_xy(&mut self, (x, y): Point) {
        (self.x, self.y) = (r(x), r(y));
        self.lines.push(format!("G1 X{} Y{} F{}", Num::F(self.x), Num::F(self.y), Num::F(self.feed)));
    }

    fn plunge_to(&mut self, z: f64) {
        self.lines.push(format!("G1 Z{} F{}", Num::F(r(z)), Num::F(self.plunge)));
    }

    /// Counterclockwise, as every outside contour here runs.
    fn arc(&mut self, (x, y): Point, (cx, cy): Point) {
        let (i, j) = (r(cx - self.x), r(cy - self.y));
        (self.x, self.y) = (r(x), r(y));
        let [x, y, i, j, f] = [self.x, self.y, i, j, self.feed].map(Num::F);
        self.lines.push(format!("G3 X{x} Y{y} I{i} J{j} F{f}"));
    }

    fn comment(&mut self, text: &str) {
        self.lines.push(format!("({})", text.replace(['(', ')', ';', '\r', '\n'], " ")));
    }
}

type Point = (f64, f64);

enum Segment {
    Line(Point),
    /// End and center.
    Arc(Point, Point),
}

impl Segment {
    fn end(&self) -> Point {
        match self {
            Segment::Line(p) | Segment::Arc(p, _) => *p,
        }
    }
}
use Segment::{Arc, Line};

/// A side of a checked part.
fn side(part: &Value, key: &str) -> f64 {
    part[key].as_f64().unwrap_or(f64::NAN)
}

fn frame(part: &Value) -> [f64; 4] {
    ["x", "y", "width", "height"].map(|k| side(part, k))
}

fn rect_segments(part: &Value, tool_r: f64) -> (Point, Vec<Segment>) {
    let [x, y, w, h] = frame(part);
    let radius = get_true(part, "radius").and_then(Value::as_f64).unwrap_or(0.0);
    let inner = radius.min(w / 2.0).min(h / 2.0);
    let (left, right, bottom, top) = (r(x - tool_r), r(x + w + tool_r), r(y - tool_r), r(y + h + tool_r));
    // CCW outside path, start on the bottom edge after the SW corner.
    let (x0, x1, y0, y1) = (r(x + inner), r(x + w - inner), r(y + inner), r(y + h - inner));
    let start = (x0, bottom);
    let segments = vec![
        Line((x1, bottom)),
        Arc((right, y0), (x1, y0)),
        Line((right, y1)),
        Arc((x1, top), (x1, y1)),
        Line((x0, top)),
        Arc((left, y1), (x0, y1)),
        Line((left, y0)),
        Arc(start, (x0, y0)),
    ];
    (start, segments)
}

fn gable_segments(part: &Value, tool_r: f64) -> Res<(Point, Vec<Segment>)> {
    let [x, y, w, h] = frame(part);
    if h <= w / 2.0 + 1e-6 {
        return value("Gable height must exceed the rounded-top radius");
    }
    let spring = r(y + h - w / 2.0);
    let (left, right, bottom) = (r(x - tool_r), r(x + w + tool_r), r(y - tool_r));
    let start = (r(x), bottom);
    let segments = vec![
        Line((r(x + w), bottom)),
        Arc((right, r(y)), (r(x + w), r(y))),
        Line((right, spring)),
        Arc((left, spring), (r(x + w / 2.0), spring)),
        Line((left, r(y))),
        Arc(start, (r(x), r(y))),
    ];
    Ok((start, segments))
}

fn part_segments(part: &Value, tool_r: f64) -> Res<(Point, Vec<Segment>)> {
    match get_true(part, "profile").map_or_else(|| "rect".into(), str).as_str() {
        "rect" | "rounded_rect" => Ok(rect_segments(part, tool_r)),
        "gable" => gable_segments(part, tool_r),
        other => value(format!("Unknown sheet profile · {other}")),
    }
}

fn length((x0, y0): Point, (x1, y1): Point) -> f64 {
    (x1 - x0).hypot(y1 - y0)
}

/// Start and end distances of the tabs on one line.
fn line_tabs(from: Point, to: Point, tab_width: f64, min_keep: f64) -> Vec<Point> {
    let length = length(from, to);
    if length < min_keep + tab_width {
        return Vec::new();
    }
    let count = if length >= 80.0 { 2 } else { 1 };
    let keep = min_keep.max(4.0);
    (0..count)
        .filter_map(|i| {
            let center = length * f64::from(i + 1) / f64::from(count + 1);
            let a = keep.max(center - tab_width / 2.0);
            let b = (length - keep).min(center + tab_width / 2.0);
            (b - a >= tab_width * 0.6 && b - a > min_keep + 1e-6).then_some((a, b))
        })
        .collect()
}

fn point_on_line(from: Point, to: Point, dist: f64) -> Point {
    let length = length(from, to);
    let t = dist / if length == 0.0 { 1.0 } else { length };
    (r(from.0 + (to.0 - from.0) * t), r(from.1 + (to.1 - from.1) * t))
}

fn has_tabs(part: &Value, tool_r: f64, tab_width: f64) -> Res<bool> {
    let (mut at, segments) = part_segments(part, tool_r)?;
    for seg in &segments {
        if let Line(end) = seg {
            if !line_tabs(at, *end, tab_width, tool_r * 2.0).is_empty() {
                return Ok(true);
            }
        }
        at = seg.end();
    }
    Ok(false)
}

/// The tabs that `emit_contour` leaves around one part. `bottom` is the Z of the bottom of the board, `floor` of the cut.
fn held(part: &Value, tool_r: f64, tabs: &Tabs, bottom: f64, floor: f64) -> Res<Option<Held>> {
    let (start, segments) = part_segments(part, tool_r)?;
    let (mut from, mut run) = (start, 0.0);
    let (mut ring, mut at) = (vec![[start.0, start.1]], Vec::new());
    for seg in &segments {
        let end = seg.end();
        match seg {
            Line(_) => {
                at.extend(line_tabs(from, end, tabs.width, tool_r * 2.0).iter().map(|(a, b)| (run + (a + b) / 2.0, (b - a) / 2.0)));
            }
            Arc(_, c) => {
                let a = (from.1 - c.1).atan2(from.0 - c.0);
                let turn = ((end.1 - c.1).atan2(end.0 - c.0) - a).rem_euclid(std::f64::consts::TAU);
                let n = 24;
                ring.extend((1..n).map(|i| a + turn * f64::from(i) / f64::from(n)).map(|t| [c.0 + length(from, *c) * t.cos(), c.1 + length(from, *c) * t.sin()]));
            }
        }
        ring.push([end.0, end.1]);
        run = ring.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        from = end;
    }
    ring.pop(); // back at the start
    Ok((tabs.on && !at.is_empty()).then_some(Held { ring, r: tool_r, top: tabs.z, bottom, floor, at }))
}

/// The tabs of a `profile` or a `sheet` that was posted without an error.
pub fn tabs_of(shape: &Value, tool: &Value, at: &str, stock_bottom: Option<Num>) -> Res<Vec<Held>> {
    let diameter = value_at(tool, "diameter", "tool", true)?;
    let tool_r = diameter.f() / 2.0;
    if get_true(shape, "kind").and_then(Value::as_str) == Some("profile") {
        let depth = value_at(shape, "depth", at, true)?;
        let tabs = profile_tabs(shape, at, diameter, depth, stock_bottom)?;
        let mut part = shape.clone();
        part["profile"] = "rect".into();
        return Ok(held(&part, tool_r, &tabs, -tab_floor(depth, stock_bottom).f(), -depth.f())?.into_iter().collect());
    }
    let thickness = value_at(shape, "thickness", at, true)?;
    let z = sheet_tab_z(thickness, value_or(shape, "tab_height", Num::I(3), at, true)?);
    let width = value_or(shape, "tab_width", Num::I(10), at, true)?.f();
    let past = value_or(shape, "breakthrough", Num::F(0.4), at, false)?.f();
    let mut out = Vec::new();
    for part in shape["parts"].as_array().into_iter().flatten() {
        out.extend(held(part, tool_r, &Tabs { z, width, on: part.get("tabs").is_none_or(truthy) }, -thickness.f(), -thickness.f() - past)?);
    }
    Ok(out)
}

struct Tabs {
    z: f64,
    width: f64,
    on: bool,
}

fn emit_contour(em: &mut Emitter, part: &Value, tool_r: f64, depths: &[f64], tabs: &Tabs) -> Res<()> {
    let (start, segments) = part_segments(part, tool_r)?;
    let name = get_true(part, "name").or_else(|| get_true(part, "profile")).map_or_else(|| "part".into(), str);
    em.comment(&format!("PART {name}"));
    em.retract();
    em.rapid_xy(start);
    for depth in depths {
        em.plunge_to(*depth);
        let mut at = start;
        // Every pass below the tab top lifts, or an earlier pass removes the tab.
        let lift = tabs.on && *depth < tabs.z - 1e-9;
        for seg in &segments {
            match seg {
                Line(end) => {
                    let mut travelled = 0.0;
                    let spans = if lift { line_tabs(at, *end, tabs.width, tool_r * 2.0) } else { Vec::new() };
                    for (a, b) in spans {
                        if a > travelled + 1e-6 {
                            em.feed_xy(point_on_line(at, *end, a));
                        }
                        em.plunge_to(tabs.z);
                        em.feed_xy(point_on_line(at, *end, b));
                        em.plunge_to(*depth);
                        travelled = b;
                    }
                    em.feed_xy(*end);
                }
                Arc(end, center) => em.arc(*end, *center),
            }
            at = seg.end();
        }
        em.retract();
        if Some(depth) != depths.last() {
            em.rapid_xy(start);
        }
    }
    Ok(())
}

fn emit_holes(em: &mut Emitter, holes: &[&Value], cut_z: f64) {
    let Some(first) = holes.first() else { return };
    let at = |hole: &Value| (r(side(hole, "x")), r(side(hole, "y")));
    em.comment("PREDRILL HOLES SYNTHETIC DIAMETER MATCHES EXAMPLE CUTTER");
    em.retract();
    em.rapid_xy(at(first));
    let (x, y) = at(first);
    let [x, y, z, back, f] = [x, y, r(cut_z), em.clearance, em.plunge].map(Num::F);
    em.lines.push(format!("G99 G81 X{x} Y{y} Z{z} R{back} F{f}"));
    for hole in &holes[1..] {
        let (x, y) = at(hole);
        em.lines.push(format!("X{} Y{}", Num::F(x), Num::F(y)));
    }
    em.lines.push("G80".into());
    em.retract();
}

fn pass_depths(depth: Num, step: Num, at: &str) -> Res<Vec<f64>> {
    let mut depths = Vec::new();
    for n in 1..=1000 {
        let z = r(-(Num::I(n) * step).min(depth).f());
        depths.push(z);
        if (z + depth.f()).abs() < 1e-9 {
            return Ok(depths);
        }
    }
    value(format!("{at}.stepdown gives more than 1000 passes"))
}

/// A number that has a default only when the key is absent.
fn value_or(obj: &Value, key: &str, default: Num, at: &str, positive: bool) -> Res<Num> {
    if obj.get(key).is_none() { Ok(default) } else { value_at(obj, key, at, positive) }
}

fn check_tab_width(obj: &Value, at: &str, diameter: Num) -> Res<Num> {
    let width = value_or(obj, "tab_width", Num::I(10), at, true)?;
    if width <= diameter {
        return value(format!("{at}.tab_width must be larger than tool.diameter ({diameter} mm), or no tab is left"));
    }
    Ok(width)
}

/// Check one finished outline.
fn part_values(part: &Value, at: &str, diameter: Num) -> Res<()> {
    for key in ["x", "y"] {
        value_at(part, key, at, false)?;
    }
    for key in ["width", "height"] {
        if value_at(part, key, at, true)? <= diameter {
            return value(format!("{at}.{key} must be larger than tool.diameter ({diameter} mm)"));
        }
    }
    match get_true(part, "radius") {
        Some(v) if number(v).is_none_or(|n| n.f() < 0.0) => value(format!("{at}.radius must be 0 or more")),
        _ => Ok(()),
    }
}

/// Tab thickness is measured from stock bottom, or the cut floor if higher.
fn tab_floor(depth: Num, stock_bottom: Option<Num>) -> Num {
    match stock_bottom {
        Some(bottom) if bottom.f() < 0.0 => depth.min(-bottom),
        _ => depth,
    }
}

fn profile_tabs(shape: &Value, at: &str, diameter: Num, depth: Num, stock_bottom: Option<Num>) -> Res<Tabs> {
    let mut tabs = Tabs { z: -depth.f(), width: 10.0, on: flag(shape, "tabs", true, at)? };
    if tabs.on {
        tabs.width = check_tab_width(shape, at, diameter)?.f();
        let height = value_or(shape, "tab_height", Num::I(3), at, true)?;
        let floor = tab_floor(depth, stock_bottom);
        if height >= floor {
            return value(format!("{at}.tab_height must be less than {floor} mm"));
        }
        tabs.z = r(-(floor - height).f());
    }
    Ok(tabs)
}

fn sheet_tab_z(thickness: Num, tab_height: Num) -> f64 {
    r(-(thickness - tab_height).f())
}

/// Cut outside one rectangular contour, leaving holding tabs.
pub fn draft_profile(shape: &Value, tool: &Value, at: &str, stock_bottom: Option<Num>) -> Res<String> {
    let (Some(fields), true) = (shape.as_object(), tool.is_object()) else {
        return value("Profile parameters and tool required");
    };
    let diameter = value_at(tool, "diameter", "tool", true)?;
    let v = cut_values(shape, &["depth", "stepdown", "clearance", "rpm", "feed", "plunge"], at)?;
    let [depth, step, clearance, rpm, feed, plunge] = v[..] else { unreachable!() };
    part_values(shape, at, diameter)?;
    let tool_r = diameter.f() / 2.0;
    let tabs = profile_tabs(shape, at, diameter, depth, stock_bottom)?;
    let mut part = fields.clone();
    let name = get_true(shape, "name").map_or_else(String::new, |n| comment_text(&str(n)));
    part.insert("name".into(), if name.is_empty() { "profile".into() } else { name.into() });
    part.insert("profile".into(), "rect".into());
    let part = Value::Object(part);
    if tabs.on && !has_tabs(&part, tool_r, tabs.width)? {
        return value(format!(
            "{at}.tab_width leaves no side long enough for a holding tab; check width and height"
        ));
    }
    let (start, _) = part_segments(&part, tool_r)?;
    let mut em = Emitter::new(clearance, feed, plunge, Vec::new());
    em.lines = vec![
        "(OFFLINE DRAFT ONLY - PREINSTALLED TOOL - G54 STOCK TOP)".into(),
        "G21 G90 G17 G54".into(),
        format!("G0 Z{}", Num::F(em.clearance)),
        format!("G0 X{} Y{}", Num::F(start.0), Num::F(start.1)),
        format!("S{} M3", rpm.f() as i64),
    ];
    // Each pass ends at clearance.
    emit_contour(&mut em, &part, tool_r, &pass_depths(depth, step, at)?, &tabs)?;
    em.lines.extend(["M5".into(), "M30".into(), String::new()]);
    Ok(em.lines.join("\n"))
}

pub fn draft_sheet(shape: &Value, tool: &Value, at: &str) -> Res<String> {
    let (Some(fields), true) = (shape.as_object(), tool.is_object()) else {
        return value("Sheet parameters and tool required");
    };
    let parts = match fields.get("parts") {
        Some(Value::Array(parts)) if !parts.is_empty() => parts,
        _ => return value(format!("{at}.parts needs at least one nested part")),
    };
    let diameter = value_at(tool, "diameter", "tool", true)?;
    let mut values = fields.clone();
    values.entry("breakthrough").or_insert(json!(0.4));
    values.entry("tab_height").or_insert(json!(3));
    let values = Value::Object(values);
    let v = cut_values(&values, &["thickness", "stepdown", "clearance", "rpm", "feed", "plunge", "tab_height"], at)?;
    let [thickness, step, clearance, rpm, feed, plunge, tab_height] = v[..] else { unreachable!() };
    let breakthrough = value_at(&values, "breakthrough", at, false)?;
    if breakthrough.f() < 0.0 {
        return value(format!("{at}.breakthrough must be 0 or more"));
    }
    if (thickness / step).f() > 1000.0 {
        return value(format!("{at}.stepdown gives more than 1000 passes"));
    }
    if tab_height >= thickness {
        return value(format!("{at}.tab_height must be less than {at}.thickness"));
    }
    let tool_r = diameter.f() / 2.0;
    let total = r((thickness + breakthrough).f());
    let tab_z = sheet_tab_z(thickness, tab_height);
    let depths = pass_depths(Num::F(total), step, at)?;
    // Only read, and then checked, when a part has tabs.
    let tab_width = fields.get("tab_width").map_or(10.0, |w| w.as_f64().unwrap_or(f64::NAN));
    let mut holes = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let label = format!("{at}.parts[{i}]");
        if !part.is_object() {
            return value(format!("{label} must be an object"));
        }
        let profile = get_true(part, "profile");
        match profile {
            Some(Value::Array(_) | Value::Object(_)) => return type_error("unhashable profile"),
            Some(p) if !matches!(p.as_str(), Some("rect" | "rounded_rect" | "gable")) => {
                return value(format!("{label}.profile is unknown · {}", str(p)));
            }
            _ => {}
        }
        part_values(part, &label, diameter)?;
        let gable = profile.and_then(Value::as_str) == Some("gable");
        if gable && side(part, "height") <= side(part, "width") / 2.0 + 1e-6 {
            return value(format!("{label}.height must exceed the rounded-top radius"));
        }
        if part.get("tabs").is_none_or(truthy) {
            check_tab_width(shape, at, diameter)?;
            if !has_tabs(part, tool_r, tab_width)? {
                return value(format!("{label} has no side long enough for a holding tab"));
            }
        }
        let listed = match get_true(part, "holes") {
            None => &[][..],
            Some(Value::Array(a)) => &a[..],
            Some(_) => return value(format!("{label}.holes must be a list")),
        };
        for (j, hole) in listed.iter().enumerate() {
            let at = format!("{label}.holes[{j}]");
            if !hole.is_object() {
                return value(format!("{at} must be an object"));
            }
            for key in ["x", "y"] {
                value_at(hole, key, &at, false)?;
            }
            if let Some(size) = get(hole, "diameter") {
                if number(size).is_none_or(|n| (n - diameter).abs().f() > 1e-6) {
                    return value(format!(
                        "{at}.diameter is {} mm, but a drilled hole is one plunge of the {diameter} mm cutter. \
                         Use tool.diameter, or a circle operation for a larger hole",
                        str(size)
                    ));
                }
            }
            holes.push(hole);
        }
    }
    let mut em = Emitter::new(clearance, feed, plunge, Vec::new());
    em.lines = vec![
        "(SYNTHETIC EXAMPLE ONLY - NOT A VERIFIED SETUP)".into(),
        "(NESTED SHEET DRAFT - TOOL-CENTER PATHS - TABS AND PREDRILL)".into(),
        "(OFFLINE DRAFT ONLY - PREINSTALLED TOOL - G54 STOCK TOP)".into(),
        "G21 G90 G17 G40 G54".into(),
        format!("G0 Z{}", Num::F(em.clearance)),
        format!("S{} M3", rpm.f() as i64),
    ];
    emit_holes(&mut em, &holes, -total);
    for part in parts {
        let tabs = Tabs { z: tab_z, width: tab_width, on: part.get("tabs").is_none_or(truthy) };
        emit_contour(&mut em, part, tool_r, &depths, &tabs)?;
    }
    em.retract();
    em.lines.extend(["M5".into(), "M30".into(), String::new()]);
    Ok(em.lines.join("\n"))
}

/// Corner holes of a toolbox part, below the rounded top of a gable.
fn place_holes(gable: bool, [x, y, w, h]: [f64; 4], inset: f64, diameter: f64) -> Value {
    let mut top = h - inset;
    if gable {
        top = top.min(h - w / 2.0 - inset);
    }
    let spots = if w >= 60.0 && top - inset >= 12.0 {
        vec![(inset, inset), (w - inset, inset), (inset, top), (w - inset, top)]
    } else if w >= 40.0 {
        let middle = (h / 2.0).min(top);
        vec![(inset, middle), (w - inset, middle)]
    } else {
        Vec::new()
    };
    spots.into_iter().map(|(dx, dy)| json!({"x": r(x + dx), "y": r(y + dy), "diameter": r(diameter)})).collect()
}

/// Lay a Castor-style open toolbox on one synthetic sheet, sizes in the order
/// length, width, height, thickness, tool diameter (Python defaults 300, 150, 100, 12, 6).
///
/// Finished sizes. Long sides sit between the gables. Handle is a flat plate.
pub fn nest_toolbox(sizes: [f64; 5]) -> Res<Value> {
    let [length, width, height, thickness, tool_d] = sizes.map(r);
    if [length, width, height, thickness, tool_d].iter().any(|v| *v <= 0.0) {
        return value("Toolbox example sizes must be positive");
    }
    let gap = r((tool_d + 10.0).max(16.0));
    let margin = r((tool_d + 12.0).max(18.0));
    let side_len = r(length - 2.0 * thickness);
    if side_len <= tool_d {
        return value("Toolbox length must leave room for gable thickness");
    }
    let handle_h = if height >= 40.0 { Num::I(40) } else { Num::F(r((height / 2.0).max(24.0))) };
    let gable_h = r(height + width / 2.0);
    let inset = r((tool_d + 4.0).max(12.0));
    let part = |name: &str, profile: &str, place: [f64; 4], radius: f64| {
        let [x, y, w, h] = place.map(r);
        let holes = place_holes(profile == "gable", [x, y, w, h], inset, tool_d);
        json!({"name": name, "profile": profile, "x": x, "y": y, "width": w, "height": h,
               "radius": radius, "tabs": true, "holes": holes})
    };
    let y1 = r(margin + width + gap);
    let y2 = r(y1 + height + gap);
    let parts = [
        part("bottom", "rect", [margin, margin, length, width], 0.0),
        part("handle", "rounded_rect", [margin + length + gap, margin, side_len, handle_h.f()], 6.0),
        part("side-front", "rect", [margin, y1, side_len, height], 0.0),
        part("side-back", "rect", [margin + side_len + gap, y1, side_len, height], 0.0),
        part("gable-left", "gable", [margin, y2, width, gable_h], 0.0),
        part("gable-right", "gable", [margin + width + gap, y2, width, gable_h], 0.0),
    ];
    let sheet_w = r((margin + length + gap + side_len + margin)
        .max(margin + side_len + gap + side_len + margin)
        .max(margin + width + gap + width + margin));
    let sheet_h = r(y2 + gable_h + margin);
    Ok(json!({
        "sheet": [sheet_w, sheet_h, thickness], "parts": parts, "length": length, "width": width, "height": height,
        "thickness": thickness, "side_len": side_len, "gable_h": gable_h, "handle_h": handle_h.json(),
    }))
}

/// `(shape, stock, nested)` of the example toolbox a brief asks for.
pub fn toolbox_shape(brief: &str, tool: &Value, cut: &Value) -> Res<(Value, Value, Value)> {
    let dims = parse_box_mm(brief);
    let dim = |key: &str, default: f64| get_true(&dims, key).and_then(Value::as_f64).unwrap_or(default);
    let sizes = [dim("length", 300.0), dim("width", 150.0), dim("height", 100.0), 12.0, to_float(item(tool, "diameter")?)?];
    let nested = nest_toolbox(sizes)?;
    let sheet = &nested["sheet"];
    let mut shape = Map::new();
    shape.insert("kind".into(), "sheet".into());
    shape.insert("thickness".into(), sheet[2].clone());
    shape.insert("breakthrough".into(), json!(0.4));
    for key in ["stepdown", "clearance", "rpm", "feed", "plunge"] {
        shape.insert(key.into(), item(cut, key)?.clone());
    }
    shape.insert("tab_width".into(), json!(10));
    shape.insert("tab_height".into(), json!(3));
    shape.insert("parts".into(), nested["parts"].clone());
    shape.insert("synthetic".into(), json!(true));
    shape.insert("defaults_used".into(), json!(dims["from_brief"] != json!(true)));
    for key in ["length", "width", "height"] {
        shape.insert(key.into(), nested[key].clone());
    }
    let stock = json!([0, 0, r(-side(&nested, "thickness")), sheet[0], sheet[1], 0]);
    Ok((Value::Object(shape), stock, nested))
}
