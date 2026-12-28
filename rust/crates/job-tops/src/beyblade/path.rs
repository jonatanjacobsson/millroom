//! From the stairs of a grid line to lines and arcs, and the text of a program.
use super::{FEED, LOW, PX, RAMP, SAFE, SLOPE};
use crate::num::{add, atan2, cos, dist, dot, hypot, modulo, sin, sub, unwrap, P2};
use millroom_model::np;

/// A line from `a` to `b`, or an arc around `centre` that sweeps an angle.
#[derive(Clone, Copy)]
pub struct Seg {
    a: P2,
    b: P2,
    centre: Option<P2>,
    sweep: f64,
}

/// Centre of the circle through three points.
fn circle(a: P2, b: P2, c: P2) -> Option<P2> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-9 {
        return None;
    }
    let q = [a, b, c].map(|v| v[0] * v[0] + v[1] * v[1]);
    Some([
        (q[0] * (b[1] - c[1]) + q[1] * (c[1] - a[1]) + q[2] * (a[1] - b[1])) / d,
        (q[0] * (c[0] - b[0]) + q[1] * (a[0] - c[0]) + q[2] * (b[0] - a[0])) / d,
    ])
}

/// One line or arc from the first to the last of the points that stays within `tol` of all of them.
fn fit(v: &[P2], tol: f64) -> Option<Seg> {
    let (a, b) = (v[0], v[v.len() - 1]);
    let (along, length) = (sub(b, a), dist(a, b));
    if length > 0.02 {
        let side = |p: &P2| (along[0] * (p[1] - a[1]) - along[1] * (p[0] - a[0])).abs();
        let t = |p: P2| dot(sub(p, a), along) / length;
        if np::max(v.iter().map(side)) / length < tol && v.windows(2).all(|w| t(w[1]) - t(w[0]) > -tol) {
            return Some(Seg { a, b, centre: None, sweep: 0.0 });
        }
    }
    if v.len() < 5 || length < 0.02 {
        return None;
    }
    let c = circle(a, v[(v.len() - 1) / 2], b)?;
    let r = dist(c, a);
    if !(0.3 < r && r < 500.0) || v.iter().any(|p| (hypot(p[0] - c[0], p[1] - c[1]) - r).abs() > tol) {
        return None;
    }
    let angles: Vec<f64> = v.iter().map(|p| atan2(p[1] - c[1], p[0] - c[0])).collect();
    let angles = unwrap(&angles);
    let sweep = angles[angles.len() - 1] - angles[0];
    (0.02 < sweep.abs() && sweep.abs() < 2.8).then_some(Seg { a, b, centre: Some(c), sweep })
}

/// Evens out the staircase of the grid, then the fewest lines and arcs that stay within `tol`.
pub fn tidy(line: &[P2], tol: f64, closed: bool) -> Vec<Seg> {
    let len = line.len() as isize;
    let w = 6.min(len / 8);
    let mean = |i: isize| {
        // In the order of the shifts, as the last bits of a sum depend on it.
        let near = (-w..=w).map(|s| line[if closed { (i - s).rem_euclid(len) } else { (i + s).clamp(0, len - 1) } as usize]);
        near.fold([0.0; 2], add).map(|v| v / (2 * w + 1) as f64 * PX)
    };
    let mut q: Vec<P2> = (0..len).map(mean).collect();
    if closed {
        q.push(q[0]);
    }
    let n = q.len() - 1;
    let fit = |a: usize, b: usize| fit(&q[a..=b], tol);
    let (mut out, mut a) = (vec![], 0);
    while a < n {
        let mut good = (a + 1, Seg { a: q[a], b: q[a + 1], centre: None, sweep: 0.0 });
        // Twice as far until it no longer fits, then halfway between.
        let mut step = 2;
        while a + step <= n {
            let Some(f) = fit(a, a + step) else { break };
            good = (a + step, f);
            step *= 2;
        }
        let (mut lo, mut hi) = (good.0, n.min(a + step));
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            match fit(a, mid) {
                Some(f) => {
                    lo = mid;
                    good = (mid, f);
                }
                None => hi = mid - 1,
            }
        }
        out.push(good.1);
        a = good.0;
    }
    out
}

/// A number of the program: at most three decimals, and no zeros at the end.
pub fn number(v: f64) -> String {
    let text = format!("{:.3}", v + 0.0);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() { "0" } else { text }.into()
}

/// X, Y, I and J are numpy numbers in the Python script, which round by way of a product.
fn plane(v: f64) -> String {
    number(np::round(v, 3))
}

fn height(v: f64) -> String {
    number(millroom_py::round(v, 3))
}

/// A program, and where the cutter is.
#[derive(Default)]
pub struct Out {
    pub lines: Vec<String>,
    pub at: Option<[f64; 3]>,
    feed: Option<u32>,
    /// The pass of a rounding that the next one belongs to.
    pub turn: Option<usize>,
}

impl Out {
    /// The place in the plane, or `other` before the first move.
    pub fn here(&self, other: P2) -> P2 {
        self.at.map_or(other, |at| [at[0], at[1]])
    }

    /// The height, above everything before the first move.
    pub fn z(&self) -> f64 {
        self.at.map_or(SAFE as f64, |at| at[2])
    }

    /// F stays in force until it changes, so it is written only then.
    fn feed(&mut self, f: u32) -> String {
        if self.feed.replace(f) == Some(f) { String::new() } else { format!(" F{f}") }
    }

    /// Above the start, then straight down through air to z, which is already cut.
    pub fn go(&mut self, p: P2, z: f64) {
        let feed = self.feed(RAMP);
        self.lines.extend([
            format!("G0 Z{SAFE}"),
            format!("G0 X{} Y{}", plane(p[0]), plane(p[1])),
            format!("G0 Z{LOW}"),
            format!("G1 Z{}{feed}", height(z)),
        ]);
        self.at = Some([p[0], p[1], z]);
    }

    pub fn to(&mut self, p: P2, z: f64, feed: u32, arc: Option<(P2, f64)>) {
        let to = [p[0], p[1], z];
        let at = self.at.unwrap_or(to);
        if dist(at, to) < 5e-4 {
            return;
        }
        let here = [at[0], at[1]];
        let (word, centre) = match arc {
            Some((c, sweep)) if dist(here, p) >= 0.05 => (
                if sweep > 0.0 { "G3" } else { "G2" },
                format!(" I{} J{}", plane(c[0] - at[0]), plane(c[1] - at[1])),
            ),
            _ => ("G1", String::new()),
        };
        let down = if (z - at[2]).abs() > 1e-9 { format!(" Z{}", height(z)) } else { String::new() };
        let feed = self.feed(feed);
        self.lines.push(format!("{word} X{} Y{}{down}{centre}{feed}", plane(p[0]), plane(p[1])));
        self.at = Some(to);
    }

    pub fn lift(&mut self, z: f64) {
        let feed = self.feed(RAMP);
        self.lines.push(format!("G1 Z{}{feed}", height(z)));
        if let Some(at) = &mut self.at {
            at[2] = z;
        }
    }
}

/// Lines and arcs on the board, measured by the length from the start.
pub struct Track {
    closed: bool,
    segs: Vec<Seg>,
    /// The start of every piece, and the end of the last.
    pub points: Vec<P2>,
    /// The length up to each point.
    pub lengths: Vec<f64>,
    pub length: f64,
}

impl Track {
    pub fn new(segs: Vec<Seg>, shift: P2, closed: bool) -> Self {
        let move_seg = |s: Seg| Seg { a: add(s.a, shift), b: add(s.b, shift), centre: s.centre.map(|c| add(c, shift)), ..s };
        let segs: Vec<Seg> = segs.into_iter().map(move_seg).collect();
        let mut points: Vec<P2> = segs.iter().map(|s| s.a).collect();
        points.extend(segs.last().map(|s| s.b));
        let (mut lengths, mut length) = (vec![0.0], 0.0);
        for s in &segs {
            length += s.centre.map_or_else(|| dist(s.a, s.b), |c| s.sweep.abs() * dist(s.a, c));
            lengths.push(length);
        }
        Track { closed, segs, points, lengths, length }
    }

    /// The piece at length s, and how much of it lies before s.
    fn piece(&self, s: f64) -> (&Seg, f64) {
        let s = if self.closed { modulo(s, self.length) } else { s.max(0.0).min(self.length) };
        let i = (self.lengths.partition_point(|v| *v <= s) - 1).min(self.segs.len() - 1);
        (&self.segs[i], (s - self.lengths[i]) / (self.lengths[i + 1] - self.lengths[i]))
    }

    pub fn point(&self, s: f64) -> P2 {
        let (g, t) = self.piece(s);
        let Some(c) = g.centre else {
            return [g.a[0] + (g.b[0] - g.a[0]) * t, g.a[1] + (g.b[1] - g.a[1]) * t];
        };
        let ([x, y], k, h) = (sub(g.a, c), cos(g.sweep * t), sin(g.sweep * t));
        add(c, [x * k - y * h, x * h + y * k])
    }

    /// Along the track from length a to b while Z goes evenly from z0 to z1. Laps allowed, backwards too.
    pub fn run(&self, o: &mut Out, a: f64, b: f64, z0: f64, z1: f64, feed: u32) {
        let (lo, hi) = (a.min(b), a.max(b));
        let mut stops = vec![];
        for lap in (lo / self.length).floor() as i64..=(hi / self.length).floor() as i64 {
            let ends = self.lengths[..self.segs.len()].iter().map(|s| lap as f64 * self.length + s);
            stops.extend(ends.filter(|s| lo + 1e-6 < *s && *s < hi - 1e-6));
        }
        stops.sort_by(f64::total_cmp);
        if b <= a {
            stops.reverse();
        }
        stops.push(b);
        let mut last = a;
        for s in stops {
            let (g, _) = self.piece((s + last) / 2.0);
            let z = if b != a { z0 + (z1 - z0) * (s - a) / (b - a) } else { z1 };
            let arc = g.centre.map(|c| (c, if b > a { g.sweep } else { -g.sweep }));
            o.to(self.point(s), z, feed, arc);
            last = s;
        }
    }

    pub fn cut(&self, o: &mut Out, a: f64, b: f64, z: f64) {
        self.run(o, a, b, z, z, FEED);
    }

    /// Down from z0 to z1 along the track. Returns the length where it ends.
    pub fn ramp(&self, o: &mut Out, a: f64, z0: f64, z1: f64) -> f64 {
        let run = (z0 - z1) / SLOPE * 1.02;
        self.run(o, a, a + run, z0, z1, RAMP);
        a + run
    }
}

/// The points of an arc, for a check of a program. `three` is G3, counter-clockwise.
#[cfg(test)]
pub fn open_arc(at: [f64; 3], to: [f64; 3], offset: P2, three: bool) -> Vec<[f64; 3]> {
    use std::f64::consts::PI;
    let c = [at[0] + offset[0], at[1] + offset[1]];
    let (a0, a1) = ((at[1] - c[1]).atan2(at[0] - c[0]), (to[1] - c[1]).atan2(to[0] - c[0]));
    let r = dist([at[0], at[1]], c);
    assert!((r - dist([to[0], to[1]], c)).abs() < 0.003, "{at:?} {to:?}");
    let sweep = if three { modulo(a1 - a0, 2.0 * PI) } else { -modulo(a0 - a1, 2.0 * PI) };
    let n = ((sweep.abs() * r / 0.2) as usize + 1).max(2);
    let at = |t: f64| {
        let a = a0 + sweep * t;
        [c[0] + r * a.cos(), c[1] + r * a.sin(), at[2] + (to[2] - at[2]) * t]
    };
    let mut out: Vec<[f64; 3]> = np::linspace(0.0, 1.0, n).into_iter().map(at).collect();
    out[n - 1] = to;
    out
}
