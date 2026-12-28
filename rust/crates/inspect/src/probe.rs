//! Port of `scripts/probe.py`: documented XYZ probe points as text.
//! The MASSO USB digitize format is unverified.
use crate::csv::{header, rows, sniff};
use crate::text::{b64decode, digit, float, is_word, utf8};
use millroom_py::{get_true, is_space, split_lines, strip, type_error, type_name, value, Res};
use serde_json::{json, Value};

const NOTES: [&str; 3] = [
    "MASSO G38.6 USB digitize file format is not documented in local evidence.",
    "Imported points are unverified work coordinates. Probe hardware, tip radius and offsets are unknown.",
    "Plotting points cannot authorize machining or set work zero.",
];
const NC_WORDS: [&str; 9] = ["G0", "G1", "G2", "G3", "G38", "M3", "M30", "G21", "G90"];

type Point = ([f64; 3], usize);

fn finite(p: &[f64; 3]) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() <= 1e6)
}

/// A line that starts with an X word; spaces before it may include line ends.
fn starts_with_x(text: &str) -> bool {
    text.char_indices().filter(|(_, c)| matches!(c, 'X' | 'x')).any(|(i, _)| {
        let before = text[..i].trim_end_matches(is_space);
        before.is_empty() || text[before.len()..i].contains('\n')
    })
}

/// The last X, Y and Z word of a line.
fn xyz_words(line: &str) -> Option<[f64; 3]> {
    let s: Vec<char> = line.chars().collect();
    let skip = |mut i: usize| {
        while s.get(i).copied().is_some_and(is_space) {
            i += 1;
        }
        i
    };
    let digits = |from: usize, out: &mut String| {
        let mut i = from;
        while let Some(d) = s.get(i).copied().and_then(digit) {
            out.push(d);
            i += 1;
        }
        i
    };
    let mut found = [None; 3];
    let mut at = 0;
    while at < s.len() {
        let axis = match s[at] {
            'X' | 'x' => 0,
            'Y' | 'y' => 1,
            'Z' | 'z' => 2,
            _ => {
                at += 1;
                continue;
            }
        };
        let mut i = skip(at + 1);
        if matches!(s.get(i), Some(':' | '=')) {
            i = skip(i + 1);
        }
        let mut text = String::new();
        if let Some(sign @ ('+' | '-')) = s.get(i) {
            text.push(*sign);
            i += 1;
        }
        let whole = digits(i, &mut text);
        let mut end = whole;
        if s.get(whole) == Some(&'.') {
            text.push('.');
            end = digits(whole + 1, &mut text);
        }
        // A point needs a digit on one side.
        if whole == i && end <= i + 1 {
            at += 1;
            continue;
        }
        found[axis] = text.parse::<f64>().ok();
        at = end;
    }
    Some([found[0]?, found[1]?, found[2]?])
}

fn csv_points(text: &str) -> Res<Vec<Point>> {
    let sample = split_lines(text);
    let Some(dialect) = sniff(&sample[..sample.len().min(8)].join("\n")) else { return Ok(Vec::new()) };
    let rows = rows(text, dialect)?;
    let names = rows.first().map(|r| header(r)).unwrap_or_default();
    let (Some(&x), Some(&y), Some(&z)) = (names.get("x"), names.get("y"), names.get("z")) else {
        return Ok(Vec::new());
    };
    let read = |row: &Vec<String>| Some([float(row.get(x)?)?, float(row.get(y)?)?, float(row.get(z)?)?]);
    Ok((2..).zip(&rows[1..]).filter_map(|(n, row)| Some((read(row).filter(finite)?, n))).collect())
}

fn result(status: &str, format: Option<&str>, points: &[Point], extra: Option<&str>, name: &Value) -> Value {
    let points: Vec<Value> =
        points.iter().map(|([x, y, z], line)| json!({"x": x, "y": y, "z": z, "line": line})).collect();
    let notes: Vec<&str> = NOTES.into_iter().chain(extra).collect();
    json!({"status": status, "format": format, "points": points, "notes": notes, "name": name})
}

pub fn parse_probe(text: &str, name: &Value) -> Res<Value> {
    if strip(text).is_empty() {
        return value("Empty probe file");
    }
    if text.chars().count() > 1_000_000 {
        return value("Probe file too large");
    }
    let text = text.trim_start_matches('\u{feff}');
    let nc = text.split(|c| !is_word(c)).any(|w| NC_WORDS.iter().any(|k| k.eq_ignore_ascii_case(w)));
    if nc && !starts_with_x(text) {
        let note = "File looks like NC or G38 probing code, not a documented point list. \
                    No MASSO probe sample is present locally.";
        return Ok(result("UNSUPPORTED", None, &[], Some(note), name));
    }
    let points = csv_points(text)?;
    if !points.is_empty() {
        return Ok(result("IMPORTED", Some("csv-xyz"), &points, None, name));
    }
    let points: Vec<Point> =
        (1..).zip(split_lines(text)).filter_map(|(n, l)| Some((xyz_words(l).filter(finite)?, n))).collect();
    if !points.is_empty() {
        return Ok(result("IMPORTED", Some("xyz-words"), &points, None, name));
    }
    let note = "No documented XYZ point list found. Provide CSV columns X,Y,Z or lines with X Y Z words.";
    Ok(result("UNSUPPORTED", None, &[], Some(note), name))
}

/// `POST /api/probe`.
pub fn handle(data: &Value) -> Res<Value> {
    if !data.is_object() {
        return value("Probe import requires JSON");
    }
    let empty = json!("");
    let name = get_true(data, "name").unwrap_or(&empty);
    let raw;
    let text = match (millroom_py::get(data, "text"), get_true(data, "content_b64")) {
        (Some(Value::String(s)), _) => s.as_str(),
        (Some(_), _) | (None, None) => "",
        (None, Some(Value::String(s))) => {
            raw = b64decode(s)?;
            utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw))?
        }
        (None, Some(v)) => {
            return type_error(format!(
                "argument should be a bytes-like object or ASCII string, not '{}'",
                type_name(v)
            ))
        }
    };
    parse_probe(text, name)
}
