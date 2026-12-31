use crate::sheet;
use millroom_py::{get_true, number, str, strip, value, Kind, Num, PyError, Res};
use serde_json::Value;

const MAX_OPERATIONS: usize = 100;
const CUT_FIELDS: [&str; 6] = ["depth", "stepdown", "clearance", "rpm", "feed", "plunge"];
const TITLE: &str = "(OFFLINE DRAFT ONLY - PREINSTALLED TOOL - G54 STOCK TOP)";

/// One generator number. The error names the field.
pub fn value_at(obj: &Value, key: &str, at: &str, positive: bool) -> Res<Num> {
    let Some(raw) = millroom_py::get(obj, key) else {
        return value(format!("Missing {at}.{key}"));
    };
    let v = match number(raw) {
        Some(v) if v.abs().f() <= 1e6 && v == v.round(4) => v,
        _ => return value(format!("{at}.{key} must be a finite number with at most 4 decimals")),
    };
    if positive && v.f() <= 0.0 {
        return value(format!("{at}.{key} must be above 0"));
    }
    Ok(v)
}

/// Numbers in the order of `keys`; `x` and `y` may be zero or negative.
pub fn cut_values(obj: &Value, keys: &[&str], at: &str) -> Res<Vec<Num>> {
    let mut out = Vec::with_capacity(keys.len());
    for k in keys {
        out.push(value_at(obj, k, at, !matches!(*k, "x" | "y"))?);
    }
    let of = |name: &str| keys.iter().position(|k| *k == name).map(|i| out[i].f());
    if of("rpm").is_some_and(|v| v != v.trunc()) {
        return value(format!("{at}.rpm must be a whole number"));
    }
    if let (Some(d), Some(s)) = (of("depth"), of("stepdown")) {
        if d / s > 1000.0 {
            return value(format!("{at}.stepdown gives more than 1000 passes"));
        }
    }
    Ok(out)
}

fn fields(first: &[&'static str], stepover: bool) -> Vec<&'static str> {
    let mut keys = first.to_vec();
    keys.extend(CUT_FIELDS);
    if stepover {
        keys.push("stepover");
    }
    keys
}

fn header(clearance: Num, x: Num, y: Num, rpm: Num) -> Vec<String> {
    vec![
        TITLE.into(),
        "G21 G90 G17 G54".into(),
        format!("G0 Z{clearance}"),
        format!("G0 X{x} Y{y}"),
        format!("S{} M3", rpm.f() as i64),
    ]
}

fn passes(depth: Num, step: Num) -> std::ops::RangeInclusive<i64> {
    1..=millroom_py::round(depth.f() / step.f(), 9).ceil() as i64
}

fn pass_z(i: i64, step: Num, depth: Num) -> Num {
    -(Num::I(i) * step).min(depth).round(4)
}

fn close(mut lines: Vec<String>) -> String {
    lines.extend(["M5".into(), "M30".into(), String::new()]);
    lines.join("\n")
}

/// Trace a closed tool-centre rectangle. Stock top is G54 Z0.
pub fn draft(j: &Value, at: &str) -> Res<String> {
    if !j.is_object() {
        return value("Rectangle parameters required");
    }
    let v = cut_values(j, &fields(&["x", "y", "width", "height"], false), at)?;
    let [x, y, w, h, d, step, z, rpm, f, p] = v[..] else { unreachable!() };
    let mut lines = header(z, x, y, rpm);
    for i in passes(d, step) {
        lines.push(format!("G1 Z{} F{p}", pass_z(i, step, d)));
        for (a, b) in [(x + w, y), (x + w, y + h), (x, y + h), (x, y)] {
            lines.push(format!("G1 X{} Y{} F{f}", a.round(4), b.round(4)));
        }
    }
    lines.push(format!("G0 Z{z}"));
    Ok(close(lines))
}

/// Clear a finished rectangular pocket. Inside corners keep the cutter radius.
fn draft_pocket(j: &Value, tool: &Value, at: &str) -> Res<String> {
    if !j.is_object() || !tool.is_object() {
        return value("Pocket parameters and tool required");
    }
    let v = cut_values(j, &fields(&["x", "y", "width", "height"], true), at)?;
    let [x, y, w, h, d, step, z, rpm, f, p, stepover] = v[..] else { unreachable!() };
    let diameter = value_at(tool, "diameter", "tool", true)?;
    if stepover > diameter {
        return value(format!("{at}.stepover must not exceed tool.diameter ({diameter} mm)"));
    }
    for (key, size) in [("width", w), ("height", h)] {
        if size <= diameter {
            return value(format!("{at}.{key} must be larger than tool.diameter ({diameter} mm)"));
        }
    }
    let radius = diameter / Num::I(2);
    let (ix, iy) = ((x + radius).round(4), (y + radius).round(4));
    let (iw, ih) = ((w - diameter).round(4), (h - diameter).round(4));
    if ih.f() / stepover.f() > 10000.0 {
        return value(format!("{at}.stepover gives too many pocket rows"));
    }
    let mut rows = Vec::new();
    let mut cursor = iy;
    while cursor.f() < (iy + ih).f() - 1e-9 {
        rows.push(cursor.round(4));
        cursor = cursor + stepover;
    }
    if rows.last().is_none_or(|r| (r.f() - (iy + ih).f()).abs() > 1e-6) {
        rows.push((iy + ih).round(4));
    }
    let mut lines = header(z, ix, iy, rpm);
    for i in passes(d, step) {
        lines.push(format!("G0 X{ix} Y{}", rows[0]));
        lines.push(format!("G1 Z{} F{p}", pass_z(i, step, d)));
        for (n, row) in rows.iter().enumerate() {
            let target = if n % 2 == 0 { (ix + iw).round(4) } else { ix };
            lines.push(format!("G1 X{target} Y{row} F{f}"));
            if let Some(next) = rows.get(n + 1) {
                lines.push(format!("G1 X{target} Y{next} F{f}"));
            }
        }
        lines.push(format!("G1 X{ix} Y{iy} F{f}"));
        for (a, b) in [(ix + iw, iy), (ix + iw, iy + ih), (ix, iy + ih), (ix, iy)] {
            lines.push(format!("G1 X{} Y{} F{f}", a.round(4), b.round(4)));
        }
        lines.push(format!("G0 Z{z}"));
    }
    Ok(close(lines))
}

/// Cut a finished circular pocket or hole with G17 I/J full circles.
fn draft_circle(j: &Value, tool: &Value, at: &str) -> Res<String> {
    if !j.is_object() || !tool.is_object() {
        return value("Circle parameters and tool required");
    }
    let v = cut_values(j, &fields(&["x", "y", "diameter"], true), at)?;
    let [cx, cy, finished, d, step, z, rpm, f, p, stepover] = v[..] else { unreachable!() };
    let tool_d = value_at(tool, "diameter", "tool", true)?;
    if stepover > tool_d {
        return value(format!("{at}.stepover must not exceed tool.diameter ({tool_d} mm)"));
    }
    if finished.f() + 1e-9 < tool_d.f() {
        return value(format!("{at}.diameter {finished} mm is smaller than tool.diameter ({tool_d} mm)"));
    }
    let radius = ((finished - tool_d) / Num::I(2)).round(4);
    let mut rings = Vec::new();
    if radius.f() > 1e-9 {
        if radius.f() / stepover.f() > 10000.0 {
            return value(format!("{at}.stepover gives too many circle rings"));
        }
        let mut cursor = stepover.min(radius).min(tool_d / Num::I(2));
        while cursor.f() < radius.f() - 1e-9 {
            rings.push(cursor.round(4));
            cursor = cursor + stepover;
        }
        rings.push(radius);
    }
    let start_x = (cx + rings.first().copied().unwrap_or(Num::I(0))).round(4);
    let mut lines = header(z, start_x, cy, rpm);
    for i in passes(d, step) {
        let depth = pass_z(i, step, d);
        if rings.is_empty() {
            lines.push(format!("G0 X{cx} Y{cy}"));
            lines.push(format!("G1 Z{depth} F{p}"));
            lines.push(format!("G0 Z{z}"));
            continue;
        }
        lines.push(format!("G0 X{start_x} Y{cy}"));
        lines.push(format!("G1 Z{depth} F{p}"));
        for ring in &rings {
            let x = (cx + *ring).round(4);
            if *ring != rings[0] {
                lines.push(format!("G1 X{x} Y{cy} F{f}"));
            }
            lines.push(format!("G2 X{x} Y{cy} I{} J0 F{f}", -*ring));
        }
        lines.push(format!("G0 Z{z}"));
    }
    Ok(close(lines))
}

/// `obj.get("kind") or "rectangle"`.
fn kind_of(obj: &Value) -> String {
    get_true(obj, "kind").map_or_else(|| "rectangle".into(), str)
}

/// Post one geometry object. `stock_bottom` (stock[2]) places profile tabs.
/// Post one geometry object. `stock` is the box of the board; its bottom places tabs.
pub fn draft_shape(shape: &Value, tool: &Value, at: &str, stock_bottom: Option<Num>, stock: Option<&Value>) -> Res<String> {
    draft_beside(shape, tool, at, stock_bottom, stock, &[])
}

fn draft_beside(
    shape: &Value,
    tool: &Value,
    at: &str,
    stock_bottom: Option<Num>,
    stock: Option<&Value>,
    others: &[millroom_cam::flat::Shape],
) -> Res<String> {
    if !shape.is_object() {
        return value(format!("{at} must be an object"));
    }
    if ["rectangle", "pocket", "circle", "sheet", "profile"].contains(&kind_of(shape).as_str())
        && shape.get("finish").is_some_and(|f| !f.is_null() && *f != false)
    {
        return value(format!("{at}.finish does not work with kind {}. For a finishing pass use area (a pocket) or contour (a hole or a part) with the same sizes", kind_of(shape)));
    }
    match kind_of(shape).as_str() {
        "rectangle" => draft(shape, at),
        "pocket" => draft_pocket(shape, tool, at),
        "circle" => draft_circle(shape, tool, at),
        "sheet" => sheet::draft_sheet(shape, tool, at),
        "profile" => sheet::draft_profile(shape, tool, at, stock_bottom),
        kind if millroom_cam::KINDS.contains(&kind) => {
            Ok(millroom_cam::post(kind, shape, tool, at, millroom_cam::box_of(stock), others).map_err(|e| PyError::new(Kind::Value, e))?)
        }
        kind => value(format!("{at}.kind is unknown · {kind}")),
    }
}

/// The program of one entry of `ops` and the tabs it leaves, for the check of what the entries do to each other.
/// None when it cannot be posted.
pub fn with_tabs(ops: &[Value], i: usize, tool: &Value, stock: Option<&Value>) -> Option<millroom_cam::tabs::Posted> {
    let bottom = stock.and_then(Value::as_array).filter(|s| s.len() == 6).and_then(|s| number(&s[2]));
    let (op, at) = (ops.get(i).filter(|o| o.is_object())?, format!("operations[{i}]"));
    let others = beside(ops, i, tool);
    let kind = kind_of(op);
    if millroom_cam::KINDS.contains(&kind.as_str()) {
        return millroom_cam::posted(&kind, op, tool, &at, millroom_cam::box_of(stock), &others).ok();
    }
    let source = draft_beside(op, tool, &at, bottom, stock, &others).ok()?;
    let tabs = if matches!(kind.as_str(), "profile" | "sheet") { sheet::tabs_of(op, tool, &at, bottom).ok()? } else { vec![] };
    Some((source, tabs))
}

/// Only a lead looks beyond its own outline.
fn beside(ops: &[Value], i: usize, tool: &Value) -> Vec<millroom_cam::flat::Shape> {
    if ops[i].get("lead").is_some() { millroom_cam::check::parts_of_others(ops, i, tool) } else { vec![] }
}

/// Program comments free of parentheses, semicolons and line breaks.
pub fn comment_text(text: &str) -> String {
    let keep = |c: char| c.is_ascii_alphanumeric() || " _.,+#/-".contains(c);
    let clean: String = text.chars().map(|c| if keep(c) { c } else { ' ' }).collect();
    strip(&clean).into()
}

fn is_spindle(line: &str) -> bool {
    line.strip_prefix('S')
        .and_then(|t| t.strip_suffix(" M3"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn spindle_at(lines: &[&str]) -> Res<usize> {
    lines
        .iter()
        .position(|t| is_spindle(t))
        .ok_or_else(|| PyError::new(Kind::Other, "The draft has no spindle start"))
}

/// Post a list of geometry objects with one tool as one program, in list order.
pub fn draft_operations(operations: &Value, tool: &Value, stock_bottom: Option<Num>, stock: Option<&Value>) -> Res<String> {
    let ops = match operations.as_array() {
        Some(a) if !a.is_empty() && a.len() <= MAX_OPERATIONS => a,
        _ => return value(format!("operations must be a list of 1 to {MAX_OPERATIONS} entries")),
    };
    let mut posted = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        let at = format!("operations[{i}]");
        if !op.is_object() {
            return value(format!("{at} must be an object"));
        }
        match millroom_py::get(op, "name") {
            None => {}
            Some(Value::String(s)) if s.chars().count() <= 80 => {}
            Some(_) => return value(format!("{at}.name must be text of at most 80 characters")),
        }
        let others = beside(ops, i, tool);
        posted.push((op, draft_beside(op, tool, &at, stock_bottom, stock, &others)?));
    }
    let mut clearance = None;
    for op in ops {
        let v = number(&op["clearance"]).unwrap_or(Num::I(0));
        clearance = Some(clearance.map_or(v, |c: Num| c.max(v)));
    }
    let clearance = clearance.unwrap_or(Num::I(0));
    let mut program: Vec<String> = Vec::new();
    let mut bodies: Vec<String> = Vec::new();
    for (i, (op, text)) in posted.iter().enumerate() {
        let lines: Vec<&str> = text.split('\n').collect();
        let spindle = spindle_at(&lines)?;
        let (head, mut body) = (&lines[..spindle], &lines[spindle + 1..]);
        while let [rest @ .., "" | "M5" | "M30"] = body {
            body = rest;
        }
        for t in head.iter().filter(|t| t.starts_with('(')) {
            if !program.iter().any(|p| p == t) {
                program.push((*t).into());
            }
        }
        let mut label = format!("OP {} OF {} - {}", i + 1, posted.len(), kind_of(op));
        let name = op.get("name").and_then(Value::as_str).map(comment_text).unwrap_or_default();
        if !name.is_empty() {
            label += &format!(" - {name}");
        }
        bodies.push(format!("({label})"));
        bodies.push(format!("G0 Z{clearance}"));
        bodies.extend(head.iter().filter(|t| t.starts_with("G0 X")).map(|t| t.to_string()));
        bodies.push(lines[spindle].into());
        bodies.extend(body.iter().map(|t| t.to_string()));
    }
    let sheet = ops.iter().any(|op| op.get("kind").and_then(Value::as_str) == Some("sheet"));
    program.push(if sheet { "G21 G90 G17 G40 G54" } else { "G21 G90 G17 G54" }.into());
    program.extend(bodies);
    Ok(close(program))
}

/// Dust collector in the VAC outlet: M8 before the first M3, M9 before the final M5.
/// The controller waits for the router to spin up after M3, so M8 after it would start the vacuum late.
pub fn with_vacuum(source: &str) -> Res<String> {
    let mut lines: Vec<&str> = source.split('\n').collect();
    let start = spindle_at(&lines)?;
    let stop = lines
        .iter()
        .rposition(|t| *t == "M5")
        .ok_or_else(|| PyError::new(Kind::Value, "'M5' is not in list"))?;
    lines.insert(stop, "M9");
    lines.insert(start, "M8");
    Ok(lines.join("\n"))
}

/// Post the job's program. `job.vacuum` false leaves out M8 and M9.
pub fn program_from(job: &Value) -> Res<String> {
    let vacuum = match job.get("vacuum") {
        None => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => return value("vacuum must be true or false"),
    };
    let source = plain_program(job)?;
    if vacuum { with_vacuum(&source) } else { Ok(source) }
}

fn plain_program(job: &Value) -> Res<String> {
    let Some(j) = job.as_object() else {
        return value("Job or rectangle parameters required");
    };
    let bottom = match job.get("stock").and_then(Value::as_array) {
        Some(s) if s.len() == 6 => number(&s[2]),
        _ => None,
    };
    let empty = Value::Object(Default::default());
    let tool = get_true(job, "tool").unwrap_or(&empty);
    if let Some(ops) = j.get("operations") {
        return draft_operations(ops, tool, bottom, job.get("stock"));
    }
    if let Some(shape) = j.get("shape") {
        return draft_shape(shape, tool, "shape", bottom, job.get("stock"));
    }
    match j.get("rectangle") {
        Some(r) if !j.contains_key("width") => draft(r, "rectangle"),
        _ => draft(job, "rectangle"),
    }
}

/// An optional true/false field with a default; the message is the generator's.
pub fn flag(obj: &Value, key: &str, default: bool, at: &str) -> Res<bool> {
    match obj.get(key) {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => value(format!("{at}.{key} must be true or false")),
    }
}
