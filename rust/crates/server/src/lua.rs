//! Lua text only: a syntax check, the MASSO event names, offline drafts, and the one bundled generator.
//! Never accepts executable code via HTTP and never runs a script it was given.
use crate::app::App;
use crate::process::{checked, run};
use crate::util::{list, relative, unique_dir, write};
use millroom_draft::draft;
use millroom_py::{firmware, get_true, item, number, str, strip, time::stamp, value, Res};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

const KEYS: [&str; 10] = ["x", "y", "width", "height", "depth", "stepdown", "clearance", "rpm", "feed", "plunge"];

pub fn events() -> Vec<String> {
    let mut out: Vec<String> = [
        "000-System - On power up",
        "001-System - Background",
        "012-Homing - Before Homing",
        "013-Homing - After Homing",
        "014-Homing - Homing error",
        "018-E-Stop - Pressed",
        "019-E-Stop - Released",
        "020-Door - Opened",
        "021-Door - Closed",
        "040-Tool Change - Before Tool Change",
        "041-Tool Change - After Tool Change",
        "044-Tool Change - Tool Change error",
    ]
    .map(String::from)
    .to_vec();
    out.extend((1..=16).map(|i| format!("{:03}-Graphical Interface - Action Button {i}", 76 + i)));
    out.push("114-Job - End of Job".into());
    out.iter().map(|s| format!("{s}.mcs")).collect()
}

/// `{"1": "000-System - On power up.mcs", ...}`
pub fn events_json() -> Value {
    Value::Object(events().into_iter().enumerate().map(|(i, s)| ((i + 1).to_string(), s.into())).collect::<Map<_, _>>())
}

/// The function names of API 1.0 (v5 software) and 2.0 (V6), from the vendor's pages.
static API: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../../docs/lua-api.json")).expect("docs/lua-api.json"));

/// The event names, and which of them the V6 beta does not have.
pub fn events_answer() -> Value {
    json!({"events": events_json(), "not_yet": API["events_not_yet"], "level": API["level"], "apis": API["apis"]})
}

/// The API of the software in the profile, or None when that software runs no scripts, with the reason in words.
fn api_of(profile: &Value) -> (Option<&'static str>, String) {
    let firmware = profile["firmware"].as_str().unwrap_or("");
    let level = profile["dashboard_level"].as_str().unwrap_or("not stated");
    let (api, about) = match firmware::version(firmware) {
        Some(v) if v[0] >= 6 => (Some("2.0"), format!("{firmware} has Lua API 2.0")),
        Some(v) if v >= [5, 13, 0] => (Some("1.0"), format!("{firmware} has Lua API 1.0")),
        Some(_) => (None, format!("{firmware} runs no scripts: Lua came with software 5.13")),
        None => (None, "The software of the controller is not stated, so its Lua API is unknown".into()),
    };
    (api, format!("{about}. Scripts also need the Professional level; the profile says {level}"))
}

/// The same text with comments and strings blanked, so that only code is searched. Lines keep their numbers.
fn code_only(src: &str) -> String {
    let raw = src.as_bytes();
    let mut out = raw.to_vec();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| out[from..to].iter_mut().filter(|b| **b != b'\n').for_each(|b| *b = b' ');
    // The end of a long bracket `[==[ ... ]==]` that starts at i.
    let long = |i: usize| -> Option<usize> {
        let level = raw.get(i + 1..)?.iter().take_while(|b| **b == b'=').count();
        if raw[i] != b'[' || raw.get(i + 1 + level) != Some(&b'[') {
            return None;
        }
        let close = [&b"]"[..], &b"=".repeat(level), b"]"].concat();
        let body = i + 2 + level;
        Some(raw[body..].windows(close.len()).position(|w| w == close).map_or(raw.len(), |n| body + n + close.len()))
    };
    let mut i = 0;
    while i < raw.len() {
        let end = match raw[i] {
            b'-' if raw.get(i + 1) == Some(&b'-') => raw
                .get(i + 2)
                .and_then(|_| long(i + 2))
                .unwrap_or_else(|| raw[i..].iter().position(|b| *b == b'\n').map_or(raw.len(), |n| i + n)),
            quote @ (b'"' | b'\'') => {
                let mut k = i + 1;
                while k < raw.len() && raw[k] != quote && raw[k] != b'\n' {
                    k += if raw[k] == b'\\' { 2 } else { 1 };
                }
                (k + 1).min(raw.len())
            }
            b'[' => long(i).unwrap_or(i),
            _ => i,
        };
        blank(&mut out, i, end);
        i = end.max(i + 1);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Every call of an M function in the code, against one API version.
fn calls(src: &str, api: &str) -> (Vec<Value>, Vec<Value>) {
    static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bM(?:\s*\.\s*[A-Za-z_]\w*)+").unwrap());
    // M[...], M.job[...], or M or a group of it under another name.
    static HIDDEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\bM(?:\s*\.\s*\w+)*\s*\[|=\s*M(?:\s*\.\s*\w+)?\s*(?:[\n;,]|$)|\(\s*M\s*[,)]").unwrap());
    let code = code_only(src);
    let line = |at: usize| code[..at].matches('\n').count() + 1;
    let (mut found, mut findings) = (Vec::new(), Vec::new());
    for m in CALL.find_iter(&code) {
        let name: String = m.as_str().split_whitespace().collect();
        let known = &API["functions"][&name];
        let mut say = |kind: &str, text: String| findings.push(json!({"line": line(m.start()), "name": name, "kind": kind, "text": text}));
        let second = known["v2"].as_str().unwrap_or("");
        let instead = known["use"].as_str().unwrap_or("");
        if known.is_null() {
            // A group alone is no call; what it is used for is reported as hidden.
            if name.matches('.').count() > 1 {
                say("unknown", format!("{name} is in neither API"));
            }
            continue;
        }
        if api == "2.0" {
            match second {
                "renamed" => say("renamed", format!("{name} is called {instead} in API 2.0")),
                "not_yet" => say("not_yet", format!("{name} is not in the V6 beta 6.00.04b yet and stops the script")),
                "changed" => say("changed", known["note"].as_str().unwrap_or("").into()),
                _ => {}
            }
            if second == "renamed" {
                if API["functions"][instead]["v2"] == "not_yet" {
                    say("not_yet", format!("{instead} is not in the V6 beta 6.00.04b yet and stops the script"));
                }
                if let Some(note) = known["note"].as_str() {
                    say("changed", note.into());
                }
            }
        } else if known["v1"] == false {
            say("not_in_api", format!("{name} is not in API 1.0, it came with V6"));
        }
        if known["effect"] == "moves" {
            say("moves", format!("{name} can start or move the machine, or let go of the tool"));
        }
        found.push(json!({"line": line(m.start()), "name": name, "api_1_0": known["v1"], "api_2_0": second, "use": known["use"], "effect": known["effect"]}));
    }
    for m in HIDDEN.find_iter(&code) {
        findings.push(json!({"line": line(m.start()), "name": null, "kind": "hidden",
            "text": "An M function is reached by another name or an index here. Read by hand what it calls"}));
    }
    (found, findings)
}

/// Parse text only. Never invokes the script or calls a controller. `api` is 1.0 or 2.0; without it the software in
/// the profile decides, and 1.0 where that runs no scripts.
pub fn check(src: &str, api: Option<&str>, profile: &Value) -> Res<Value> {
    if src.contains('\0') || src.starts_with('\x1b') {
        return value("text Lua only");
    }
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bM(?:\.[A-Za-z_]\w*)+").unwrap());
    let (own, about) = api_of(profile);
    let api = match api {
        Some(v @ ("1.0" | "2.0")) => v,
        Some(_) => return value("api must be 1.0 (v5 software) or 2.0 (V6)"),
        None => own.unwrap_or("1.0"),
    };
    let (calls, findings) = calls(src, api);
    let result = run(Command::new("luac").args(["-p", "-"]), Some(src), Duration::from_secs(5))?;
    let mut names: Vec<&str> = NAME.find_iter(src).map(|m| m.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    Ok(json!({
        "syntax": result.code == Some(0),
        "diagnostics": result.stderr,
        "possible_references": names,
        "review_all_calls": true,
        "controller_compatibility": "unverified",
        "api": api,
        "controller_api": own,
        "controller_note": about,
        "calls": calls,
        "findings": findings,
    }))
}

impl App {
    /// Runs the bundled, reviewed generator and compares its motion with the Rust draft.
    pub fn lua_generate(&self, rect: &Value) -> Res<String> {
        if !rect.is_object() {
            return value("Rectangle parameters required");
        }
        let reference = draft(rect, "rectangle")?;
        let mut args = Vec::new();
        for k in KEYS {
            args.push(format!("{:.4}", number(item(rect, k)?).map_or(f64::NAN, |n| n.f())));
        }
        let mut command = Command::new("lua5.4");
        command.args(["-E", "lua/local.lua"]).args(args).current_dir(&self.root);
        let made = checked(&mut command, None, Duration::from_secs(3))?.stdout;
        let actual = self.review(&made, &json!({}), None)?;
        if actual != self.review(&reference, &json!({}), None)? || !list(&actual, "errors").is_empty() {
            return value("Lua and Python motion traces disagree or are incomplete");
        }
        Ok(made)
    }

    pub fn draft_lua_app(&self, args: &Value) -> Res<Value> {
        let kind = args.get("kind").map_or_else(|| "action_button".into(), str);
        let button = match get_true(args, "button") {
            Some(b) => crate::archive::index(b)?,
            None => 16,
        };
        let profile = self.profile()?;
        let api = get_true(args, "api").map(str).unwrap_or_else(|| api_of(&profile).0.unwrap_or("1.0").into());
        let mut event = None;
        let text = match kind.as_str() {
            "custom" => match get_true(args, "source").map(str).filter(|s| !strip(s).is_empty()) {
                Some(s) => s,
                None => return value("Custom Lua source required"),
            },
            "rectangle_generator" => self.text("lua/rectangle.lua")?,
            "action_button" => {
                if !(1..=16).contains(&button) {
                    return value("Action button must be 1 through 16");
                }
                let name = events()[11 + button as usize].clone();
                // The V6 beta cannot tell which file is loaded.
                let (reads, line) = match api.as_str() {
                    "2.0" => ("job counter", "local count = M.job.get_counter()"),
                    _ => ("loaded path", "local path = M.file.loaded_gcode_file()"),
                };
                let text = format!(
                    "-- Offline draft for {name}. Not saved, exported or installed.\n\
                     -- Reads the {reads} only. No motion, writes or interlock changes.\n\
                     {line}\n"
                );
                event = Some(name);
                text
            }
            _ => return value("Unknown Lua app kind"),
        };
        static UNSAFE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\b(os\.|io\.|dofile|loadfile|load\s*\(|require\s*\(|package\.|debug\.)").unwrap()
        });
        if UNSAFE.is_match(&text) {
            return value("Lua draft uses a blocked facility");
        }
        let checked = check(&text, Some(&api), &profile)?;
        if let Some(f) = list(&checked, "findings").iter().find(|f| f["kind"] == "moves") {
            return value(format!("Lua draft refused · line {}: {}", f["line"], str(&f["text"])));
        }
        let folder = unique_dir(&self.root.join("out/harness"), &format!("lua-{}-{}", stamp(), std::process::id()))?;
        let name = get_true(args, "name").map_or_else(|| kind.clone(), str).replace('/', "-");
        let path = folder.join(format!("{name}.lua"));
        write(&path, &text)?;
        Ok(json!({
            "kind": kind,
            "path": relative(&path, &self.root),
            "lua_check": checked,
            "source": text,
            "event": event,
            "executed": false,
            "installed": false,
            "note": "Syntax check only. Controller compatibility unverified. Review any NC separately.",
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str, api: &str) -> Vec<(u64, String)> {
        let rows = calls(src, api).1;
        rows.iter().map(|f| (f["line"].as_u64().unwrap(), f["kind"].as_str().unwrap().to_string())).collect()
    }

    #[test]
    fn a_v5_script_is_told_what_v6_renamed() {
        let src = "-- M.sys.get_machine_units()\nlocal n = M.sys.get_job_counter()\nM.gui.show_message('M.fake.x', [[\nM.fake.y]])\nlocal d = M.tool.get_diameter(1)\n";
        assert_eq!(kinds(src, "1.0"), []);
        assert_eq!(kinds(src, "2.0"), [(2, "renamed".into()), (5, "not_yet".into())]);
        assert!(calls(src, "2.0").1[0]["text"].as_str().unwrap().contains("M.job.get_counter"));
        // renamed to something that the beta does not have either
        assert_eq!(kinds("M.file.load_gcode_file('a.nc')", "2.0"), [(1, "renamed".into()), (1, "not_yet".into())]);
        assert_eq!(kinds("local u = M.sys.get_machine_units()", "2.0"), [(1, "renamed".into()), (1, "changed".into())]);
    }

    #[test]
    fn a_v6_script_is_told_what_v5_lacks_and_what_moves() {
        assert_eq!(kinds("M.var.set_int(1, 2)", "1.0"), [(1, "not_in_api".into())]);
        assert_eq!(kinds("M.var.set_int(1, 2)", "2.0"), []);
        assert_eq!(kinds("\nM . job\n.cycle_start()", "2.0"), [(2, "moves".into())]);
        assert_eq!(kinds("M.fake.missing()", "2.0"), [(1, "unknown".into())]);
        for hidden in ["local j = M.job\nj.cycle_start()", "M['job'].cycle_start()", "M.job['cycle_start']()", "local m = M", "f(M)"] {
            assert!(kinds(hidden, "2.0").iter().any(|k| k.1 == "hidden"), "{hidden}");
        }
        assert_eq!(kinds("local x = 'it\\'s M.a.b' -- M.c.d\n--[==[ M.e.f\n]] M.g.h ]==] M.i.j()", "2.0"), [(3, "unknown".into())]);
    }

    #[test]
    fn the_profile_decides_the_api() {
        let of = |v: &str| api_of(&json!({"firmware": v})).0;
        assert_eq!((of("5-Axis v5.09"), of("5-Axis v5.13"), of("v5.110"), of("6.00.04b"), of("")), (None, Some("1.0"), Some("1.0"), Some("2.0"), None));
    }

    #[test]
    fn every_new_name_is_in_the_table() {
        for (name, f) in API["functions"].as_object().unwrap() {
            if let Some(to) = f["use"].as_str() {
                assert!(API["functions"][to].is_object(), "{name} -> {to}");
            }
        }
        let names = events();
        assert!(API["events_not_yet"]["2.0"].as_array().unwrap().iter().all(|e| names.iter().any(|n| e == n)));
    }
}
