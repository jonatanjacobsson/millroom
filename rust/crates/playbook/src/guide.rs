//! `research/onefinity/guide.md`: `## group | title`, a `Sources:` line, notes and `- [ ]` items.
use millroom_py::{is_space, split_lines, strip, value, Res};
use serde_json::{json, Value};

/// `(intro, sections)`.
pub fn parse_guide(text: &str) -> Res<(String, Vec<Value>)> {
    let mut parts = strip(text).split("\n## ");
    let intro = parts.next().unwrap_or("").to_string();
    let mut parsed = Vec::new();
    for section in parts {
        let lines = split_lines(strip(section));
        let [head, refs, body @ ..] = &lines[..] else {
            return value(format!("not enough values to unpack (expected at least 2, got {})", lines.len()));
        };
        let Some((group, title)) = head.split_once(" | ") else {
            return value("not enough values to unpack (expected 2, got 1)");
        };
        let mut items: Vec<(&str, Vec<&str>)> = Vec::new();
        let mut open = false;
        let mut notes = Vec::new();
        for line in body {
            let line: &str = line;
            if let Some(action) = line.strip_prefix("- [ ] ") {
                items.push((strip(action), Vec::new()));
                open = true;
                continue;
            }
            if let Some((_, detail)) = items.last_mut().filter(|_| open && line.starts_with("  ")) {
                detail.push(strip(line));
                continue;
            }
            open = false;
            if !strip(line).is_empty() {
                notes.push(strip(line));
            }
        }
        let sources: Vec<&str> = refs
            .strip_prefix("Sources: ")
            .map(|r| r.split(is_space).filter(|w| !w.is_empty()).collect())
            .unwrap_or_default();
        let items: Vec<Value> =
            items.iter().map(|(action, detail)| json!({"action": action, "detail": detail.join(" ")})).collect();
        parsed.push(json!({"group": group, "title": title, "sources": sources, "notes": notes, "items": items}));
    }
    Ok((intro, parsed))
}
