//! The tapered ball: rounded edges, hollow cells and engraved lines.
use super::cut::smooth_distance;
use super::figure::{Map, Part, MID, SEAT};
use super::path::{tidy, Out, Track};
use super::{FINE, K, PX, SLOPE};
use crate::grid::{contours, extremes, maximum_disc, stretches, Grid};
use crate::num::{add, cos, dist, hypot, pow, sin, tan, P2};
use millroom_model::np;
use std::f64::consts::PI;

/// Tip radius.
const BALL: f64 = 0.8;
/// Between neighbouring passes of the ball.
const PASS: f64 = 0.45;

/// Whether a flat level drops towards its edge, or sinks towards the middle.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Ridge,
    Bowl,
}

struct Shape {
    base: f64,
    /// Width of the slope, and how far it drops.
    width: f64,
    drop: f64,
    kind: Kind,
}

const fn shape(base: f64, width: f64, drop: f64, kind: Kind) -> Shape {
    Shape { base, width, drop, kind }
}

const WINGS: [Shape; 2] = [shape(0.0, 2.6, 1.5, Kind::Ridge), shape(-3.0, 5.0, 1.8, Kind::Bowl)];
const HEADS: [Shape; 2] = [shape(0.0, 5.0, 2.0, Kind::Ridge), shape(-3.0, 4.5, 1.8, Kind::Ridge)];
const CORE: [Shape; 2] = [shape(-3.0, 5.0, 2.2, Kind::Ridge), shape(-6.0, 4.0, 1.8, Kind::Ridge)];

fn shapes(name: &str) -> &'static [Shape] {
    match name {
        "wings" => &WINGS,
        "dragon heads" => &HEADS,
        "fire core" => &CORE,
        _ => &[],
    }
}

pub fn has_details(name: &str) -> bool {
    !shapes(name).is_empty()
}

impl Shape {
    /// The finished surface over the flat level at distance e from the edge. None where it says nothing.
    fn surface(&self, e: f64) -> Option<f64> {
        let part = (e / self.width).clamp(0.0, 1.0);
        match self.kind {
            Kind::Ridge if e < 0.0 => Some(-99.0),
            Kind::Ridge => Some(-self.drop * pow(1.0 - part, 1.7)),
            Kind::Bowl if e < 0.0 => None,
            Kind::Bowl => Some(-self.drop * sin(part * PI / 2.0)),
        }
    }

    /// The height of the tip where the ball touches the surface at distance e from the edge.
    fn tip(&self, e: f64) -> f64 {
        let touch = np::arange(-1.6, 1.61, 0.05);
        let z = np::max(touch.iter().filter_map(|q| Some(self.surface(e + q)? - ball(q.abs()))));
        (self.base + z).min(self.base)
    }
}

/// Height of the cutter's side above its tip at distance d from its axis; 4.5 degrees per side is assumed.
fn ball(d: f64) -> f64 {
    let a = 4.5f64.to_radians();
    let j = BALL * cos(a);
    if d <= j {
        BALL - (BALL * BALL - d * d).max(0.0).sqrt()
    } else {
        BALL * (1.0 - sin(a)) + (d - j) / tan(a)
    }
}

struct Pass {
    turn: usize,
    z: f64,
    track: Track,
}

/// The passes that round one level. Each follows the edge at one height.
fn passes(part: &Part, high: &Grid<f64>, s: &Shape) -> Vec<Pass> {
    let (m, base) = (&part.map, s.base);
    let corner = part.at.map(|v| v - m.half);
    let area = m.z.map(|z| (z - base).abs() < 1e-6);
    let hole = m.disc(MID / 2.0 + 3.0);
    let inner = match s.kind {
        Kind::Ridge => m.z.map(|z| z > base - 1e-6).or(&hole),
        Kind::Bowl => area.clone(),
    };
    let levels = match s.kind {
        Kind::Ridge => np::arange(s.width, -0.3, -PASS),
        Kind::Bowl => np::arange(1.05, inner.distance(|d| d).max() * PX - PX / 2.0, PASS),
    };
    let d = smooth_distance(&inner);
    let mut near = area.dilate(4);
    if part.name == "dragon heads" && base == 0.0 {
        near = near.and(&m.disc(SEAT * K + 1.0).not()); // the fire core covers it
    }
    let mut out = vec![];
    for (turn, e) in levels.into_iter().enumerate() {
        let z = s.tip(e);
        if base - z < 0.03 {
            continue;
        }
        let mut pass = |line: &[P2], closed| {
            let track = Track::new(tidy(line, 0.03, closed), corner, closed);
            // Crumbs are too short to ramp on.
            if track.length > 2.0 {
                out.push(Pass { turn, z, track });
            }
        };
        for mut line in contours(&d, e) {
            let fits = |i: usize| near.v[i] && high.v[i] < base + 0.05 && !hole.v[i];
            let mut ok: Vec<bool> = line.iter().map(|p| fits(d.nearest(*p))).collect();
            match ok.iter().position(|v| !v) {
                None => pass(&line, true),
                Some(first) => {
                    line.rotate_left(first);
                    ok.rotate_left(first);
                    stretches(&ok).into_iter().filter(|r| r.len() > 25).for_each(|r| pass(&line[r], false));
                }
            }
        }
    }
    out
}

/// Rounds the flat levels. Every pass follows the edge at one height, so the ball never drops into wood.
pub fn relief(o: &mut Out, part: &Part, top: &Grid<f64>) {
    // 1 mm around each cell
    let high = maximum_disc(top, 10);
    for s in shapes(part.name) {
        let mut todo = passes(part, &high, s);
        while !todo.is_empty() {
            let here = o.here(part.at);
            let ends: Vec<(f64, f64)> =
                todo.iter().map(|p| (dist(p.track.point(0.0), here), dist(p.track.point(p.track.length), here))).collect();
            let gap = |i: usize| ends[i].0.min(ends[i].1);
            // A neighbour of the last pass, one step down, else the highest that is left nearest.
            let next = (0..todo.len()).find(|i| Some(todo[*i].turn) == o.turn && gap(*i) < 1.6 && o.z() < 2.0);
            let key = |i: usize| (todo[i].turn, gap(i));
            let best = next.unwrap_or_else(|| (1..todo.len()).fold(0, |a, b| if key(b) < key(a) { b } else { a }));
            let (from_start, from_end) = ends[best];
            let Pass { turn, z, track } = todo.remove(best);
            let back = from_end < from_start;
            let start = track.point(if back { track.length } else { 0.0 });
            if Some(turn) == o.turn && dist(start, here) < 1.6 && o.z() < 2.0 && o.z() >= z - 1e-9 {
                o.to(start, o.z(), FINE, None);
            } else {
                o.go(start, s.base + 0.02);
            }
            follow(o, &track, z, back);
            o.turn = Some(turn + 1);
        }
        o.turn = None;
    }
}

/// Down to z by going to and fro on the first stretch, then along the whole line.
fn follow(o: &mut Out, track: &Track, z: f64, back: bool) {
    let at = |s: f64| if back { track.length - s } else { s };
    let (reach, mut ahead) = (track.length.min(6.0), true);
    while o.z() > z + 1e-9 {
        let n = z.max(o.z() - SLOPE * reach);
        let (from, to) = if ahead { (0.0, reach) } else { (reach, 0.0) };
        track.run(o, at(from), at(to), o.z(), n, FINE);
        ahead = !ahead;
    }
    if !ahead {
        track.run(o, at(reach), at(0.0), z, z, FINE);
    }
    track.run(o, at(0.0), at(track.length), z, z, FINE);
}

/// Points every 0.2 mm along a line.
fn resample(p: &[P2]) -> Vec<P2> {
    let mut length = 0.0;
    let mut s = vec![0.0];
    for w in p.windows(2) {
        length += hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]);
        s.push(length);
    }
    let axis = |k: usize| p.iter().map(|p| p[k]).collect::<Vec<_>>();
    let (x, y) = (axis(0), axis(1));
    np::arange(0.0, length + 0.1, 0.2).into_iter().map(|q| [np::interp(q, &s, &x), np::interp(q, &s, &y)]).collect()
}

/// Each line at its depth below the finished surface; it stops before a step in height. Returns how many are cut.
pub fn engrave(o: &mut Out, part: &Part, top: &Grid<f64>, routes: &[(Vec<P2>, f64)]) -> usize {
    if routes.is_empty() {
        return 0;
    }
    let m: &Map = &part.map;
    let (lo, hi) = extremes(top, 23);
    let inner = m.part().distance(|d| d * PX > 1.2);
    let mut count = 0;
    for (line, depth) in routes {
        let line = resample(line);
        let cells: Vec<usize> = line.iter().map(|p| top.nearest(p.map(|v| (v + m.half) / PX))).collect();
        let ok: Vec<bool> = cells.iter().map(|i| inner.v[*i] && hi.v[*i] - lo.v[*i] < 0.05).collect();
        for r in stretches(&ok).into_iter().filter(|r| r.len() >= 16) {
            let end = top.v[cells[r.start]] - depth;
            let v = &line[r];
            let mut way = vec![v[0]];
            way.extend(v[..v.len() - 2].iter().skip(2).step_by(2));
            way.push(v[v.len() - 1]);
            way.iter_mut().for_each(|p| *p = add(*p, part.at));
            o.go(way[0], 0.0);
            // From the top, down in a zigzag along the line, and once more at the depth.
            let mut z = 0.0f64;
            loop {
                let deep = z <= end + 1e-9;
                for w in &way[1..] {
                    if !deep {
                        z = end.max(z - SLOPE * dist(o.here(*w), *w));
                    }
                    o.to(*w, z, FINE, None);
                }
                way.reverse();
                if deep {
                    break;
                }
            }
            count += 1;
        }
    }
    count
}
