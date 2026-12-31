//! What each posted geometry object cuts, and with which values.
use crate::{fact, missing_text, MISSING};
use millroom_py::{get, get_true, str, type_error, type_name, Res};
use serde_json::{json, Value};

/// `(entry, kind)` for each posted geometry object, in program order.
pub fn entries(job: &Value) -> Vec<(Value, Value)> {
    let kind = |op: &Value| get_true(op, "kind").cloned().unwrap_or_else(|| json!("rectangle"));
    if let Some(operations) = job.get("operations").and_then(Value::as_array).filter(|o| !o.is_empty()) {
        return operations
            .iter()
            .map(|op| if op.is_object() { op.clone() } else { json!({}) })
            .map(|op| (op.clone(), kind(&op)))
            .collect();
    }
    let single = |key: &str| get_true(job, key).filter(|v| v.is_object()).cloned();
    if let Some(entry) = single("rectangle") {
        return vec![(entry, json!("rectangle"))];
    }
    single("shape").map(|entry| (entry.clone(), kind(&entry))).into_iter().collect()
}

struct Reader<'a> {
    entry: &'a Value,
    gap: bool,
}

impl Reader<'_> {
    fn unit(&mut self, key: &str, unit: &str) -> String {
        let shown = missing_text(self.entry.get(key));
        if shown == MISSING {
            self.gap = true;
            return shown;
        }
        shown + unit
    }

    fn mm(&mut self, key: &str) -> String {
        self.unit(key, " mm")
    }

    /// The default is the one the generator applies when the key is left out.
    fn or(&mut self, key: &str, default: &str) -> String {
        if self.entry.get(key).is_none() {
            return format!("{default} mm (default)");
        }
        self.mm(key)
    }

    fn size(&mut self) -> String {
        format!("{} × {} mm", self.unit("width", ""), self.unit("height", ""))
    }

    fn at(&mut self) -> String {
        format!("X{} Y{}", self.unit("x", ""), self.unit("y", ""))
    }
}

struct Words {
    geometry: String,
    geometry_gap: bool,
    cutting: String,
    cutting_gap: bool,
}

fn describe(entry: &Value, kind: &Value) -> Words {
    let mut g = Reader { entry, gap: false };
    let name = kind.as_str().unwrap_or("");
    let words = match name {
        "rectangle" => {
            vec![format!("tool-centre path {} from {}", g.size(), g.at()), format!("depth {}", g.mm("depth"))]
        }
        "pocket" => vec![format!("finished {}, lower-left {}", g.size(), g.at()), format!("depth {}", g.mm("depth"))],
        "circle" => vec![
            format!("finished diameter {}, centre {}", g.mm("diameter"), g.at()),
            format!("depth {}", g.mm("depth")),
        ],
        "profile" => {
            let radius = get(entry, "radius").map_or_else(|| "0 mm (default)".to_string(), |_| g.mm("radius"));
            let mut words = vec![
                format!("cut outside a finished {} part, lower-left {}", g.size(), g.at()),
                format!("corner radius {radius}"),
                format!("depth {}", g.mm("depth")),
            ];
            match entry.get("tabs").unwrap_or(&Value::Bool(true)) {
                Value::Bool(false) => words.push("no holding tabs, the part comes free".into()),
                Value::Bool(true) => {
                    words.push(format!("holding tabs, raised tool-centre length {}", g.or("tab_width", "10")));
                    words.push(format!("tab height {}", g.or("tab_height", "3")));
                }
                _ => {
                    g.gap = true;
                    words.push("holding tabs Missing".into());
                }
            }
            words
        }
        "sheet" => {
            let parts = entry.get("parts").and_then(Value::as_array).filter(|p| !p.is_empty());
            g.gap = parts.is_none();
            vec![
                "Sheet draft. Confirm outlines, tabs and predrill from the posted program".into(),
                format!("thickness {}", g.mm("thickness")),
                format!("parts {}", parts.map_or_else(|| MISSING.to_string(), |p| p.len().to_string())),
                format!("sheet breakthrough {}", g.or("breakthrough", "0.4")),
                format!("raised tab length {}", g.or("tab_width", "10")),
                format!("tab height {}", g.or("tab_height", "3")),
            ]
        }
        "surface" | "contour" | "area" | "vcarve" | "engrave" | "edge" | "groove" | "keyhole" | "drill" | "inlay" => {
            let what = if name == "surface" {
                "the whole top of the board".into()
            } else if name == "keyhole" {
                format!("from {}, slot length {}", g.at(), g.mm("length"))
            } else if let Some(text) = get_true(entry, "text").and_then(Value::as_str) {
                format!("the words \"{text}\", capital letters {} high", g.mm("height"))
            } else if get_true(entry, "svg").or(get_true(entry, "dxf")).is_some() {
                "a drawing".into()
            } else if let Some(points) = entry.get("points").and_then(Value::as_array) {
                format!("{} points", points.len())
            } else if get(entry, "diameter").is_some() {
                format!("diameter {}, centre {}", g.mm("diameter"), g.at())
            } else {
                format!("outline {}, lower-left {}", g.size(), g.at())
            };
            let depth = if matches!(name, "vcarve" | "edge") && get(entry, "depth").is_none() {
                "depth from the shape".into()
            } else {
                format!("depth {}", g.mm("depth"))
            };
            let what = match get_true(entry, "part").and_then(Value::as_str).filter(|_| name == "inlay") {
                Some(part) => format!("{part}, {what}"),
                None => what,
            };
            vec![what, depth]
        }
        _ => {
            g.gap = true;
            vec![format!("Unknown kind {}", missing_text(Some(kind)))]
        }
    };

    let mut c = Reader { entry, gap: false };
    let shaped = !matches!(name, "rectangle" | "pocket" | "circle" | "profile" | "sheet") && kind_label(kind).is_ok_and(|l| l.is_some());
    let whole = shaped && get(entry, "stepdown").is_none();
    let down = if whole { "whole depth (default)".to_string() } else { c.mm("stepdown") };
    let mut values = vec![format!("stepdown {down}")];
    if matches!(name, "pocket" | "circle" | "surface" | "area") {
        values.push(format!("stepover {}", c.mm("stepover")));
    }
    if name == "area" && get(entry, "strategy").is_some_and(|s| s == "adaptive") {
        values.push("adaptive".into());
    }
    values.push(format!("clearance {}", c.mm("clearance")));
    values.push(format!("feed {}", c.unit("feed", " mm/min")));
    values.push(format!("plunge {}", c.unit("plunge", " mm/min")));
    let rpm = c.unit("rpm", "");
    values.push(if rpm == MISSING { format!("S {rpm}") } else { format!("S{rpm}") });
    Words { geometry: words.join(" · "), geometry_gap: g.gap, cutting: values.join(" · "), cutting_gap: c.gap }
}

fn kind_label(kind: &Value) -> Res<Option<&'static str>> {
    if kind.is_array() || kind.is_object() {
        return type_error(format!("unhashable type: '{}'", type_name(kind)));
    }
    Ok(match kind.as_str() {
        Some("rectangle") => Some("Rectangular centerline groove"),
        Some("pocket") => Some("Finished rectangular pocket"),
        Some("circle") => Some("Circular pocket or hole"),
        Some("profile") => Some("Outside rectangular profile"),
        Some("sheet") => Some("Nested sheet contours"),
        Some("surface") => Some("Flattened board"),
        Some("contour") => Some("Cut along an outline"),
        Some("area") => Some("Cleared shape"),
        Some("vcarve") => Some("V-carving"),
        Some("engrave") => Some("Engraved lines"),
        Some("edge") => Some("Shaped edge"),
        Some("groove") => Some("Dovetail or T-slot groove"),
        Some("keyhole") => Some("Keyhole"),
        Some("drill") => Some("Drilled holes"),
        Some("inlay") => Some("Inlay"),
        _ => None,
    })
}

/// A fact that keeps its text when only part of it is missing.
fn program_fact(label: &str, text: &str, gap: bool) -> Value {
    let mut item = fact(label, Some(&json!(text)), "reviewed job");
    if gap {
        item["incomplete"] = json!(true);
    }
    item
}

/// Program kind, then what each geometry object cuts and with which values.
pub fn program(job: &Value) -> Res<(String, Vec<Value>)> {
    let entries = entries(job);
    if entries.is_empty() {
        let (kind, what) = match get_true(job, "source") {
            Some(_) => ("Posted G-code", "Program text was submitted for review. A brief is not a posted job."),
            None => ("Unknown program", MISSING),
        };
        return Ok((kind.into(), vec![program_fact("What it cuts", what, false)]));
    }
    if !job.get("operations").is_some_and(Value::is_array) {
        let (entry, kind) = &entries[0];
        let w = describe(entry, kind);
        return Ok((
            kind_label(kind)?.unwrap_or("Unknown program").into(),
            vec![
                program_fact("What it cuts", &w.geometry, w.geometry_gap),
                program_fact("Cutting values", &w.cutting, w.cutting_gap),
            ],
        ));
    }
    let total = entries.len();
    let title = format!("{total} operation{} in program order", if total == 1 { "" } else { "s" });
    let mut rows = vec![program_fact("What it cuts", &format!("{title}, one tool"), false)];
    for (i, (entry, kind)) in entries.iter().enumerate() {
        let w = describe(entry, kind);
        let mut what = kind_label(kind)?.unwrap_or("Unknown operation").to_string();
        if let Some(name) = get_true(entry, "name") {
            what += &format!(" \"{}\"", str(name));
        }
        let head = format!("Operation {} of {total}", i + 1);
        rows.push(program_fact(&head, &format!("{what} · {}", w.geometry), w.geometry_gap));
        rows.push(program_fact(&format!("{head} cutting values"), &w.cutting, w.cutting_gap));
    }
    Ok((title, rows))
}
