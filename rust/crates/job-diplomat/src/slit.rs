//! One POM-C wear part around the opening + plywood upper board.
//!
//! Assembled CAD coordinates as in `edges`. NC: X = 30 + w, Y = C - z, Z = -x (front). Back: strip turned about Y80,
//! Y = 160 - Yfront.
use crate::edges::{
    dag_chamfer, dag_edge, dag_slope, fals_chamfer, fals_edge, fals_slope, terraces, trench, Place, Tabs, NO_TABS,
};
use crate::math::Point;
use crate::shared::{bore, clear, write_jobs, Job, Nc, Numpy, Rect, SHOP};
use crate::Files;
use serde_json::json;

const PINS: [Point; 2] = [(12.0, 80.0), (186.0, 80.0)];
const X0: f64 = 30.0;
const W: f64 = 138.0;
/// POM: Y = 122.5 - z, height 85, full thickness up to z 65.
const C_POM: f64 = 122.5;
const POM_HEIGHT: f64 = 85.0;
const SHOULDER: f64 = 65.0;
/// Plywood: Y = 196.5 - z for z 65-168, thickness 18 assumed.
const C_PLY: f64 = 196.5;
const GAP: f64 = 0.2;

/// Place of a board: Y = c - z, mirrored when its back is up.
#[derive(Clone, Copy)]
struct Board {
    c: f64,
    back: bool,
}

impl Board {
    fn y(self, z: f64) -> f64 {
        if self.back { 160.0 - (self.c - z) } else { self.c - z }
    }

    fn rect(self, w0: f64, w1: f64, z0: f64, z1: f64) -> Rect {
        let (a, b) = (self.y(z0), self.y(z1));
        (X0 + w0, X0 + w1, a.min(b), a.max(b))
    }
}

impl Place for Board {
    fn path(&self, points: &[Point]) -> Vec<Point> {
        points.iter().map(|&(w, z)| (X0 + w, self.y(z))).collect()
    }

    fn numpy(&self, (w, z): Numpy) -> Numpy {
        (w, z)
    }
}

/// The whole edge at tool offset `d` <= 0, with toes trimmed square at z = 0.
fn opening(d: f64) -> Vec<Point> {
    let mut path = fals_edge(d, 90.0);
    path.extend(dag_edge(d, 95.0));
    path
}

fn cut_opening(nc: &mut Nc, at: Board, depth: f64) {
    nc.say("OPENING");
    let path = |d: f64| at.path(&opening(d));
    trench(nc, &[path(-2.0), path(-0.3)], &path(0.0), depth, NO_TABS);
}

fn pin_holes(nc: &mut Nc, name: &str, depth: f64) {
    for c in PINS {
        nc.say(name);
        bore(nc, c, 8.0, depth);
    }
}

fn pocket(nc: &mut Nc, name: &str, r: Rect, depth: f64) {
    nc.say(name);
    clear(nc, r, depth, 0.0);
}

fn fixture() -> String {
    let notes = ["FLAT BOARD AT LEAST 200 X 160 X 18", "X0 Y0 LOWER LEFT CORNER, Z0 BOARD TOP"];
    let mut n = Nc::new(SHOP.rpm, "SLIT 1 FIXTURE PLATE", &notes);
    pin_holes(&mut n, "PIN HOLE 8 X 10 DEEP", 10.0);
    n.text()
}

fn pom_front() -> String {
    let notes = ["POM-C 20 MM STRIP 120 WIDE, LONG EDGE AT Y20, END AT X0", "KEEP G54 X Y FROM PROGRAM 1, Z0 STRIP TOP"];
    let mut n = Nc::new(SHOP.rpm, "SLIT 2 POM FRONT", &notes);
    let at = Board { c: C_POM, back: false };
    pin_holes(&mut n, "PIN HOLE THROUGH INTO FIXTURE HOLE", 21.0);
    n.say("SLOPE, FALS SIDE");
    terraces(&mut n, fals_slope(76.0), at);
    n.say("SLOPE, DAGPLATTA SIDE");
    terraces(&mut n, dag_slope(78.0), at);
    cut_opening(&mut n, at, 12.0);
    let outline = |a: f64| {
        at.path(&[
            (24.0, -3.0 - a),
            (-3.0 - a, -3.0 - a),
            (-3.0 - a, POM_HEIGHT + 3.0 + a),
            (W + 3.0 + a, POM_HEIGHT + 3.0 + a),
            (W + 3.0 + a, -3.0 - a),
            (121.0, -3.0 - a),
        ])
    };
    n.say("OUTLINE WITH TABS");
    let tabs = at.path(&[(-3.0, 45.0), (W + 3.0, 45.0), (40.0, POM_HEIGHT + 3.0), (98.0, POM_HEIGHT + 3.0)]);
    trench(&mut n, &[outline(0.3)], &outline(0.0), 12.0, Tabs { centres: &tabs, z: 7.5 });
    n.text()
}

fn pom_back() -> String {
    let notes = ["TURN STRIP ABOUT ITS LONG AXIS ONTO THE TWO PINS", "KEEP G54 X Y, Z0 = 20.000 ABOVE FIXTURE BOARD"];
    let mut n = Nc::new(SHOP.rpm, "SLIT 3 POM BACK", &notes);
    let at = Board { c: C_POM, back: true };
    pocket(&mut n, "LAP FOR PLYWOOD", at.rect(-4.0, W + 4.0, SHOULDER, POM_HEIGHT + 4.0), 10.0);
    pocket(&mut n, "SIDE LIP, FALS", at.rect(-4.0, 17.0, -4.0, SHOULDER + 4.0), 10.0);
    pocket(&mut n, "SIDE LIP, DAGPLATTA", at.rect(125.0, W + 4.0, -4.0, SHOULDER + 4.0), 10.0);
    n.say("BACK CHAMFER, FALS SIDE");
    terraces(&mut n, fals_chamfer(76.0), at);
    n.say("BACK CHAMFER, DAGPLATTA SIDE");
    terraces(&mut n, dag_chamfer(78.0), at);
    cut_opening(&mut n, at, 8.5);
    n.text()
}

/// Closed outline of the plywood board at distance `a` outside the finished one.
fn ply_outline(at: Board, a: f64) -> Vec<Point> {
    let bottom = 62.0 + GAP - a;
    at.path(&[
        (60.0, bottom),
        (-3.0 - a, bottom),
        (-3.0 - a, 171.0 + a),
        (W + 3.0 + a, 171.0 + a),
        (W + 3.0 + a, bottom),
        (60.0, bottom),
    ])
}

fn ply_front() -> String {
    let notes = ["PLYWOOD 18 MM, 200 X 160, CORNER AT X0 Y0", "KEEP G54 X Y FROM PROGRAM 1, Z0 BOARD TOP"];
    let mut n = Nc::new(SHOP.rpm, "SLIT 4 PLYWOOD FRONT", &notes);
    let at = Board { c: C_PLY, back: false };
    pin_holes(&mut n, "PIN HOLE THROUGH INTO FIXTURE HOLE", 19.0);
    pocket(&mut n, "LAP FOR POM", at.rect(-4.0, W + 4.0, 61.0, POM_HEIGHT + GAP), 10.0);
    n.say("OUTLINE WITH TABS");
    let tabs = at.path(&[(-3.0, 125.0), (W + 3.0, 125.0), (40.0, 171.0), (98.0, 171.0)]);
    trench(&mut n, &[ply_outline(at, 0.3)], &ply_outline(at, 0.0), 10.0, Tabs { centres: &tabs, z: 7.0 });
    n.text()
}

fn ply_back() -> String {
    let notes = ["TURN BOARD ABOUT ITS LONG AXIS ONTO THE TWO PINS", "KEEP G54 X Y, Z0 = 18.000 ABOVE FIXTURE BOARD"];
    let mut n = Nc::new(SHOP.rpm, "SLIT 5 PLYWOOD BACK", &notes);
    let at = Board { c: C_PLY, back: true };
    pocket(&mut n, "SIDE LIP, FALS", at.rect(-4.0, 17.0, 61.0, 172.0), 8.0);
    pocket(&mut n, "SIDE LIP, DAGPLATTA", at.rect(125.0, W + 4.0, 61.0, 172.0), 8.0);
    n.say("OUTLINE, LEAVES TABS");
    trench(&mut n, &[ply_outline(at, 0.3)], &ply_outline(at, 0.0), 8.5, NO_TABS);
    n.text()
}

pub fn make() -> (Files, Vec<String>) {
    let board = json!([0, 0, -18, 200, 160, 0]);
    let strip = json!([0, 20, -20, 1000, 140, 0]);
    let size = (200.0, 160.0);
    let jobs = [
        Job { key: "1-fixtur", program: fixture, material: "flat board, not chosen", stock: board.clone(), size },
        Job { key: "2-pom-framsida", program: pom_front, material: "POM-C natural", stock: strip.clone(), size },
        Job {
            key: "3-pom-baksida",
            program: pom_back,
            material: "POM-C natural, turned about Y80",
            stock: strip,
            size,
        },
        Job {
            key: "4-plywood-framsida",
            program: ply_front,
            material: "plywood 18 mm (assumed)",
            stock: board.clone(),
            size,
        },
        Job {
            key: "5-plywood-baksida",
            program: ply_back,
            material: "plywood 18 mm (assumed), turned about Y80",
            stock: board,
            size,
        },
    ];
    write_jobs(&jobs.iter().collect::<Vec<_>>(), "Diplomat slit", 0)
}
