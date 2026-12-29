//! Changes of the machine's tool table, in two steps. `plan` only reads, and says what would change, with a digest of
//! the plan and of the table it was made from. `write` takes that digest, and nothing else: what is written is what
//! was shown. The person says yes between the two.
use super::base::*;
use super::http::{segment, Failure};
use super::Session;
use millroom_py::{value, Res};
use serde_json::{json, Map, Value};
use std::time::{Duration, Instant};

const PLANS_KEPT: usize = 8;
/// The vendor's program sends the table in some seconds.
const SEND: Duration = Duration::from_secs(60);
const READ_BACK: Duration = Duration::from_secs(20);
/// Sizes come back as 32-bit numbers, so 34.9 is 34.900002.
const NEAR: f64 = 0.000_2;

enum Kind {
    Text(usize),
    /// The type of the cutter, by MASSO's own names. Its list is not in the API, so MASSO Link judges it.
    Type,
    Number,
    /// Not below 0.
    Size,
    Whole(u64),
    OneOf(&'static [&'static str]),
    Percent,
    Slot,
    Switch,
}

struct Field {
    /// The name in Millroom, as in the list of `tools`.
    key: &'static str,
    /// The name in MASSO Link, and the axis in it.
    link: &'static str,
    axis: Option<&'static str>,
    label: &'static str,
    kind: Kind,
}

const fn field(key: &'static str, link: &'static str, label: &'static str, kind: Kind) -> Field {
    Field { key, link, axis: None, label, kind }
}

const fn axis(key: &'static str, link: &'static str, axis: &'static str, label: &'static str) -> Field {
    Field { key, link, axis: Some(axis), label, kind: Kind::Number }
}

const FIELDS: &[Field] = &[
    field("name", "name", "Name", Kind::Text(29)),
    field("type", "type", "Type", Kind::Type),
    field("diameter", "diameter", "Diameter, mm", Kind::Size),
    field("flutes", "flutes", "Cutting edges", Kind::Whole(100)),
    field("material", "material", "Material", Kind::OneOf(&["hss", "carbide", "other"])),
    field("max_rpm", "maxRpm", "Highest speed, rpm", Kind::Whole(100_000)),
    field("direction", "direction", "Direction", Kind::OneOf(&["any", "cw", "ccw"])),
    field("slot", "slot", "Place in the tool changer", Kind::Slot),
    field("corner_radius", "cornerRadius", "Corner radius, mm", Kind::Size),
    field("flute_length", "fluteLength", "Length of the cutting edge, mm", Kind::Size),
    field("tip_angle", "tipAngle", "Angle of the tip, degrees", Kind::Size),
    field("approx_length", "approxLength", "Length, about, mm", Kind::Size),
    field("life_limit_min", "lifeLimit", "Tool life, minutes", Kind::Whole(1_000_000)),
    field("life_warn_percent", "lifeWarn", "Warning at, percent of the tool life", Kind::Percent),
    field("notes", "notes", "Notes", Kind::Text(31)),
    field("off_centre", "offCentre", "Measured off centre", Kind::Switch),
    field("auto_tool_zero", "autoToolZero", "Auto tool zero", Kind::Switch),
    axis("z_offset", "offsets", "z", "Z offset, mm"),
    axis("offset_x", "offsets", "x", "X offset, mm"),
    axis("offset_y", "offsets", "y", "Y offset, mm"),
    axis("offset_a", "offsets", "a", "A offset"),
    axis("offset_b", "offsets", "b", "B offset"),
    axis("wear_x", "wear", "x", "X wear, mm"),
    axis("wear_y", "wear", "y", "Y wear, mm"),
    axis("wear_z", "wear", "z", "Z wear, mm"),
    axis("wear_a", "wear", "a", "A wear"),
    axis("wear_b", "wear", "b", "B wear"),
    axis("setter_x", "setterOffset", "x", "Place on the tool setter in X, mm"),
    axis("setter_y", "setterOffset", "y", "Place on the tool setter in Y, mm"),
];

impl Field {
    /// Measured at the machine: a wrong value drives the cutter to the wrong place.
    fn measured(&self) -> bool {
        self.axis.is_some()
    }

    fn of(&self, row: &Value) -> Value {
        let got = match self.axis {
            Some(axis) if self.key == "z_offset" && row[self.link][axis].is_null() => &row["zOffset"],
            Some(axis) => &row[self.link][axis],
            None => &row[self.link],
        };
        shown(got)
    }

    fn put(&self, body: &mut Value, wanted: &Value) {
        match self.axis {
            Some(axis) => body[self.link][axis] = wanted.clone(),
            None => body[self.link] = wanted.clone(),
        }
    }

    fn read(&self, tool: u64, wanted: &Value) -> Res<Value> {
        let no = |what: &str| value(format!("T{tool}: {} must be {what}", self.key));
        match &self.kind {
            Kind::Text(most) => match wanted.as_str() {
                Some(s) if s.len() <= *most && s.bytes().all(|b| (32..127).contains(&b)) => Ok(json!(s.trim())),
                _ => no(&format!("a text of at most {most} plain letters. å, ä and ö are not sent: it is not known what the machine makes of them")),
            },
            Kind::Type => match wanted {
                Value::Null => Ok(Value::Null),
                Value::String(s) if !s.trim().is_empty() && s.len() <= 40 => Ok(json!(s.trim())),
                _ => no("the name of a type at the machine, such as End mill or V-bit"),
            },
            Kind::Number => match wanted.as_f64().filter(|n| n.abs() <= 10_000.0) {
                Some(_) => Ok(shown(wanted)),
                None => no("a number"),
            },
            Kind::Size => match wanted.as_f64().filter(|n| (0.0..=10_000.0).contains(n)) {
                Some(_) => Ok(shown(wanted)),
                None => no("a number, 0 or more"),
            },
            Kind::Whole(most) => match wanted.as_f64().filter(|n| n.fract() == 0.0 && (0.0..=*most as f64).contains(n)) {
                Some(n) => Ok(json!(n as u64)),
                None => no(&format!("a whole number up to {most}")),
            },
            Kind::OneOf(all) => match wanted.as_str().filter(|s| all.contains(s)) {
                Some(s) => Ok(json!(s)),
                None => no(&all.join(", ")),
            },
            Kind::Percent => match wanted.as_u64().filter(|n| [70, 80, 90].contains(n)) {
                Some(n) => Ok(json!(n)),
                None => no("70, 80 or 90"),
            },
            Kind::Slot => match wanted {
                Value::Null => Ok(Value::Null),
                Value::String(s) if s == "hand" => Ok(json!("hand")),
                _ => match wanted.as_u64().filter(|n| (1..=254).contains(n)) {
                    Some(n) => Ok(json!(n)),
                    None => no("1 to 254, hand, or null for not set"),
                },
            },
            Kind::Switch => if wanted.is_boolean() { Ok(wanted.clone()) } else { no("true or false") },
        }
    }

    fn same(&self, a: &Value, b: &Value) -> bool {
        // A type is known with or without spaces and capitals.
        let plain = |v: &Value| v.as_str().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        match self.kind {
            Kind::Type => plain(a) == plain(b),
            _ => same(a, b),
        }
    }
}

/// Four decimals are enough for a size, and hide the noise of the 32-bit numbers. Whole numbers have no decimals.
pub fn shown(v: &Value) -> Value {
    match v.as_f64().filter(|_| !v.is_u64() && !v.is_i64()) {
        Some(n) => {
            let n = millroom_py::round(n, 4);
            if n.fract() == 0.0 && n.abs() < 1e9 { json!(n as i64) } else { json!(n) }
        }
        None => v.clone(),
    }
}

/// A field that is not set comes as null, 0, false or an empty text.
fn unset(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < NEAR,
        _ => a == b || (unset(a) && unset(b)),
    }
}

/// What is wanted for one tool, already checked.
#[derive(Clone)]
struct Wish {
    tool: u64,
    clear: bool,
    reset_life: bool,
    fields: Vec<(&'static Field, Value)>,
}

impl Wish {
    fn read(wanted: &Value, writable: u64) -> Res<Wish> {
        let Some(given) = wanted.as_object() else { return value("Each tool must be an object with index and the fields to change") };
        let Some(tool) = given.get("index").and_then(Value::as_u64) else {
            return value("Each tool needs its number in index");
        };
        if (105..=118).contains(&tool) {
            return value(format!("T{tool} is one of the machine's heads. It is only set at the machine, in F1 > Multi-head"));
        }
        if tool == 0 || tool > writable {
            return value(format!("T{tool} cannot be changed from here. T1 to T{writable} can"));
        }
        let mut wish = Wish { tool, clear: false, reset_life: false, fields: Vec::new() };
        for (key, wanted) in given {
            match key.as_str() {
                "index" => {}
                "clear" | "reset_life" => match wanted.as_bool() {
                    Some(on) if key == "clear" => wish.clear = on,
                    Some(on) => wish.reset_life = on,
                    None => return value(format!("T{tool}: {key} must be true or false")),
                },
                _ => match FIELDS.iter().find(|f| f.key == key) {
                    Some(f) if tool > 100 && matches!(f.key, "offset_x" | "offset_y") => {
                        return value(format!("T{tool}: {} is only set at the machine, in F1 > Multi-head", f.label));
                    }
                    Some(f) => wish.fields.push((f, f.read(tool, wanted)?)),
                    None => {
                        let all: Vec<_> = FIELDS.iter().map(|f| f.key).chain(["reset_life", "clear"]).collect();
                        return value(format!("T{tool}: {key} is not a field that can be changed. These can: {}", all.join(", ")));
                    }
                },
            }
        }
        if wish.clear && (wish.reset_life || !wish.fields.is_empty()) {
            return value(format!("T{tool}: clear empties the tool, so no other field can go with it"));
        }
        if !wish.clear && !wish.reset_life && wish.fields.is_empty() {
            return value(format!("T{tool}: no field to change was given"));
        }
        Ok(wish)
    }

    /// The rows of the list that the person sees.
    fn changes(&self, row: &Value) -> Vec<Value> {
        let line = |f: &Field, from: &Value, to: Value| json!({"index": self.tool, "field": f.key, "label": f.label, "from": from, "to": to, "measured": f.measured()});
        if self.clear {
            return FIELDS.iter().map(|f| (f, f.of(row))).filter(|(_, old)| !unset(old)).map(|(f, old)| line(f, &old, Value::Null)).collect();
        }
        let mut out: Vec<Value> = self
            .fields
            .iter()
            .map(|(f, new)| (f, f.of(row), new))
            .filter(|(f, old, new)| !f.same(old, new))
            .map(|(f, old, new)| line(f, &old, new.clone()))
            .collect();
        if self.reset_life && !unset(&row["lifeUsed"]) {
            out.push(json!({"index": self.tool, "field": "reset_life", "label": "Used tool life, minutes", "from": row["lifeUsed"], "to": 0, "measured": false}));
        }
        out
    }

    fn body(&self) -> Value {
        if self.clear {
            return json!({"clear": true});
        }
        let mut body = json!({});
        for (f, new) in &self.fields {
            f.put(&mut body, new);
        }
        if self.reset_life {
            body["resetLife"] = true.into();
        }
        body
    }

    /// The machine counts the used life itself, so only the table that was read back tells whether it began again.
    fn life_began_again(&self, now: &Value) -> bool {
        !self.reset_life || now["lifeUsed"].as_f64().unwrap_or(0.0) < 1.0
    }

    /// Whether the row is the old one with exactly these changes.
    fn fits(&self, old: &Value, now: &Value) -> bool {
        if self.clear {
            return word(now, "name").is_empty() && same(&now["diameter"], &Value::Null) && unset(&shown(&now["zOffset"]));
        }
        FIELDS.iter().all(|f| {
            let wanted = self.fields.iter().find(|(w, _)| w.key == f.key).map(|(_, new)| new.clone());
            f.same(&f.of(now), &wanted.unwrap_or_else(|| f.of(old)))
        })
    }
}

pub struct Plan {
    digest: String,
    wishes: Vec<Wish>,
    wanted: Value,
}

fn row(table: &Value, tool: u64) -> &Value {
    table["tools"].as_array().into_iter().flatten().find(|t| t["tool"] == tool).unwrap_or(&Value::Null)
}

/// What of the table must stay as it was shown. The used life and the tool in the spindle may change.
fn settled(table: &Value) -> Value {
    let rows = table["tools"].as_array().into_iter().flatten().map(|t| {
        let fields: Map<String, Value> = FIELDS.iter().map(|f| (f.key.to_string(), f.of(t))).filter(|(_, v)| !unset(v)).collect();
        json!([t["tool"], fields])
    });
    json!({"revision": table["revision"], "rows": rows.collect::<Vec<_>>()})
}

fn digest(serial: &str, table: &Value, wanted: &Value) -> String {
    millroom_py::sha256(json!([serial, settled(table), wanted]).to_string().as_bytes())
}

/// The vendor's codes for a send that failed, in words that say what to do.
fn refusal(send: &Value) -> String {
    match send["code"].as_u64() {
        Some(2) => "The machine did not take one of the values".into(),
        Some(3) => "The machine could not save its tool table".into(),
        Some(10) => "The machine did not answer".into(),
        Some(11) => "The software in the machine cannot take a tool table. It needs V6".into(),
        Some(12) => super::http::OFFLINE.into(),
        Some(13) => "The send was cancelled".into(),
        Some(14) => "The tool window is open on the MASSO screen. Close it and try again".into(),
        Some(15) => "Editing of tools is locked on the machine. Unlock it on the MASSO screen first".into(),
        Some(16) => "The tool table on the machine was changed in the meantime. Make a new list of changes".into(),
        Some(17) => "The machine did not take the changes, or cannot keep one of the fields".into(),
        _ => format!("The machine did not take the changes · {}", word(send, "message")),
    }
}

impl Session {
    fn table(&self, id: &str) -> Result<Value, Failure> {
        self.api.call("GET", &format!("/machines/{id}/tools"), None, QUESTION)
    }

    /// The machine may be changed now: the right one, in contact, and with no program.
    fn may_write(&self, expected: &str) -> Res<String> {
        self.ask_status(Duration::ZERO);
        let id = self.require()?;
        let s = self.state();
        let status = s.status.as_ref().unwrap_or(&Value::Null);
        if serial(status).as_deref() != Some(expected) {
            return value(format!("The connected machine is not {expected}, the one that Millroom is set up for. Nothing was changed"));
        }
        if working(status) {
            return value("The machine runs or waits in a program. The tool table is not changed now. Try again when it is done");
        }
        if !matches!(word(status, "state"), "ready" | "alarm") {
            return value("The state of the machine is not known. The tool table is not changed now");
        }
        if word(status, "busy") != "none" {
            return value("MASSO Link is sending to the machine. Try again when it is done");
        }
        Ok(id)
    }

    /// The table, when it is whole, fresh and without changes of others that wait to be sent.
    fn clean_table(&self, id: &str) -> Res<Value> {
        if self.state().leftover {
            self.undo(id)?;
        }
        let table = self.table(id)?;
        if table["toolWrite"] != true || table["extended"] != true {
            return value("The software in the machine cannot take a tool table. It needs V6");
        }
        if table["live"] != true {
            return value("MASSO Link has not read the tool table of the machine yet. Try again in a moment");
        }
        match table["changes"].as_u64() {
            Some(0) => Ok(table),
            Some(n) => value(format!(
                "MASSO Link already holds changes of {n} tools that are not sent, and Millroom did not make them. Send or undo them in MASSO Link first"
            )),
            None => value("MASSO Link did not say whether it holds changes that are not sent"),
        }
    }

    /// Takes back what waits in MASSO Link. What cannot be taken back now is taken back before the next plan.
    fn undo(&self, id: &str) -> Result<(), Failure> {
        let done = self.api.call("DELETE", &format!("/machines/{id}/tools/changes"), None, QUESTION);
        self.state().leftover = done.is_err();
        done.map(|_| ())
    }

    /// What would change. `{"tools": [{"index": 5, "name": "6 mm upcut"}]}`. Nothing is changed anywhere.
    pub fn plan_tools(&self, data: &Value, expected: &str) -> Res<Value> {
        let Ok(_one) = self.sending.try_lock() else {
            return value("Something is being sent to the machine. Try again when it is done");
        };
        let id = self.may_write(expected)?;
        let table = self.clean_table(&id)?;
        let writable = table["writable"].as_u64().unwrap_or(100).min(104);
        let wanted = &data["tools"];
        let Some(list) = wanted.as_array().filter(|l| !l.is_empty()) else {
            return value("tools must be a list of the tools to change, each with index and the fields to change");
        };
        let mut wishes = list.iter().map(|w| Wish::read(w, writable)).collect::<Res<Vec<_>>>()?;
        wishes.sort_by_key(|w| w.tool);
        if let Some(twice) = wishes.windows(2).find(|w| w[0].tool == w[1].tool) {
            return value(format!("T{} is in the list twice", twice[0].tool));
        }
        // A field that already has the wanted value is no change, and a tool without any is not sent.
        let mut changes = Vec::new();
        let mut unchanged = Vec::new();
        wishes.retain(|w| {
            let found = w.changes(row(&table, w.tool));
            if found.is_empty() {
                unchanged.push(w.tool);
            }
            changes.extend(found.iter().cloned());
            !found.is_empty()
        });
        let mut warnings = Vec::new();
        for w in &wishes {
            let old = row(&table, w.tool);
            let measured: Vec<&str> = changes.iter().filter(|c| c["index"] == w.tool && c["measured"] == true).filter_map(|c| c["label"].as_str()).collect();
            if w.clear {
                warnings.push(format!("T{} \"{}\" is emptied, with everything that was measured for it", w.tool, word(old, "name")));
            } else if !measured.is_empty() {
                warnings.push(format!("T{}: {} is measured at the machine. A wrong value drives the cutter to the wrong place", w.tool, measured.join(" and ")));
            }
            if old["inSpindle"] == true {
                warnings.push(format!("T{} is the cutter in the spindle now", w.tool));
            }
        }
        let names: Vec<Value> = wishes.iter().map(|w| json!({"index": w.tool, "name": word(row(&table, w.tool), "name"), "clear": w.clear})).collect();
        let key = digest(expected, &table, wanted);
        let made = !wishes.is_empty();
        if made {
            let mut plans = crate::lock(&self.plans);
            plans.retain(|p| p.digest != key);
            if plans.len() == PLANS_KEPT {
                plans.remove(0);
            }
            plans.push(Plan { digest: key.clone(), wishes, wanted: wanted.clone() });
        }
        Ok(json!({
            "plan": made.then_some(key), "written": false, "serial": expected, "tools": names, "changes": changes, "unchanged": unchanged,
            "warnings": warnings, "table_read_at": table["readAt"], "revision": table["revision"],
        }))
    }

    /// Writes a plan, once, and reads the table back.
    pub fn write_tools(&self, plan: &str, expected: &str) -> Res<Value> {
        let Ok(_one) = self.sending.try_lock() else {
            return value("Something is being sent to the machine. Try again when it is done");
        };
        let id = self.may_write(expected)?;
        let old = self.clean_table(&id)?;
        let plan = {
            let mut plans = crate::lock(&self.plans);
            match plans.iter().position(|p| p.digest == plan) {
                Some(at) => plans.remove(at),
                None => return value("This plan is not known, or was used already. Nothing was changed. Make a new list of changes and show it again"),
            }
        };
        if digest(expected, &old, &plan.wanted) != plan.digest {
            return value("The tool table on the machine has changed since the list was made. Nothing was changed. Make a new list and show it again");
        }
        let changes: Vec<Value> = plan.wishes.iter().flat_map(|w| w.changes(row(&old, w.tool))).collect();
        // From here on, everything that goes wrong before the send takes the changes back.
        if let Err(e) = self.stage(&id, &plan, &old).and_then(|()| self.may_write(expected).map(|_| ())) {
            let undone = self.undo(&id).is_ok();
            let left = if undone { "" } else { ". The changes still wait in MASSO Link, and Millroom takes them back before the next plan" };
            return value(format!("{}. Nothing was sent to the machine{left}", millroom_py::PyError::text(&e)));
        }
        self.send_table(&id)?;
        let table = self.read_back(&id, |now| fits(&plan, &old, now) && plan.wishes.iter().all(|w| w.life_began_again(row(now, w.tool))))?;
        let right = |w: &Wish| w.fits(row(&old, w.tool), row(&table, w.tool)) && w.life_began_again(row(&table, w.tool));
        let wrong: Vec<u64> = plan.wishes.iter().filter(|w| !right(w)).map(|w| w.tool).collect();
        let others = others_same(&plan, &old, &table);
        let problem = match (&wrong[..], others) {
            ([], true) => None,
            ([], false) => Some("The changes are in the table, but another tool is not as it was before. Look at the table on the machine".to_string()),
            (wrong, _) => {
                let all: Vec<String> = wrong.iter().map(|n| format!("T{n}")).collect();
                Some(format!("The machine said yes, but the table read back is not as wanted for {}. Look at the table on the machine", all.join(", ")))
            }
        };
        Ok(json!({"written": true, "verified": problem.is_none(), "problem": problem, "changes": changes, "table_read_at": table["readAt"], "revision": table["revision"]}))
    }

    /// Gives MASSO Link the changes and looks that it holds these and no others. Nothing is on the machine yet.
    fn stage(&self, id: &str, plan: &Plan, old: &Value) -> Res<()> {
        self.state().leftover = true;
        for wish in &plan.wishes {
            self.api.call("PATCH", &format!("/machines/{id}/tools/{}", wish.tool), Some(&wish.body()), QUESTION)?;
        }
        let staged = self.table(id)?;
        let mut marked: Vec<u64> = staged["tools"].as_array().into_iter().flatten().filter(|t| t["changed"] == true).filter_map(|t| t["tool"].as_u64()).collect();
        marked.sort_unstable();
        let wanted: Vec<u64> = plan.wishes.iter().map(|w| w.tool).collect();
        if marked != wanted || staged["changes"].as_u64() != Some(wanted.len() as u64) || staged["revision"] != old["revision"] || !fits(plan, old, &staged) {
            return value("MASSO Link did not take the changes as they were meant");
        }
        Ok(())
    }

    fn send_table(&self, id: &str) -> Res<()> {
        const UNSURE: &str = "It is not known whether the machine has the changes. Read the tool table again, or look at it on the MASSO screen";
        let asked = json!({"from": id, "machines": [id], "scope": "changed"});
        let mut now = match self.api.call("POST", "/tools/send", Some(&asked), QUESTION) {
            Ok(v) => v,
            Err(Failure::Lost(e)) => return value(format!("{e}. {UNSURE}")),
            Err(e) => {
                let _ = self.undo(id);
                return value(format!("{}. Nothing was changed on the machine", e.text()));
            }
        };
        let batch = now["batch"].as_u64().map(|n| n.to_string()).or_else(|| now["batch"].as_str().map(String::from)).unwrap_or_default();
        let at = format!("/tools/send/{}", segment(&batch)?);
        let begun = Instant::now();
        loop {
            // A machine that began a program gets the table after it, so this one is never the last word.
            let send = now["sends"].as_array().into_iter().flatten().find(|s| s["machine"] == id).cloned().unwrap_or_default();
            match (word(&send, "state"), send["code"].as_u64()) {
                ("done", Some(0) | None) => {
                    self.state().leftover = false;
                    return Ok(());
                }
                ("done" | "failed", code) => {
                    // The changes stay in MASSO Link after a failed send, and would be in the way of the next one.
                    let _ = self.undo(id);
                    let end = if code == Some(10) { UNSURE } else { "Nothing was changed on the machine" };
                    return value(format!("{}. {end}", refusal(&send)));
                }
                _ if begun.elapsed() > SEND => return value(format!("The machine has not taken the changes yet · {}. {UNSURE}", word(&send, "message"))),
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(300));
            now = match self.api.call("GET", &at, None, QUESTION) {
                Ok(v) => v,
                Err(e) if e.passing() && begun.elapsed() <= SEND => continue,
                Err(e) => return value(format!("{}. {UNSURE}", e.text())),
            };
        }
    }

    /// Reads the table from the machine again, and waits for a new one that fits.
    fn read_back(&self, id: &str, fits: impl Fn(&Value) -> bool) -> Res<Value> {
        const SENT: &str = "The machine took the changes, but the table could not be read back. Look at it on the MASSO screen";
        let before = self.table(id).ok().map(|t| t["readAt"].clone());
        let asked = self.api.call("POST", &format!("/machines/{id}/tools/read"), None, QUESTION);
        let begun = Instant::now();
        let mut last = None;
        while begun.elapsed() < READ_BACK {
            std::thread::sleep(Duration::from_millis(400));
            let Ok(now) = self.table(id) else { continue };
            // A stale copy says nothing about the machine.
            if asked.is_ok() && now["live"] == true && before.as_ref().is_some_and(|b| *b != now["readAt"]) {
                if fits(&now) {
                    return Ok(now);
                }
                last = Some(now);
            }
        }
        last.map_or_else(|| value(SENT), Ok)
    }
}

fn others_same(plan: &Plan, old: &Value, now: &Value) -> bool {
    let numbers = [old, now].into_iter().flat_map(|t| t["tools"].as_array().into_iter().flatten()).filter_map(|t| t["tool"].as_u64());
    numbers.filter(|n| plan.wishes.iter().all(|w| w.tool != *n)).all(|n| FIELDS.iter().all(|f| f.same(&f.of(row(old, n)), &f.of(row(now, n)))))
}

fn fits(plan: &Plan, old: &Value, now: &Value) -> bool {
    plan.wishes.iter().all(|w| w.fits(row(old, w.tool), row(now, w.tool))) && others_same(plan, old, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(v: Value) -> Res<Wish> {
        Wish::read(&v, 104)
    }

    #[test]
    fn a_32_bit_number_is_the_same_size() {
        let row = json!({"tool": 1, "name": "Planfras", "diameter": 34.900_001_525_9, "zOffset": -31.25});
        assert_eq!(FIELDS[2].of(&row), json!(34.9));
        assert!(wish(json!({"index": 1, "diameter": 34.9})).unwrap().changes(&row).is_empty());
        let got = wish(json!({"index": 1, "diameter": 35})).unwrap().changes(&row);
        assert_eq!((&got[0]["from"], &got[0]["to"], &got[0]["measured"]), (&json!(34.9), &json!(35), &json!(false)));
        let z = wish(json!({"index": 1, "z_offset": -30})).unwrap().changes(&row);
        assert_eq!((&z[0]["from"], &z[0]["measured"]), (&json!(-31.25), &json!(true)));
    }

    #[test]
    fn what_cannot_be_written_is_refused() {
        for bad in [
            json!({"index": 105, "name": "a"}), json!({"index": 118, "name": "a"}), json!({"index": 0, "name": "a"}), json!({"index": 119, "name": "a"}),
            json!({"name": "a"}), json!({"index": 3}), json!({"index": 3, "flags": 1}), json!({"index": 3, "name": "å"}),
            json!({"index": 3, "name": "a name of thirty letters, long"}), json!({"index": 3, "diameter": -1}), json!({"index": 3, "clear": true, "name": "a"}),
            json!({"index": 101, "offset_x": 1}), json!({"index": 3, "diameter": "6"}), json!({"index": 3, "clear": 1}),
        ] {
            assert!(wish(bad.clone()).is_err(), "{bad}");
        }
        assert!(wish(json!({"index": 101, "z_offset": 1})).is_ok() && Wish::read(&json!({"index": 101, "name": "a"}), 100).is_err());
    }

    #[test]
    fn a_plan_of_another_table_has_another_digest() {
        let table = |z: f64, used: u64| json!({"revision": 1, "tools": [{"tool": 1, "name": "a", "zOffset": z, "lifeUsed": used}]});
        let d = |t: Value| digest("G3-1", &t, &json!([1]));
        assert_eq!(d(table(1.0, 2)), d(table(1.0, 3)));
        assert_ne!(d(table(1.0, 2)), d(table(2.0, 2)));
        assert_ne!(d(table(1.0, 2)), digest("G3-2", &table(1.0, 2), &json!([1])));
    }
}
