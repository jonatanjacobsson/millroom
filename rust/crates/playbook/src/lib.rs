//! Port of `scripts/playbook.py`: job evidence only, missing values stay missing.
//! The playbook cannot authorize machining, Cycle Start, or USB load.
mod describe;
mod fields;
mod guide;

pub use guide::parse_guide;

use describe::program;
use fields::{fill_guide_detail, program_facts};
use millroom_draft::group_findings;
use millroom_py::{eq, get, get_true, is_space, sha256, str, truthy, type_error, type_name, value, Kind, PyError, Res};
use serde_json::{json, Map, Value};

const DISCLAIMER: &str = "This playbook cannot authorize machining, Cycle Start, or USB load. \
F7 remains the general field guide. Missing setup stays explicit.";

const JOB_GUIDE_SECTIONS: [&str; 6] = [
    "First article and daily preflight",
    "Machine travel and work coordinates",
    "Work zero with a touch plate",
    "Choose a post and audit the output",
    "Workholding and break-through",
    "Establish a cutting recipe",
];

const PROFILE_FIELDS: [&str; 16] = [
    "controller",
    "type",
    "dashboard_level",
    "firmware",
    "lua_enabled",
    "setup_source",
    "g54_tool_center_bounds_mm",
    "clearance_z_mm",
    "lowest_tip_z_mm",
    "max_feed_mm_min",
    "max_plunge_mm_min",
    "rpm_range",
    "installed_tool",
    "model",
    "nominal_cut_area_mm",
    "router",
];

/// The flag marks the fields that are listed even when the job leaves them out.
const TOOL_FIELDS: [(&str, bool); 9] = [
    ("name", true),
    ("diameter", true),
    ("flute", true),
    ("stickout", true),
    ("holder", true),
    ("shank", false),
    ("rpm_limit", true),
    ("center_cut", true),
    ("shape", false),
];

const MISSING: &str = "Missing";

/// The value for the sheet, `Missing` when there is none.
fn missing_text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => MISSING.into(),
        Some(Value::String(s)) if s.is_empty() => MISSING.into(),
        Some(Value::Bool(b)) => if *b { "yes" } else { "no" }.into(),
        Some(Value::Array(a)) if a.is_empty() => MISSING.into(),
        Some(Value::Array(a)) => {
            a.iter().map(|x| if x.is_null() { MISSING.into() } else { str(x) }).collect::<Vec<_>>().join(", ")
        }
        Some(v @ Value::Object(_)) => millroom_py::dumps_as(v, millroom_py::json::SORTED),
        Some(v) => str(v),
    }
}

fn fact(label: &str, v: Option<&Value>, evidence: &str) -> Value {
    let shown = missing_text(v);
    let missing = shown == MISSING;
    json!({"label": label, "value": shown, "missing": missing, "evidence": evidence})
}

/// `" ".join(text.split())`.
fn squeeze(text: &str) -> String {
    text.split(is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

fn check(action: &str, detail: &str, evidence: &str) -> Res<Value> {
    let action = squeeze(action);
    if action.is_empty() {
        return value("Playbook check needs an action");
    }
    Ok(json!({"action": action, "detail": squeeze(detail), "evidence": evidence}))
}

fn dict(v: &Value) -> Res<&Map<String, Value>> {
    v.as_object()
        .ok_or_else(|| PyError::new(Kind::Attribute, format!("'{}' object has no attribute 'get'", type_name(v))))
}

/// `v.get(key) or {}`, which has to be a dict.
fn sub<'a>(v: &'a Value, key: &str) -> Res<&'a Value> {
    static EMPTY: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| Value::Object(Map::new()));
    match get_true(v, key) {
        Some(x) => dict(x).map(|_| x),
        None => Ok(&EMPTY),
    }
}

/// `list(v.get(key) or [])`.
fn list(v: &Value, key: &str) -> Res<Vec<Value>> {
    match get_true(v, key) {
        None => Ok(Vec::new()),
        Some(Value::Array(a)) => Ok(a.clone()),
        Some(Value::String(s)) => Ok(s.chars().map(|c| Value::from(c.to_string())).collect()),
        Some(Value::Object(m)) => Ok(m.keys().map(|k| Value::from(k.as_str())).collect()),
        Some(x) => type_error(format!("'{}' object is not iterable", type_name(x))),
    }
}

/// `", ".join(items)`: only texts can be joined.
fn join(items: &[Value]) -> Res<String> {
    let mut out = Vec::new();
    for (i, x) in items.iter().enumerate() {
        match x.as_str() {
            Some(s) => out.push(s),
            None => return type_error(format!("sequence item {i}: expected str instance, {} found", type_name(x))),
        }
    }
    Ok(out.join(", "))
}

/// Build a short operator sheet from a reviewed job. `guide_text` is `research/onefinity/guide.md`,
/// `sources` the parsed `sources.json` beside it (`{}` when there is none). `profile` is always given:
/// Python's `None` for machine.json is the caller's to resolve.
pub fn generate(reviewed: &Value, profile: &Value, guide_text: &str, sources: &Value) -> Res<Value> {
    if !reviewed.is_object() {
        return value("Reviewed job required");
    }
    let source = match get_true(reviewed, "source") {
        None => return value("Reviewed program text required"),
        Some(Value::String(s)) => s.as_str(),
        Some(x) => {
            return Err(PyError::new(Kind::Attribute, format!("'{}' object has no attribute 'encode'", type_name(x))))
        }
    };
    if get_true(reviewed, "report").is_none() {
        return value("mill-review report required");
    }
    let (job, report) = (sub(reviewed, "job")?, sub(reviewed, "report")?);
    dict(profile)?;
    let digest = sha256(source.as_bytes());
    if get_true(report, "sha256").is_some_and(|s| s.as_str() != Some(&digest)) {
        return value("Review digest does not match the program");
    }
    let facts = program_facts(source, report, &digest)?;
    let (kind, cuts) = program(job)?;
    let (_, sections) = parse_guide(guide_text)?;
    let missing = list(report, "missing")?;
    let errors = list(report, "errors")?;
    let tool = sub(job, "tool")?;
    let tool_note = "Selected tool not confirmed against machine profile";
    // An archive replay has no such finding on F2. Keep it as its own check here.
    let same_tool = eq(profile.get("installed_tool").unwrap_or(&Value::Null), tool.get("name").unwrap_or(&Value::Null));
    let unconfirmed_tool = !same_tool && !errors.iter().any(|e| e.as_str() == Some(tool_note));
    let findings = group_findings(&errors);
    let status = if !missing.is_empty() || !errors.is_empty() || unconfirmed_tool {
        json!("BLOCKED")
    } else {
        get_true(report, "status").cloned().unwrap_or_else(|| json!("BLOCKED"))
    };
    let digest_text = missing_text(facts.get("sha256"));

    let example = get_true(job, "synthetic").is_some()
        || get_true(job, "brief").is_some_and(|b| str(b).starts_with("Example only"));
    let mut identity = vec![
        fact("Brief", job.get("brief"), "job"),
        fact("Material", job.get("material"), "job"),
        fact("Synthetic example", if example { Some(&Value::Bool(true)) } else { job.get("synthetic") }, "job"),
        fact("Stock XYZ min/max mm", job.get("stock"), "job"),
        fact("Fixture boxes", job.get("fixtures"), "job"),
        fact("Program digest SHA-256", facts.get("sha256"), "mill-review"),
        fact("Review status", Some(&status), "mill-review"),
        fact("Review revision", report.get("revision"), "workshop review"),
    ];
    for (key, always) in TOOL_FIELDS {
        if always || tool.get(key).is_some() {
            identity.push(fact(&format!("Tool {}", key.replace('_', " ")), tool.get(key), "selected tool"));
        }
    }
    for key in PROFILE_FIELDS {
        identity.push(fact(&format!("Profile {}", key.replace('_', " ")), profile.get(key), "machine.json"));
    }

    let mut program = vec![fact("Program kind", Some(&json!(kind)), "reviewed job")];
    program.extend(cuts);
    program.push(fact("Breakthrough allowance past stock bottom mm", job.get("breakthrough_allowance_mm"), "job"));
    for (label, key, evidence) in [
        ("Line count", "line_count", "posted text"),
        ("First line", "first_line", "posted text"),
        ("Last line", "last_line", "posted text"),
        ("Units", "units", "mill-review"),
        ("Commanded extents mm", "extents_mm", "file insight"),
        ("Feeds mm/min", "feeds_mm_min", "file insight"),
        ("Programmed tools", "tools", "file insight"),
        ("Motion blocks", "move_count", "mill-review"),
        ("First XYZ mm", "first_xyz", "mill-review"),
        ("Deepest Z mm", "deepest_z_mm", "mill-review"),
        ("Last XYZ mm", "last_xyz", "mill-review"),
        ("Trace complete", "trace_complete", "mill-review"),
        ("Stopped at line", "stopped_at", "mill-review"),
        ("Last known position mm", "last_position_mm", "mill-review"),
        ("Rapid rate", "rapid_note", "file insight"),
    ] {
        program.push(fact(label, facts.get(key), evidence));
    }

    let mut field = Vec::new();
    let mut cited: Vec<Value> = Vec::new();
    for section in &sections {
        let title = section["title"].as_str().unwrap_or("");
        if !JOB_GUIDE_SECTIONS.contains(&title) {
            continue;
        }
        for item in section["items"].as_array().into_iter().flatten() {
            let (action, detail) = (item["action"].as_str().unwrap_or(""), item["detail"].as_str().unwrap_or(""));
            let text = fill_guide_detail(action, detail, job, profile, report, &facts)?;
            field.push(check(action, &text, &format!("F7 · {title}"))?);
        }
        for key in section["sources"].as_array().into_iter().flatten() {
            let Some(entry) = get_true(sources, key.as_str().unwrap_or("")) else { continue };
            if cited.iter().any(|c| eq(c, entry)) {
                continue;
            }
            let mut row = Map::from_iter([("key".to_string(), key.clone())]);
            match entry {
                Value::Object(m) => millroom_py::update(&mut row, m.clone()),
                x => return type_error(format!("'{}' object is not a mapping", type_name(x))),
            }
            cited.push(Value::Object(row));
        }
    }

    let mut blockers = Vec::new();
    if missing.is_empty() {
        blockers.push(check(
            "Confirm recorded setup",
            "No mill-review missing keys. Operator confirmation is still required.",
            "mill-review",
        )?);
    } else {
        blockers.push(check(
            "Record missing setup",
            &format!("Missing · {}. Leave these fields empty until measured.", join(&missing)?),
            "machine.json / mill-review",
        )?);
    }
    if errors.is_empty() {
        blockers.push(check(
            "Read remaining limits",
            "No review errors recorded. Preview coverage is not machine clearance.",
            "mill-review",
        )?);
    }
    for group in findings.as_array().into_iter().flatten() {
        let count = group["count"].as_u64().unwrap_or(0);
        let mut seen = format!("{count} finding{}", if count == 1 { "" } else { "s" });
        if let Some(lines) = group["lines"].as_str().filter(|l| !l.is_empty()) {
            seen += &format!(" · {lines}");
        }
        blockers.push(check(&format!("Resolve review finding · {}", str(&group["message"])), &seen, "mill-review")?);
    }
    if unconfirmed_tool {
        blockers.push(check("Confirm the installed cutter", tool_note, "machine.json")?);
    }
    for limit in list(report, "limitations")? {
        blockers.push(check("Keep model limit visible", &str(&limit), "mill-review")?);
    }
    blockers.push(check(
        "Keep status blocked",
        "BLOCKED is the default while setup is missing. MANUAL REVIEW still cannot authorize cutting.",
        "docs/HANDOVER.md",
    )?);

    let controller = [
        check(
            "Leave Cycle Start local",
            "Keep Cycle Start, unlock, jog and home at the controller. This sheet cannot start motion.",
            "docs/workshop.md",
        )?,
        check(
            "Keep USB load separate",
            "Upload stores a file on controller USB only. A stored file is not a reviewed or loaded job.",
            "docs/workshop.md",
        )?,
        check(
            "Match the reviewed digest",
            &format!("Compare the posted file to digest {digest_text} before any later load."),
            "mill-review",
        )?,
        check(
            "Select the intended file",
            "On the controller, select the intended file and use Rewind after loading. \
             Do this only after blockers are cleared by the operator.",
            "research/onefinity/guide.md",
        )?,
        check(
            "Read live firmware first",
            &format!(
                "Recorded firmware {}. Lua entitlement {}. Confirm serial and firmware on F6 and the MASSO About screen.",
                missing_text(profile.get("firmware")),
                missing_text(profile.get("lua_enabled"))
            ),
            "machine.json",
        )?,
        check(
            "Stop on any mismatch",
            "If stock, tool, offset, digest or firmware disagree with this sheet, stop. \
             Do not edit the program to silence review.",
            "F7 · First article and daily preflight",
        )?,
    ];
    let after = [
        check(
            "Inspect the first part",
            "Measure against the drawing before repeating. Record measurements, tool wear, edge quality, \
             job revision and any overrides.",
            "F7 · First article and daily preflight",
        )?,
        check(
            "Leave the machine stopped",
            "Keep the operator at the machine. This playbook does not record a finished cut or clear a blocker.",
            "F7",
        )?,
        check(
            "Save the job revision",
            &format!(
                "Preserve the reviewed digest {digest_text} with the setup snapshot. \
                 Reopening recalculates against the current profile."
            ),
            "docs/workshop.md",
        )?,
    ];

    Ok(json!({
        "title": get_true(job, "brief").map_or_else(|| kind.clone(), |b| missing_text(Some(b))),
        "kind": kind,
        "status": status,
        "authorizes_machining": false,
        "authorizes_cycle_start": false,
        "authorizes_usb_load": false,
        "disclaimer": DISCLAIMER,
        "sha256": facts.get("sha256"),
        "missing": missing,
        "errors": errors,
        "findings": findings,
        "sections": [
            {"id": "identity", "title": "Job identity", "facts": identity},
            {"id": "program", "title": "What the program does", "facts": program},
            {"id": "field", "title": "Field-guide actions for this job", "checks": field},
            {"id": "blockers", "title": "Blockers", "checks": blockers},
            {"id": "controller", "title": "Controller steps", "checks": controller},
            {"id": "after", "title": "After the cut", "checks": after},
        ],
        "sources": cited,
        "source": source,
    }))
}

/// The sheet as plain text.
pub fn render_text(book: &Value) -> String {
    let text = |v: &Value, key: &str| get(v, key).map_or_else(String::new, str);
    let mut lines = vec![
        "F8 · Job playbook".to_string(),
        text(book, "title"),
        format!("Status · {}", text(book, "status")),
        text(book, "disclaimer"),
        String::new(),
    ];
    for section in book["sections"].as_array().into_iter().flatten() {
        lines.push(text(section, "title"));
        for item in section["facts"].as_array().into_iter().flatten() {
            lines.push(format!("  {}: {}", text(item, "label"), text(item, "value")));
        }
        for item in section["checks"].as_array().into_iter().flatten() {
            lines.push(format!("- [ ] {}", text(item, "action")));
            if item.get("detail").is_some_and(truthy) {
                lines.push(format!("  {}", text(item, "detail")));
            }
        }
        lines.push(String::new());
    }
    format!("{}\n", lines.join("\n").trim_end_matches(is_space))
}
