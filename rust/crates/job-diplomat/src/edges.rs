//! The edge around the opening of the scraper wall, as paths of the tool centre, and the slots that follow it.
//!
//! Assembled CAD coordinates: w = width 0-138 (fals y, dagplatta y + 79), z = height, x = thickness, front x = 0.
//! Paths are (w, z).
use crate::math::{arange, arc, dist, interp, length, linspace, reversed, Point, PI};
use crate::shared::{levels, over_tab, Level, Nc, Numpy, FEED, PLUNGE, R, STEP};

/// A leg of the wall as w at each height of `heights`.
type Wall = Vec<f64>;
/// Tool paths with the depth that each is cut at.
pub type Steps = Vec<(Traced, f64)>;

fn heights() -> Vec<f64> {
    linspace(0.0, 20.0, 801)
}

fn wall(w: impl Fn(f64) -> f64) -> Wall {
    heights().into_iter().map(w).collect()
}

/// w of the round between a leg and the toe, `down` below its upper end.
fn blend(down: f64) -> f64 {
    3.0 - (9.0 - down * down).max(0.0).sqrt()
}

/// Fals leg, opening edge: 45 degree toe, R3 blend. `s` scales the toe.
fn fals_wall(s: f64, z: f64) -> f64 {
    let c = 2.743;
    let e = if z >= c { 0.0 } else { blend((c - z).min(2.1213)) };
    20.0 + s * if z < c - 2.1213 { 21.5 - z - 20.0 } else { e }
}

/// Dagplatta leg: R3 blend into a rounded R0.5 nose, as an inset from 123.3.
fn dag_wall(s: f64, z: f64) -> f64 {
    let e = if z >= 2.74 { 0.0 } else { blend((2.74 - z).min(2.9)) };
    let nose = || {
        let from_middle = (z - 0.5).abs().min(0.5);
        0.313 + (0.25 - from_middle * from_middle).max(0.0).sqrt()
    };
    123.3 - s * if z < 0.82 { nose() } else { e }
}

/// Tool centre rolling along a leg (gouge free envelope), from z = -3 up to z = 20. `right`: the tool is at larger w.
fn leg(wall: &Wall, right: bool) -> Vec<Point> {
    let zz = heights();
    let mut centres = linspace(-3.0, 4.0, 57);
    centres.push(20.0);
    let roll = |c: f64| {
        let touching = zz.iter().zip(wall).filter(|(z, _)| (*z - c).abs() <= R);
        let reach = touching.map(|(z, w)| (*w, (R * R - (z - c) * (z - c)).max(0.0).sqrt()));
        if right {
            reach.map(|(w, r)| w + r).fold(f64::NEG_INFINITY, f64::max)
        } else {
            reach.map(|(w, r)| w - r).fold(f64::INFINITY, f64::min)
        }
    };
    centres.into_iter().map(|c| (roll(c), c)).collect()
}

/// A path of the tool centre with the origin of its numbers: those computed from the offset of a terrace are numpy
/// numbers in Python, the others are not.
#[derive(Default)]
pub struct Traced {
    pub points: Vec<Point>,
    pub numpy: Vec<Numpy>,
}

impl Traced {
    fn add(&mut self, points: impl IntoIterator<Item = Point>, numpy: Numpy) {
        self.points.extend(points);
        self.numpy.resize(self.points.len(), numpy);
    }

    pub fn reverse(&mut self) {
        self.points.reverse();
        self.numpy.reverse();
    }
}

const FIXED: Numpy = (false, false);
const FROM_OFFSET: Numpy = (true, true);
/// A fixed w at a height that depends on the offset.
const HEIGHT_FROM_OFFSET: Numpy = (false, true);

/// Fals side of the opening at tool offset `d` from the edge, negative inside the opening, ending at w = `end`.
fn fals(d: f64, wall: &Wall, end: f64) -> Traced {
    let (a, b) = ((23.0, 25.0), (75.3, 38.5));
    let mut path = Traced::default();
    path.add(leg(wall, true), FIXED);
    if d < 0.0 {
        path.add([(a.0 - d, a.1 + d), (b.0 - d, a.1 + d), (b.0 - d, b.1 + d)], FROM_OFFSET);
    } else {
        let round = |path: &mut Traced, corner: Point, from: f64| {
            if d == 0.0 {
                path.add([corner], FIXED);
            } else {
                path.add(arc(corner, d, from, PI / 2.0, 25), FROM_OFFSET);
            }
        };
        round(&mut path, a, PI);
        let mut from = PI;
        if d < 13.5 {
            path.add([(b.0 - d, a.1 + d)], FROM_OFFSET);
        } else {
            // The arc about the upper corner already starts above the lower edge.
            from = PI - ((d - 13.5) / d).asin();
        }
        round(&mut path, b, from);
    }
    path.add([(end, b.1 + d)], HEIGHT_FROM_OFFSET);
    path
}

/// Dagplatta side of the opening at tool offset `d`, starting at w = `start`.
fn dag(d: f64, wall: &Wall, start: f64) -> Traced {
    let corner = (120.3, 38.5);
    let mut path = Traced::default();
    path.add([(start, corner.1 + d)], HEIGHT_FROM_OFFSET);
    if d <= 0.0 {
        path.add([(corner.0 + d, corner.1 + d)], FROM_OFFSET);
    } else {
        path.add(arc(corner, d, PI / 2.0, 0.0, 25), FROM_OFFSET);
    }
    path.add(leg(wall, false).into_iter().rev(), FIXED);
    path
}

/// Fals side of the opening edge for a tool offset `d` <= 0, up to w = `end`, with the toe trimmed square at z = 0.
pub fn fals_edge(d: f64, end: f64) -> Vec<Point> {
    let mut path = vec![(12.0, -3.0)];
    path.extend(fals(d, &wall(|z| fals_wall(1.0, z) - d), end).points);
    path
}

/// Dagplatta side of the opening edge, from w = `start`.
pub fn dag_edge(d: f64, start: f64) -> Vec<Point> {
    let mut path = dag(d, &wall(|z| dag_wall(1.0, z) + d), start).points;
    path.push((130.0, -3.0));
    path
}

/// Sloped lead-in on the front of the fals side, outermost and shallowest first: 3 mm deep over 18 mm.
pub fn fals_slope(end: f64) -> Steps {
    let step = |d: f64| {
        let share = 1.0 - d / 18.0;
        (fals(d, &wall(|z| fals_wall(0.3 * share, z) - d), end), 3.0 * share)
    };
    arange(17.5, -0.01, -0.5).into_iter().map(step).collect()
}

/// Sloped lead-in on the front of the dagplatta side: 3 mm deep over 12 mm.
pub fn dag_slope(start: f64) -> Steps {
    let step = |d: f64| {
        let share = 1.0 - d / 12.0;
        let s = (0.3 + 0.75 * share).min(1.0);
        (dag(d, &wall(|z| dag_wall(s, z) + d), start), 3.0 * share)
    };
    arange(11.5, -0.01, -0.5).into_iter().map(step).collect()
}

/// Chamfer on the back of the fals side, 2 mm deep.
pub fn fals_chamfer(end: f64) -> Steps {
    let step = |b: f64| {
        let d = 2.5 * (1.0 - b / 2.0);
        (fals(d, &wall(|z| (20.0 - d).max(21.5 - z)), end), b)
    };
    arange(0.25, 2.01, 0.25).into_iter().map(step).collect()
}

/// Chamfer on the back of the dagplatta side, 1 mm deep, from the wall out to the measured back edge.
pub fn dag_chamfer(start: f64) -> Steps {
    const BACK: [Point; 8] = [
        (0.0, 44.21),
        (0.3, 44.44),
        (0.6, 44.65),
        (1.0, 44.87),
        (1.5, 45.08),
        (2.0, 45.21),
        (2.74, 45.3),
        (20.0, 45.3),
    ];
    let step = |b: f64| {
        let d = 1.0 - b;
        (dag(d, &wall(|z| dag_wall(1.0, z) * b + (79.0 + interp(z, &BACK)) * d), start), b)
    };
    arange(0.25, 1.01, 0.25).into_iter().map(step).collect()
}

/// Centres of the holding tabs in program coordinates and the depth that the cutter keeps over them.
#[derive(Clone, Copy)]
pub struct Tabs<'a> {
    pub centres: &'a [Point],
    pub z: f64,
}

pub const NO_TABS: Tabs = Tabs { centres: &[], z: 0.0 };

/// Follows an open path; a ramp or tabs divide it into pieces of at most 3 mm.
fn run(nc: &mut Nc, path: &[Point], level: Level, tabs: Tabs) {
    let split = !tabs.centres.is_empty() || matches!(level, Level::Ramp(..));
    let total = length(path);
    let mut along = 0.0;
    for side in path.windows(2) {
        let (a, b) = (side[0], side[1]);
        let d = dist(a, b);
        let n = if split { (d / 3.0).ceil().max(1.0) as usize } else { 1 };
        for k in 1..=n {
            let part = |whole: f64| whole * k as f64 / n as f64;
            let q = (a.0 + part(b.0 - a.0), a.1 + part(b.1 - a.1));
            let z = level.z(along + part(d), total);
            let z = tabs.centres.iter().fold(z, |z, &t| z.max(over_tab(tabs.z, dist(q, t))));
            nc.cut_to(q, z, FEED);
        }
        along += d;
    }
}

/// A slot wider than the cutter: each pass ramps down along the first rough path and back, then follows the others
/// there and back. The finishing path is cut once, at full depth.
pub fn trench(nc: &mut Nc, rough: &[Vec<Point>], finish: &[Point], depth: f64, tabs: Tabs) {
    let first = &rough[0];
    for (from, z) in levels(0.0, -depth, STEP) {
        if from == 0.0 || nc.position().is_none_or(|p| dist(p, first[0]) > 0.01) {
            nc.rapid_to(first[0]);
            nc.feed_z((from + 1.0).min(1.0), PLUNGE);
            nc.feed_z(from, PLUNGE);
        }
        run(nc, first, Level::Ramp(from, z), tabs);
        run(nc, &reversed(first), Level::Flat(z), tabs);
        for path in &rough[1..] {
            nc.feed_to(path[0], FEED);
            run(nc, path, Level::Flat(z), tabs);
            run(nc, &reversed(path), Level::Flat(z), tabs);
        }
        nc.feed_to(first[0], FEED);
    }
    nc.feed_to(finish[0], FEED);
    run(nc, finish, Level::Flat(-depth), tabs);
    nc.up();
}

/// Where a board lies on the machine.
pub trait Place {
    fn path(&self, points: &[Point]) -> Vec<Point>;
    /// The origin of X and Y from that of w and z.
    fn numpy(&self, of: Numpy) -> Numpy;

    fn traced(&self, path: &Traced) -> Traced {
        Traced { points: self.path(&path.points), numpy: path.numpy.iter().map(|n| self.numpy(*n)).collect() }
    }
}

/// Slope or chamfer as terraces, each path at its own depth.
pub fn terraces(nc: &mut Nc, steps: Steps, place: impl Place) {
    for (path, depth) in steps {
        let Traced { points, numpy } = place.traced(&path);
        nc.rapid_to_rounded(points[0], numpy[0]);
        nc.feed_z(1.0, PLUNGE);
        nc.feed_z(-depth, PLUNGE);
        for (side, numpy) in points.windows(2).zip(numpy.windows(2)) {
            // As in `run`: from the start of the side, so the sum is numpy when either end is.
            let (a, b) = (side[0], side[1]);
            let q = (a.0 + (b.0 - a.0), a.1 + (b.1 - a.1));
            nc.feed_to_rounded(q, (numpy[0].0 || numpy[1].0, numpy[0].1 || numpy[1].1), FEED);
        }
        nc.feed_z(1.0, FEED);
    }
    nc.up();
}
