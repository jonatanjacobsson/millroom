//! Find the program's collisions, correct what may be corrected, and review again.
//!
//! Only the clearance height of a generated program is changed here. Part dimensions, stock, fixtures and tools
//! are the user's facts: findings that need them changed are returned with advice for the next round. A clean
//! result means no known collision in the model. It never lifts BLOCKED or MANUAL REVIEW.
use crate::app::App;
use crate::util::list;
use crate::validate_service::seconds;
use millroom_py::{get_true, item, number, str, strip, truthy, Kind, Num, Res};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::LazyLock;

const MAX_ROUNDS: usize = 4;
const MARGIN_MM: i64 = 5;
/// How long one tool call waits for the check.
const WAIT_S: f64 = 150.0;
const SEVERITY_ORDER: [&str; 4] = ["collision", "margin", "limit", "process"];
const SHOWN_GROUPS: usize = 12;
const GENERATED: [&str; 3] = ["operations", "shape", "rectangle"];
const ADVICE: [(&str, &str); 11] = [
    (r"Rapid intersects stock", "Retract to the clearance height before moving in X or Y, and enter material with G1."),
    (r"Z plate", "The Z plate keeps its height above the table. Move or lower the clamp, move the stock, or raise the plate and set plate_height_mm."),
    (r"Collet nut|Router body|clamp|[Hh]ousing", "Use more stickout if the cutter allows it, a longer cutter, or move or lower the clamp."),
    (r"([Cc]utter|[Ss]hank).*(fixture|jaw|chuck|tailstock)", "Route the path around the fixture or lift over it. If the cut has to pass there, ask the user to move the fixture."),
    (r"Holder", "Use more stickout if the cutter allows it, or a longer cutter. Otherwise keep the path further from the obstacle."),
    (r"[Ss]hank", "The cut is deeper than the flutes. Use a cutter with longer flutes, or ask the user whether the cut may be shallower."),
    (r"above the top of Z travel", "Use a lower clearance height, less stickout or thinner stock."),
    (r"below the reach of Z travel", "Use more stickout or a longer cutter, or raise the stock on a spoilboard."),
    (r"below the stock|breakthrough", "Ask the user whether the cut may enter the spoilboard, and how far. Do not assume it."),
    (r"fixture|jaw|chuck|tailstock", "Route the path around the fixture, or ask the user to move it."),
    (r"spindle speed|RPM", "State a spindle speed inside the tool's limit."),
];

static PATTERNS: LazyLock<Vec<(Regex, &str)>> =
    LazyLock::new(|| ADVICE.iter().map(|(p, a)| (Regex::new(p).unwrap(), *a)).collect());
pub static COLLISION_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Rapid intersects|Clearance|[Ff]ixture|Z plate|Collet nut|Router body|clamp|Holder|[Ss]hank|[Jj]aw|[Cc]huck|[Tt]ailstock").unwrap()
});

fn advice(text: &str) -> &'static str {
    PATTERNS.iter().find(|(p, _)| p.is_match(text)).map_or("Correct this line and review again.", |(_, a)| a)
}

/// The line of `L12 message`.
pub fn line_of(text: &str) -> Option<(u64, &str)> {
    let rest = text.strip_prefix('L')?;
    let end = rest.bytes().take_while(u8::is_ascii_digit).count();
    Some((rest[..end].parse().ok()?, rest[end..].strip_prefix(' ')?))
}

/// One group of the core: what is shown, and the program lines it covers.
pub struct Group {
    pub shown: Value,
    ranges: Vec<(u64, u64)>,
    depth: f64,
}

/// The core's groups in the shape the loop returns: most serious first, line ranges instead of lines.
fn groups_of(result: &Value) -> Vec<Group> {
    let mut out: Vec<Group> = list(result, "groups")
        .iter()
        .map(|group| {
            let (fix, worst, first) = (&group["fix"], &group["worst"], &group["first"]);
            let ranges: Vec<(u64, u64)> = list(group, "lines")
                .iter()
                .filter_map(|r| Some((r.get(0)?.as_u64()?, r.get(1)?.as_u64()?)))
                .collect();
            let mut shown: Vec<String> = ranges
                .iter()
                .take(5)
                .map(|(a, b)| if a == b { format!("L{a}") } else { format!("L{a}-{b}") })
                .collect();
            if ranges.len() > 5 {
                shown.push(format!("and {} more ranges", ranges.len() - 5));
            }
            let words: Vec<String> = [
                get_true(group, "part").map(str),
                get_true(group, "target").map(str),
                get_true(group, "kind").map(|k| str(k).replace('_', " ")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let text = words.join(" · ");
            let nc = get_true(worst, "nc").map(str).unwrap_or_default();
            let mut at = format!("L{}: {}", str(&worst["line"]), strip(&nc));
            if let Some(depth) = worst.get("depth_mm").and_then(number) {
                at += &format!(" · {} mm deep", depth.g());
            }
            let first_line = get_true(first, "line").cloned().or_else(|| ranges.first().map(|r| r.0.into()));
            Group {
                shown: json!({
                    "advice": get_true(fix, "text").cloned().unwrap_or_else(|| advice(&text).into()),
                    "finding": if text.is_empty() { "finding".into() } else { text },
                    "severity": group["severity"],
                    "count": get_true(group, "count").cloned().unwrap_or_else(|| 0.into()),
                    "lines": shown,
                    "worst": at,
                    "first_line": first_line,
                    "fix": fix["action"],
                    "needs_user": truthy(&fix["needs_user"]),
                }),
                ranges,
                depth: worst["depth_mm"].as_f64().unwrap_or(0.0),
            }
        })
        .collect();
    out.sort_by_key(|g| SEVERITY_ORDER.iter().position(|s| g.shown["severity"] == *s).unwrap_or(SEVERITY_ORDER.len()));
    out
}

/// The program lines of a set of groups. A long program has hundreds of thousands of findings to look up.
pub struct Covered(Vec<(u64, u64)>);

impl Covered {
    pub fn new(groups: &[Group]) -> Covered {
        let mut all: Vec<(u64, u64)> = groups.iter().flat_map(|g| g.ranges.iter().copied()).filter(|r| r.0 <= r.1).collect();
        all.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (a, b) in all {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        Covered(merged)
    }

    pub fn has(&self, n: u64) -> bool {
        let after = self.0.partition_point(|r| r.0 <= n);
        after > 0 && n <= self.0[after - 1].1
    }
}

/// What the checks of one program found.
struct Found {
    lines: Vec<String>,
    /// Cuts that take away holding tabs. They belong to no single line.
    tabs: Vec<String>,
    groups: Vec<Group>,
    /// Why the program is not fully checked.
    reason: Option<String>,
}

impl Found {
    fn total(&self) -> u64 {
        (self.lines.len() + self.tabs.len()) as u64 + self.groups.iter().map(|g| g.shown["count"].as_u64().unwrap_or(0)).sum::<u64>()
    }

    fn any(&self) -> bool {
        !self.lines.is_empty() || !self.tabs.is_empty() || !self.groups.is_empty()
    }
}

fn grouped(found: &[String], source: &str) -> Vec<Value> {
    let lines: Vec<&str> = source.split('\n').collect();
    let mut groups: Vec<(&str, u64, Vec<String>)> = Vec::new();
    for (n, text) in found.iter().filter_map(|e| line_of(e)) {
        let i = groups.iter().position(|g| g.0 == text).unwrap_or_else(|| {
            groups.push((text, 0, Vec::new()));
            groups.len() - 1
        });
        let group = &mut groups[i];
        group.1 += 1;
        if let Some(line) = (n as usize).checked_sub(1).and_then(|i| lines.get(i)).filter(|_| group.2.len() < 6) {
            group.2.push(format!("L{n}: {}", strip(line)));
        }
    }
    let row = |(text, count, lines): (&str, u64, Vec<String>)| {
        json!({"finding": text, "count": count, "lines": lines, "advice": advice(text)})
    };
    groups.into_iter().map(row).collect()
}

fn is_rapid(line: &str) -> bool {
    static RAPID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(N\d+\s*)?G0?0\b").unwrap());
    RAPID.is_match(strip(line))
}

/// What a reader must not miss in the groups: the same moves counted twice, rapid moves far down a list of lines,
/// and advice about a longer tool when the clamp stands where the cutter cuts.
fn tidy(groups: &mut Vec<Group>, source: &str) {
    let lines: Vec<&str> = source.split('\n').collect();
    let whose = |g: &Group| str(&g.shown["finding"]).rsplit_once(" · ").map(|(a, _)| a.to_string()).unwrap_or_default();
    let hits: Vec<(String, Covered)> = groups
        .iter()
        .filter(|g| g.shown["severity"] == "collision")
        .map(|g| (whose(g), Covered::new(std::slice::from_ref(g))))
        .collect();
    groups.retain(|g| {
        let same = hits.iter().find(|(name, _)| g.shown["severity"] == "margin" && *name == whose(g));
        same.is_none_or(|(_, hit)| !g.ranges.iter().all(|(a, b)| (*a..=*b).all(|n| hit.has(n))))
    });
    let mut in_cut = false;
    for g in groups.iter_mut() {
        let name = str(&g.shown["finding"]);
        if g.shown["severity"] != "collision" || !name.contains("fixture") {
            continue;
        }
        let covered = Covered::new(std::slice::from_ref(g));
        let text = |n: usize| strip(lines[n - 1]).to_string();
        let hit = (1..=lines.len()).filter(|n| covered.has(*n as u64));
        let (rapid, cut): (Vec<usize>, Vec<usize>) = hit.partition(|n| is_rapid(lines[*n - 1]));
        if !rapid.is_empty() {
            g.shown["rapids"] = rapid.iter().take(5).map(|n| format!("L{n}: {}", text(*n))).collect::<Vec<_>>().into();
        }
        in_cut |= name.starts_with("flute") && !cut.is_empty();
    }
    if in_cut {
        for g in groups.iter_mut().filter(|g| str(&g.shown["finding"]).contains("fixture")) {
            g.shown["advice"] = "The fixture stands where the program cuts. This cannot be cut until the user moves the \
                                 fixture. A longer tool or more stickout does not help."
                .into();
        }
    }
}

/// Lift rapid moves over the highest fixture: the changed job and what changed.
fn raise_clearance(job: &Value, found: &Found, source: &str) -> Option<(Value, String)> {
    let covered = Covered::new(&found.groups);
    let named: HashSet<u64> = found.lines.iter().filter_map(|e| line_of(e)).map(|(n, _)| n).collect();
    let tops = list(job, "fixtures")
        .iter()
        .filter_map(|f| f.as_array().filter(|f| f.len() == 6).and_then(|f| number(&f[5])))
        .reduce(Num::max)?;
    let mut numbered = (1u64..).zip(source.split('\n'));
    if !numbered.any(|(n, line)| is_rapid(line) && (covered.has(n) || named.contains(&n))) {
        return None;
    }
    let wanted = (tops + Num::I(MARGIN_MM)).round(3);
    let mut out = job.clone();
    let mut old: Option<Num> = None;
    let mut raise = |part: &mut Value| {
        if let Some(c) = part.get("clearance").and_then(number).filter(|c| *c < wanted) {
            old = Some(old.map_or(c, |o| o.min(c)));
            part["clearance"] = wanted.json();
        }
    };
    if get_true(job, "operations").is_some() {
        out["operations"].as_array_mut()?.iter_mut().for_each(&mut raise);
    } else if let Some(key) = ["shape", "rectangle"].into_iter().find(|k| get_true(job, k).is_some()) {
        raise(&mut out[key]);
    } else {
        raise(&mut out);
    }
    let change = format!(
        "Clearance height raised from {} to {} mm, {MARGIN_MM} mm over the highest fixture",
        old?.g(),
        wanted.g()
    );
    Some((out, change))
}

/// Findings by group, and what was not covered.
pub type Checked = (Vec<Group>, Vec<String>);

/// The same job with so much more stickout that the holder passes over the fixture, when that is all that is wrong.
fn more_stickout(job: &Value, found: &Found) -> Option<(Value, String)> {
    if !found.lines.is_empty() || found.groups.iter().any(|g| g.shown["fix"] != "move_fixture") {
        return None;
    }
    let old = job["tool"].get("stickout").and_then(number)?;
    let more = found.groups.iter().map(|g| g.depth).fold(0.0, f64::max).ceil() as i64 + 2;
    let wanted = old + Num::I(more);
    let mut out = job.clone();
    out["tool"]["stickout"] = wanted.json();
    let choice = format!(
        "{} mm stickout instead of {} mm, if the cutter is long enough and still held well. Checked: no findings left. \
         A fixture {more} mm lower gives the same room.",
        wanted.g(),
        old.g()
    );
    Some((out, choice))
}

impl App {
    /// Runs the check of the core. `Err` is the reason when no answer came, otherwise the groups and what
    /// was not checked.
    pub fn backend_check(&self, job: &Value, source: &str) -> Res<Result<Checked, String>> {
        let wait = seconds("MILLROOM_VALIDATE_WAIT_S", WAIT_S);
        let started = self.validate_start(Some(&source.into()), job, None, None);
        let out = match started.and_then(|id| self.validate.wait(&id, wait)) {
            Ok(out) => out,
            Err(e) if e.kind == Kind::Value => return Ok(Err(format!("The backend check did not run · {}", e.text()))),
            Err(e) => return Err(e),
        };
        let state = str(&out["state"]);
        if state != "done" {
            let p = &out["progress"];
            let left = match get_true(p, "total") {
                Some(total) => format!(" · {} of {} moves", str(&p["done"]), str(total)),
                None => String::new(),
            };
            return Ok(Err(if matches!(state.as_str(), "queued" | "running") {
                format!(
                    "The backend check is still running{left} · call this tool again with the same program \
                     to collect it (id {})",
                    millroom_py::clip(&str(&out["id"]), 12)
                )
            } else {
                get_true(&out, "error").map(str).unwrap_or_else(|| format!("The backend check ended as {state}"))
            }));
        }
        let result = &out["result"];
        let mut reasons: Vec<String> =
            list(result, "not_checked").iter().map(|n| format!("{} · {}", str(&n["what"]), str(&n["why"]))).collect();
        if result["result"] == "INCOMPLETE" && reasons.is_empty() {
            reasons.push("The backend check reported INCOMPLETE".into());
        }
        Ok(Ok((groups_of(result), reasons)))
    }

    /// Findings tied to a program line from every check. A review finding on a line the core already reports as a
    /// collision is not repeated. Missing setup data is not a finding here.
    fn program_findings(&self, drafted: &Value) -> Res<Found> {
        let report = item(drafted, "report")?;
        let mut lines: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (from, e) in [report, &drafted["mill_review"]].into_iter().enumerate().flat_map(|(i, r)| list(r, "errors").iter().map(move |e| (i, e))) {
            let e = str(e);
            if line_of(&e).is_some() && (seen.insert(e.clone()) || from == 0) {
                lines.push(e);
            }
        }
        lines.retain(|e| !e.contains("M00 pause recorded")); // a planned stop, nothing to correct
        let tabs = list(report, "errors").iter().map(str).filter(|e| line_of(e).is_none() && millroom_cam::tabs::is_finding(e)).collect();
        let mut found = Found { lines, tabs, groups: Vec::new(), reason: None };
        if list(report, "moves").is_empty() {
            found.reason = Some("The collision check did not run · no moves".into());
            return Ok(found);
        }
        match self.backend_check(item(drafted, "job")?, drafted["source"].as_str().unwrap_or(""))? {
            Err(reason) => found.reason = Some(reason),
            Ok((groups, reasons)) => {
                let covered = Covered::new(&groups);
                let known = |e: &String| {
                    COLLISION_TEXT.is_match(e) && line_of(e).is_some_and(|(n, _)| covered.has(n))
                };
                found.lines.retain(|e| !known(e));
                found.groups = groups;
                tidy(&mut found.groups, drafted["source"].as_str().unwrap_or(""));
                found.reason = Some(reasons.join("; ")).filter(|r| !r.is_empty());
            }
        }
        Ok(found)
    }

    /// Review, correct and review again. `redraft` posts a changed job. Returns the program kept and the loop.
    pub fn iterate(&self, mut drafted: Value, redraft: impl Fn(&Value) -> Res<Value>) -> Res<(Value, Value)> {
        let mut found = self.program_findings(&drafted)?;
        let mut rounds = vec![json!({"round": 1, "findings": found.total(), "change": null})];
        while found.any() && rounds.len() < MAX_ROUNDS {
            let job = &drafted["job"];
            if job.get("source").is_some() || !GENERATED.iter().any(|k| job.get(k).is_some()) {
                break; // posted NC is changed by whoever wrote it
            }
            let fix = raise_clearance(job, &found, drafted["source"].as_str().unwrap_or(""));
            let Some((job, change)) = fix else { break };
            let candidate = redraft(&job)?;
            let left = self.program_findings(&candidate)?;
            let kept = left.total() < found.total();
            rounds.push(json!({"round": rounds.len() + 1, "findings": left.total(), "change": change, "kept": kept}));
            if !kept {
                break;
            }
            drafted = candidate;
            found = left;
        }
        let generated = |job: &Value| job.get("source").is_none() && GENERATED.iter().any(|k| job.get(k).is_some());
        let mut choices: Vec<String> = Vec::new();
        if let Some((job, choice)) = more_stickout(&drafted["job"], &found).filter(|_| generated(&drafted["job"])) {
            if !self.program_findings(&redraft(&job)?)?.any() {
                choices.push(choice);
                choices.push("Or the user moves the fixture away from the cut. Then run the check again with its new place.".into());
            }
        }
        let raised = rounds.iter().rev().find(|r| r["kept"] == true).map(|r| str(&r["change"]));
        let flagged = found.any();
        let clean = !flagged && found.reason.is_none();
        let mut findings: Vec<Value> = found.groups.iter().map(|g| g.shown.clone()).collect();
        findings.extend(grouped(&found.lines, drafted["source"].as_str().unwrap_or("")));
        findings.extend(found.tabs.iter().map(|t| {
            let (text, advice) = t.rsplit_once(" · ").unwrap_or((t, "Move one of the cuts."));
            json!({"finding": text, "count": 1, "lines": [], "advice": format!("{}{}", advice[..1].to_uppercase(), &advice[1..])})
        }));
        let omitted = findings.len().saturating_sub(SHOWN_GROUPS);
        findings.truncate(SHOWN_GROUPS);
        let (result, next) = if flagged {
            (
                "FIX AND RUN AGAIN",
                "Correct the program or job using the advice, then call run_job again. Repeat until no findings are left. \
                 A finding with needs_user true changes something the user stated: ask the user with concrete choices. \
                 Never change a dimension the user stated, a fixture or a tool without asking the user.",
            )
        } else if clean {
            (
                "NO COLLISIONS FOUND",
                "No line of the program has a finding. Missing setup data still has to be confirmed at the machine.",
            )
        } else {
            ("NOT FULLY CHECKED", "Run the check that is missing before relying on this result.")
        };
        let mut report = json!({
            "result": result,
            "rounds": rounds,
            "findings": findings,
            "not_checked": found.reason.into_iter().collect::<Vec<_>>(),
            "next": next,
            "authorizes_machining": false,
        });
        if !choices.is_empty() {
            report["choices"] = choices.into();
        }
        if let Some(change) = raised {
            report["changed"] = format!("{change}. Tell the user.").into();
        }
        if omitted > 0 {
            report["groups_omitted"] = omitted.into();
        }
        Ok((drafted, report))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_lines_are_those_of_the_ranges() {
        let group = |ranges: &[(u64, u64)]| Group { shown: json!({}), ranges: ranges.to_vec(), depth: 0.0 };
        let groups = [group(&[(5, 9), (20, 20), (7, 12), (30, 28)]), group(&[]), group(&[(1, 2), (12, 13), (40, 90), (50, 60)])];
        let covered = Covered::new(&groups);
        for n in 0..100 {
            let plain = groups.iter().any(|g| g.ranges.iter().any(|(a, b)| (*a..=*b).contains(&n)));
            assert_eq!(covered.has(n), plain, "line {n}");
        }
    }
}
