//! Grouped findings and the XY preview drawing of a review.
use millroom_py::{get, repr_float, str, truthy};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

/// `(label, line, message)` of `[label ]L12 message`.
fn line_finding(text: &str) -> Option<(Option<&str>, u64, &str)> {
    let at_line = |s: &str| -> Option<(u64, usize)> {
        let digits = s.strip_prefix('L')?.bytes().take_while(u8::is_ascii_digit).count();
        let n = s[1..1 + digits].parse().ok()?;
        s[1 + digits..].starts_with(' ').then_some((n, digits + 2))
    };
    let one_line = |s: &str| !s.contains('\n') || s.find('\n') == Some(s.len() - 1);
    // The optional label is tried first, as in the regular expression.
    if let Some(space) = text.find(' ') {
        let label = &text[..space];
        let rest = &text[space + 1..];
        if !label.is_empty() && !label.contains(char::is_whitespace) {
            if let Some((n, skip)) = at_line(rest) {
                if one_line(&rest[skip..]) {
                    return Some((Some(label), n, rest[skip..].trim_end_matches('\n')));
                }
            }
        }
    }
    let (n, skip) = at_line(text)?;
    one_line(&text[skip..]).then(|| (None, n, text[skip..].trim_end_matches('\n')))
}

/// Collapse repeated findings into one message with its line ranges.
pub fn group_findings(errors: &[Value]) -> Value {
    let mut order: Vec<(String, u64, BTreeSet<u64>)> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for e in errors {
        let text = str(e);
        let (key, line) = match line_finding(&text) {
            Some((Some(label), n, message)) => (format!("{label}: {message}"), Some(n)),
            Some((None, n, message)) => (message.to_string(), Some(n)),
            None => (text, None),
        };
        let i = *seen.entry(key.clone()).or_insert_with(|| {
            order.push((key, 0, BTreeSet::new()));
            order.len() - 1
        });
        order[i].1 += 1;
        order[i].2.extend(line);
    }
    order
        .into_iter()
        .map(|(message, count, lines)| {
            let mut spans: Vec<(u64, u64)> = Vec::new();
            for n in lines {
                match spans.last_mut() {
                    Some(last) if n == last.1 + 1 => last.1 = n,
                    _ => spans.push((n, n)),
                }
            }
            let text: Vec<String> =
                spans.iter().map(|(a, b)| if a == b { format!("L{a}") } else { format!("L{a}-{b}") }).collect();
            json!({"message": message, "count": count, "lines": text.join(", ")})
        })
        .collect()
}

fn xyz(p: Option<&Value>) -> Option<(f64, f64, &Value)> {
    let p = p?;
    Some((p.get("X")?.as_f64()?, p.get("Y")?.as_f64()?, p.get("Z")?))
}

pub fn svg(moves: &[Value]) -> String {
    let path = |m: &Value| -> Vec<(f64, f64, String)> {
        let points = match get(m, "path").filter(|p| truthy(p)).and_then(Value::as_array) {
            Some(path) => path.iter().filter_map(|p| xyz(Some(p))).collect(),
            None => Vec::from_iter(xyz(m.get("end"))),
        };
        points.into_iter().map(|(x, y, z)| (x, y, str(z))).collect()
    };
    let mut out = vec![concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="480" viewBox="0 0 800 480"><rect width="100%" height="100%" fill="white"/>"#,
        r#"<text x="20" y="26">DRAFT XY · blue feed / orange rapid · incomplete moves omitted · no collision check</text>"#
    )
    .to_string()];
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (x, y, _) in moves.iter().flat_map(path) {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    if x0.is_finite() {
        let scale = (700.0 / (x1 - x0).max(0.001)).min(350.0 / (y1 - y0).max(0.001));
        let mut prev: Option<(f64, f64)> = None;
        for m in moves {
            let color = if m.get("rapid").is_some_and(truthy) { "#c45500" } else { "#1057aa" };
            for (x, y, z) in path(m) {
                let (a, b) = (50.0 + (x - x0) * scale, 420.0 - (y - y0) * scale);
                if let Some((px, py)) = prev {
                    out.push(format!(
                        r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{color}" stroke-width="3"><title>Line {} Z{z}</title></line>"#,
                        repr_float(px), repr_float(py), repr_float(a), repr_float(b),
                        m.get("line").map_or_else(|| "None".into(), str)
                    ));
                }
                prev = Some((a, b));
            }
        }
    }
    out.push("</svg>".into());
    out.join("\n")
}
