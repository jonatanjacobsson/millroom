//! `json.dumps` byte for byte: digests, stored files and responses keep the Python form.
use crate::repr_float;
use serde_json::{Map, Value};

#[derive(Clone, Copy)]
pub struct Style {
    pub sort: bool,
    pub indent: Option<usize>,
    /// `separators=(",", ":")`.
    pub compact: bool,
    pub ascii: bool,
}

pub const PLAIN: Style = Style { sort: false, indent: None, compact: false, ascii: true };
pub const SORTED: Style = Style { sort: true, ..PLAIN };
pub const COMPACT: Style = Style { compact: true, ..PLAIN };
pub const INDENT: Style = Style { indent: Some(2), ..PLAIN };
pub const INDENT_SORTED: Style = Style { sort: true, ..INDENT };
pub const UNICODE: Style = Style { ascii: false, ..PLAIN };

pub fn dumps(v: &Value) -> String {
    dumps_as(v, PLAIN)
}

pub fn dumps_as(v: &Value, style: Style) -> String {
    let mut out = String::new();
    write(v, style, 0, &mut out);
    out
}

fn newline(level: usize, style: Style, out: &mut String) {
    if let Some(n) = style.indent {
        out.push('\n');
        out.extend(std::iter::repeat_n(' ', n * level));
    }
}

fn separator(style: Style, out: &mut String) {
    out.push(',');
    if style.indent.is_none() && !style.compact {
        out.push(' ');
    }
}

fn write(v: &Value, style: Style, level: usize, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            use std::fmt::Write;
            match n.as_f64().filter(|_| n.is_f64()) {
                // The same digits as `repr_float`, without a string for each number of a mesh.
                Some(f) if f == 0.0 || (1e-4..1e15).contains(&f.abs()) => {
                    out.push_str(zmij::Buffer::new().format_finite(f));
                }
                Some(f) => out.push_str(&repr_float(f)),
                None => write!(out, "{n}").expect("a string takes any text"),
            }
        }
        Value::String(s) => string(s, style.ascii, out),
        Value::Array(a) if a.is_empty() => out.push_str("[]"),
        Value::Array(a) => {
            out.push('[');
            for (i, item) in a.iter().enumerate() {
                if i > 0 {
                    separator(style, out);
                }
                newline(level + 1, style, out);
                write(item, style, level + 1, out);
            }
            newline(level, style, out);
            out.push(']');
        }
        Value::Object(m) if m.is_empty() => out.push_str("{}"),
        Value::Object(m) => {
            out.push('{');
            let mut pair = |i: usize, k: &str, item: &Value| {
                if i > 0 {
                    separator(style, out);
                }
                newline(level + 1, style, out);
                string(k, style.ascii, out);
                out.push_str(if style.compact { ":" } else { ": " });
                write(item, style, level + 1, out);
            };
            if style.sort {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort_unstable();
                keys.iter().enumerate().for_each(|(i, k)| pair(i, k, &m[*k]));
            } else {
                m.iter().enumerate().for_each(|(i, (k, item))| pair(i, k, item));
            }
            newline(level, style, out);
            out.push('}');
        }
    }
}

fn string(s: &str, ascii: bool, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ if ascii || c < ' ' => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
            _ => out.push(c),
        }
    }
    out.push('"');
}

/// `{**a, **b}` in place.
pub fn update(target: &mut Map<String, Value>, other: Map<String, Value>) {
    for (k, v) in other {
        target.insert(k, v);
    }
}
