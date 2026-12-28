//! The scraper wall in two POM-C halves with tongue and groove.
//!
//! NC: X = part + z, Y = part + w. Back: strip turned about Y60. The fixture and groove programs come unchanged from
//! `job`.
use crate::edges::{
    dag_chamfer, dag_edge, dag_slope, fals_chamfer, fals_edge, fals_slope, terraces, trench, Place, Tabs,
};
use crate::math::{arc, Point, PI};
use crate::shared::{
    bore, clear, fixture, groove, lap, levels, pick, write_jobs, Job, Level, Nc, Numpy, Rect, ALLOW, FEED, PLUNGE, R, SHOP,
    STEP,
};
use crate::Files;
use millroom_py::Res;
use serde_json::json;

/// Place of a half on the strip; `w0` is its w at `oy`.
#[derive(Clone, Copy)]
pub struct Half {
    pub ox: f64,
    pub oy: f64,
    pub w0: f64,
    pub back: bool,
}

impl Half {
    fn y(self, w: f64) -> f64 {
        let y = self.oy + w - self.w0;
        if self.back { 120.0 - y } else { y }
    }

    pub fn point(self, (w, z): Point) -> Point {
        (self.ox + z, self.y(w))
    }

    /// Rectangle from two w and two z.
    pub fn rect(self, a: f64, b: f64, z0: f64, z1: f64) -> Rect {
        let (a, b) = (self.y(a), self.y(b));
        (self.ox + z0, self.ox + z1, a.min(b), a.max(b))
    }
}

impl Place for Half {
    fn path(&self, points: &[Point]) -> Vec<Point> {
        points.iter().map(|&p| self.point(p)).collect()
    }

    fn numpy(&self, (w, z): Numpy) -> Numpy {
        (z, w)
    }
}

/// Where the edge of each half ends, inside the opening of the other one.
pub const FALS_END: f64 = 96.0;
pub const DAG_START: f64 = 73.0;

/// Outline at distance `a` outside the finished one, from the opening round to the joint.
pub fn fals_outline(a: f64) -> Vec<Point> {
    vec![
        (24.0, -3.0 - a),
        (-3.0 - a, -3.0 - a),
        (-3.0 - a, 171.0 + a),
        (93.0 + a, 171.0 + a),
        (93.0 + a, 36.0),
    ]
}

pub fn dag_outline(a: f64) -> Vec<Point> {
    vec![
        (121.0, -3.0 - a),
        (141.0 + a, -3.0 - a),
        (141.0 + a, 171.0 + a),
        (76.0 - a, 171.0 + a),
        (76.0 - a, 36.0),
    ]
}

const FALS_TABS: [Point; 4] = [(-3.0, 60.0), (-3.0, 130.0), (30.0, 171.0), (62.0, 171.0)];
const DAG_TABS: [Point; 4] = [(141.0, 60.0), (141.0, 130.0), (92.0, 171.0), (116.0, 171.0)];
const TAB_Z: f64 = 7.5;

/// Pull holes, centred on each visible half.
pub const FALS_HOLE: Point = (39.5, 140.0);
pub const DAG_HOLE: Point = (108.5, 140.0);
pub const HOLE_DIAMETER: f64 = 25.0;

/// Round pocket without a loose core: ramped centre circle, rings outwards, one full-depth finish lap.
fn hole(nc: &mut Nc, c: Point, diameter: f64, depth: f64) {
    let circle = |a: f64| {
        let mut points = arc(c, a, 0.0, 2.0 * PI, 73);
        points.pop();
        points
    };
    let right = |a: f64| (c.0 + a, c.1);
    let end = diameter / 2.0 - R;
    nc.rapid_to(right(2.5));
    nc.feed_z(1.0, PLUNGE);
    nc.feed_z(0.0, PLUNGE);
    for (from, z) in levels(0.0, -depth, STEP) {
        nc.feed_to(right(2.5), FEED);
        lap(nc, &circle(2.5), Level::Ramp(from, z));
        for a in [2.5, 4.9, 7.2, end - ALLOW] {
            nc.feed_to(right(a), FEED);
            lap(nc, &circle(a), Level::Flat(z));
        }
    }
    nc.feed_to(right(end), FEED);
    lap(nc, &circle(end), Level::Flat(-depth));
    nc.feed_to(c, FEED);
    nc.up();
}

fn pocket(nc: &mut Nc, name: &str, r: Rect, depth: f64) {
    nc.say(name);
    clear(nc, r, depth, 0.0);
}

fn side(back: bool) -> String {
    let fals = Half { ox: 30.0, oy: 15.0, w0: 0.0, back };
    let dag = Half { ox: 222.0, oy: 30.0, w0: 79.0, back };
    let mut n;
    if back {
        let notes =
            ["TURN STRIP ABOUT ITS LONG AXIS ONTO THE TWO PINS", "KEEP G54 X Y, Z0 = 20.000 ABOVE FIXTURE PLATE"];
        n = Nc::new(SHOP.rpm, "SPLIT 3 BACK SIDE UP", &notes);
        pocket(&mut n, "SIDE LIP, FALS HALF", fals.rect(-4.0, 17.0, -4.0, 172.0), 10.0);
        pocket(&mut n, "SIDE LIP, DAG HALF", dag.rect(125.0, 142.0, -4.0, 172.0), 10.0);
        n.say("BACK CHAMFER, FALS HALF");
        terraces(&mut n, fals_chamfer(FALS_END), fals);
        n.say("BACK CHAMFER, DAG HALF");
        terraces(&mut n, dag_chamfer(DAG_START), dag);
    } else {
        let notes = ["POM-C STRIP 1000 X 120 X 20 ON FIXTURE PLATE", "KEEP G54 X Y FROM PROGRAM 1, Z0 STRIP TOP"];
        n = Nc::new(SHOP.rpm, "SPLIT 2 FRONT UP", &notes);
        for c in SHOP.pins {
            n.say("PIN HOLE THROUGH INTO FIXTURE HOLE");
            bore(&mut n, c, 8.0, 21.0);
        }
        n.say("SLOPE, FALS HALF");
        terraces(&mut n, fals_slope(FALS_END), fals);
        n.say("SLOPE, DAG HALF");
        terraces(&mut n, dag_slope(DAG_START), dag);
    }
    pocket(&mut n, "TONGUE", fals.rect(79.0, 94.0, 37.5, 172.0), 6.5);
    let depth = if back { 8.5 } else { 12.0 };
    n.say("PULL HOLE 25 MM, FALS HALF");
    hole(&mut n, fals.point(FALS_HOLE), HOLE_DIAMETER, depth);
    n.say("PULL HOLE 25 MM, DAG HALF");
    hole(&mut n, dag.point(DAG_HOLE), HOLE_DIAMETER, depth);

    n.say("OPENING, FALS HALF");
    let edge = |d: f64| fals.path(&fals_edge(d, FALS_END));
    let no_tabs = Tabs { centres: &[], z: TAB_Z };
    trench(&mut n, &[edge(-2.0), edge(-0.3)], &edge(0.0), depth, no_tabs);
    n.say("OPENING, DAG HALF");
    let edge = |d: f64| dag.path(&dag_edge(d, DAG_START));
    trench(&mut n, &[edge(-2.0), edge(-0.3)], &edge(0.0), depth, no_tabs);

    // The tabs are made from the front; from the back the outline stops above them.
    let tabs = |half: Half, centres: &[Point]| if back { vec![] } else { half.path(centres) };
    n.say("OUTLINE, FALS HALF");
    let outline = |a: f64| fals.path(&fals_outline(a));
    let centres = tabs(fals, &FALS_TABS);
    trench(&mut n, &[outline(0.3)], &outline(0.0), depth, Tabs { centres: &centres, z: TAB_Z });
    n.say("OUTLINE, DAG HALF");
    let outline = |a: f64| dag.path(&dag_outline(a));
    let centres = tabs(dag, &DAG_TABS);
    trench(&mut n, &[outline(0.3)], &outline(0.0), depth, Tabs { centres: &centres, z: TAB_Z });
    n.text()
}

pub fn make(args: &[String]) -> Res<(Files, Vec<String>)> {
    let strip = json!([0, 0, -20, 1000, 120, 0]);
    let (plate_size, strip_size) = ((440.0, 200.0), (420.0, 120.0));
    let jobs = [
        Job {
            key: "1-fixtur",
            program: || fixture(&SHOP),
            material: "flat board, not chosen",
            stock: json!([0, 0, -18, 440, 200, 0]),
            size: plate_size,
        },
        Job {
            key: "2-framsida",
            program: || side(false),
            material: "POM-C natural",
            stock: strip.clone(),
            size: strip_size,
        },
        Job {
            key: "3-baksida",
            program: || side(true),
            material: "POM-C natural, turned about Y60",
            stock: strip,
            size: strip_size,
        },
        Job {
            key: "4-spar",
            program: || groove(&SHOP),
            material: "POM-C natural, dag half standing",
            stock: json!([71.5, 140, -59, 198, 160, 0]),
            size: plate_size,
        },
    ];
    Ok(write_jobs(&pick(&jobs, args)?, "Diplomat split", 0))
}
