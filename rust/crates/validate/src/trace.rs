//! One review trace of the program, typed. Tools and the spindle are tagged per line from the source.
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, Default, Clone, Copy)]
pub struct End {
    #[serde(rename = "X")]
    pub x: Option<f64>,
    #[serde(rename = "Y")]
    pub y: Option<f64>,
    #[serde(rename = "Z")]
    pub z: Option<f64>,
    #[serde(rename = "A")]
    pub a: Option<f64>,
}

#[derive(Deserialize)]
pub struct Pt {
    #[serde(rename = "X")]
    pub x: f64,
    #[serde(rename = "Y")]
    pub y: f64,
    #[serde(rename = "Z")]
    pub z: f64,
    #[serde(rename = "A")]
    pub a: Option<f64>,
}

#[derive(Deserialize)]
pub struct RMove {
    pub line: u32,
    pub rapid: bool,
    pub end: End,
    pub feed: Option<f64>,
    pub path: Option<Vec<Pt>>,
}

#[derive(Deserialize)]
pub struct Review {
    pub status: String,
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub missing: Vec<String>,
    #[serde(default)]
    pub moves: Vec<RMove>,
    #[serde(default)]
    pub trace: Trace,
}

/// How far the program was read. After a stop no later line has a move.
#[derive(Deserialize, Default)]
pub struct Trace {
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub stopped_at: Option<u32>,
}

pub fn review(source: &str, request: &Value) -> Result<Review, String> {
    let mut req = json!({"source": source, "cfg": request.get("machine").cloned().unwrap_or(Value::Null)});
    if let Some(idx) = request.get("index") {
        req["index"] = idx.clone();
    }
    let mut buf = Vec::new();
    millroom_review::review_to(&req, &mut buf)?;
    drop(req);
    serde_json::from_slice(&buf).map_err(|e| format!("review output: {e}"))
}

/// One resolved tool pose step: position of the tip in work coordinates and the angle A.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct P {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub a: f64,
}

pub struct Seg {
    pub mv: u32,
    pub feed: Option<f64>,
    pub line: u32,
    pub rapid: bool,
    pub tool: u32,
    pub spindle: bool,
    pub from: P,
    pub to: P,
    pub arc: bool,
}

/// Straight segments in order. An arc is its path polyline; axes not yet given carry over. A move before
/// X, Y and Z are all known is returned as `unplaced`.
pub fn segments(r: &Review, lines: &Lines, start: Option<[f64; 3]>) -> (Vec<Seg>, Vec<u32>) {
    let mut out = Vec::with_capacity(r.moves.len());
    let mut cur: [Option<f64>; 4] = [start.map(|s| s[0]), start.map(|s| s[1]), start.map(|s| s[2]), Some(0.0)];
    let mut unplaced = Vec::new();
    let mut prev: Option<P> = start.map(|s| P { x: s[0], y: s[1], z: s[2], a: 0.0 });
    for (mv, m) in r.moves.iter().enumerate() {
        let mv = mv as u32;
        let e = [m.end.x, m.end.y, m.end.z, m.end.a];
        let mut start = cur;
        for k in 0..4 {
            if let Some(v) = e[k] {
                cur[k] = Some(v);
            }
        }
        let (Some(x), Some(y), Some(z)) = (cur[0], cur[1], cur[2]) else {
            unplaced.push(m.line);
            continue;
        };
        let a = cur[3].unwrap_or(0.0);
        let to = P { x, y, z, a };
        let from = prev.unwrap_or_else(|| {
            let _ = &mut start;
            to
        });
        let tool = lines.tool(m.line);
        let spindle = lines.spindle(m.line);
        match &m.path {
            Some(path) if !path.is_empty() => {
                let mut p0 = from;
                let n = path.len();
                for (i, q) in path.iter().enumerate() {
                    let p1 = if i + 1 == n { to } else { P { x: q.x, y: q.y, z: q.z, a: q.a.unwrap_or(a) } };
                    out.push(Seg { mv, feed: m.feed, line: m.line, rapid: m.rapid, tool, spindle, from: p0, to: p1, arc: true });
                    p0 = p1;
                }
            }
            _ => out.push(Seg { mv, feed: m.feed, line: m.line, rapid: m.rapid, tool, spindle, from, to, arc: false }),
        }
        prev = Some(to);
    }
    (out, unplaced)
}

/// Tool number and spindle state in force at each program line (1-based).
pub struct Lines {
    tool: Vec<u16>,
    spindle: Vec<bool>,
    text: Vec<(usize, usize)>,
    src_len: usize,
    fits: bool,
}

const NO_TOOL: u16 = u16::MAX;

/// The number of the cutter fitted by M6 at each program line, 0 before the first.
pub fn fitted_cutters(source: &str) -> Vec<u32> {
    let lines = Lines::scan(source);
    (1..=lines.tool.len() as u32).map(|n| if lines.fits { lines.tool(n) } else { 0 }).collect()
}

impl Lines {
    pub fn scan(source: &str) -> Lines {
        let mut tool = Vec::new();
        let mut spindle = Vec::new();
        let mut text = Vec::new();
        // T fetches the next tool, M6 fits it. A program without M6 keeps the tool of its T words.
        let (mut next, mut t, mut on) = (NO_TOOL, NO_TOOL, false);
        let (mut fits, mut selected) = (false, Vec::new());
        let mut pos = 0usize;
        for raw in source.split('\n') {
            text.push((pos, pos + raw.len()));
            pos += raw.len() + 1;
            let code = strip(raw);
            let words = words(&code);
            let m6 = words.iter().any(|(l, v)| *l == 'M' && *v == 6.0);
            for (l, v) in &words {
                if *l == 'T' && *v >= 0.0 && *v < 65535.0 {
                    next = *v as u16;
                }
            }
            if m6 {
                fits = true;
                t = next;
            }
            for (l, v) in &words {
                if *l == 'M' && (*v == 3.0 || *v == 4.0) {
                    on = true;
                }
                if *l == 'M' && (*v == 5.0 || *v == 2.0 || *v == 30.0) {
                    on = false;
                }
            }
            tool.push(t);
            selected.push(next);
            spindle.push(on);
        }
        let tool = if fits { tool } else { selected };
        Lines { tool, spindle, text, src_len: source.len(), fits }
    }

    /// Lines where the tool in force changes (the T word that selects it): (line, tool).
    pub fn selections(&self) -> Vec<(u32, u32)> {
        let mut out = vec![];
        let mut prev = NO_TOOL;
        for (i, &t) in self.tool.iter().enumerate() {
            if t != prev && t != NO_TOOL {
                out.push((i as u32 + 1, t as u32));
            }
            prev = t;
        }
        out
    }

    /// Tool number at a line; 0 when none was selected yet.
    pub fn tool(&self, line: u32) -> u32 {
        match self.tool.get((line as usize).wrapping_sub(1)) {
            Some(&t) if t != NO_TOOL => t as u32,
            _ => 0,
        }
    }

    pub fn spindle(&self, line: u32) -> bool {
        self.spindle.get((line as usize).wrapping_sub(1)).copied().unwrap_or(false)
    }

    pub fn text<'a>(&self, source: &'a str, line: u32) -> &'a str {
        match self.text.get((line as usize).wrapping_sub(1)) {
            Some(&(a, b)) if b <= self.src_len => source[a..b].trim_end_matches('\r'),
            _ => "",
        }
    }
}

fn strip(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0;
    for c in raw.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ';' if depth == 0 => break,
            _ if depth == 0 => out.push(c.to_ascii_uppercase()),
            _ => {}
        }
    }
    out
}

fn words(code: &str) -> Vec<(char, f64)> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.' || b[j] == b'-' || b[j] == b'+') {
                j += 1;
            }
            if let Ok(v) = code[i + 1..j].parse::<f64>() {
                out.push((c, v));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}
