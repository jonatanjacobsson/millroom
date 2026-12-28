//! What the four generators share: the NC writer, the cutter and its data, pockets and holes, the fixture and groove
//! programs, the simulation that reads the finished NC text back, and the output files.
use crate::math::{dist, dist_n, length, Point, PI};
use crate::Files;
use millroom_py::{dumps, format_g, repr_float, round, Kind, PyError, Res};
use serde_json::{json, Value};

/// Cutter radius: CMT 191.060.11, 6 mm.
pub const R: f64 = 3.0;
pub const SAFE: f64 = 10.0;
pub const STEP: f64 = 2.0;
/// Sideways step in a pocket.
pub const OVER: f64 = 2.5;
/// Left on the walls for the last lap at full depth.
pub const ALLOW: f64 = 0.3;
pub const FEED: u32 = 1000;
pub const PLUNGE: u32 = 250;
const BORE_FEED: u32 = 300;

/// The upright dagplatta: X = 30 + z, Y = 160 - x.
const STAND_X: f64 = 30.0;
const STAND_Y: f64 = 160.0;

/// Finished size x0, x1, y0, y1.
pub type Rect = (f64, f64, f64, f64);

/// What `diplomat_plan` changes in the programs that it takes over from `diplomat_job`.
pub struct Shop {
    pub rpm: u32,
    pub pins: [Point; 2],
    /// Pocket path: program, finished size, depth and the level it starts from, both downwards.
    pub clear: fn(&mut Nc, Rect, f64, f64),
}

pub const SHOP: Shop = Shop { rpm: 10000, pins: [(12.0, 60.0), (408.0, 60.0)], clear };

pub struct Nc {
    lines: Vec<String>,
    /// Last written position; X and Y are unknown until the first move.
    at: [Option<f64>; 3],
}

impl Nc {
    pub fn new(rpm: u32, name: &str, notes: &[&str]) -> Nc {
        let mut lines = vec![format!("(DIPLOMAT {name})"), "(DRAFT - FEEDS AND SPEED ARE UNTESTED IN POM)".into()];
        lines.extend(notes.iter().map(|n| format!("({n})")));
        lines.push("(T1 CMT 191.060.11 6 MM SPIRAL Z2)".into());
        lines.push("G21 G90 G17 G54".into());
        lines.push("G40".into());
        lines.push(format!("G0 Z{}", format_g(SAFE)));
        lines.push(format!("S{rpm} M03"));
        lines.push("M08".into());
        Nc { lines, at: [None, None, Some(SAFE)] }
    }

    /// One line with the axes that move at least half a thousandth; no feed means a rapid.
    fn go(&mut self, to: [Option<f64>; 3], feed: Option<u32>) {
        self.go_rounded(to, feed, (false, false));
    }

    /// `numpy` tells which of X and Y are numpy numbers in Python.
    fn go_rounded(&mut self, to: [Option<f64>; 3], feed: Option<u32>, numpy: Numpy) {
        let round = [numpy.0, numpy.1, false].map(round_of);
        let mut words = Vec::new();
        for (axis, (letter, target)) in ["X", "Y", "Z"].into_iter().zip(to).enumerate() {
            let Some(v) = target else { continue };
            if self.at[axis].is_none_or(|old| (v - old).abs() > 5e-4) {
                // + 0.0 turns a negative zero into 0.
                words.push(format!("{letter}{}", format_g(round[axis](v) + 0.0)));
                self.at[axis] = Some(v);
            }
        }
        if words.is_empty() {
            return;
        }
        let words = words.join(" ");
        self.lines.push(match feed {
            None => format!("G0 {words}"),
            Some(f) => format!("G1 {words} F{f}"),
        });
    }

    /// Feed in XY.
    pub fn feed_to(&mut self, p: Point, feed: u32) {
        self.go([Some(p.0), Some(p.1), None], Some(feed));
    }

    /// Feed in XY with the rounding of each number as in Python.
    pub fn feed_to_rounded(&mut self, p: Point, numpy: Numpy, feed: u32) {
        self.go_rounded([Some(p.0), Some(p.1), None], Some(feed), numpy);
    }

    pub fn rapid_to_rounded(&mut self, p: Point, numpy: Numpy) {
        self.up();
        self.go_rounded([Some(p.0), Some(p.1), None], None, numpy);
    }

    /// Feed in XY and Z at once.
    pub fn cut_to(&mut self, p: Point, z: f64, feed: u32) {
        self.go([Some(p.0), Some(p.1), Some(z)], Some(feed));
    }

    pub fn feed_z(&mut self, z: f64, feed: u32) {
        self.go([None, None, Some(z)], Some(feed));
    }

    pub fn up(&mut self) {
        self.go([None, None, Some(SAFE)], None);
    }

    /// Rapid over the work at safe height.
    pub fn rapid_to(&mut self, p: Point) {
        self.up();
        self.go([Some(p.0), Some(p.1), None], None);
    }

    pub fn say(&mut self, text: &str) {
        self.up();
        self.lines.push(format!("({text})"));
    }

    pub fn position(&self) -> Option<Point> {
        Some((self.at[0]?, self.at[1]?))
    }

    pub fn text(mut self) -> String {
        self.up();
        self.lines.extend(["M09", "M05", "M30"].map(String::from));
        self.lines.join("\n") + "\n"
    }
}

/// Whether each coordinate of a point is a numpy number in Python. `round` of those takes 103.7375 to 103.738, while
/// that of a Python float gives 103.737. Both occur in the terraces, and the NC text shows the difference.
pub type Numpy = (bool, bool);

fn round_of(numpy: bool) -> fn(f64) -> f64 {
    if numpy { numpy_thousandths } else { thousandths }
}

/// Rounds the exact value of the number.
fn thousandths(v: f64) -> f64 {
    round(v, 3)
}

/// Rounds the number times 1000, itself already rounded: a value next to a tie becomes a tie, which goes to even.
fn numpy_thousandths(v: f64) -> f64 {
    (v * 1000.0).round_ties_even() / 1000.0
}

/// Z along a path.
#[derive(Clone, Copy)]
pub enum Level {
    Flat(f64),
    /// Down evenly from the first Z to the second over the whole path.
    Ramp(f64, f64),
}

impl Level {
    pub fn z(self, along: f64, total: f64) -> f64 {
        match self {
            Level::Flat(z) => z,
            Level::Ramp(from, to) => from + (to - from) * along / total,
        }
    }
}

/// The passes from `top` down to `bottom` as pairs of old and new Z.
pub fn levels(top: f64, bottom: f64, step: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut z = top;
    while z > bottom + 1e-9 {
        let next = bottom.max(z - step);
        out.push((z, next));
        z = next;
    }
    out
}

/// A closed path from its first point. `z` gives the height from the distance along and the total; `split` divides the
/// sides into pieces of at most 3 mm so that a varying height is followed.
fn lap_with(nc: &mut Nc, points: &[Point], split: bool, z: impl Fn(f64, f64) -> f64) {
    let mut path = points.to_vec();
    path.push(points[0]);
    let total = length(&path);
    let mut along = 0.0;
    for side in path.windows(2) {
        let (a, b) = (side[0], side[1]);
        let d = dist(a, b);
        let n = if split { (d / 3.0).ceil().max(1.0) as usize } else { 1 };
        for k in 1..=n {
            let t = k as f64 / n as f64;
            nc.cut_to((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), z(along + d * t, total), FEED);
        }
        along += d;
    }
}

pub fn lap(nc: &mut Nc, points: &[Point], level: Level) {
    lap_with(nc, points, matches!(level, Level::Ramp(..)), |s, total| level.z(s, total));
}

/// The corners of a rectangle moved inwards by `offset`, or nothing when no room is left.
pub fn ring(r: Rect, offset: f64) -> Option<Vec<Point>> {
    let (x0, x1, y0, y1) = (r.0 + offset, r.1 - offset, r.2 + offset, r.3 - offset);
    if x1 - x0 < -1e-6 || y1 - y0 < -1e-6 {
        return None;
    }
    Some(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
}

/// The first lap of a pocket: with allowance, or without it where the pocket is too narrow.
pub fn first_ring(r: Rect) -> Vec<Point> {
    ring(r, R + ALLOW).or_else(|| ring(r, R)).expect("a pocket at least as wide as the cutter")
}

/// The laps inside the first one, outermost first; the last is on the centre line when no whole lap fits.
pub fn inner_rings(r: Rect) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    let mut offset = R + ALLOW + OVER;
    while ring(r, offset - OVER / 2.0 - 0.5).is_some() {
        match ring(r, offset) {
            Some(q) => out.push(q),
            None => {
                let middle = (r.1 - r.0).min(r.3 - r.2) / 2.0;
                out.extend(ring(r, middle));
                break;
            }
        }
        offset += OVER;
    }
    out
}

/// Flat pocket: ramped entry, 0.3 mm left for a last lap at full depth.
pub fn clear(nc: &mut Nc, r: Rect, depth: f64, top: f64) {
    let first = first_ring(r);
    nc.rapid_to(first[0]);
    nc.feed_z(-top + 1.0, PLUNGE);
    nc.feed_z(-top, PLUNGE);
    for (from, z) in levels(-top, -depth, STEP) {
        lap(nc, &first, Level::Ramp(from, z));
        lap(nc, &first, Level::Flat(z));
        for q in inner_rings(r) {
            nc.feed_to(q[0], FEED);
            lap(nc, &q, Level::Flat(z));
        }
        nc.feed_to(first[0], FEED);
    }
    let wall = ring(r, R).expect("a pocket at least as wide as the cutter");
    nc.feed_to(wall[0], FEED);
    lap(nc, &wall, Level::Flat(-depth));
    nc.up();
}

/// The least depth of the cutter near a tab: flat for 6 mm to each side of the centre, then a ramp down.
pub fn over_tab(tab_z: f64, from_centre: f64) -> f64 {
    -tab_z - (from_centre - 6.0).max(0.0) * 0.35
}

/// Outside contour, climb. `tabs` are centres on the contour; the cutter never goes deeper than `tab_z` there.
pub fn outline(nc: &mut Nc, r: Rect, depth: f64, tabs: &[Point], tab_z: f64) {
    let path = |offset: f64| {
        let q = ring(r, -R - offset).expect("an outline is larger than its part");
        vec![q[0], q[3], q[2], q[1]]
    };
    let run = |nc: &mut Nc, points: &[Point], level: Level| {
        let centres = tabs_along(points, tabs);
        let split = !tabs.is_empty() || matches!(level, Level::Ramp(..));
        lap_with(nc, points, split, |s, total| {
            centres.iter().fold(level.z(s, total), |z, c| {
                let away = (s - c).abs();
                z.max(over_tab(tab_z, away.min(total - away)))
            })
        });
    };
    let rough = path(ALLOW);
    nc.rapid_to(rough[0]);
    nc.feed_z(0.0, PLUNGE);
    for (from, z) in levels(0.0, -depth, STEP) {
        run(nc, &rough, Level::Ramp(from, z));
    }
    run(nc, &rough, Level::Flat(-depth));
    let wall = path(0.0);
    nc.feed_to(wall[0], FEED);
    run(nc, &wall, Level::Flat(-depth));
    nc.up();
}

/// Distances along a closed path to the tabs that lie within 5 mm of it.
fn tabs_along(points: &[Point], tabs: &[Point]) -> Vec<f64> {
    let mut out = Vec::new();
    let mut along = 0.0;
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let d = dist(a, b);
        for t in tabs {
            let on = ((t.0 - a.0) * (b.0 - a.0) + (t.1 - a.1) * (b.1 - a.1)) / d;
            let off = ((t.0 - a.0) * (b.1 - a.1) - (t.1 - a.1) * (b.0 - a.0)).abs() / d;
            if off < 5.0 && 0.0 <= on && on <= d {
                out.push(along + on);
            }
        }
        along += d;
    }
    assert_eq!(out.len(), tabs.len(), "each tab must lie on one side of the outline");
    out
}

/// Round hole as a helix of 0.5 mm per turn, with one more turn at the bottom.
pub fn bore(nc: &mut Nc, centre: Point, diameter: f64, depth: f64) {
    const PER_TURN: usize = 24;
    let a = diameter / 2.0 - R;
    nc.rapid_to((centre.0 + a, centre.1));
    nc.feed_z(0.0, PLUNGE);
    let turns = (depth / 0.5).ceil() as usize;
    for k in 1..=PER_TURN * (turns + 1) {
        let w = 2.0 * PI * k as f64 / PER_TURN as f64;
        let z = -depth.min(0.5 * k as f64 / PER_TURN as f64);
        nc.cut_to((centre.0 + a * w.cos(), centre.1 + a * w.sin()), z, BORE_FEED);
    }
    nc.feed_to(centre, BORE_FEED);
    nc.up();
}

pub fn fixture(shop: &Shop) -> String {
    let notes = ["MDF OR PLYWOOD 440 X 200, AT LEAST 18 THICK", "X0 Y0 LOWER LEFT CORNER, Z0 PLATE TOP"];
    let mut n = Nc::new(shop.rpm, "1 FIXTURE PLATE", &notes);
    for c in shop.pins {
        n.say("PIN HOLE 8 X 10 DEEP");
        bore(&mut n, c, 8.0, 10.0);
    }
    n.say("STOP PIN HOLE 8 X 10 DEEP");
    bore(&mut n, (STAND_X + 168.0 + 4.0, STAND_Y - 15.0), 8.0, 10.0);
    n.say("SLOT FOR DAGPLATTA LIP 10.2 X 13.5 DEEP");
    (shop.clear)(&mut n, (22.0, 208.0, STAND_Y - 10.1, STAND_Y + 0.1), 13.5, 0.0);
    n.text()
}

pub fn groove(shop: &Shop) -> String {
    let notes = [
        "LIP IN FIXTURE SLOT, END AGAINST STOP PIN, CLAMP BLOCKS ON BOTH FACES",
        "KEEP G54 X Y, Z0 TOP EDGE OF PART, 46 ABOVE FIXTURE PLATE",
    ];
    let mut n = Nc::new(shop.rpm, "4 DAGPLATTA GROOVE, PART STANDING", &notes);
    n.say("GROOVE 7.1 X 11.5 DEEP");
    (shop.clear)(&mut n, (STAND_X + 37.5, STAND_X + 172.0, STAND_Y - 13.6, STAND_Y - 6.5), 11.5, 0.0);
    n.text()
}

/// Cell of the simulation in mm.
pub const CELL: f64 = 0.25;

/// The stock after a program, as cut heights at or below 0.
pub struct Cut {
    pub ny: usize,
    /// By X, then Y.
    pub height: Vec<f64>,
    /// Program lines, from 1, whose rapid goes through stock.
    pub bad: Vec<usize>,
}

impl Cut {
    fn deepest(&self) -> String {
        repr_float(self.height.iter().copied().fold(f64::INFINITY, f64::min))
    }

    /// `deepest ... rapids in stock [...]` with the first five lines, as each script ends its report.
    pub fn report(&self, separator: &str) -> String {
        let lines: Vec<String> = self.bad.iter().take(5).map(usize::to_string).collect();
        format!("deepest {}{separator}rapids in stock [{}]", self.deepest(), lines.join(", "))
    }
}

/// The straight moves of an NC text: line number from 1, rapid, feed if given, start and end.
struct Move {
    line: usize,
    rapid: bool,
    feed: Option<f64>,
    from: [f64; 3],
    to: [f64; 3],
}

fn moves(nc: &str) -> Vec<Move> {
    let mut out = Vec::new();
    let mut at = [0.0, 0.0, SAFE];
    for (i, line) in nc.lines().enumerate() {
        let mut words = line.split_whitespace();
        let rapid = match words.next() {
            Some("G0") => true,
            Some("G1") => false,
            _ => continue,
        };
        let (from, mut feed) = (at, None);
        for word in words {
            let v: f64 = word[1..].parse().expect("the writer above only writes numbers");
            match &word[..1] {
                "X" => at[0] = v,
                "Y" => at[1] = v,
                "Z" => at[2] = v,
                _ => feed = Some(v),
            }
        }
        out.push(Move { line: i + 1, rapid, feed, from, to: at });
    }
    out
}

/// Independent readback of the NC text on a stock of `size` with its corner at X0 Y0.
pub fn simulate(nc: &str, size: (f64, f64)) -> Cut {
    let (nx, ny) = ((size.0 / CELL) as usize, (size.1 / CELL) as usize);
    let mut height = vec![0.0; nx * ny];
    let mut bad = Vec::new();
    let reach = (R / CELL) as i64 + 1;
    let cells = |v: f64, n: usize| {
        let c = (v / CELL).round_ties_even() as i64;
        (c - reach).clamp(0, n as i64) as usize..(c + reach + 1).clamp(0, n as i64) as usize
    };
    for m in moves(nc) {
        let (p, q) = (m.from, m.to);
        let across = (dist((p[0], p[1]), (q[0], q[1])) / 0.2).ceil();
        let n = across.max(((p[2] - q[2]).abs() / 0.5).ceil()).max(1.0);
        let mut hit = false;
        for i in 0..=n as usize {
            let [x, y, z] = std::array::from_fn(|j| p[j] + (q[j] - p[j]) * i as f64 / n);
            if z >= 0.0 {
                continue;
            }
            for ix in cells(x, nx) {
                let dx = (ix as f64 + 0.5) * CELL - x;
                for iy in cells(y, ny) {
                    let dy = (iy as f64 + 0.5) * CELL - y;
                    if dx * dx + dy * dy <= R * R {
                        let cell = &mut height[ix * ny + iy];
                        hit |= m.rapid && *cell > z + 1e-6;
                        *cell = cell.min(z);
                    }
                }
            }
        }
        if hit {
            bad.push(m.line);
        }
    }
    Cut { ny, height, bad }
}

/// Machining time with rapids at 5000 mm/min.
fn minutes(nc: &str) -> f64 {
    moves(nc).iter().fold(0.0, |t, m| t + dist_n(m.from, m.to) / m.feed.unwrap_or(5000.0))
}

/// One program of a list.
pub struct Job {
    pub key: &'static str,
    pub program: fn() -> String,
    pub material: &'static str,
    /// Box x0, y0, z0, x1, y1, z1 of the stock.
    pub stock: Value,
    /// The part of the stock that is simulated.
    pub size: (f64, f64),
}

/// The jobs named in `args`, in that order, or all of them.
pub fn pick<'a>(jobs: &'a [Job], args: &[String]) -> Res<Vec<&'a Job>> {
    if args.is_empty() {
        return Ok(jobs.iter().collect());
    }
    let find = |key: &String| jobs.iter().find(|j| j.key == key).ok_or_else(|| PyError::new(Kind::Key, key));
    args.iter().map(find).collect()
}

/// NC and job file of each program and one printed line. `brief` starts the brief; `digits` are those of the minutes.
pub fn write_jobs(jobs: &[&Job], brief: &str, digits: usize) -> (Files, Vec<String>) {
    let (mut files, mut lines) = (Files::new(), Vec::new());
    for job in jobs {
        let key = job.key;
        let text = (job.program)();
        let time = match digits {
            0 => format!("{:.0}", minutes(&text)),
            _ => repr_float(round(minutes(&text), digits)),
        };
        let cut = simulate(&text, job.size);
        lines.push(format!("{key} {} lines, about {time} min, {}", text.lines().count(), cut.report(" ")));
        let record = json!({
            "brief": format!("{brief} {key}"),
            "material": job.material,
            "stock": job.stock,
            "source": text,
            "tool": {
                "name": "CMT 191.060.11 6 mm spiral Z2",
                "diameter": 6,
                "flute": 27,
                "stickout": null,
                "holder": null,
                "rpm_limit": null,
                "center_cut": null,
            },
        });
        files.push((format!("{key}.nc"), text.into_bytes()));
        files.push((format!("{key}.job.json"), dumps(&record).into_bytes()));
    }
    (files, lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_next_to_a_tie_round_as_in_python_and_numpy() {
        assert_eq!((thousandths(103.7375), numpy_thousandths(103.7375)), (103.737, 103.738));
        assert_eq!((thousandths(104.9875), numpy_thousandths(104.9875)), (104.987, 104.988));
    }

    /// The absence of rapids in stock means nothing unless the simulation can find one.
    #[test]
    fn a_rapid_through_stock_is_found() {
        let cut = simulate("(X)\nG0 X10 Y10\nG1 Z-2 F250\nG1 X20 F1000\nG0 X10\nG0 X10 Y30\nG0 Z10\n", (40.0, 40.0));
        assert_eq!(cut.bad, [6]);
        assert_eq!(cut.report("; "), "deepest -2.0; rapids in stock [6]");
        assert_eq!(simulate("G0 X10 Y10\nG0 Z-1\n", (40.0, 40.0)).bad, [2]);
    }
}
