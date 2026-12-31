//! Job checks against stock, fixtures, tool and the measured router. Port of `workshop.analyze`.
use crate::app::App;
use crate::geometry::geometry_findings;
use crate::program_cutters::resolve;
use crate::util::{float, list, num, read_json, six, text, without};
use millroom_draft::{group_findings, program_from};
use millroom_py::{
    dumps_as, eq, format_g as g, get, item, json::SORTED, number, round, sha256, split_lines, str, strip, thousands,
    truthy, value, Kind, PyError, Res,
};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub const GEOMETRY: [&str; 4] = ["source", "rectangle", "shape", "operations"];
const MAX_LINES: usize = 1_000_000;
const MAX_CHARS: usize = 40_000_000;
/// A cutter that does not cut at its centre may go down along a ramp of about 7 degrees at most.
const RAMP_SLOPE: f64 = 0.125;
/// Programs state 0.001 mm: on a move of a few hundredths that alone makes a ramp look steeper than it is.
const ROUNDING: f64 = 0.0015;
/// A place this near to an earlier path lies on it, mm: an arc of a program may be 0.016 mm off the outline that it
/// stands for (`BULGE` in the cam crate), and is followed here in chords.
const ON_PATH: f64 = 0.025;

/// How deep the middle of the cutter has been at `p` while feeding along these moves.
fn passed(moves: &[(u32, [f64; 3], [f64; 3])], cutter: u32, p: [f64; 2]) -> f64 {
    let mut deep = f64::INFINITY;
    for (_, a, b) in moves.iter().filter(|m| m.0 == cutter) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0] * d[0] + d[1] * d[1];
        if l < 1e-12 {
            continue; // straight down is remembered by its place
        }
        let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0);
        if (a[0] + t * d[0] - p[0]).hypot(a[1] + t * d[1] - p[1]) <= ON_PATH {
            deep = deep.min(a[2] + t * (b[2] - a[2]));
        }
    }
    deep
}

type P3 = [f64; 3];

fn above_zero(v: Option<&Value>) -> bool {
    v.and_then(number).is_some_and(|n| n.f() > 0.0)
}

pub fn valid_tool(t: &Value, catalog: bool) -> Res<()> {
    if !t.is_object() {
        return value("tool must be an object");
    }
    if !t.get("name").and_then(Value::as_str).is_some_and(|n| !strip(n).is_empty()) {
        return value("Tool name required · tool.name");
    }
    for key in ["diameter", "flute", "stickout", "holder", "rpm_limit"] {
        if catalog && matches!(key, "stickout" | "holder" | "rpm_limit") && get(t, key).is_none() {
            continue;
        }
        if !above_zero(t.get(key)) {
            return value(format!("Invalid tool.{key} · must be a number above 0"));
        }
    }
    if get(t, "shank").is_some() && !above_zero(t.get("shank")) {
        return value("Invalid tool.shank · must be a number above 0");
    }
    if get(t, "stickout").is_some() && num(t, "flute")? > num(t, "stickout")? {
        return value("tool.stickout is shorter than tool.flute");
    }
    if catalog && get(t, "center_cut").is_none() {
        return Ok(());
    }
    if !t.get("center_cut").is_some_and(Value::is_boolean) {
        return value("tool.center_cut must be true or false · check flute length and plunge capability");
    }
    Ok(())
}

/// Slab intersection with rectangular expansion of a vertical tool component.
fn hit(a: &P3, b: &P3, bx: &[f64; 6], r: f64, lo: f64, hi: f64) -> bool {
    let mins = [bx[0] - r, bx[1] - r, bx[2] - hi];
    let maxs = [bx[3] + r, bx[4] + r, bx[5] - lo];
    let (mut start, mut end) = (0.0f64, 1.0f64);
    for i in 0..3 {
        let (x, y) = (a[i], b[i]);
        if x == y {
            if !(mins[i] <= x && x <= maxs[i]) {
                return false;
            }
        } else {
            let (u, v) = ((mins[i] - x) / (y - x), (maxs[i] - x) / (y - x));
            start = start.max(u.min(v));
            end = end.min(u.max(v));
        }
    }
    start <= end
}

/// Does a rectangle that travels with the cutter (offsets x0, y0, x1, y1) pass over the box in X and Y?
fn over_box(a: &P3, b: &P3, area: &[f64; 4], bx: &[f64; 6]) -> bool {
    let (mut start, mut end) = (0.0f64, 1.0f64);
    for i in 0..2 {
        let (mn, mx) = (bx[i] - area[i + 2], bx[i + 3] - area[i]);
        if a[i] == b[i] {
            if !(mn < a[i] && a[i] < mx) {
                return false;
            }
        } else {
            let (u, v) = ((mn - a[i]) / (b[i] - a[i]), (mx - a[i]) / (b[i] - a[i]));
            start = start.max(u.min(v));
            end = end.min(u.max(v));
        }
    }
    start < end
}

pub(crate) fn check_box(v: &Value, name: &str) -> Res<[f64; 6]> {
    let ok = v.as_array().is_some_and(|a| {
        a.len() == 6
            && a.iter().all(|x| number(x).is_some_and(|n| n.f().abs() < 1e6))
            && (0..3).all(|i| float(&a[i]).unwrap_or(0.0) < float(&a[i + 3]).unwrap_or(0.0))
    });
    if !ok {
        return value(format!("{name} needs [x0, y0, z0, x1, y1, z1] with each minimum below its maximum"));
    }
    six(v)
}

/// Program lines apart from M8 and M9, so a program saved before they were added still matches.
fn without_vacuum(source: &str) -> Vec<&str> {
    split_lines(source).into_iter().filter(|t| !matches!(strip(t), "M8" | "M9")).collect()
}

pub fn check_size(source: &str) -> Res<()> {
    if source.chars().count() > MAX_CHARS || source.bytes().filter(|b| *b == b'\n').count() >= MAX_LINES {
        return value(format!("Maximum {} lines / {} characters", thousands(MAX_LINES), thousands(MAX_CHARS)));
    }
    Ok(())
}

/// The measured setup of the router and Z axis, for the stickout and stock of one job.
struct Setup {
    plate: Option<ZPlate>,
    /// (name, radius, from, to) above the tip.
    router: Vec<(&'static str, f64, f64, f64)>,
    /// Highest place of the tip, and how far Z goes down from there.
    reach: Option<(f64, f64)>,
}

struct ZPlate {
    height: f64,
    z: f64,
    /// Where it is beside the cutter. None: only its height is known.
    area: Option<[f64; 4]>,
}

impl Setup {
    fn new(geo: &Value, stickout: f64, table: f64) -> Res<Setup> {
        let router = match geo.get("body") {
            None => vec![],
            Some(body) => {
                let low = stickout + num(body, "start_above_nut")?;
                vec![
                    ("Collet nut", num(item(geo, "nut")?, "diameter")? / 2.0, stickout, low),
                    ("Router body", num(body, "diameter")? / 2.0, low, 1e7),
                ]
            }
        };
        let plate = geo.get("plate").map(|p| -> Res<ZPlate> {
            let height = num(p, "height")?;
            let area = match p.get("width_x") {
                None => None,
                Some(w) => {
                    let (half, front) = (float(w)? / 2.0, num(p, "front_from_cutter_centre")?);
                    Some([-half, front, half, front + num(p, "depth_y")?])
                }
            };
            Ok(ZPlate { height, z: table + height, area })
        });
        let reach = geo.get("z").filter(|z| z.get("nut_to_table_at_top").is_some()).map(|z| -> Res<(f64, f64)> {
            Ok((table + num(z, "nut_to_table_at_top")? - stickout, num(z, "travel")?))
        });
        Ok(Setup {
            plate: plate.transpose()?,
            router,
            reach: reach.transpose()?,
        })
    }
}

/// What the review could check with the sizes that the user stated in Your machine, and what it had to leave out.
fn own_machine(s: &Setup, travel: Option<f64>) -> String {
    let mut done = Vec::new();
    let mut left = Vec::new();
    if s.router.is_empty() {
        left.push("Router");
    } else {
        done.push("The router is checked with the sizes in Your machine.".to_string());
    }
    match &s.plate {
        Some(p) => done.push(format!(
            "The Z plate is checked by its height alone, {} mm above the table: how wide and deep it is, is not known.",
            g(p.height)
        )),
        None => left.push("Z plate"),
    }
    match travel {
        Some(t) if s.reach.is_some() => done.push(format!(
            "How high and how low the cutter reaches is checked with the height of the nut and the Z travel, {} mm, that were stated.",
            g(t)
        )),
        Some(t) => done.push(format!(
            "The collision check compares the Z travel, {} mm, with how far the program goes up and down in all. \
             Whether the cutter reaches down to the work is not checked.",
            g(t)
        )),
        None => left.push("Z reach"),
    }
    let left = match &left[..] {
        [] => "The dust boot is not checked: its size is not known".to_string(),
        more => format!("{} and dust boot are not checked: their sizes are not known", more.join(", ")),
    };
    format!("{} {left}. Stock is taken to lie directly on the table", done.join(" "))
}

/// Checks the sizes of one cutter, and gives a tapered ball its tip.
fn checked_cutter(t: &mut Value) -> Res<()> {
    if !t.is_object() {
        return value("tool must be an object");
    }
    if millroom_cutters::has_codes(t) {
        *t = millroom_cutters::from_codes(t).or_else(value)?;
    }
    valid_tool(t, true)?;
    let missing: Vec<String> = ["stickout", "holder", "rpm_limit", "center_cut"]
        .iter()
        .filter(|k| get(t, k).is_none())
        .map(|k| format!("tool.{k}"))
        .collect();
    if !missing.is_empty() {
        return value(format!("Incomplete tool setup · {}", missing.join(", ")));
    }
    match t.get("shape") {
        None => {}
        Some(Value::String(s)) if s == "straight" => {}
        Some(_) => *t = millroom_cutters::resolve(t).or_else(value)?,
    }
    valid_tool(t, false)
}

/// One cutter in the measured router, as the line checks use it.
struct Fitted {
    flute: f64,
    stickout: f64,
    holder: f64,
    radius: f64,
    shank_radius: f64,
    center_cut: bool,
    rpm_limit: f64,
    setup: Option<Setup>,
}

impl Fitted {
    fn new(t: &Value, geo: Option<&Value>, table: f64) -> Res<Fitted> {
        let diameter = num(t, "diameter")?;
        let shank = t.get("shank").map_or(Ok(diameter), float)?;
        let stickout = num(t, "stickout")?;
        // a V cutter with a narrow point leaves nothing in the middle uncut on the way down
        let pointed = t["tip"] == "vee" && t["tip_radius"].as_f64().is_some_and(|r| r <= 0.25);
        Ok(Fitted {
            flute: num(t, "flute")?,
            stickout,
            holder: num(t, "holder")? / 2.0,
            radius: diameter / 2.0,
            shank_radius: (diameter / 2.0).max(shank / 2.0),
            center_cut: truthy(&t["center_cut"]) || pointed,
            rpm_limit: num(t, "rpm_limit")?,
            setup: geo.map(|g| Setup::new(g, stickout, table)).transpose()?,
        })
    }
}

/// `S` words outside comments.
static RPM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"S([+-]?[0-9.]+)").unwrap());
const TOO_FAST: &str = "Tool RPM limit exceeded (tool.rpm_limit)";
pub static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^()]*\)").unwrap());

fn point(p: &Value) -> Res<P3> {
    Ok([num(p, "X")?, num(p, "Y")?, num(p, "Z")?])
}

/// A bar with its middle at Y0 Z0, as the rotary unit holds it.
pub fn is_bar(stock: &[f64; 6]) -> bool {
    stock[5] > 0.0 && stock[2] == -stock[5] && stock[1] == -stock[4] && stock[4] == stock[5]
}

/// A bar on the rotary unit, its middle at Y0 Z0, and a program with an A word outside its comments.
pub fn turns_bar(stock: &[f64; 6], source: &str) -> bool {
    static A_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)A\s*[-+]?\.?\d").unwrap());
    is_bar(stock) && split_lines(source).iter().any(|l| A_WORD.is_match(&COMMENT.replace_all(l.split(';').next().unwrap_or(""), " ")))
}

impl App {
    /// Measured router and Z assembly, shifted when the job states another plate height.
    pub fn setup_geometry(&self, job: &Value) -> Res<Option<Value>> {
        let Some(mut geo) = millroom_model::machine::geometry(&self.root)? else {
            return Ok(None);
        };
        if let Some(raw) = get(job, "plate_height_mm") {
            let height = match number(raw) {
                Some(h) if 0.0 < h.f() && h.f() < 300.0 => h,
                _ => return value("plate_height_mm must be the plate's height above the table in mm"),
            };
            // The height of the nut is known only with the measured setup; the job's plate height counts anyway.
            if geo["z"].get("nut_to_table_at_top").is_none() || geo.get("plate").is_none() {
                geo["plate"] = json!({"height": height.json(), "status": "stated in the job"});
                return Ok(Some(geo));
            }
            let bad = || PyError::new(Kind::Type, "setup-geometry.json has no numbers for the plate and Z");
            let was = number(&geo["plate"]["height"]).ok_or_else(bad)?;
            let reach = number(&geo["z"]["nut_to_table_at_top"]).ok_or_else(bad)?;
            geo["plate"]["height"] = height.json();
            geo["z"]["nut_to_table_at_top"] = (reach + (height - was)).json();
        }
        Ok(Some(geo))
    }

    /// POST /api/path: where a program goes, before its board and cutter are known. Only the text is read, so the
    /// answer is always BLOCKED and asks for them. `/api/review` still refuses a job without them.
    pub fn path_only(&self, source: &str) -> Res<Value> {
        static A_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)A\s*[-+]?\.?\d").unwrap());
        check_size(source)?;
        let mut report = self.review(source, &self.profile()?, None)?;
        report["sha256"] = sha256(source.as_bytes()).into();
        if split_lines(source).iter().any(|l| A_WORD.is_match(&COMMENT.replace_all(l.split(';').next().unwrap_or(""), " "))) {
            report["rotary"] = true.into();
        }
        let mut issues: Vec<Value> = vec![
            "Board not stated · nothing is checked against the wood or the table".into(),
            "Cutter not stated · nothing is checked for its size, its shaft and the router".into(),
        ];
        issues.extend(list(&report, "errors").iter().cloned());
        report["status"] = "BLOCKED".into();
        let mut limits: Vec<Value> = list(&report, "limitations").to_vec();
        limits.push("Only the path was read. The board and the cutter are not known, so depth, reach and collisions are not checked".into());
        report["limitations"] = limits.into();
        report["findings"] = group_findings(&issues);
        report["errors"] = issues.into();
        Ok(json!({"source": source, "report": report}))
    }

    /// Review a job. With `nc`, check those exact bytes against the job setup.
    pub fn analyze(&self, job: &Value, cfg: &Value, nc: Option<&str>) -> Res<Value> {
        if !job.is_object() {
            return value("job must be an object");
        }
        // Earlier cuts come from the saved series only.
        let mut j = without(job, &["prior"]);
        let kinds: Vec<&str> = GEOMETRY.into_iter().filter(|k| j.get(k).is_some()).collect();
        if kinds.len() > 1 || (nc.is_none() && kinds.is_empty()) {
            let have = if kinds.is_empty() { "none".into() } else { kinds.join(", ") };
            return value(format!("Provide either NC source, rectangle, shape or operations · job has {have}"));
        }
        if j.get("rectangle").is_some_and(|v| !v.is_object()) {
            return value("Rectangle setup required · rectangle must be an object");
        }
        if j.get("shape").is_some_and(|v| !v.is_object()) {
            return value("Shape setup required · shape must be an object");
        }
        if j.get("source").is_some_and(|v| v.as_str().is_none_or(|s| strip(s).is_empty())) {
            return value("Empty program · source");
        }
        if j.get("fixtures").is_none() {
            j["fixtures"] = json!([]);
        }
        // The first cutter is `tool`. A program that changes cutter has them all in `tools`.
        let written = nc.or_else(|| j.get("source").and_then(Value::as_str)).unwrap_or("").to_string();
        check_size(&written)?;
        let (resolved, mut cutters) = resolve(&j, &written);
        j = resolved;
        for key in ["tool", "stock", "material"] {
            if j.get(key).is_none() {
                return value(format!("Missing job field {key}"));
            }
        }
        let allowance = match get(&j, "breakthrough_allowance_mm") {
            None => None,
            Some(v) => match number(v) {
                Some(n) if n.f() >= 0.0 => Some(n.f()),
                _ => return value("breakthrough_allowance_mm must be a number, 0 or more"),
            },
        };
        checked_cutter(&mut j["tool"])?;
        if cutters.many() {
            for (n, t) in &mut cutters.known {
                checked_cutter(t).map_err(|e| PyError::new(e.kind, format!("Cutter T{n} · {}", e.text())))?;
            }
            j["tools"] = cutters.json();
        }
        let fixtures = match j["fixtures"].as_array() {
            Some(a) if a.len() <= 50 => a.clone(),
            _ => return value("fixtures must be a list · Use up to 50 fixture boxes"),
        };
        let stock = check_box(&j["stock"], "stock")?;
        let mut boxes = Vec::new();
        for (i, b) in fixtures.iter().enumerate() {
            boxes.push(check_box(b, &format!("fixtures[{i}]"))?);
        }
        let posted = nc.is_some() || j.get("source").is_some();
        let turned = posted && turns_bar(&stock, &written);
        if stock[5] != 0.0 && !(stock[2] == 0.0 && posted) && !turned {
            return value(format!(
                "Z0 must be the top of the stock (stock[5] = 0){}",
                if posted { " or the table under it (stock[2] = 0)" } else { " for generated programs" }
            ));
        }
        if !j["material"].as_str().is_some_and(|m| !strip(m).is_empty()) {
            return value("material is required");
        }
        let lua = j.get("generator").and_then(Value::as_str) == Some("lua") && j.get("rectangle").is_some();
        let generated = match (&kinds[..], lua) {
            ([], _) => None,
            (_, true) => Some(self.lua_generate(&j["rectangle"])?),
            _ => match j.get("source").and_then(Value::as_str) {
                Some(s) => Some(s.to_string()),
                None => Some(program_from(&j)?),
            },
        };
        let source = nc.map(str::to_string).or_else(|| generated.clone()).unwrap_or_default();
        check_size(&source)?;
        let cfg = &self.profile_for(cfg, &j, &sha256(source.as_bytes()))?;
        let before = self.earlier(&j)?;
        let cut_before = truthy(&before["before"]) && !truthy(&before["problems"]);
        let sunk = crate::sunk::is_sunk(&j)?;
        if sunk && !turned {
            return value(format!("mount {} is for a round or square bar with a program that turns A", crate::sunk::MOUNT));
        }
        let mut report = self.review(&crate::sunk::seen(&j, &source)?, cfg, None)?;
        report["sha256"] = sha256(source.as_bytes()).into();
        if turned {
            report["rotary"] = true.into();
        }
        if sunk {
            report["mount"] = crate::sunk::MOUNT.into();
        }
        let mut issues: Vec<Value> = list(&report, "errors").to_vec();
        if !eq(cfg.get("installed_tool").unwrap_or(&Value::Null), &j["tool"]["name"]) {
            issues.push("Selected tool not confirmed against machine profile".into());
        }
        if let (Some(nc), Some(made)) = (nc, &generated) {
            if without_vacuum(nc) != without_vacuum(made) {
                issues.push(format!("NC differs from the program generated by job.{}", kinds[0]).into());
            }
        }
        issues.extend(geometry_findings(&j, if is_bar(&stock) { &[] } else { list(&before, "prior") })?.into_iter().map(Value::from));
        issues.extend(list(&before, "problems").iter().cloned());

        for (n, line) in cutters.unknown() {
            issues.push(
                format!("L{line} Cutter T{n} has no sizes in the job; its cuts are judged with another cutter").into(),
            );
        }
        let geo = self.setup_geometry(&j)?;
        // The stock is taken to lie directly on the table, so the table is at the stock bottom.
        let first = Fitted::new(&j["tool"], geo.as_ref(), stock[2])?;
        let mut others: HashMap<u32, Fitted> = HashMap::new();
        if cutters.many() {
            for (n, t) in &cutters.known {
                others.insert(*n, Fitted::new(t, geo.as_ref(), stock[2])?);
            }
        }
        let fitted = |line: u64| others.get(&cutters.judge(line)).unwrap_or(&first);
        let mut solid = vec![("stock".to_string(), stock)];
        solid.extend(boxes.iter().enumerate().map(|(i, b)| (format!("fixture {}", i + 1), *b)));
        let below = "Tip at or below stock bottom";
        let mut prev: Option<P3> = None;
        let mut bored: HashMap<(u32, u64, u64), f64> = HashMap::new();
        // the feed moves so far, for a cutter that may not go down into wood
        let mut fed: Vec<(u32, [f64; 3], [f64; 3])> = Vec::new();
        for m in list(&report, "moves") {
            let end = item(m, "end")?;
            let n = str(item(m, "line")?);
            let line = m["line"].as_u64().unwrap_or(0);
            let Fitted { flute, stickout, holder, radius, shank_radius, center_cut, setup, .. } = fitted(line);
            let (flute, stickout, holder) = (*flute, *stickout, *holder);
            let (radius, shank_radius, center_cut) = (*radius, *shank_radius, *center_cut);
            let samples = match m.get("path").filter(|p| truthy(p)).and_then(Value::as_array) {
                Some(path) => path.as_slice(),
                None => std::slice::from_ref(end),
            };
            for sample in samples {
                let Some(z) = get(sample, "Z").map(float).transpose()? else { continue };
                if z > stock[2] {
                    continue;
                }
                match allowance {
                    None => issues.push(
                        format!("L{n} {below} · set breakthrough_allowance_mm to cut into a spoilboard").into(),
                    ),
                    Some(a) if z < stock[2] - a - 1e-9 => {
                        issues.push(format!("L{n} {below} beyond breakthrough_allowance_mm ({} mm)", g(a)).into())
                    }
                    Some(_) => {}
                }
            }
            if end.as_object().map_or(0, |o| o.len()) < 3 {
                continue;
            }
            let mut chain: Vec<P3> = prev.into_iter().collect();
            for sample in samples {
                chain.push(point(sample)?);
            }
            let last = chain[chain.len() - 1];
            if prev.is_some() {
                let rapid = truthy(item(m, "rapid")?);
                let mut flag = |msg: String| issues.push(format!("L{n} {msg}").into());
                for pair in chain.windows(2) {
                    let (start, end) = (&pair[0], &pair[1]);
                    if let Some(s) = setup.as_ref().filter(|_| !turned) {
                        for (name, b) in &solid {
                            for (part, r, lo, hi) in &s.router {
                                if hit(start, end, b, *r, *lo, *hi) {
                                    flag(format!("{part} reaches {name}"));
                                }
                            }
                        }
                        if let Some((p, area)) = s.plate.as_ref().and_then(|p| Some((p, p.area.as_ref()?))) {
                            for (name, b) in solid.iter().filter(|(_, b)| b[5] >= p.z) {
                                if over_box(start, end, area, b) {
                                    flag(format!("Z plate reaches {name} · it stays {} mm above the table", g(p.height)));
                                }
                            }
                        }
                        if let Some((top, travel)) = s.reach {
                            if start[2].max(end[2]) > top + 1e-6 {
                                let high = g(top);
                                flag(format!("Tip above the top of Z travel · highest is Z{high} with this stickout"));
                            }
                            if end[2] < top - travel - 1e-6 {
                                let low = g(top - travel);
                                flag(format!("Tip below the reach of Z travel · lowest is Z{low} with this stickout"));
                            }
                        }
                    }
                    for (i, b) in boxes.iter().enumerate() {
                        if hit(start, end, b, shank_radius, 0.0, stickout) {
                            flag(format!("Cutter or shank intersects fixture {} envelope", i + 1));
                        }
                        if hit(start, end, b, holder, stickout, 1e7) {
                            flag(format!("Holder intersects fixture {} envelope", i + 1));
                        }
                    }
                    if cut_before || turned {
                        continue; // the board is no longer a full box: the collision check has its real shape
                    }
                    if hit(start, end, &stock, holder, stickout, 1e7) {
                        flag("Holder reaches stock envelope".into());
                    }
                    if hit(start, end, &stock, shank_radius, flute, stickout) {
                        flag("Unfluted shank reaches stock".into());
                    }
                    let upright = end[0] == start[0] && end[1] == start[1];
                    // A hole is only known to be wide enough for the cutter that made it.
                    let spot = (cutters.judge(line), (round(end[0], 4) + 0.0).to_bits(), (round(end[1], 4) + 0.0).to_bits());
                    let deep = bored.get(&spot).copied().unwrap_or(f64::INFINITY);
                    if hit(start, end, &stock, radius, 0.0, flute) {
                        // Straight up out of the cut, or back down a hole already this deep (pecking).
                        let own_hole = upright && end[2] >= start[2].min(deep) - 1e-6;
                        if rapid && !own_hole {
                            flag("Rapid intersects stock".into());
                        }
                        let run = (start[0] - end[0]).hypot(start[1] - end[1]);
                        let drop = start[2] - end[2];
                        // where the middle of the cutter has been this deep before, there is nothing left under it
                        let entering = end[2] < stock[5].min(deep) - 1e-6 && drop > RAMP_SLOPE * run + ROUNDING;
                        // it may also have passed there on its way along a cut
                        if entering && !center_cut && !(upright && end[2] >= passed(&fed, spot.0, [end[0], end[1]]) - 1e-6) {
                            flag("Descending cut with non-center-cutting tool".into());
                        }
                    }
                    if !rapid {
                        let from = if upright { start[2] } else { f64::INFINITY };
                        bored.insert(spot, deep.min(end[2]).min(from));
                        if !center_cut {
                            fed.push((spot.0, [start[0], start[1], start[2]], [end[0], end[1], end[2]]));
                        }
                    }
                }
            }
            prev = Some(last);
        }
        // Only the height of the plate is known: what is that tall may meet it, wherever it stands.
        if let Some(p) = first.setup.as_ref().filter(|_| !turned).and_then(|s| s.plate.as_ref()).filter(|p| p.area.is_none()) {
            for (name, b) in solid.iter().filter(|(_, b)| b[5] >= p.z) {
                let tall = g(round(b[5] - stock[2], 3));
                issues.push(format!("Z plate may reach {name} · it stays {} mm above the table, and this goes up to {tall} mm", g(p.height)).into());
            }
        }
        let under = crate::frame::check(
            &j,
            read_json(&self.root.join("web/table-frame.json")).ok().as_ref(),
            millroom_model::machine::frame_known(&self.root),
            &stock,
            &report,
            |line| fitted(line).radius,
        )?;
        issues.extend(under.issues.into_iter().map(Value::from));
        if let Some(s) = under.summary {
            report["frame"] = s;
        }
        // S stays on until the next S, also through a change to a cutter that takes less.
        let mut speeds: Vec<f64> = Vec::new();
        let mut told: HashSet<(u32, u64)> = HashSet::new();
        let mut speed = 0.0;
        for (i, line) in split_lines(&source).into_iter().enumerate() {
            let code = line.split(';').next().unwrap_or("").to_uppercase();
            let at = i as u64 + 1;
            for word in RPM.captures_iter(&COMMENT.replace_all(&code, " ")) {
                speed = word[1].parse().map_err(|_| {
                    PyError::new(Kind::Value, format!("could not convert string to float: '{}'", &word[1]))
                })?;
                if speed > fitted(at).rpm_limit {
                    told.insert((cutters.judge(at), speed.to_bits()));
                    issues.push(format!("L{at} {TOO_FAST}").into());
                }
            }
            if cutters.many() {
                speeds.push(speed);
            }
        }
        if cutters.many() {
            for m in list(&report, "moves").iter().filter(|m| !truthy(&m["rapid"])) {
                let at = m["line"].as_u64().unwrap_or(0);
                let speed = speeds.get(at.saturating_sub(1) as usize).copied().unwrap_or(0.0);
                if speed > fitted(at).rpm_limit && told.insert((cutters.judge(at), speed.to_bits())) {
                    issues.push(format!("L{at} {TOO_FAST}").into());
                }
            }
            report["cutters"] = cutters.changes().into();
        }
        cutters.tag(crate::util::list_mut(&mut report, "moves"));
        let blocked = !issues.is_empty() || truthy(item(&report, "missing")?);
        report["status"] = if blocked { "BLOCKED" } else { "MANUAL REVIEW" }.into();
        let mut limits: Vec<Value> = list(&report, "limitations").to_vec();
        if boxes.is_empty() {
            limits.push(
                "No clamps or screws stated. The operator places them at the machine after viewing the path there".into(),
            );
        }
        limits.extend([
            "Static boxes, square radial expansion, constant shank diameter. Remaining stock is computed by the Rust core, or by FreeCAD or SolidCraft with MILLROOM_ENGINE=python; Millroom only visualizes the returned mesh".into(),
            "First approach and vertical rapid withdrawal require separate verification".into(),
            "No material-specific cutting data, head, machine kinematics or workholding force model".into(),
        ]);
        if stock[2] == 0.0 {
            limits.push(format!("Z0 is the table under the stock. The top of the stock is Z{}", g(stock[5])).into());
        }
        if cutters.many() {
            let names: Vec<String> =
                cutters.known.iter().map(|(n, t)| Ok(format!("T{n} {}", text(t, "name")?))).collect::<Res<_>>()?;
            limits.push(
                format!(
                    "Every line is judged with the cutter that T and M6 have fitted there: {}. \
                     That the right one is put in, and its length measured, is up to the operator",
                    names.join(", ")
                )
                .into(),
            );
        }
        if turned {
            limits.push(
                "The bar turns with A around Y0 Z0. Router, Z plate, holder, shank, rapids and plunges against it \
                 are judged by the collision check only. Z travel, zero and direction of A are not checked"
                    .into(),
            );
        }
        limits.push(match &first.setup {
            _ if sunk => "The bar lies along Y in the box of web/rotary-box.json. Moves and findings are given along the bar: \
                          X there is -Y of the program, Y there is X. The box is taken from its cutting programs and not measured: \
                          measure the height of the axis, and that the bar runs true, before the first cut"
                .into(),
            _ if turned => "The height of the rotary unit is from drawings and listings, not measured".into(),
            Some(Setup { plate: Some(p), reach: Some(_), .. }) if p.area.is_some() => format!(
                "Router, Z plate and Z reach use measured setup sizes, plate {} mm above the table. \
                 Stock is taken to lie directly on the table. The dust boot is set by the operator and not checked",
                g(p.height)
            )
            .into(),
            Some(s) => own_machine(s, geo.as_ref().and_then(|g| g["z"]["travel"].as_f64())).into(),
            None => "Router, Z plate and Z reach not checked · their sizes are not known. Choose your router in Your machine"
                .into(),
        });
        if let Some(a) = allowance.filter(|a| *a != 0.0) {
            limits.push(
                format!(
                    "breakthrough_allowance_mm permits {} mm past stock bottom. \
                     Verify the spoilboard thickness and what lies beneath",
                    g(a)
                )
                .into(),
            );
        }
        if j.get("series").is_some_and(truthy) {
            let mut s = crate::series::parse(&j)?.map_or(json!({}), |s| s.json());
            s["file"] = crate::series::filename(&j)?.into();
            s["before"] = before["before"].clone();
            s["problems"] = before["problems"].clone();
            report["series"] = s;
            limits.extend(list(&before, "notes").iter().cloned());
            if cut_before {
                let names: Vec<&str> =
                    list(&before, "before").iter().map(|b| text(b, "name")).collect::<Res<_>>()?;
                limits.push(
                    format!(
                        "Taken as already cut out of the board: {}. Holder, shank, rapids and plunges \
                         against the board are judged by the collision check only",
                        names.join(", ")
                    )
                    .into(),
                );
            }
        }
        limits.extend(under.limits.into_iter().map(Value::from));
        report["limitations"] = limits.into();
        report["findings"] = group_findings(&issues);
        report["errors"] = issues.into();
        report["revision"] = sha256(dumps_as(&json!([j, cfg]), SORTED).as_bytes()).into();
        // Moved in: json! would copy the moves of the whole program.
        let mut out = json!({"job": j, "source": source, "report": null});
        out["report"] = report;
        // Beside the report: it changes no status, no finding and no revision.
        if let Some(a) = millroom_cutters::advice(&out["job"]).filter(|_| nc.is_none()) {
            out["advice"] = a;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_programs_fit_and_longer_ones_are_refused() {
        assert!(check_size(&"\n".repeat(MAX_LINES - 1)).is_ok());
        let error = check_size(&"\n".repeat(MAX_LINES)).unwrap_err();
        assert_eq!(error.text(), "Maximum 1,000,000 lines / 40,000,000 characters");
        assert!(check_size(&"x".repeat(MAX_CHARS + 1)).is_err());
    }
    #[test]
    fn a_part_beside_the_cutter_is_judged_along_the_whole_move() {
        // 10 to 20 mm behind the cutter, from x 0 to 200: a box in the middle is met, one 21 mm behind is not
        let (from, to, area) = ([0.0; 3], [200.0, 0.0, 0.0], [-5.0, 10.0, 5.0, 20.0]);
        assert!(over_box(&from, &to, &area, &[90.0, 12.0, 0.0, 91.0, 13.0, 9.0]));
        assert!(!over_box(&from, &to, &area, &[90.0, 21.0, 0.0, 91.0, 22.0, 9.0]));
    }
}
