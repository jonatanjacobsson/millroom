//! Sizes and requests in a brief that a supplied job does not carry out.
use crate::build::part_request;
use crate::rx::guarded;
use crate::spec::fmt;
use crate::talk::{conversation_turns, merge};
use crate::words::MACHINING_REQUESTS;
use crate::{show, unique};
use millroom_py::{get_true, number, type_error, type_name, value, Kind, Num, PyError, Res};
use serde_json::{Map, Value};

pub fn brief_conflicts(brief: Option<&Value>, job: &Value) -> Res<Vec<String>> {
    guarded(|| compare(brief, job))
}

fn differs(a: Num, b: Option<&Value>) -> bool {
    b.and_then(number).is_none_or(|b| (a - b).abs().f() > 1e-6)
}

/// `dict(v)`.
fn as_dict(v: &Value) -> Res<Map<String, Value>> {
    match v {
        Value::Object(m) => Ok(m.clone()),
        Value::Array(a) if a.is_empty() => Ok(Map::new()),
        Value::String(s) if s.is_empty() => Ok(Map::new()),
        Value::String(_) => value("A sheet part or hole must be an object"),
        _ => type_error(format!("'{}' object is not a sheet part or hole", type_name(v))),
    }
}

/// `v or []` of a list.
fn listed<'a>(v: &'a Value, key: &str) -> Res<&'a [Value]> {
    match get_true(v, key) {
        None => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        Some(other) => type_error(format!("{key} must be a list, not '{}'", type_name(other))),
    }
}

/// Every geometry object of the job, sheet parts and their holes included.
fn geometry(job: &Value) -> Res<Vec<Map<String, Value>>> {
    let single;
    let entries: &[Value] = match get_true(job, "operations") {
        Some(Value::Array(a)) => a,
        Some(Value::Bool(_) | Value::Number(_)) => return type_error("operations must be a list"),
        Some(_) => &[],
        None => {
            single = get_true(job, "shape").or_else(|| job.get("rectangle")).cloned();
            single.as_slice()
        }
    };
    let as_kind = |v: &Value, kind: &str| -> Res<Map<String, Value>> {
        let mut out = as_dict(v)?;
        out.insert("kind".into(), kind.into());
        out.insert("depth".into(), Value::Null);
        Ok(out)
    };
    let mut flat = Vec::new();
    for entry in entries {
        let Value::Object(fields) = entry else { continue };
        if fields.get("kind").and_then(Value::as_str) != Some("sheet") {
            flat.push(fields.clone());
            continue;
        }
        for part in listed(entry, "parts")? {
            flat.push(as_kind(part, "profile")?);
            if !part.is_object() {
                return Err(PyError::new(Kind::Attribute, "A sheet part must be an object"));
            }
            for hole in listed(part, "holes")? {
                flat.push(as_kind(hole, "circle")?);
            }
        }
    }
    Ok(flat)
}

/// The words ask for a finishing pass, not for a milling direction or a spring pass.
fn asks_finish(source: &str) -> bool {
    let s = source.to_lowercase();
    s.starts_with("finish") || s == "finskär" || s == "roughing"
}

/// An operation of the job has a finishing pass.
fn finishes(job: &Value) -> bool {
    let on = |v: &Value| v.get("finish").is_some_and(|f| !f.is_null() && *f != false);
    job.get("shape").is_some_and(on) || job.get("operations").and_then(Value::as_array).is_some_and(|a| a.iter().any(on))
}

fn compare(brief: Option<&Value>, job: &Value) -> Res<Vec<String>> {
    let state = merge(&conversation_turns(brief, None)?);
    if !job.is_object() {
        return Err(PyError::new(Kind::Attribute, format!("'{}' object has no attribute 'get'", type_name(job))));
    }
    let mut problems: Vec<String> = state
        .unsupported
        .iter()
        .filter(|(label, _)| MACHINING_REQUESTS.iter().chain(&["inch"]).any(|m| label.starts_with(m)))
        .filter(|(label, source)| !(label.starts_with("finishing pass") && asks_finish(source) && finishes(job)))
        .map(|(label, source)| format!("{label} (“{source}”) is not in the supplied job"))
        .collect();
    let mut clash = |what: String, said: Value, has: Option<&Value>| {
        problems.push(format!("{what}: brief says {}, job has {}", show(&said), show(has.unwrap_or(&Value::Null))));
    };

    let stock = job.get("stock").and_then(Value::as_array).filter(|s| s.len() == 6);
    let stock: Option<Vec<Num>> = stock.and_then(|s| s.iter().map(number).collect());
    let size = stock.map(|s| [s[3] - s[0], s[4] - s[1], s[5] - s[2]]);
    for (axis, (said, _)) in &state.stock.0 {
        if let Some(size) = &size {
            let has = size[(*axis as u8 - b'x') as usize].json();
            if differs(*said, Some(&has)) {
                clash(format!("stock {}", axis.to_ascii_uppercase()), said.json(), Some(&has));
            }
        }
    }
    let diameter = job.get("tool").and_then(|t| t.get("diameter"));
    if let Some((said, _)) = state.cutter.as_ref().filter(|c| differs(c.0, diameter)) {
        clash("cutter diameter".into(), said.json(), diameter);
    }
    let allowance = job.get("breakthrough_allowance_mm");
    if let Some((said, _)) = state.allowance.as_ref().filter(|a| differs(a.0, allowance)) {
        clash("breakthrough allowance".into(), said.json(), allowance);
    }

    let flat = geometry(job)?;
    if flat.is_empty() {
        // Posted G-code: only the setup values above can be compared.
        return Ok(problems);
    }
    let kind = |e: &Map<String, Value>| e.get("kind").and_then(Value::as_str).map(str::to_string);
    let profiles = flat.iter().filter(|e| kind(e).as_deref() == Some("profile")).count();
    let mut open = Vec::new();
    for f in &state.features {
        let label = match f.kind {
            "round" => "round pocket",
            "part" => "cut-out part",
            other => other,
        };
        let found: Vec<&Map<String, Value>> = flat
            .iter()
            .filter(|e| match (f.kind, e.get("kind").unwrap_or(&Value::Null)) {
                ("groove", Value::Null) => true,
                (wanted, Value::String(k)) => match wanted {
                    "pocket" => k == "pocket",
                    "groove" => k == "rectangle",
                    "part" => k == "profile",
                    _ => k == "circle",
                },
                _ => false,
            })
            .collect();
        let part = f.kind == "part";
        if part && !part_request(f) {
            continue;
        }
        let Some(first) = found.first() else {
            if f.kind != "groove" || f.keys().iter().any(|k| *k != "corners") {
                open.push(format!("brief asks for a {label}; the job has none"));
            }
            continue;
        };
        let mut clash = |what: &str, said: Value, has: Value| {
            open.push(format!("{label} {what}: brief says {}, job has {}", show(&said), show(&has)));
        };
        let has = |key: &str| first.get(key).cloned().unwrap_or(Value::Null);
        for (key, other) in [("width", "height"), ("height", "width"), ("diameter", ""), ("depth", "")] {
            let Some(said) = f.num(key).filter(|_| !(part && key == "depth")) else { continue };
            let nowhere = |key: &str| found.iter().all(|e| differs(said, e.get(key)));
            // A part may have been turned.
            if nowhere(key) && (!part || other.is_empty() || nowhere(other)) {
                clash(key, said.json(), has(key));
            }
        }
        let thickness = size.map(|s| s[2].f()).filter(|t| *t != 0.0);
        if let (true, Some(thickness)) = (f.has("through"), thickness) {
            let deep = |e: &&Map<String, Value>| {
                e.get("depth").and_then(number).is_some_and(|d| d.f() >= thickness - 1e-6)
            };
            if !found.iter().any(deep) {
                clash("depth", "through".into(), has("depth"));
            }
        }
        if let Some(count) = f.num("count").filter(|n| n.f() != 0.0) {
            let expected = if part { count } else { count * Num::I(profiles.max(1) as i64) };
            let is = |n: Num| found.len() as f64 == n.f();
            if !is(expected) && (part || !is(count)) {
                clash("count", expected.json(), found.len().into());
            }
        }
        let Some([size_x, size_y, _]) = size.filter(|_| profiles == 0) else { continue };
        let half = |v: Num| v / Num::I(2);
        let mut points = Vec::new();
        if let Some((given, _)) = &f.coords {
            points.clone_from(given);
            if let (true, "pocket" | "groove", Some(w), Some(h)) =
                (f.has("centered"), f.kind, f.num("width"), f.num("height"))
            {
                points = points.into_iter().map(|(x, y)| (x - half(w), y - half(h))).collect();
            }
        } else if let Some(i) = f.num("inset") {
            points = vec![(i, i), (size_x - i, i), (size_x - i, size_y - i), (i, size_y - i)];
        } else if f.has("centered") {
            let round = matches!(f.kind, "round" | "hole");
            let side = |key: &str| if round { Some(Num::I(0)) } else { first.get(key).and_then(number) };
            if let (Some(w), Some(h)) = (side("width"), side("height")) {
                points = vec![(half(size_x - w), half(size_y - h))];
            }
        }
        let off = |(x, y): &&(Num, Num)| found.iter().all(|e| differs(*x, e.get("x")) || differs(*y, e.get("y")));
        if let Some((x, y)) = points.iter().find(off) {
            let at = |key: &str| fmt(first.get(key).and_then(number));
            clash(
                "position",
                format!("X{} Y{}", x.g(), y.g()).into(),
                format!("X{} Y{}", at("x"), at("y")).into(),
            );
        }
    }
    problems.extend(open);
    Ok(unique(problems))
}
