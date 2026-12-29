//! Machine profile validation, reproducing the reference for any JSON value.
use crate::arcs::{PyErr, Res};
use serde_json::{Map, Value};
use std::cmp::Ordering;

const KEYS: [&str; 9] = [
    "setup_source",
    "installed_tool",
    "firmware",
    "g54_tool_center_bounds_mm",
    "clearance_z_mm",
    "lowest_tip_z_mm",
    "max_feed_mm_min",
    "max_plunge_mm_min",
    "rpm_range",
];

/// Typed limits. Only built from a profile that passed validation.
#[derive(Default, Clone)]
pub struct Profile {
    pub bounds: Option<[(f64, f64); 3]>,
    pub clear: Option<f64>,
    pub lowest: Option<f64>,
    pub max_feed: Option<f64>,
    pub max_plunge: Option<f64>,
    /// How fast A may turn while cutting, in degrees a minute. It may be left out: A then counts like X and Y.
    pub max_a_feed: Option<f64>,
    pub rpm: Option<(f64, f64)>,
    /// The stated software is V6 or later, so its new codes are known.
    pub v6: bool,
}

/// Python `number()`: a finite int or float, not a bool.
fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        _ => None,
    }
}

fn pair(v: Option<&Value>) -> Option<(f64, f64)> {
    let Some(Value::Array(a)) = v else {
        return None;
    };
    if a.len() != 2 {
        return None;
    }
    let lo = number(&a[0])?;
    let hi = number(&a[1])?;
    if lo < hi {
        Some((lo, hi))
    } else {
        None
    }
}

fn is_missing(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        _ => false,
    }
}

fn is_some(v: Option<&Value>) -> bool {
    !matches!(v, None | Some(Value::Null))
}

fn py_isspace_str_blank(s: &str) -> bool {
    s.chars().all(crate::pyfmt::py_isspace)
}

fn numeric_kind(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

fn py_eq(a: &Value, b: &Value) -> bool {
    if let (Some(x), Some(y)) = (numeric_kind(a), numeric_kind(b)) {
        return x == y;
    }
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| py_eq(v, w)))
        }
        _ => false,
    }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) => {
            if n.is_f64() {
                "float"
            } else {
                "int"
            }
        }
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// Python `a <= b` for JSON values. Unorderable pairs raise TypeError.
fn py_le(a: &Value, b: &Value) -> Res<bool> {
    Ok(py_cmp(a, b)? != Ordering::Greater)
}

fn py_cmp(a: &Value, b: &Value) -> Res<Ordering> {
    if let (Some(x), Some(y)) = (numeric_kind(a), numeric_kind(b)) {
        return Ok(x.partial_cmp(&y).unwrap_or(Ordering::Less));
    }
    match (a, b) {
        (Value::String(x), Value::String(y)) => Ok(x.cmp(y)),
        (Value::Array(x), Value::Array(y)) => {
            for (p, q) in x.iter().zip(y) {
                if !py_eq(p, q) {
                    return py_cmp(p, q);
                }
            }
            Ok(x.len().cmp(&y.len()))
        }
        _ => Err(PyErr::other(format!(
            "'<=' not supported between instances of '{}' and '{}'",
            type_name(a),
            type_name(b)
        ))),
    }
}

/// `(errors, missing)`; an Err means the reference would raise.
pub fn validate(cfg: &Map<String, Value>, compat: bool) -> Res<(Vec<String>, Vec<&'static str>)> {
    let mut errors = Vec::new();
    let missing: Vec<&'static str> = KEYS
        .iter()
        .copied()
        .filter(|k| is_missing(cfg.get(*k)))
        .collect();
    let bounds = cfg.get("g54_tool_center_bounds_mm");
    if is_some(bounds) {
        let ok = match bounds {
            Some(Value::Object(m)) => ["X", "Y", "Z"].iter().all(|a| pair(m.get(*a)).is_some()),
            _ => false,
        };
        if !ok {
            errors.push("invalid XYZ bounds".to_string());
        }
    }
    for key in [
        "max_feed_mm_min",
        "max_plunge_mm_min",
        "lowest_tip_z_mm",
        "clearance_z_mm",
        "max_a_feed_deg_min",
    ] {
        let v = cfg.get(key);
        if is_some(v) {
            let v = v.unwrap_or(&Value::Null);
            let bad = match number(v) {
                None => true,
                Some(x) => key.starts_with("max") && x <= 0.0,
            };
            if bad {
                errors.push(format!("invalid {key}"));
            }
        }
    }
    for key in ["setup_source", "installed_tool", "firmware"] {
        if !missing.contains(&key) {
            let bad = match cfg.get(key) {
                Some(Value::String(s)) => py_isspace_str_blank(s),
                _ => true,
            };
            if bad {
                errors.push(format!("invalid {key}"));
            }
        }
    }
    let speeds = cfg.get("rpm_range");
    if is_some(speeds) {
        let bad = match pair(speeds) {
            None => true,
            Some((lo, _)) => lo < 0.0,
        };
        if bad {
            errors.push("invalid rpm_range".to_string());
        }
    }
    let clear = cfg.get("clearance_z_mm");
    let lowest = cfg.get("lowest_tip_z_mm");
    if let (true, true) = (is_some(clear), is_some(lowest)) {
        if let (Some(c), Some(l)) = (clear, lowest) {
            // Text where a number belongs is already reported; only numbers compare (D-011).
            let comparable = compat || (number(c).is_some() && number(l).is_some());
            if comparable && py_le(c, l)? {
                errors.push("inconsistent clearance and minimum depth".to_string());
            }
        }
    }
    Ok((errors, missing))
}

pub fn build(cfg: &Map<String, Value>) -> Profile {
    let num = |k: &str| cfg.get(k).and_then(number);
    let bounds = match cfg.get("g54_tool_center_bounds_mm") {
        Some(Value::Object(m)) => {
            let x = pair(m.get("X"));
            let y = pair(m.get("Y"));
            let z = pair(m.get("Z"));
            match (x, y, z) {
                (Some(x), Some(y), Some(z)) => Some([x, y, z]),
                _ => None,
            }
        }
        _ => None,
    };
    Profile {
        bounds,
        clear: num("clearance_z_mm"),
        lowest: num("lowest_tip_z_mm"),
        max_feed: num("max_feed_mm_min"),
        max_plunge: num("max_plunge_mm_min"),
        max_a_feed: num("max_a_feed_deg_min"),
        rpm: pair(cfg.get("rpm_range")),
        v6: cfg.get("firmware").and_then(Value::as_str).is_some_and(crate::firmware::is_v6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(v: Value) -> Res<(Vec<String>, Vec<&'static str>)> {
        validate(v.as_object().unwrap(), true)
    }

    #[test]
    fn empty_profile_is_all_missing() {
        let (e, m) = run(json!({})).unwrap();
        assert!(e.is_empty());
        assert_eq!(m.len(), 9);
    }

    #[test]
    fn wrong_types_are_invalid_not_panics() {
        let (e, m) = run(json!({
            "setup_source": "  ", "installed_tool": 5, "firmware": [],
            "g54_tool_center_bounds_mm": [], "clearance_z_mm": true,
            "lowest_tip_z_mm": -3, "max_feed_mm_min": 0, "max_plunge_mm_min": "x",
            "rpm_range": [5, 1]
        }))
        .unwrap();
        assert_eq!(
            e,
            vec![
                "invalid XYZ bounds",
                "invalid max_feed_mm_min",
                "invalid max_plunge_mm_min",
                "invalid clearance_z_mm",
                "invalid setup_source",
                "invalid installed_tool",
                "invalid rpm_range",
            ]
        );
        assert!(m.contains(&"firmware") && m.contains(&"g54_tool_center_bounds_mm"));
    }

    #[test]
    fn mixed_type_comparison_raises() {
        assert!(run(json!({"clearance_z_mm": "a", "lowest_tip_z_mm": 1})).is_err());
        assert!(run(json!({"clearance_z_mm": "a", "lowest_tip_z_mm": "b"})).is_ok());
        assert!(run(json!({"clearance_z_mm": [1, 2], "lowest_tip_z_mm": [1, 3]})).is_ok());
    }
}
