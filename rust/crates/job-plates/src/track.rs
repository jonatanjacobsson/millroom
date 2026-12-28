//! Train track programs for the owner's 6 mm down-cut cutter. One face, one setup, no tool change.
//!
//!   1-passprov      100 x 100 plate with one peg and one socket: cut this first and try the fit
//!   2-forsta-ralsen one long straight, one large curve and one short straight, grooves on the top face
//!
//! The cutter enters on ramps, never straight down, because it is not confirmed as centre cutting. The last pass
//! leaves SKIN under the parts, so nothing cuts into the spoilboard. Feeds are a careful start, not measured
//! values for this cutter.
use crate::nc::{n, Nc, P2};
use crate::outline::{bbox, dims, offset_loop, rigid, Arc, Edge, Piece};
use millroom_py::{value, Res};
use serde_json::{json, Value};
use std::f64::consts::PI;

const D: f64 = 6.0;
const R: f64 = 3.0;
const FEED: u32 = 1000;
pub const SLOPE: f64 = 0.1;
/// Through the tab that is removed last.
const TAB_FEED: u32 = 500;
/// Stock left under the parts.
pub const SKIN: f64 = 0.3;
/// Tab height above the stock bottom, and flat width.
const TAB: f64 = 2.5;
const TAB_WIDTH: f64 = 8.0;
const MARGIN: f64 = 30.0;
const GAP: f64 = 16.0;
const GROOVE_STEP: f64 = 1.5;
const WARNING: &str = "MILLROOM TRAIN TRACK";

pub const PROGRAMS: [(&str, &[Piece]); 2] =
    [("1-passprov", &[Piece::Calib]), ("2-forsta-ralsen", &[Piece::Long, Piece::Short, Piece::CurveLarge])];

/// Depth per pass and ramp feed.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub step: f64,
    pub ramp: u32,
}

pub const CAREFUL: Pace = Pace { step: 2.0, ramp: 400 };

/// A program being written at a pace.
struct Mill {
    nc: Nc,
    pace: Pace,
}

pub struct Program {
    pub text: String,
    /// The smallest board in mm, rounded up to 5.
    pub board: (i64, i64),
    pub placed: Placed,
    /// Number of tabs by piece.
    pub tabs: Vec<(Piece, usize)>,
}

pub fn job(source: &str, board: (i64, i64), thickness: f64) -> Value {
    json!({
        "brief": "Tågräls, 6 mm downcut", "material": "Wood board, kind not given", "source": source,
        "stock": [0, 0, -thickness, board.0, board.1, 0], "fixtures": [],
        "tool": {"name": "6 mm downcut, model not given", "diameter": D, "flute": null, "shank": 6, "stickout": null,
                 "holder": 25, "rpm_limit": null, "center_cut": false},
    })
}

/// Each piece and how far its outline is moved.
pub type Placed = Vec<(Piece, P2)>;

/// Pieces stacked along Y, each in its own row, and the smallest board.
fn nest(pieces: &[Piece]) -> Res<(Placed, (i64, i64))> {
    let d = dims()?;
    let (mut y, mut width, mut placed) = (MARGIN, 0.0_f64, vec![]);
    for &piece in pieces {
        let b = bbox(&piece.edges(&d)?);
        placed.push((piece, (MARGIN - b.0, y - b.1)));
        width = width.max(b.2 - b.0);
        y += b.3 - b.1 + GAP;
    }
    let up = |v: f64| (v / 5.0).ceil() as i64 * 5;
    Ok((placed, (up(width + 2.0 * MARGIN), up(y - GAP + MARGIN))))
}

/// Even passes down to depth, none deeper than step.
fn levels(depth: f64, step: f64) -> Vec<f64> {
    let k = (depth / step - 1e-9).ceil() as i64;
    (1..=k).map(|i| -depth * i as f64 / k as f64).collect()
}

/// Edges end to end, cut with a Z that is linear between breakpoints along the path.
struct Path {
    edges: Vec<Edge>,
    starts: Vec<f64>,
    total: f64,
    feed: u32,
}

impl Path {
    fn new(edges: Vec<Edge>, feed: u32) -> Path {
        let (mut starts, mut total) = (vec![0.0], 0.0);
        for e in &edges {
            total += e.length();
            starts.push(total);
        }
        Path { edges, starts, total, feed }
    }

    /// A closed loop that starts on the edge with the highest score, the first of equals.
    fn closed(mut edges: Vec<Edge>, feed: u32, score: impl Fn(&Edge) -> f64) -> Path {
        let mut best = 0;
        for i in 1..edges.len() {
            if score(&edges[i]) > score(&edges[best]) {
                best = i;
            }
        }
        edges.rotate_left(best);
        Path::new(edges, feed)
    }

    /// The edge at path length s.
    fn edge_at(&self, s: f64) -> usize {
        self.starts.partition_point(|x| *x <= s).saturating_sub(1).min(self.edges.len() - 1)
    }

    /// The point at path length s, on the edge that holds `near`.
    fn point(&self, near: f64, s: f64) -> P2 {
        let i = self.edge_at(near);
        self.edges[i].point(s - self.starts[i])
    }
}

impl Mill {
    fn new(title: &str, notes: &[String], pace: Pace) -> Mill {
        let mut nc = Nc::new(title, WARNING, notes);
        nc.start();
        Mill { nc, pace }
    }

    /// From path length a to b while Z goes z0 to z1. Without a feed: the ramp feed down, else that of the path.
    fn cut(&mut self, path: &Path, (a, b): (f64, f64), (z0, z1): (f64, f64), feed: Option<u32>) {
        let mut stops = vec![a];
        stops.extend(path.starts.iter().filter(|s| a + 1e-6 < **s && **s < b - 1e-6));
        stops.push(b);
        let feed = feed.unwrap_or(if z1 >= z0 - 1e-9 { path.feed } else { self.pace.ramp });
        for w in stops.windows(2) {
            let (s, t) = (w[0], w[1]);
            let i = path.edge_at((s + t) / 2.0);
            let e = path.edges[i].sub(s - path.starts[i], t - path.starts[i]);
            let z = z0 + (z1 - z0) * (t - a) / (b - a);
            let mut words = format!("X{} Y{}", n(e.p1.0), n(e.p1.1));
            if (z1 - z0).abs() > 1e-9 {
                words += &format!(" Z{}", n(z));
            }
            let code = match e.arc {
                None => "G1",
                Some(Arc { c, sw, .. }) => {
                    words += &format!(" I{} J{}", n(c.0 - e.p0.0), n(c.1 - e.p0.1));
                    if sw > 0.0 { "G3" } else { "G2" }
                }
            };
            self.nc.raw(format!("{code} {words} F{feed}"));
        }
    }

    /// Down to an already planed surface: there and back along the first straight, never straight down.
    fn descend(&mut self, path: &Path, top: f64) {
        self.nc.touch(self.pace.ramp);
        if top < 0.0 {
            let run = -top / SLOPE / 2.0;
            self.cut(path, (0.0, run), (0.0, top / 2.0), None);
            let (x, y) = path.edges[0].p0;
            self.nc.line_z(x, y, top, self.pace.ramp);
        }
    }

    /// One cutter wide, there and back: ramp down along the groove, then clean the ramp on the way back.
    fn groove(&mut self, e: &Edge, depth: f64, top: f64, feed: u32) {
        let ways = [Path::new(vec![*e], feed), Path::new(vec![e.reversed()], feed)];
        self.nc.go(e.p0.0, e.p0.1);
        self.descend(&ways[0], top);
        let mut z = top;
        let passes = levels(depth, GROOVE_STEP);
        for (i, v) in passes.iter().enumerate() {
            let (path, z1) = (&ways[i % 2], top + v);
            let ramp = (z - z1) / SLOPE;
            self.cut(path, (0.0, ramp), (z, z1), None);
            self.cut(path, (ramp, path.total), (z1, z1), None);
            z = z1;
        }
        let last = &ways[passes.len() % 2];
        self.cut(last, (0.0, last.total), (z, z), None);
        self.nc.up();
    }

    /// Helix that clears the middle of a socket, with one level lap at the end.
    fn island(&mut self, c: P2, depth: f64) {
        let r = 2.0;
        self.nc.go(c.0 + r, c.1);
        self.nc.touch(self.pace.ramp);
        for z in levels(depth, 2.0 * PI * r * SLOPE).into_iter().chain([-depth]) {
            self.nc.raw(format!("G2 X{} Y{} Z{} I{} J0 F{}", n(c.0 + r), n(c.1), n(z), n(-r), self.pace.ramp));
        }
        self.nc.up();
    }

    /// Outline down to SKIN over the bottom, with tabs. Returns the number of tabs.
    fn contour(&mut self, edges: Vec<Edge>, thickness: f64) -> usize {
        // starts on the longest straight
        let path = Path::closed(edges, FEED, |e| if e.arc.is_none() { e.length() } else { e.length() - 1e3 });
        let (top, marks) = (-(thickness - TAB), tabs(&path, self.pace.step));
        let start = path.edges[0].p0;
        self.nc.go(start.0, start.1);
        self.nc.touch(self.pace.ramp);
        let mut z = 0.0;
        for z1 in levels(thickness - SKIN, self.pace.step) {
            let mut s = (z - z1) / SLOPE;
            self.cut(&path, (0.0, s), (z, z1), None);
            if z1 < top - 1e-9 {
                let down = (top - z1) / SLOPE;
                for &t in &marks {
                    self.cut(&path, (s, t), (z1, z1), None);
                    self.lift(top);
                    self.cut(&path, (t, t + TAB_WIDTH), (top, top), None);
                    self.cut(&path, (t + TAB_WIDTH, t + TAB_WIDTH + down), (top, z1), None);
                    s = t + TAB_WIDTH + down;
                }
            }
            self.cut(&path, (s, path.total), (z1, z1), None);
            z = z1;
        }
        self.cut(&path, (0.0, self.pace.step / SLOPE), (z, z), None); // the ramp of the last pass
        self.nc.up();
        marks.len()
    }

    /// Straight up to the top of a tab.
    fn lift(&mut self, z: f64) {
        self.nc.raw(format!("G1 Z{} F{}", n(z), self.pace.ramp));
    }

    /// Contour with square tabs: straight up, across, down on a ramp past the tab and back to clean the ramp.
    /// Returns the number of tabs left when the first has been cut away.
    fn outline(&mut self, edges: Vec<Edge>, start_z: f64, deepest: f64, feed: u32, tabs: &SmallTabs) -> Res<usize> {
        let path = Path::closed(edges, feed, |e| if e.arc.is_none() { e.length() } else { 0.0 });
        let (flat, top) = (tabs.width + D, tabs.top);
        let marks = tabs.starts(&path);
        let Some(&first) = marks.first() else { return value("no straight side is long enough for a tab") };
        let start = path.edges[0].p0;
        self.nc.go(start.0, start.1);
        self.descend(&path, start_z);
        let mut z = start_z;
        for v in levels(-deepest + start_z, self.pace.step) {
            let z1 = start_z + v;
            let mut s = (z - z1) / SLOPE;
            self.cut(&path, (0.0, s), (z, z1), None);
            if z1 < top - 1e-9 {
                for &t in &marks {
                    self.cut(&path, (s, t), (z1, z1), None);
                    self.lift(top);
                    self.cut(&path, (t, t + flat), (top, top), None);
                    let down = (top - z1) / SLOPE;
                    self.cut(&path, (t + flat, t + flat + down), (top, z1), None);
                    let (x, y) = path.point(t, t + flat);
                    self.nc.line(x, y, feed);
                    s = t + flat;
                }
            }
            self.cut(&path, (s, path.total), (z1, z1), None);
            z = z1;
        }
        let ramp = self.pace.step / SLOPE;
        self.cut(&path, (0.0, ramp), (z, z), None);
        self.nc.note("remove the tab on this side - the other one holds the part");
        self.cut(&path, (ramp, first - 2.0), (z, z), None);
        self.cut(&path, (first - 2.0, first + flat + 2.0), (z, z), Some(TAB_FEED));
        self.nc.up();
        Ok(marks.len() - 1)
    }

    /// Lower the rectangle x0, y0, x1, y1 (cut edges) by depth: rows along Y, then once round the edge.
    fn face(&mut self, area: [f64; 4], depth: f64, feed: u32) {
        let [x0, y0, x1, y1] = [area[0] + R, area[1] + R, area[2] - R, area[3] - R];
        let rows = ((x1 - x0) / 4.6).ceil() as u32;
        self.nc.go(x0, y0);
        self.nc.touch(self.pace.ramp);
        let mut z = 0.0;
        for z1 in levels(depth, self.pace.step) {
            self.nc.line_z(x0, y0 + (z - z1) / SLOPE, z1, self.pace.ramp);
            z = z1;
            for i in 0..=rows {
                let x = x0 + (x1 - x0) * i as f64 / rows as f64;
                if i > 0 {
                    self.nc.line(x, self.nc.at.1, feed);
                }
                self.nc.line(x, if i % 2 == 1 { y0 } else { y1 }, feed);
            }
            // the rows end in one of the two right corners; go round from there
            let round = [(x1, y1), (x1, y0), (x0, y0), (x0, y1), (x1, y1), (x1, y0), (x0, y0)];
            for (x, y) in round.into_iter().skip(if self.nc.at.1 == y0 { 0 } else { 1 }) {
                self.nc.line(x, y, feed);
            }
        }
        self.nc.up();
    }
}

/// Tab starts on straights and large arcs, clear of the start ramp and of the corners.
fn tabs(path: &Path, step: f64) -> Vec<f64> {
    let foot = TAB_WIDTH + step * 1.6 / SLOPE; // flat part plus the ramp back down
    let mut out = vec![];
    for (i, e) in path.edges.iter().enumerate() {
        if e.arc.is_some_and(|a| a.r < 60.0) {
            continue;
        }
        let (mut a, b) = (path.starts[i] + 4.0, path.starts[i + 1] - 4.0);
        if i == 0 {
            a += step / SLOPE;
        }
        let room = b - a;
        if room > 2.6 * foot + 20.0 {
            out.extend([a + room * 0.1, b - room * 0.1 - foot]);
        } else if room > foot {
            out.push(a + (room - foot) / 2.0);
        }
    }
    out
}

/// One tab in the middle of each long straight side.
struct SmallTabs {
    width: f64,
    /// Z of the top of the tabs.
    top: f64,
}

impl SmallTabs {
    /// Starts of the flats. A flat is one cutter longer than the tab, so the wood left standing is `width` wide.
    fn starts(&self, path: &Path) -> Vec<f64> {
        let long = path.edges.iter().zip(&path.starts).filter(|(e, _)| e.arc.is_none() && e.length() > 90.0);
        long.map(|(e, s)| s + (e.length() - self.width - D) / 2.0).collect()
    }
}

pub fn program(name: &str, pieces: &[Piece], thickness: f64) -> Res<Program> {
    if !thickness.is_finite() {
        return value("--thickness must be a finite number");
    }
    let d = dims()?;
    let (placed, board) = nest(pieces)?;
    let mut p = Mill::new(
        &format!("{} - 6 MM DOWNCUT", name.to_uppercase().replace('-', " ")),
        &[
            format!("BOARD AT LEAST {} X {} X {} MM", board.0, board.1, n(thickness)),
            "X0 Y0 FRONT LEFT CORNER - Z0 TOP OF THE BOARD".into(),
            "ROUTER DIAL 3.5 - NO TOOL CHANGE IN THE PROGRAM".into(),
            format!("LEAVES {} MM UNDER THE PARTS AND TABS OF {} MM", n(SKIN), n(TAB)),
        ],
        CAREFUL,
    );
    let label = |piece: Piece| piece.name().replace('_', " ");
    for &(piece, off) in &placed {
        p.nc.note(&format!("grooves {}", label(piece)));
        for e in piece.grooves(&d, off) {
            p.groove(&e, d.groove_depth, 0.0, FEED);
        }
    }
    let mut tabs = vec![];
    for &(piece, off) in &placed {
        p.nc.note(&format!("socket {}", label(piece)));
        p.island((d.socket_centre + off.0, off.1), thickness - SKIN);
        p.nc.note(&format!("outline {}", label(piece)));
        let path = offset_loop(&rigid(&piece.edges(&d)?, 0.0, off), R)?;
        tabs.push((piece, p.contour(path, thickness)));
    }
    Ok(Program { text: p.nc.stop(), board, placed, tabs })
}

/// One straight along Y on a board, planed down to a height. Sizes in mm.
#[derive(Clone, Copy, Debug)]
pub struct Single {
    pub piece: Piece,
    /// Where its cut starts in X.
    pub x_left: f64,
    pub board: (u32, u32),
    pub thickness: f64,
    pub height: f64,
    /// How far the outline goes under the board, and the diameter of the socket. Both are stated by the operator,
    /// and so is the size of the one tab on each long side.
    pub below: f64,
    pub hole: f64,
    pub tab_width: f64,
    pub tab_height: f64,
    pub feed: u32,
    /// Length of the opening, from the end of the track to where the round hole begins.
    pub throat: Option<f64>,
    pub pace: Pace,
}

pub struct SingleProgram {
    pub text: String,
    /// The cut area: x0, y0, x1, y1.
    pub area: [f64; 4],
    pub outline: Vec<Edge>,
    pub tabs: usize,
}

/// Has no command of its own, as in the Python: called from code with the operator's sizes.
pub fn single(s: &Single) -> Res<SingleProgram> {
    let mut d = dims()?;
    if s.hole <= d.socket_throat {
        return value("the socket hole must be wider than its opening");
    }
    d.socket_head = s.hole;
    if let Some(throat) = s.throat {
        let (r, half) = (s.hole / 2.0, d.socket_throat / 2.0);
        d.socket_centre = throat + (r * r - half * half).sqrt();
    }
    let deepest = -(s.thickness + s.below);
    let (drop, half) = (s.thickness - s.height, d.width / 2.0);
    let shape = s.piece.edges(&d)?;
    let b = bbox(&shape);
    let at = (s.x_left + D + half, millroom_py::round((s.board.1 as f64 - (b.2 - b.0)) / 2.0 - b.0, 1));
    let turned = |edges: &[Edge]| rigid(edges, PI / 2.0, at);
    let area = [s.x_left, at.1 + b.0 - D, s.x_left + 2.0 * (half + D), at.1 + b.2 + D];
    let mut p = Mill::new(
        &format!("TRACK {} {} MM HIGH - 6 MM DOWNCUT", s.piece.name().to_uppercase(), n(s.height)),
        &[
            format!("BOARD {} X {} X {} MM", s.board.0, s.board.1, n(s.thickness)),
            "X0 Y0 FRONT LEFT CORNER - Z0 TOP OF THE BOARD".into(),
            format!("CUTS X {} TO {} AND Y {} TO {}", n(area[0]), n(area[2]), n(area[1]), n(area[3])),
            format!("THE TIP MUST STICK OUT MORE THAN {} MM", n(-deepest)),
            "ROUTER DIAL 3.5 - NO TOOL CHANGE IN THE PROGRAM".into(),
            if s.below != 0.0 {
                format!("GOES {} MM UNDER THE BOARD - NEEDS WOOD BELOW IT", n(s.below))
            } else {
                "CUTS TO THE UNDERSIDE OF THE BOARD".into()
            },
            format!("TABS {} WIDE AND {} THICK - THE RIGHT ONE IS CUT AWAY LAST", n(s.tab_width), n(s.tab_height)),
        ],
        s.pace,
    );
    p.nc.note(&format!("plane {} mm", n(drop)));
    p.face(area, drop, s.feed);
    p.nc.note("grooves");
    for e in turned(&s.piece.grooves(&d, (0.0, 0.0))) {
        p.groove(&e, d.groove_depth, -drop, s.feed);
    }
    p.nc.note("socket");
    p.island((at.0, at.1 + d.socket_centre), -deepest);
    p.nc.note("outline");
    let outline = turned(&shape);
    let small = SmallTabs { width: s.tab_width, top: -(s.thickness - s.tab_height) };
    let tabs = p.outline(offset_loop(&outline, R)?, -drop, deepest, s.feed, &small)?;
    Ok(SingleProgram { text: p.nc.stop(), area, outline, tabs })
}
