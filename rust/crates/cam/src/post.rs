//! The program of one operation, in the form of the other Millroom drafts.
use crate::flat::{above, dist, need, opt, P2};
use serde_json::Value;

pub const TITLE: &str = "(OFFLINE DRAFT ONLY - PREINSTALLED TOOL - G54 STOCK TOP)";
/// Drop per mm along the path where the cutter goes down into wood.
pub const RAMP: f64 = 0.1;

pub fn show(v: f64) -> String {
    let t = format!("{v:.3}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.into() }
}

fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[derive(Clone, Copy)]
pub struct Cut {
    pub depth: f64,
    pub step: f64,
    pub clearance: f64,
    pub rpm: f64,
    pub feed: f64,
    pub plunge: f64,
}

impl Cut {
    /// `depth` may be left out where an operation knows it.
    pub fn read(v: &Value, at: &str, depth: Option<f64>) -> Result<Cut, String> {
        let depth = match (opt(v, "depth", at)?, depth) {
            (None, Some(d)) => d,
            _ => above(v, "depth", at)?,
        };
        let c = Cut {
            depth,
            step: match opt(v, "stepdown", at)? {
                None => depth,
                Some(_) => above(v, "stepdown", at)?,
            },
            clearance: above(v, "clearance", at)?,
            rpm: above(v, "rpm", at)?,
            feed: above(v, "feed", at)?,
            plunge: above(v, "plunge", at)?,
        };
        if c.rpm.fract() != 0.0 {
            return Err(format!("{at}.rpm must be a whole number"));
        }
        if c.depth / c.step > 1000.0 {
            return Err(format!("{at}.stepdown gives more than 1000 passes"));
        }
        Ok(c)
    }

    pub fn levels(&self, from: f64) -> Vec<f64> {
        let n = ((self.depth - from) / self.step - 1e-9).ceil().max(1.0) as usize;
        (1..=n).map(|i| -(from + i as f64 * self.step).min(self.depth)).collect()
    }
}

pub fn stepover(v: &Value, at: &str, width: f64) -> Result<f64, String> {
    let s = above(v, "stepover", at)?;
    if need(v, "stepover", at)? > width + 1e-9 {
        return Err(format!("{at}.stepover must not exceed the width of the cutter there ({} mm)", show(width)));
    }
    Ok(s)
}

pub struct Out {
    lines: Vec<String>,
    pub cut: Cut,
    pos: Option<[f64; 3]>,
    feed: f64,
    /// Points of a cut that is not written yet: it may become arcs.
    path: Vec<[f64; 3]>,
}

/// How far a point of the path may lie from the arc that replaces it.
const ON_ARC: f64 = 0.008;
/// How far the middle of a straight step may lie from it. More than that was meant to be straight.
const BULGE: f64 = 0.016;

/// How far the height may lie from an even way down along the arc.
const EVEN: f64 = 0.004;

fn flat(a: [f64; 3], b: [f64; 3]) -> f64 {
    dist([a[0], a[1]], [b[0], b[1]])
}

/// The longest arc of at most half a turn from point `i`: its last point, its middle and its direction.
fn arc_from(p: &[[f64; 3]], i: usize) -> Option<(usize, P2, bool)> {
    let mut best = None;
    // three steps at least: two lines and a corner always lie on some circle
    for j in i + 3..p.len() {
        match arc_over(&p[i..=j]) {
            Some((c, clockwise)) => best = Some((j, c, clockwise)),
            None => break,
        }
    }
    best
}

fn arc_over(q: &[[f64; 3]]) -> Option<(P2, bool)> {
    let all: f64 = q.windows(2).map(|w| flat(w[0], w[1])).sum();
    let (top, drop) = (q[0][2], q[q.len() - 1][2] - q[0][2]);
    let mut s = 0.0;
    for w in q.windows(2) {
        s += flat(w[0], w[1]);
        if (top + drop * s / all.max(1e-9) - w[1][2]).abs() > EVEN {
            return None;
        }
    }
    let p: Vec<P2> = q.iter().map(|p| [p[0], p[1]]).collect();
    let (a, b) = (p[0], p[p.len() - 1]);
    let chord = dist(a, b);
    if chord < 0.05 {
        return None;
    }
    // the middle lies at the same distance from both ends, whatever the points between say
    let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let n = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
    let q = p[1..p.len() - 1].iter().max_by(|x, y| {
        let h = |q: &P2| ((q[0] - m[0]) * n[0] + (q[1] - m[1]) * n[1]).abs();
        h(x).total_cmp(&h(y))
    })?;
    let (d, h) = ((q[0] - m[0]) * (b[0] - a[0]) / chord + (q[1] - m[1]) * (b[1] - a[1]) / chord, (q[0] - m[0]) * n[0] + (q[1] - m[1]) * n[1]);
    if h.abs() < 1e-4 {
        return None;
    }
    let t = (d * d + h * h - chord * chord / 4.0) / (2.0 * h);
    let c = [m[0] + t * n[0], m[1] + t * n[1]];
    let r = dist(c, a);
    // left of the chord means that the path turns right
    let clockwise = h > 0.0;
    // round and round on the way down needs some room
    let least = if drop < -EVEN { 1.0 } else { 0.1 };
    if !(least..=2000.0).contains(&r) || t * h > 1e-6 {
        return None;
    }
    let good = p.windows(2).all(|w| {
        let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
        let turn = (w[0][0] - c[0]) * (w[1][1] - c[1]) - (w[0][1] - c[1]) * (w[1][0] - c[0]);
        (dist(w[1], c) - r).abs() <= ON_ARC && (dist(mid, c) - r).abs() <= BULGE && (turn < 0.0) == clockwise
    });
    good.then_some((c, clockwise))
}

impl Out {
    pub fn new(cut: Cut) -> Out {
        Out { lines: vec![], cut, pos: None, feed: 0.0, path: vec![] }
    }

    fn feed_word(&mut self, f: f64) -> String {
        let f = f.floor().max(1.0);
        if f == self.feed {
            return String::new();
        }
        self.feed = f;
        format!(" F{}", show(f))
    }

    /// Down, the plunge feed limits the speed of Z.
    fn speed(&self, run: f64, drop: f64) -> f64 {
        if drop > 1e-9 { (self.cut.plunge * run.hypot(drop) / drop).min(self.cut.feed) } else if run < 1e-9 { self.cut.plunge } else { self.cut.feed }
    }

    /// Writes the cut: arcs where the points lie on one, also on the way down, and straight lines elsewhere.
    fn flush(&mut self) {
        let p = std::mem::take(&mut self.path);
        let mut i = 0;
        while i + 1 < p.len() {
            let a = p[i];
            let arc = arc_from(&p, i);
            let next = arc.map_or(i + 1, |x| x.0);
            let b = p[next];
            let mut line = match arc {
                Some((_, _, true)) => String::from("G2"),
                Some(_) => "G3".into(),
                None => "G1".into(),
            };
            for (k, name) in ["X", "Y", "Z"].iter().enumerate() {
                if b[k] != a[k] || k < 2 && arc.is_some() {
                    line += &format!(" {name}{}", show(b[k]));
                }
            }
            if let Some((_, c, _)) = arc {
                line += &format!(" I{} J{}", show(c[0] - a[0]), show(c[1] - a[1]));
            }
            let run: f64 = p[i..=next].windows(2).map(|w| flat(w[0], w[1])).sum();
            let f = self.speed(run, a[2] - b[2]);
            line += &self.feed_word(f);
            self.lines.push(line);
            i = next;
        }
    }

    /// A line for the person who reads the program.
    pub fn note(&mut self, text: &str) {
        self.flush();
        self.lines.push(format!("({text})"));
    }

    /// Above the board to a place. The first call writes the start of the program.
    pub fn over(&mut self, p: P2) {
        let z = self.cut.clearance;
        let p = [r3(p[0]), r3(p[1])];
        if self.pos.is_none() {
            self.lines.extend([TITLE.into(), "G21 G90 G17 G54".into(), format!("G0 Z{}", show(z)), format!("G0 X{} Y{}", show(p[0]), show(p[1]))]);
            self.lines.push(format!("S{} M3", self.cut.rpm as i64));
        } else {
            self.lift();
            if self.pos.is_none_or(|q| dist([q[0], q[1]], p) > 1e-6) {
                self.lines.push(format!("G0 X{} Y{}", show(p[0]), show(p[1])));
            }
        }
        self.pos = Some([p[0], p[1], z]);
    }

    pub fn lift(&mut self) {
        self.rise(self.cut.clearance);
    }

    /// Straight up or down without cutting.
    pub fn rise(&mut self, z: f64) {
        self.flush();
        if let Some(q) = self.pos.as_mut().filter(|q| (q[2] - z).abs() > 1e-6) {
            q[2] = z;
            self.lines.push(format!("G0 Z{}", show(z)));
        }
    }

    /// A feed move.
    pub fn to(&mut self, p: [f64; 3]) {
        let p = p.map(r3);
        let Some(q) = self.pos else { return };
        if p == q {
            return;
        }
        if self.path.is_empty() {
            self.path.push(q);
        }
        self.path.push(p);
        self.pos = Some(p);
    }

    pub fn at(&self) -> Option<[f64; 3]> {
        self.pos
    }

    /// Where the program is now. `back` drops what was written after it, and `since` shows it.
    pub fn mark(&mut self) -> (usize, Option<[f64; 3]>, f64) {
        self.flush();
        (self.lines.len(), self.pos, self.feed)
    }

    pub fn back(&mut self, m: (usize, Option<[f64; 3]>, f64)) {
        self.path.clear();
        self.lines.truncate(m.0);
        (self.pos, self.feed) = (m.1, m.2);
    }

    pub fn since(&mut self, line: usize) -> &[String] {
        self.flush();
        &self.lines[line..]
    }

    pub fn count(&self) -> usize {
        self.lines.len() + self.path.len()
    }

    pub fn end(mut self) -> Result<String, String> {
        if self.pos.is_none() {
            return Err("nothing is left to cut for this cutter".into());
        }
        self.lift();
        self.lines.extend(["M5".into(), "M30".into(), String::new()]);
        Ok(self.lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_paths_become_arcs_and_corners_stay() {
        let at = |z: fn(usize) -> f64, l: Vec<P2>| -> Vec<[f64; 3]> { l.iter().enumerate().map(|(i, p)| [p[0], p[1], z(i)].map(r3)).collect() };
        let round = at(|_| -1.0, crate::flat::circle([10.0, 5.0], 20.0));
        let (j, c, clockwise) = arc_from(&round, 0).unwrap();
        assert!(!clockwise && dist(c, [10.0, 5.0]) < 0.01 && j > round.len() / 3);
        let back: Vec<_> = round.iter().rev().copied().collect();
        assert!(arc_from(&back, 0).unwrap().2);
        // evenly down is one arc, a change of slope ends it
        let down = at(|i| -0.05 * i as f64, crate::flat::circle([10.0, 5.0], 20.0));
        assert_eq!(arc_from(&down, 0).unwrap().0, j);
        let step = at(|i| -0.05 * i.min(10) as f64, crate::flat::circle([10.0, 5.0], 20.0));
        assert_eq!(arc_from(&step, 0).unwrap().0, 10);
        // shallow bends between long straight sides, and a square
        let bend = (0..8).map(|i| (i as f64 * 0.05).sin_cos()).map(|(s, c)| [200.0 * s, 200.0 * c]).collect();
        assert!(arc_from(&at(|_| 0.0, bend), 0).is_none());
        assert!(arc_from(&at(|_| 0.0, vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]), 0).is_none());
    }
}
