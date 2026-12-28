//! A posted flat program as moves, and moves as a program again.
use millroom_cam::post::{show, TITLE};

pub type P = [f64; 3];

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Note(String),
    Spindle(f64),
    /// From, to and the feed. None is a rapid.
    Move(P, P, Option<f64>),
}

/// An arc becomes straight steps that lie this near to it.
const CHORD: f64 = 0.01;

/// Reads what Millroom itself posts: G0 to G3 in mm, absolute, one cutter.
pub fn read(source: &str) -> Result<Vec<Item>, String> {
    let (mut out, mut at, mut known) = (vec![], [0.0; 3], [false; 3]);
    let (mut mode, mut feed) = (0, 0.0);
    for (i, raw) in source.lines().enumerate() {
        let fail = |t: String| Err(format!("line {}: {t}", i + 1));
        let mut line = String::new();
        let mut rest = raw;
        while let Some(a) = rest.find('(') {
            line += &rest[..a];
            let b = rest[a..].find(')').map_or(rest.len(), |b| a + b + 1);
            let text = rest[a + 1..b].trim_end_matches(')').trim();
            if !text.starts_with("OFFLINE DRAFT") {
                out.push(Item::Note(text.into()));
            }
            rest = &rest[b..];
        }
        line += rest.split(';').next().unwrap_or("");
        let line = line.to_uppercase().replace(char::is_whitespace, "");
        let mut words = vec![];
        let mut s = line.as_str();
        while let Some(c) = s.chars().next() {
            let end = s[1..].find(|c: char| c.is_ascii_alphabetic()).map_or(s.len(), |e| e + 1);
            match (c.is_ascii_alphabetic(), s[1..end].parse::<f64>()) {
                (true, Ok(v)) => words.push((c, v)),
                _ => return fail(format!("cannot read {s}")),
            }
            s = &s[end..];
        }
        let (mut to, mut ij, mut moves) = (at, [0.0; 2], false);
        for (c, v) in words {
            match (c, v) {
                ('G', v) if [0.0, 1.0, 2.0, 3.0].contains(&v) => mode = v as i32,
                ('G', v) if [17.0, 21.0, 40.0, 49.0, 54.0, 80.0, 90.0, 94.0].contains(&v) => {}
                ('X' | 'Y' | 'Z', v) => {
                    let k = "XYZ".find(c).unwrap_or(0);
                    (to[k], known[k], moves) = (v, true, true);
                }
                ('I', v) => ij[0] = v,
                ('J', v) => ij[1] = v,
                ('F', v) => feed = v,
                ('S', v) => out.push(Item::Spindle(v)),
                ('M', v) if [3.0, 5.0, 8.0, 9.0, 30.0].contains(&v) => {}
                ('N', _) => {}
                _ => return fail(format!("{c}{} cannot be laid out anew. Use operations, or a program with only G0 to G3 and one cutter", show(v))),
            }
        }
        if !moves {
            continue;
        }
        let from = at;
        at = to;
        match mode {
            0 => out.push(Item::Move(from, to, None)),
            _ if !known.iter().all(|k| *k) => return fail("cuts before X, Y and Z are stated".into()),
            _ if feed <= 0.0 => return fail("cuts without a feed".into()),
            1 => out.push(Item::Move(from, to, Some(feed))),
            _ => {
                let c = [from[0] + ij[0], from[1] + ij[1]];
                let r = ij[0].hypot(ij[1]);
                if r < 1e-6 || ((to[0] - c[0]).hypot(to[1] - c[1]) - r).abs() > 0.02 {
                    return fail("the arc does not end on its own circle".into());
                }
                let (a, b) = ((from[1] - c[1]).atan2(from[0] - c[0]), (to[1] - c[1]).atan2(to[0] - c[0]));
                let full = std::f64::consts::TAU;
                let mut sweep = if mode == 3 { (b - a).rem_euclid(full) } else { -(a - b).rem_euclid(full) };
                if sweep.abs() < 1e-9 {
                    sweep = if mode == 3 { full } else { -full };
                }
                let steps = (sweep.abs() / (2.0 * (1.0 - CHORD / r).clamp(-1.0, 1.0).acos())).ceil().max(1.0) as usize;
                let mut last = from;
                for k in 1..=steps {
                    let t = k as f64 / steps as f64;
                    let q = if k == steps { to } else { [c[0] + r * (a + sweep * t).cos(), c[1] + r * (a + sweep * t).sin(), from[2] + (to[2] - from[2]) * t] };
                    out.push(Item::Move(last, q, Some(feed)));
                    last = q;
                }
            }
        }
    }
    if !out.iter().any(|m| matches!(m, Item::Move(_, _, Some(_)))) {
        return Err("the program cuts nothing".into());
    }
    Ok(out)
}

/// Writes X, Y, Z and, for a bar, A. Only what changes is said again.
pub struct Writer {
    pub lines: Vec<String>,
    at: [Option<f64>; 4],
    feed: Option<f64>,
    rpm: Option<f64>,
}

impl Writer {
    pub fn new(notes: &[String]) -> Writer {
        let mut lines = vec![TITLE.to_string()];
        lines.extend(notes.iter().map(|n| format!("({})", plain(n))));
        lines.push("G21 G90 G17 G40 G54".into());
        Writer { lines, at: [None; 4], feed: None, rpm: None }
    }

    pub fn note(&mut self, text: &str) {
        let line = format!("({})", plain(text));
        if self.lines.last() != Some(&line) {
            self.lines.push(line);
        }
    }

    /// The vacuum goes on first: the controller waits for the router to spin up.
    pub fn spindle(&mut self, rpm: f64, vacuum: bool) {
        if self.rpm == Some(rpm) {
            return;
        }
        if self.rpm.is_none() && vacuum {
            self.lines.push("M8".into());
        }
        self.rpm = Some(rpm);
        self.lines.push(format!("S{} M3", rpm as i64));
    }

    /// None leaves an axis where it is. Without a feed it is a rapid.
    pub fn go(&mut self, to: [Option<f64>; 4], feed: Option<f64>) {
        let mut line = String::new();
        for (k, name) in ["X", "Y", "Z", "A"].iter().enumerate() {
            let Some(v) = to[k].map(|v| (v * 1000.0).round() / 1000.0) else { continue };
            if self.at[k].is_none_or(|a| a != v) {
                line += &format!(" {name}{}", show(v));
                self.at[k] = Some(v);
            }
        }
        if line.is_empty() {
            return;
        }
        if let Some(f) = feed.map(|f| (f * 10.0).floor().max(1.0) / 10.0) {
            if self.feed != Some(f) {
                line += &format!(" F{}", show(f));
                self.feed = Some(f);
            }
        }
        self.lines.push(format!("{}{line}", if feed.is_some() { "G1" } else { "G0" }));
    }

    pub fn end(mut self, vacuum: bool) -> String {
        if vacuum {
            self.lines.push("M9".into());
        }
        self.lines.extend(["M5".into(), "M30".into(), String::new()]);
        self.lines.join("\n")
    }
}

fn plain(text: &str) -> String {
    millroom_draft::comment_text(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_of_a_circle_and_what_is_refused() {
        let m = read("(A)\nG21 G90 G17 G54\nG0 Z5\nG0 X10 Y0\nS18000 M3\nG1 Z-1 F100\nG3 X0 Y10 I-10 J0 F600\nM5\nM30\n").unwrap();
        assert_eq!(m[0], Item::Note("A".into()));
        let cut: Vec<_> = m.iter().filter_map(|m| if let Item::Move(a, b, Some(f)) = m { Some((*a, *b, *f)) } else { None }).collect();
        assert_eq!((cut[0].1, cut[0].2, cut[cut.len() - 1].1), ([10.0, 0.0, -1.0], 100.0, [0.0, 10.0, -1.0]));
        assert!(cut[1..].iter().all(|(_, b, f)| (b[0].hypot(b[1]) - 10.0).abs() < 1e-9 && *f == 600.0));
        for bad in ["G1 X1 F10", "G0 X0 Y0 Z0\nG1 X1", "T2 M6", "G91\nG0 X1", "G0 X0 Y0 Z5"] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}
