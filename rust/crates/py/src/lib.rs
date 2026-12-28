//! Python behaviour that shows in the API, in stored files or in digests.
mod error;
pub mod json;
mod num;
pub mod time;

pub use error::{os_error, os_text, type_error, value, Kind, PyError, Res};
pub use json::{dumps, dumps_as, update};
pub use millroom_review::firmware;
pub use millroom_review::py::{
    format_g, is_space, py_repr_str as repr_str, split_lines,
};
pub use num::{number, round, Num};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub fn sha256(raw: &[u8]) -> String {
    hex(&Sha256::digest(raw))
}

pub fn hex(raw: &[u8]) -> String {
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

/// `bool(v)`.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

/// `v.get(key)` with a missing key and `None` alike.
pub fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get(key).filter(|x| !x.is_null())
}

/// `v.get(key) or None`.
pub fn get_true<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get(key).filter(|x| truthy(x))
}

/// `v[key]`: a missing key is a KeyError.
pub fn item<'a>(v: &'a Value, key: &str) -> Res<&'a Value> {
    match v {
        Value::Object(m) => m.get(key).ok_or_else(|| PyError::new(Kind::Key, key)),
        _ => type_error(format!("{} indices must be integers, not 'str'", type_name(v))),
    }
}

pub fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// `repr(v)`.
pub fn repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) if n.is_f64() => repr_float(n.as_f64().unwrap_or(0.0)),
        Value::Number(n) => n.to_string(),
        Value::String(s) => repr_str(s),
        Value::Array(a) => format!("[{}]", a.iter().map(repr).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => format!(
            "{{{}}}",
            m.iter().map(|(k, v)| format!("{}: {}", repr_str(k), repr(v))).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// `str(v)`.
pub fn str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => repr(v),
    }
}

/// `v == w`: numbers compare by value, so `5 == 5.0`; `True == 1` as well.
pub fn eq(a: &Value, b: &Value) -> bool {
    let num = |v: &Value| match v {
        Value::Bool(x) => Some(*x as i64 as f64),
        Value::Number(n) => n.as_f64(),
        _ => None,
    };
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| eq(p, q)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| eq(p, q)))
        }
        _ => match (num(a), num(b)) {
            (Some(x), Some(y)) => x == y,
            (None, None) => a == b,
            _ => false,
        },
    }
}

/// `text.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `text[:n]` by characters.
pub fn clip(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

/// `f"{n:,}"`.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `json.loads(raw)` of bytes or text; a leading byte order mark is refused as in Python.
pub fn loads(raw: &[u8]) -> Res<Value> {
    serde_json::from_slice(raw).map_err(|e| PyError::new(Kind::Value, format!("Invalid JSON · {e}")))
}

/// `repr()` of a float. `py_float_repr` of the review core rounds an exact tie in the last of 17 digits the other way.
pub fn repr_float(v: f64) -> String {
    if !v.is_finite() {
        return millroom_review::py::py_float_repr(v);
    }
    let mut buffer = zmij::Buffer::new();
    let text = buffer.format_finite(v);
    if v == 0.0 || (1e-4..1e15).contains(&v.abs()) {
        return text.into();
    }
    let (sign, text) = text.strip_prefix('-').map_or(("", text), |t| ("-", t));
    let (number, exponent) = text.split_once('e').unwrap_or((text, "0"));
    let (whole, part) = number.split_once('.').unwrap_or((number, ""));
    let all = format!("{whole}{part}");
    let digits = all.trim_start_matches('0');
    // The value is 0.DIGITS * 10^point.
    let point = exponent.parse::<i32>().unwrap_or(0) + whole.len() as i32 - (all.len() - digits.len()) as i32;
    let digits = digits.trim_end_matches('0');
    if v.abs() >= 1.0 && point <= 16 {
        let point = point as usize;
        return match digits.get(point..).filter(|part| !part.is_empty()) {
            Some(part) => format!("{sign}{}.{part}", &digits[..point]),
            None => format!("{sign}{digits:0<point$}.0"),
        };
    }
    let e = point - 1;
    let (first, rest) = digits.split_at(1);
    let dot = if rest.is_empty() { "" } else { "." };
    format!("{sign}{first}{dot}{rest}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dumps_like_python() {
        let v = json!({"b": 1.0, "a": [1, 1e22, 1e-7, true, null, "å\n\u{1F600}\u{7f}"], "c": {}, "d": []});
        assert_eq!(
            dumps(&v),
            r#"{"b": 1.0, "a": [1, 1e+22, 1e-07, true, null, "\u00e5\n\ud83d\ude00\u007f"], "c": {}, "d": []}"#
        );
        assert_eq!(dumps_as(&json!({"b": 1, "a": [1]}), json::INDENT_SORTED), "{\n  \"a\": [\n    1\n  ],\n  \"b\": 1\n}");
        assert_eq!(dumps_as(&json!({"b": [1, 2]}), json::COMPACT), "{\"b\":[1,2]}");
    }

    #[test]
    fn floats_like_python() {
        for (v, text) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e-4, "0.0001"),
            (9.999999999999999e-5, "9.999999999999999e-05"),
            (1.5e-5, "1.5e-05"),
            (999999999999999.9, "999999999999999.9"),
            (1e15, "1000000000000000.0"),
            (1234567890123456.0, "1234567890123456.0"),
            (1234567890123456.8, "1234567890123456.8"),
            (9999999999999998.0, "9999999999999998.0"),
            (1e16, "1e+16"),
            (-1.25e100, "-1.25e+100"),
            (5e-324, "5e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
            // Its exact value ends in 7578125, between two texts of 17 digits: the even one.
            (21449720855.757812, "21449720855.757812"),
        ] {
            assert_eq!(repr_float(v), text);
            assert_eq!(dumps(&v.into()), text);
        }
    }

    #[test]
    fn numbers_keep_their_type() {
        assert_eq!((Num::I(5) + Num::I(1)).to_string(), "6");
        assert_eq!((Num::I(5) + Num::F(1.0)).to_string(), "6.0");
        assert_eq!((Num::I(6) / Num::I(2)).to_string(), "3.0");
        assert_eq!((-Num::F(0.0)).to_string(), "-0.0");
        assert_eq!(Num::I(2).min(Num::F(2.0)).to_string(), "2");
        assert_eq!(round(2.675, 2), 2.67);
        assert_eq!(round(0.5, 0), 0.0);
        assert_eq!(round(0.12345, 4), 0.1235);
    }

    #[test]
    fn text_like_python() {
        assert_eq!(repr(&json!({"a": [1, 2.0, "x'y", null, true]})), r#"{'a': [1, 2.0, "x'y", None, True]}"#);
        assert_eq!(thousands(8_000_000), "8,000,000");
        assert_eq!(clip("åäö", 2), "åä");
        assert!(eq(&json!([5, true]), &json!([5.0, 1])));
        assert!(!eq(&json!("1"), &json!(1)));
    }
}
