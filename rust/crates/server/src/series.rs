//! Jobs that belong together: one number for the whole piece, a step number for the cutting order.
//! Offline bookkeeping; it never authorizes machining.
use crate::app::App;
use crate::stock::{segments, Segment};
use crate::util::{float, list, mkdirs, read_json, read_text, rename, six, without, write};
use millroom_draft::program_from;
use millroom_py::{dumps, format_g as g, get, get_true, item, sha256, str, strip, truthy, value, Res};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use unicode_normalization::UnicodeNormalization;

/// Two steps are the same board when their stock sizes agree this well.
const SIZE_MM: f64 = 0.5;
const UNDER: &str = "Pockets cut from the other side are not taken out, only cuts that go right through. \
                     More wood than in reality is assumed there, never less";
/// Longest name of a project or a board.
const LABEL: usize = 60;
const FEED_CACHE: usize = 16;
/// The sign behind "Try an example": three programs on one board, made by demo/release/sign.py. It has a number that
/// no saved board can get, so it is never in the user's own list.
const EXAMPLE: u64 = 0;
const SIGN: [&str; 3] = [
    include_str!("../../../../demo/jobs/sign-1.json"),
    include_str!("../../../../demo/jobs/sign-2.json"),
    include_str!("../../../../demo/jobs/sign-3.json"),
];

type Move = [f64; 6];
/// One of a bar on the A axis: x, y, z, a at both ends.
pub(crate) type Turn = [f64; 8];
/// Feed moves by the cutter that makes them.
type Feeds = Vec<(Value, Vec<Move>)>;
pub type FeedCache = VecDeque<(String, Arc<Feeds>)>;

pub struct Series {
    pub number: u64,
    pub step: u64,
    pub name: String,
    pub turned: Option<char>,
}

impl Series {
    pub fn json(&self) -> Value {
        json!({"number": self.number, "step": self.step, "name": self.name, "turned": self.turned.map(String::from)})
    }
}

/// The checked series fields of a job, or None.
pub fn parse(job: &Value) -> Res<Option<Series>> {
    let Some(s) = get(job, "series") else { return Ok(None) };
    if !s.is_object() {
        return value("series must be an object with number and step");
    }
    let whole = |key: &str, top: u64| match s.get(key).and_then(Value::as_u64) {
        Some(n) if (1..=top).contains(&n) => Ok(n),
        Some(EXAMPLE) if key == "number" && get_true(job, "synthetic").is_some() => Ok(EXAMPLE),
        _ => value(format!("series.{key} must be a whole number from 1 to {top}")),
    };
    let (number, step) = (whole("number", 999)?, whole("step", 99)?);
    let turned = match get(s, "turned") {
        None => None,
        Some(Value::String(t)) if t == "x" => Some('x'),
        Some(Value::String(t)) if t == "y" => Some('y'),
        _ => {
            return value(
                "series.turned must be \"x\" or \"y\" (the axis the board was turned over around), or left out",
            )
        }
    };
    let name = match get(s, "name") {
        None => "",
        Some(Value::String(n)) => strip(n),
        _ => return value("series.name must be text"),
    };
    Ok(Some(Series { number, step, name: name.into(), turned }))
}

fn slug(text: &str) -> String {
    let plain: String = text
        .chars()
        .map(|c| match c {
            'å' | 'ä' => 'a',
            'ö' => 'o',
            'Å' | 'Ä' => 'A',
            'Ö' => 'O',
            _ => c,
        })
        .nfkd()
        .filter(char::is_ascii)
        .collect::<String>()
        .to_lowercase();
    static OTHER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9.]+").unwrap());
    let edge = |c| c == '-' || c == '.';
    let clean = OTHER.replace_all(&plain, "-");
    let clean = clean.trim_matches(edge);
    let clean = clean[..clean.len().min(40)].trim_matches(edge);
    if clean.is_empty() { "job".into() } else { clean.into() }
}

/// `088-01-dragon.nc`
pub fn filename(job: &Value) -> Res<Option<String>> {
    let Some(s) = parse(job)? else { return Ok(None) };
    let brief = get_true(job, "brief").map_or_else(|| "job".into(), str);
    let name = if s.name.is_empty() { brief } else { s.name };
    Ok(Some(format!("{:03}-{:02}-{}.nc", s.number, s.step, slug(&name))))
}

/// One program of the example, marked as made up so that it is never sent to a machine.
fn example(step: u64) -> Res<Value> {
    let Some(text) = step.checked_sub(1).and_then(|i| SIGN.get(i as usize)) else {
        return value(format!("The example has no step {step:02}"));
    };
    let mut job: Value = serde_json::from_str(text).map_err(|e| format!("The example cannot be read: {e}"))?;
    job["brief"] = format!("Example only · {}", str(&job["brief"])).into();
    job["synthetic"] = true.into();
    job["series"]["number"] = EXAMPLE.into();
    Ok(job)
}

fn digits(name: &str, n: usize) -> bool {
    name.len() == n && name.bytes().all(|b| b.is_ascii_digit())
}

fn names(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder)
        .map(|rows| rows.flatten().filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default()
}

/// Moves of an earlier step in this step's coordinates: (moves, cutter, pockets left out).
fn place(moves: &[Move], tool: &Value, old: &[f64; 6], new: &[f64; 6], turned: [bool; 2]) -> Res<(Vec<Move>, Value, bool)> {
    let [turned_x, turned_y] = turned;
    let xy = |x: f64, y: f64| {
        (
            new[0] + if turned_y { old[3] - x } else { x - old[0] },
            new[1] + if turned_x { old[4] - y } else { y - old[1] },
        )
    };
    let cut = cutter(tool);
    if turned_x == turned_y {
        // Same face up (turned both ways is half a turn on the table).
        let lift = new[5] - old[5];
        let out = moves.iter().map(|m| {
            let ((a, b), (c, d)) = (xy(m[0], m[1]), xy(m[3], m[4]));
            [a, b, m[2] + lift, c, d, m[5] + lift]
        });
        return Ok((out.collect(), cut, false));
    }
    // From the other side only a hole right through shows. Its width there is the tip of the cutter.
    let tip = cut["tip"].as_str().unwrap_or("");
    let radius = |cut: &Value| cut.get("tip_radius").map_or(Ok(0.0), float);
    let diameter = float(item(&cut, "diameter")?)?;
    let (ball, width) = match tip {
        "flat" => (0.0, cut["diameter"].clone()),
        "ball" => (diameter / 2.0, cut["diameter"].clone()),
        "tapered_ball" => (radius(&cut)?, (2.0 * radius(&cut)?).into()),
        _ => return Ok((Vec::new(), Value::Null, true)),
    };
    let floor = old[2] - ball;
    let (mut out, mut pocket) = (Vec::new(), false);
    for m in moves {
        let (a, b) = (m[2] - floor, m[5] - floor);
        pocket = pocket || (m[2].min(m[5]) < old[5] - 1e-6 && a.max(b) > 1e-6);
        if a.min(b) > 1e-9 {
            continue;
        }
        let (mut t0, mut t1) = (0.0, 1.0);
        if a > 1e-9 {
            t0 = a / (a - b);
        } else if b > 1e-9 {
            t1 = a / (a - b);
        }
        let at = |t: f64| xy(m[0] + t * (m[3] - m[0]), m[1] + t * (m[4] - m[1]));
        let ((px, py), (qx, qy)) = (at(t0), at(t1));
        out.push([px, py, new[2], qx, qy, new[2]]);
    }
    let flute = float(item(&cut, "flute")?)?.max(new[5] - new[2] + 1.0);
    Ok((out, json!({"tip": "flat", "diameter": width, "flute": flute}), pocket))
}

pub fn cutter(tool: &Value) -> Value {
    let own = Some(tool).filter(|t| get_true(t, "tip").is_none() && !millroom_cutters::plain(t));
    let own = own.and_then(|t| millroom_cutters::resolve(t).ok());
    let tool = own.as_ref().unwrap_or(tool);
    let mut out = json!({});
    for k in ["diameter", "flute", "tip_radius", "angle_deg", "corner_radius", "profile"] {
        if let Some(v) = get(tool, k) {
            out[k] = v.clone();
        }
    }
    let ball = tool.get("shape").and_then(Value::as_str) == Some("tapered_ball");
    out["tip"] = if ball { "tapered_ball".into() } else { get_true(tool, "tip").cloned().unwrap_or_else(|| "flat".into()) };
    out
}

/// The numbers of an earlier move: six, or eight with A.
fn list_of(m: &Value) -> Res<Vec<f64>> {
    match m.as_array().filter(|m| m.len() == 6 || m.len() == 8) {
        Some(m) => m.iter().map(float).collect(),
        None => value("an earlier move must be six numbers, or eight with A"),
    }
}

/// Earlier cuts as (tools, moves) for the remaining-stock core.
pub fn stock_moves(prior: &[Value]) -> Res<(Vec<Value>, Vec<Value>)> {
    let (mut tools, mut moves) = (Vec::new(), Vec::new());
    for (i, p) in prior.iter().enumerate() {
        let n = 901 + i;
        let mut tool = json!({"number": n});
        millroom_py::update(tool.as_object_mut().expect("object"), p["tool"].as_object().cloned().unwrap_or_default());
        tools.push(tool);
        let mut at: Option<[f64; 4]> = None;
        for m in list(p, "moves") {
            // A move of a bar has an angle at both ends too.
            let bar = m.as_array().is_some_and(|m| m.len() == 8);
            let v = list_of(m)?;
            let half = v.len() / 2;
            let end = |i: usize| [v[i], v[i + 1], v[i + 2], if bar { v[i + 3] } else { 0.0 }];
            for (point, rapid) in [(end(0), true), (end(half), false)] {
                if rapid && at.is_some_and(|a| a.iter().zip(&point).all(|(a, b)| (a - b).abs() < 1e-9)) {
                    continue;
                }
                let mut end = json!({"X": point[0], "Y": point[1], "Z": point[2]});
                if bar {
                    end["A"] = point[3].into();
                }
                moves.push(json!({
                    "line": 0, "rapid": rapid, "feed": if rapid { Value::Null } else { 1000.into() }, "tool": n,
                    "end": end,
                }));
                at = Some(point);
            }
        }
    }
    Ok((tools, moves))
}

/// The feed moves of each cutter, in the order of the program.
fn by_cutter<M>(job: &Value, cutters: &crate::program_cutters::Cutters, found: &[Segment], row: impl Fn(&Segment) -> M) -> Res<Vec<(Value, Vec<M>)>> {
    let mut by_cutter: std::collections::BTreeMap<u32, Vec<M>> = Default::default();
    for m in found.iter().filter(|m| !m.rapid) {
        let n = if cutters.many() { cutters.at(m.line.as_u64().unwrap_or(0)) } else { 0 };
        by_cutter.entry(n).or_default().push(row(m));
    }
    by_cutter
        .into_iter()
        .map(|(n, moves)| match cutters.known.get(&n) {
            Some(tool) => Ok((tool.clone(), moves)),
            None if n > 0 => value(format!("its cutter T{n} has no sizes")),
            None => Ok((item(job, "tool")?.clone(), moves)),
        })
        .collect()
}

/// Whether two bars are the same wood: their section and tenon too.
fn same_bar(a: &Value, b: &Value) -> bool {
    // 86 from the browser is 86.0 in the saved step
    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
            }
            (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w)),
            _ => a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(v, w)| v == w),
        }
    }
    same(get_true(a, "section").unwrap_or(&Value::Null), get_true(b, "section").unwrap_or(&Value::Null))
}

impl App {
    fn series_base(&self) -> PathBuf {
        self.root.join("out/series")
    }

    pub fn series_path(&self, n: u64, step: u64) -> PathBuf {
        self.series_base().join(format!("{n:03}")).join(format!("{step:02}.json"))
    }

    fn series_load(&self, n: u64, step: u64) -> Res<Value> {
        if n == EXAMPLE {
            return example(step);
        }
        if let Some(job) = self.planned.lock().unwrap_or_else(|e| e.into_inner()).get(&(n, step)) {
            return Ok(job.clone());
        }
        let path = self.series_path(n, step);
        if !path.is_file() {
            return value(format!("Series {n:03} has no step {step:02}"));
        }
        read_json(&path)
    }

    fn steps(&self, n: u64) -> Vec<u64> {
        let mut out: Vec<u64> = names(&self.series_base().join(format!("{n:03}")))
            .iter()
            .filter_map(|f| f.strip_suffix(".json").filter(|s| digits(s, 2))?.parse().ok())
            .collect();
        out.sort_unstable();
        out
    }

    /// Series numbers, newest first.
    fn numbers(&self) -> Vec<u64> {
        let mut out: Vec<u64> =
            names(&self.series_base()).iter().filter(|f| digits(f, 3)).filter_map(|f| f.parse().ok()).collect();
        out.sort_unstable_by(|a, b| b.cmp(a));
        out
    }

    /// One after the highest series and after the controller's own job counter.
    fn next_number(&self) -> u64 {
        let count = self.controller.job_count().and_then(|v| v.as_u64()).filter(|n| *n < 999).unwrap_or(0);
        (self.numbers().first().copied().unwrap_or(0).max(count) + 1).min(999)
    }

    /// What the board belongs to: `project` (the whole thing), `board` (this piece of it) and `picture`, the file
    /// that shows the finished thing. Kept beside the
    /// steps, not in them, so a new name changes no program.
    fn labels(&self, n: u64) -> Value {
        let path = self.series_base().join(format!("{n:03}")).join("about.json");
        read_json(&path).ok().filter(Value::is_object).unwrap_or_else(|| json!({}))
    }

    fn save_labels(&self, n: u64, given: &Value) -> Res<Value> {
        let mut out = self.labels(n);
        let folder = self.series_base().join(format!("{n:03}"));
        for (key, text) in Self::given_labels(given)? {
            out[key] = if key == "picture" { self.save_picture(&folder, &text)? } else { text }.into();
        }
        let draft = folder.join("about.tmp");
        write(&draft, dumps(&out))?;
        rename(&draft, &folder.join("about.json"))?;
        Ok(out)
    }

    fn given_labels(data: &Value) -> Res<Vec<(&'static str, String)>> {
        let mut out = Vec::new();
        for key in ["project", "board"] {
            match get(data, key) {
                None => {}
                Some(Value::String(t)) if t.chars().count() <= LABEL && !strip(t).is_empty() => out.push((key, strip(t).into())),
                _ => return value(format!("{key} must be a name of 1 to {LABEL} characters")),
            }
        }
        match get(data, "picture") {
            None => {}
            Some(Value::String(t)) => out.push(("picture", t.clone())),
            _ => return value("picture must be a PNG or JPEG file as base64 text"),
        }
        Ok(out)
    }

    /// Name a board that is already saved, without touching its programs.
    fn series_name(&self, data: &Value) -> Res<Value> {
        let _lock = self.series_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(n) = data.get("number").and_then(Value::as_u64).filter(|n| !self.steps(*n).is_empty()) else {
            return value("job required, or the number of a saved series to name");
        };
        if Self::given_labels(data)?.is_empty() {
            return value("project, board or picture required");
        }
        let mut out = self.save_labels(n, data)?;
        out["number"] = n.into();
        Ok(out)
    }

    fn step_row(&self, n: u64, k: u64) -> Res<Value> {
        let j = self.series_load(n, k)?;
        let mut row = parse(&j)?.map_or(json!({}), |s| s.json());
        row["file"] = filename(&j)?.into();
        row["brief"] = get_true(&j, "brief").cloned().unwrap_or_else(|| "".into());
        row["tool"] = item(item(&j, "tool")?, "name")?.clone();
        if let Some(tools) = j.get("tools").and_then(Value::as_object).filter(|t| t.len() > 1) {
            row["tools"] = tools.iter().map(|(n, t)| json!({"number": n, "name": t["name"]})).collect();
        }
        row["stock"] = item(&j, "stock")?.clone();
        if let Some(section) = get_true(&j, "section") {
            row["section"] = section.clone();
        }
        Ok(row)
    }

    /// The example as one row of the listing, for the page to show its steps.
    fn example_row(&self) -> Res<Value> {
        let steps = (1..=SIGN.len() as u64).map(|k| self.step_row(EXAMPLE, k)).collect::<Res<Vec<_>>>()?;
        Ok(json!({"number": EXAMPLE, "project": "Example", "board": "Onefinity sign", "steps": steps}))
    }

    fn series_listing(&self) -> Res<Value> {
        let mut rows = Vec::new();
        for n in self.numbers() {
            let steps = self.steps(n).into_iter().map(|k| self.step_row(n, k)).collect::<Res<Vec<_>>>()?;
            if !steps.is_empty() {
                let mut row = json!({"number": n, "steps": steps});
                millroom_py::update(
                    row.as_object_mut().expect("object"),
                    self.labels(n).as_object().cloned().unwrap_or_default(),
                );
                rows.push(row);
            }
        }
        Ok(json!({"next": self.next_number(), "series": rows}))
    }

    /// The saved step with exactly this program, newest series first.
    pub fn series_find(&self, source: &str) -> Option<Value> {
        self.numbers().into_iter().find_map(|n| {
            self.steps(n)
                .into_iter()
                .filter_map(|k| self.series_load(n, k).ok())
                .find(|job| job.get("source").and_then(Value::as_str) == Some(source))
        })
    }

    /// Put a job in a series. A new series gets the next number, a new step the next place.
    fn series_save(&self, data: &Value) -> Res<Value> {
        let Some(given) = data.get("job").filter(|j| j.is_object()) else {
            return value("job required");
        };
        let named = !Self::given_labels(data)?.is_empty();
        let mut job = without(given, &["prior"]);
        let _lock = self.series_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = get_true(&job, "series").cloned().unwrap_or_else(|| json!({}));
        if !s.is_object() {
            return value("series must be an object with number and step");
        }
        for k in ["number", "step", "name", "turned"] {
            if let Some(v) = get(data, k) {
                s[k] = v.clone();
            }
        }
        if get_true(&s, "number").is_none() {
            s["number"] = self.next_number().into();
        }
        let have = s["number"].as_u64().map(|n| self.steps(n)).unwrap_or_default();
        if get_true(&s, "step").is_none() {
            s["step"] = have.last().map_or(1, |k| k + 1).into();
        }
        job["series"] = s;
        let parsed = parse(&job)?.ok_or("series must be an object with number and step")?;
        let kept = match parsed.json() {
            Value::Object(m) => Value::Object(m.into_iter().filter(|(_, v)| truthy(v)).collect()),
            other => other,
        };
        job["series"] = kept.clone();
        let path = self.series_path(parsed.number, parsed.step);
        let result = self.analyze(&job, &self.profile()?, None)?;
        let mut job = result["job"].clone();
        if given.get("source").is_some() {
            job["source"] = result["source"].clone(); // otherwise keep what the program was generated from
        }
        let body = dumps(&job);
        let folder = path.parent().unwrap_or(&path);
        if path.is_file() {
            let old = read_text(&path)?;
            if old != body {
                if !data.get("replace").is_some_and(truthy) {
                    return value(format!(
                        "Series {:03} already has a step {:02}. Use another step, or replace it",
                        parsed.number, parsed.step
                    ));
                }
                let digest = &sha256(old.as_bytes())[..8];
                write(&folder.join(format!("{:02}.{digest}.old", parsed.step)), old)?;
            }
        }
        mkdirs(folder)?;
        let draft = path.with_extension("tmp");
        write(&draft, body)?;
        rename(&draft, &path)?;
        let labels = if named { self.save_labels(parsed.number, data)? } else { self.labels(parsed.number) };
        let mut out = json!({"file": filename(&job)?, "series": kept, "job": job});
        for key in ["project", "board", "picture"] {
            if let Some(name) = labels.get(key) {
                out[key] = name.clone();
            }
        }
        Ok(out)
    }

    /// Feed moves of a stored step, in its own coordinates.
    pub(crate) fn feed_moves(&self, job: &Value) -> Res<Arc<Feeds>> {
        let body = dumps(job);
        let mut cache = self.feeds.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|(k, _)| *k == body) {
            if let Some(row) = cache.remove(i) {
                let moves = row.1.clone();
                cache.push_back(row);
                return Ok(moves);
            }
        }
        drop(cache);
        let moves = Arc::new(self.read_feeds(job)?);
        let mut cache = self.feeds.lock().unwrap_or_else(|e| e.into_inner());
        cache.push_back((body, moves.clone()));
        if cache.len() > FEED_CACHE {
            cache.pop_front();
        }
        Ok(moves)
    }

    fn read_feeds(&self, job: &Value) -> Res<Feeds> {
        let (job, cutters, found) = self.read_segments(job)?;
        if found.iter().any(|m| (m.a1 - m.a0).abs() > 1e-9) {
            return value("it turns the A axis");
        }
        by_cutter(&job, &cutters, &found, |m| [m.from[0], m.from[1], m.from[2], m.to[0], m.to[1], m.to[2]])
    }

    /// The same of a bar on the A axis, with the angles.
    pub(crate) fn read_bar_feeds(&self, job: &Value) -> Res<Vec<(Value, Vec<Turn>)>> {
        let (job, cutters, found) = self.read_segments(job)?;
        by_cutter(&job, &cutters, &found, |m| [m.from[0], m.from[1], m.from[2], m.a0, m.to[0], m.to[1], m.to[2], m.a1])
    }

    fn read_segments(&self, job: &Value) -> Res<(Value, crate::program_cutters::Cutters, Vec<Segment>)> {
        let source = match get_true(job, "source") {
            Some(Value::String(s)) => s.clone(),
            _ if job.get("generator").and_then(Value::as_str) == Some("lua") => {
                self.lua_generate(item(job, "rectangle")?)?
            }
            _ => program_from(job)?,
        };
        let (job, cutters) = crate::program_cutters::resolve(job, &source);
        let report = self.review(&crate::sunk::seen(&job, &source)?, &self.profile()?, None)?;
        let found: Vec<Segment> = segments(&report);
        if get_true(&report, "trace").is_some_and(|t| !t.get("complete").is_none_or(truthy)) {
            return value("its program could not be read to the end");
        }
        Ok((job, cutters, found))
    }

    /// What the steps before this one cut: `prior`, `before`, `problems`, `notes`.
    pub fn earlier(&self, job: &Value) -> Res<Value> {
        let mut out = json!({"prior": [], "before": [], "problems": [], "notes": []});
        let Some(s) = parse(job)? else { return Ok(out) };
        let (mut prior, mut before, mut problems) = (Vec::new(), Vec::new(), Vec::new());
        let mut under = false;
        let mut turned = [s.turned == Some('x'), s.turned == Some('y')];
        let stock = six(item(job, "stock")?)?;
        let bar = crate::workshop::is_bar(&stock);
        for k in (1..s.step).rev() {
            let old = match self.series_load(s.number, k) {
                Ok(old) => old,
                Err(e) if e.kind == millroom_py::Kind::Value => {
                    problems.push(format!(
                        "Step {k:02} of series {:03} is not saved. What it cuts away is not known here",
                        s.number
                    ));
                    continue;
                }
                Err(e) => return Err(e),
            };
            let name = filename(&old)?.ok_or("series must be an object with number and step")?;
            let name = name.trim_end_matches(".nc").to_string();
            let was = six(item(&old, "stock")?)?;
            let size = |b: &[f64; 6]| [0, 1, 2].map(|i| b[i + 3] - b[i]);
            if size(&stock).iter().zip(size(&was)).any(|(a, b)| (a - b).abs() > SIZE_MM) {
                let shown = size(&was).map(g).join(" x ");
                problems.push(format!(
                    "{name} has another stock size ({shown} mm). What it cuts away is not used here"
                ));
            } else if bar {
                // It stays in the chuck between the steps, so nothing is moved. A bar put in again is not known here.
                if turned[0] || turned[1] {
                    problems.push(format!("{name} is not taken out of the bar · it was turned over since, and only a bar that stays in the chuck is followed"));
                } else if !same_bar(job, &old) {
                    problems.push(format!("{name} is not taken out of the bar · its section is another"));
                } else {
                    match self.read_bar_feeds(&old) {
                        Ok(feeds) => {
                            for (tool, moves) in feeds.into_iter().rev() {
                                prior.push(json!({"name": name, "tool": cutter(&tool), "moves": moves}));
                            }
                            before.push(json!({"step": k, "name": name, "other_side": false}));
                        }
                        Err(e) if e.kind == millroom_py::Kind::Value => {
                            problems.push(format!("{name} is not taken out of the bar · {}", e.text()))
                        }
                        Err(e) => return Err(e),
                    }
                }
            } else {
                let placed = self.feed_moves(&old).and_then(|feeds| {
                    feeds.iter().map(|(tool, moves)| place(moves, tool, &was, &stock, turned)).collect::<Res<Vec<_>>>()
                });
                match placed {
                    Ok(cuts) => {
                        for (moves, tool, pockets) in cuts.into_iter().rev() {
                            if !moves.is_empty() {
                                prior.push(json!({"name": name, "tool": tool, "moves": moves}));
                            }
                            under |= pockets;
                        }
                        before.push(json!({"step": k, "name": name, "other_side": turned[0] != turned[1]}));
                    }
                    Err(e) if e.kind == millroom_py::Kind::Value => {
                        problems.push(format!("{name} is not taken out of the board · {}", e.text()))
                    }
                    Err(e) => return Err(e),
                }
            }
            match parse(&old)?.and_then(|s| s.turned) {
                Some('x') => turned[0] = !turned[0],
                Some(_) => turned[1] = !turned[1],
                None => {}
            }
        }
        prior.reverse();
        before.reverse();
        out["prior"] = prior.into();
        out["before"] = before.into();
        out["problems"] = problems.into();
        if under {
            out["notes"] = json!([UNDER]);
        }
        Ok(out)
    }

    pub fn series(&self, route: &str, data: Option<&Value>) -> Res<Value> {
        let rest = route.trim_start_matches("/api/series").trim_matches('/');
        if let Some(data) = data {
            return if rest.is_empty() && data.get("job").is_none() && data.get("number").is_some() {
                self.series_name(data)
            } else if rest.is_empty() { self.series_save(data) } else { value("Unknown series route") };
        }
        if rest.is_empty() {
            return self.series_listing();
        }
        if rest == "example" {
            return self.example_row();
        }
        static STEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9]{1,3})/([0-9]{1,2})$").unwrap());
        match STEP.captures(rest) {
            Some(m) => self.series_load(m[1].parse().unwrap_or(0), m[2].parse().unwrap_or(0)),
            None => value("Unknown series route"),
        }
    }
}
