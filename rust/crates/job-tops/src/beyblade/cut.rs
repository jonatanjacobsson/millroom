//! Clearing the levels and holes, and cutting the parts out.
use super::figure::{highest, spread, Map, Part};
use super::path::{tidy, Out, Track};
use super::{FEED, OVER, PX, R, RAMP, SKIN, SLOPE, STEP, T, TAB_H, TAB_W};
use crate::grid::{contours, gaussian, Grid, Mask};
use crate::num::{argmin, dist, py_sum, square_dist, sub, P2};
use millroom_model::np;
use millroom_py::{Kind, PyError, Res};

/// Distances in mm from the edge of the mask, which runs halfway between two cells. The grid makes distances jump by
/// half a cell. Averaging them gives long even lines.
pub fn smooth_distance(mask: &Mask) -> Grid<f64> {
    gaussian(&mask.distance(|d| d * PX - PX / 2.0))
}

/// The surface at level z and below, and where the cutter may go for it.
fn field(m: &Map, z: f64) -> (Mask, Mask) {
    let low = m.z.map(|v| v <= z + 1e-9);
    // Through holes keep clear of the channel; open areas may run out over the edge.
    let free = if z > -T + SKIN + 1e-9 {
        low.or(&m.part().not().and(&spread(&low, 2.0 * R + 0.3)))
    } else {
        low.clone()
    };
    (low, free)
}

/// The surface a cutter of radius rad can make, for the parts of the map that belong to the part.
pub fn reached(m: &Map, rad: f64) -> Grid<f64> {
    let mut out = Grid::new(m.z.n, 0.0);
    for z in m.levels() {
        let middle = field(m, z).1.distance(|d| d * PX >= rad);
        out.put(&spread(&middle, rad), z);
    }
    out
}

/// A cutter for `clear`, and its passes.
pub struct Cutter {
    pub radius: f64,
    pub step: f64,
    pub over: f64,
}
pub const BIG: Cutter = Cutter { radius: R, step: STEP, over: OVER };
pub const SMALL: Cutter = Cutter { radius: 1.75, step: 1.5, over: 1.4 };

struct Ring {
    level: f64,
    /// Rings with the same number are reached from each other without crossing a wall.
    area: u32,
    track: Track,
}

/// The heights to clear at, from the top down, with no step deeper than `step`.
fn depths(m: &Map, step: f64) -> Vec<f64> {
    let (mut out, mut above) = (vec![], 0.0);
    for z in m.levels() {
        let k = ((above - z) / step - 1e-9).ceil() as usize;
        out.extend((0..k).map(|i| above - (above - z) * (i + 1) as f64 / k as f64));
        above = z;
    }
    out
}

/// A place on the board in grid coordinates of the part.
fn on_grid(part: &Part, p: P2) -> P2 {
    [0, 1].map(|k| (p[k] - part.at[k] + part.map.half) / PX)
}

/// The straight way from p to q never comes closer to a wall than the radius.
fn safe(d: &Grid<f64>, part: &Part, p: P2, q: P2, radius: f64) -> bool {
    let n = ((dist(p, q) / 0.2) as usize).max(2);
    // As `np.linspace` of two points: when one coordinate stays, both are divided first and multiplied after.
    let (div, delta) = ((n - 1) as f64, sub(q, p));
    let still = delta.iter().any(|v| v / div == 0.0);
    (0..n).all(|i| {
        let along = |k: usize| {
            if i == n - 1 {
                return q[k];
            }
            let i = i as f64;
            p[k] + if still { i / div * delta[k] } else { i * (delta[k] / div) }
        };
        d.v[d.nearest(on_grid(part, [along(0), along(1)]))] >= radius - 0.05
    })
}

/// Every level above the underside, and the holes: loops from the middle of each area out to its walls.
///
/// With `before`, the surface an earlier cutter left, only what still stands is cut. Returns the surface after it.
pub fn clear(o: &mut Out, part: &Part, c: &Cutter, before: Option<&Grid<f64>>) -> Option<Grid<f64>> {
    let (m, r) = (&part.map, c.radius);
    // Cell (0, 0) on the board.
    let corner = part.at.map(|v| v - m.half);
    let mut after = before.cloned();
    for z in depths(m, c.step) {
        let (mut low, mut free) = field(m, z);
        if let Some(before) = before {
            low = low.with(before, |low, b| low & (b > z + 0.3)).open(3);
            if !low.any() {
                continue;
            }
            free = free.and(&spread(&low, 2.0 * r + 0.5));
        }
        let d = smooth_distance(&free);
        let useful = spread(&low, r);
        let areas = d.map(|d| d >= r).label();
        let mut off_path = Grid::new(d.n, true);
        let (mut rings, mut level, top) = (vec![], r + 0.02, d.max());
        while level < top {
            for line in contours(&d, level) {
                let cells: Vec<usize> = line.iter().map(|p| d.nearest(*p)).collect();
                if line.len() > 10 && cells.iter().any(|i| useful.v[*i]) {
                    cells.iter().for_each(|i| off_path.v[*i] = false);
                    rings.push(Ring { level, area: areas.v[cells[0]], track: Track::new(tidy(&line, 0.04, true), corner, true) });
                }
            }
            level += c.over;
        }
        if let Some(after) = after.as_mut().filter(|_| !rings.is_empty()) {
            // Only what the passes really sweep.
            after.put(&off_path.distance(|d| d * PX < r - 0.05).and(&low), z);
        }
        cut_rings(o, part, rings, &d, r, z, before);
    }
    after
}

/// The rings of one level: from the middle outwards, down again on a ramp where the way there is not free.
fn cut_rings(o: &mut Out, part: &Part, mut rings: Vec<Ring>, d: &Grid<f64>, r: f64, z: f64, before: Option<&Grid<f64>>) {
    let mut down = false;
    while !rings.is_empty() {
        let here = o.here(part.at);
        // The innermost ring that is reached from here without lifting.
        let mut near = None;
        if down {
            let mut order: Vec<usize> = (0..rings.len()).collect();
            order.sort_by(|a, b| rings[*b].level.total_cmp(&rings[*a].level));
            near = order.into_iter().find_map(|i| {
                let t = &rings[i].track;
                let s = t.lengths[argmin(t.points[..t.points.len() - 1].iter().map(|p| square_dist(*p, here)))];
                let q = t.point(s);
                (dist(q, here) < 9.0 && safe(d, part, here, q, r)).then_some((i, s))
            });
        }
        let (i, s) = if let Some((i, s)) = near {
            o.to(rings[i].track.point(s), z, FEED, None);
            (i, s)
        } else {
            let key = |r: &Ring| {
                let gap = np::min(r.track.points.iter().map(|p| square_dist(*p, here)));
                (if down { -r.level } else { 0.0 }, gap)
            };
            let keys: Vec<(f64, f64)> = rings.iter().map(key).collect();
            let first = (1..keys.len()).fold(0, |best, i| if keys[i] < keys[best] { i } else { best });
            // The innermost of the same area.
            let same = |i: &usize| rings[*i].area == rings[first].area;
            let i = (0..rings.len()).filter(same).reduce(|a, b| if rings[b].level > rings[a].level { b } else { a });
            let i = i.unwrap_or(first);
            let track = &rings[i].track;
            let p = track.point(0.0);
            // From the top: this spot may never have been cut.
            let start = before.map_or(0.0, |before| {
                let [x, y] = on_grid(part, p).map(|v| v.round_ties_even() as usize);
                (highest(before, x, y, (r / PX) as usize + 2) + 0.02).min(0.0)
            });
            o.go(p, start);
            (i, track.ramp(o, 0.0, start, z))
        };
        let track = rings.remove(i).track;
        track.cut(o, s, s + track.length, z);
        down = true;
    }
}

fn failed<T>(why: &str) -> Res<T> {
    Err(PyError::new(Kind::Other, why))
}

/// Cuts a part out and leaves tabs. Returns how many outlines it has, which must be one, and where the tabs are.
pub fn outline(o: &mut Out, part: &Part) -> Res<(usize, Vec<P2>)> {
    let (m, tabs) = (&part.map, part.tabs);
    let d = smooth_distance(&m.part().fill_holes().not());
    let corner = part.at.map(|v| v - m.half);
    let loops: Vec<Track> = contours(&d.map(|d| -d), -R - 0.02)
        .iter()
        .filter(|c| c.len() > 30)
        .map(|c| Track::new(tidy(c, 0.04, true), corner, true))
        .collect();
    let Some(track) = loops.iter().reduce(|a, b| if b.length > a.length { b } else { a }) else {
        return failed("no outline");
    };
    let passes = (T / STEP).ceil() as usize;
    let entry = (T - SKIN) / passes as f64 / SLOPE * 1.05;
    // Each tab with its ramp back down stays in its own stretch.
    let cell = (track.length - entry) / tabs as f64;
    // Down again in two strokes, forward and back.
    let back = TAB_H / SLOPE * 0.51;
    // A small part gets a slightly shorter tab.
    let flat = TAB_W.min(cell - back - 2.0 * R - 0.5) + 2.0 * R;
    if flat - 2.0 * R <= 6.0 {
        return failed("no room for the tabs");
    }
    // Tabs go where the line is straightest near even spacing.
    let along = np::arange(0.0, flat + 1.0, 1.0);
    let turn = |s: f64| {
        py_sum(along.iter().map(|i| {
            let (a, b) = (track.point(s + i - 3.0), track.point(s + i + 3.0));
            dist(track.point(s + i), [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])
        }))
    };
    let mut marks = vec![];
    for k in 0..tabs {
        let (a, b) = (entry + k as f64 * cell, entry + (k + 1) as f64 * cell - flat - back);
        if b <= a {
            return failed("no room for the tabs");
        }
        let places = np::arange(a, b, 1.0);
        marks.push(places[argmin(places.iter().map(|s| turn(*s) + 0.004 * (s - (a + b) / 2.0).abs()))]);
    }
    let (top, mut z) = (-(T - TAB_H), 0.0);
    o.go(track.point(0.0), 0.0);
    for i in 0..passes {
        let z1 = -(T - SKIN) * (i + 1) as f64 / passes as f64;
        let mut s = track.ramp(o, 0.0, z, z1);
        for t in marks.iter().copied().filter(|_| z1 < top - 1e-9) {
            if s > t {
                return failed("a tab in the entry ramp");
            }
            let end = t + flat;
            track.cut(o, s, t, z1);
            o.lift(top);
            track.cut(o, t, end, top);
            track.run(o, end, end + back, top, (top + z1) / 2.0, RAMP);
            track.run(o, end + back, end, (top + z1) / 2.0, z1, RAMP);
            s = end;
        }
        track.cut(o, s, track.length, z1);
        z = z1;
    }
    track.cut(o, 0.0, entry, z);
    Ok((loops.len(), marks.iter().map(|t| track.point(t + flat / 2.0)).collect()))
}
