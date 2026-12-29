//! Read-only, checksum-pinned historical NC replay. Never returns clearance.
use crate::app::App;
use crate::util::{list, read, read_json, text};
use crate::workshop::COMMENT;
use millroom_py::{dumps, format_g as g, get_true, item, loads, number, sha256, split_lines, str, strip, type_error, type_name, value, Res};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::f64::consts::TAU;
use std::sync::{Arc, LazyLock};

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Z])([+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+))").unwrap());
const GS: [f64; 11] = [0.0, 1.0, 2.0, 17.0, 21.0, 43.0, 53.0, 54.0, 90.0, 91.1, 94.0];
const MS: [f64; 8] = [0.0, 2.0, 3.0, 5.0, 6.0, 8.0, 9.0, 30.0];

/// `int(v)`
pub fn index(v: &Value) -> Res<i64> {
    match v {
        Value::Bool(b) => Ok(*b as i64),
        Value::String(s) => match strip(s).parse() {
            Ok(n) => Ok(n),
            Err(_) => value(format!("invalid literal for int() with base 10: {}", millroom_py::repr(v))),
        },
        _ => match number(v) {
            Some(n) => Ok(n.f() as i64),
            None => type_error(format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                type_name(v)
            )),
        },
    }
}

fn axis(p: &Map<String, Value>, k: &str) -> f64 {
    p.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn has_xyz(p: &Map<String, Value>) -> bool {
    ["X", "Y", "Z"].iter().all(|k| p.contains_key(*k))
}

/// The moves and what stopped or limits the replay.
fn trace(source: &str) -> (Vec<Value>, Vec<String>) {
    let mut moves = Vec::new();
    let mut errors = Vec::new();
    let mut pos: Map<String, Value> = Map::new();
    let mut mode: Option<f64> = None;
    let (mut feed, mut diameter) = (Value::Null, Value::Null);
    let (mut spindle, mut ended) = (false, false);
    let mut modes: Vec<f64> = Vec::new();
    for (i, raw) in split_lines(source).into_iter().enumerate() {
        let n = i + 1;
        let plain = COMMENT.replace_all(raw, "");
        let line = plain.split(';').next().unwrap_or("").to_uppercase();
        let line = strip(&line);
        if matches!(line, "" | "%") {
            continue;
        }
        let words: Vec<(char, f64)> = WORD
            .captures_iter(line)
            .map(|c| (c[1].chars().next().unwrap_or(' '), c[2].parse().unwrap_or(f64::NAN)))
            .collect();
        if ended
            || !strip(&WORD.replace_all(line, "")).is_empty()
            || words.iter().any(|(k, v)| !"NGMXYZAFSTHIJ".contains(*k) || !v.is_finite())
        {
            errors.push(format!("L{n} unsupported block, trace stopped"));
            break;
        }
        let w = |k: char| words.iter().rev().find(|(l, _)| *l == k).map(|(_, v)| *v);
        let gs: Vec<f64> = words.iter().filter(|(k, _)| *k == 'G').map(|(_, v)| *v).collect();
        if gs.iter().any(|v| !GS.contains(v)) || !MS.contains(&w('M').unwrap_or(0.0)) {
            errors.push(format!("L{n} unknown command, trace stopped"));
            break;
        }
        for v in &gs {
            if !modes.contains(v) {
                modes.push(*v);
            }
            if *v <= 2.0 {
                mode = Some(*v);
            }
        }
        if let Some(m) = w('M') {
            if m == 3.0 || m == 5.0 {
                spindle = m == 3.0;
                let speed = w('S').unwrap_or(0.0);
                if spindle && speed <= 1.0 {
                    errors.push(format!("L{n} verify spindle speed S{}", g(speed)));
                }
            }
            if m == 0.0 || m == 6.0 {
                errors.push(format!("L{n} verify manual stop or tool change and offsets"));
            }
            ended |= m == 2.0 || m == 30.0;
        }
        if gs.contains(&43.0) {
            let h = w('H');
            diameter = match h {
                Some(4.0) => 1.6.into(),
                Some(5.0) => 6.into(),
                _ => Value::Null,
            };
            errors.push(format!("L{n} confirm G43 H{} and installed cutter", g(h.unwrap_or(0.0))));
        }
        if let Some(f) = w('F') {
            feed = f.into();
        }
        let axes: Vec<(&str, f64)> =
            [("X", 'X'), ("Y", 'Y'), ("Z", 'Z'), ("A", 'A')].iter().filter_map(|(s, k)| Some((*s, w(*k)?))).collect();
        if axes.is_empty() {
            continue;
        }
        let Some(m) = mode.filter(|_| modes.contains(&21.0) && modes.contains(&90.0)) else {
            errors.push(format!("L{n} unknown motion mode, trace stopped"));
            break;
        };
        let mut emit = |p: Map<String, Value>| {
            moves.push(json!({"line": n, "end": p, "rapid": m == 0.0, "feed": feed, "diameter": diameter}))
        };
        if gs.contains(&53.0) {
            for (k, _) in &axes {
                pos.shift_remove(*k);
            }
            emit(Map::new());
            errors.push(format!("L{n} G53 omitted, machine transform unknown"));
            continue;
        }
        if m != 0.0 && (!spindle || feed.as_f64().is_none_or(|f| f <= 0.0)) {
            errors.push(format!("L{n} check spindle and feed"));
        }
        if m == 2.0 {
            let (i, j) = (w('I').unwrap_or(0.0), w('J').unwrap_or(0.0));
            if !has_xyz(&pos)
                || axes.iter().any(|(k, v)| pos.get(*k).and_then(Value::as_f64) != Some(*v))
                || i.hypot(j) == 0.0
            {
                errors.push(format!("L{n} unsupported arc, trace stopped"));
                break;
            }
            for step in 1..180 {
                let (sin, cos) = (TAU * step as f64 / 180.0).sin_cos();
                let mut p = pos.clone();
                p.insert("X".into(), (axis(&pos, "X") + i - i * cos - j * sin).into());
                p.insert("Y".into(), (axis(&pos, "Y") + j + i * sin - j * cos).into());
                emit(p);
            }
            errors.push(format!("L{n} assumed XY relative I/J full circle, constant Z, no thread pitch"));
        }
        for (k, v) in &axes {
            pos.insert(k.to_string(), (*v).into());
        }
        emit(pos.clone());
    }
    if !ended {
        errors.push("No interpreted program end".into());
    }
    if !modes.contains(&54.0) {
        errors.push("Work offset inherited".into());
    }
    (moves, errors)
}

impl App {
    pub fn archive_catalog(&self) -> Res<Value> {
        let path = self.root.join("private/masso-20261220/manifest.json");
        if !path.exists() {
            return Ok(json!([]));
        }
        let mut rows = Vec::new();
        for row in read_json(&path)?.as_array().into_iter().flatten() {
            let file = text(row, "file")?;
            if !file.contains('/') && file.ends_with(".nc") && get_true(row, "sha256").is_some() {
                rows.push(row.clone());
            }
        }
        Ok(rows.into())
    }

    /// `{job, source, report}` of one archived program. File and profile are checked on every call.
    pub fn archive_load(&self, index: i64) -> Res<Arc<Value>> {
        let rows = self.archive_catalog()?;
        let Some(row) = usize::try_from(index).ok().and_then(|i| rows.get(i)) else {
            return value("Unknown program");
        };
        let name = text(row, "file")?;
        let path = self.root.join("private/masso-20261220").join(name);
        if path.is_symlink() || !path.is_file() {
            return value("Missing original");
        }
        let raw = read(&path)?;
        let digest = sha256(&raw);
        if row["sha256"] != digest.as_str() {
            return value("Original checksum mismatch");
        }
        let profile = dumps(&self.profile()?).into_bytes();
        let key = self.replay_key(&digest, name, &profile)?;
        let mut last = self.replay.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, v)) = last.as_ref().filter(|(k, _)| *k == key) {
            return Ok(v.clone());
        }
        let large = raw.len() >= 1_000_000;
        let source = crate::util::decode(raw)?;
        let cached = if large { self.cache_read("trace", &key) } else { None };
        let result = match cached {
            Some(mut v) => {
                v["source"] = source.into();
                v
            }
            None => {
                let (job, report) = self.replay_build(&source, name, &digest, &loads(&profile)?)?;
                let mut kept = json!({"job": job, "report": report});
                if large {
                    self.cache_write("trace", &key, &kept);
                }
                kept["source"] = source.into();
                kept
            }
        };
        let result = Arc::new(result);
        *last = Some((key, result.clone()));
        Ok(result)
    }

    fn replay_build(&self, source: &str, name: &str, digest: &str, profile: &Value) -> Res<(Value, Value)> {
        let strict = self.review(source, profile, None)?;
        let (moves, errors) = trace(source);
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        let (mut rotary, mut radius) = (false, 0.0f64);
        for m in &moves {
            let Some(p) = m["end"].as_object().filter(|p| m["rapid"] == false && has_xyz(p)) else { continue };
            for (i, k) in ["X", "Y", "Z"].into_iter().enumerate() {
                low[i] = low[i].min(axis(p, k));
                high[i] = high[i].max(axis(p, k));
            }
            rotary |= p.contains_key("A");
            radius = radius.max(axis(p, "Y").hypot(axis(p, "Z")));
        }
        if low[0].is_infinite() {
            return value("No feed path");
        }
        let stock = if rotary {
            json!([low[0], -radius, -radius, high[0], radius, radius])
        } else {
            let floor: Value = if low[2] < -1.0 { low[2].into() } else { (-1).into() };
            json!([low[0], low[1], floor, high[0], high[1], 0])
        };
        let diameter = moves.iter().map(|m| &m["diameter"]).find(|d| !d.is_null()).cloned().unwrap_or_else(|| 6.into());
        let job = json!({
            "brief": name, "stock": stock, "fixtures": [],
            "tool": {
                "name": if rotary { "Header estimate" } else { "6 mm placeholder" },
                "diameter": diameter, "stickout": 30, "flute": 30, "holder": 32,
            },
        });
        let mut notes: Vec<String> =
            list(&strict, "errors").iter().take(3).map(|e| format!("Strict lint · {}", str(e))).collect();
        notes.extend(errors);
        let report = json!({
            "status": "BLOCKED", "sha256": digest, "review_status": strict["status"], "moves": moves,
            "rotary": rotary, "errors": notes, "missing": item(&strict, "missing")?,
            "insight": strict.get("insight"),
            "limitations": [
                "Read-only replay. Stock inferred from feed extents. Tool reach, initial approach, fixture clearance and timing unknown.",
                if rotary {
                    "A about X with assumed zero and direction, center 65 mm above bed. Flat views show XYZ."
                } else {
                    "Stock top assumed Z0."
                },
            ],
        });
        Ok((job, report))
    }
}
