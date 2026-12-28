//! The two POM-C halves plus a test coupon: the complete job list.
//!
//! Same finished geometry as `split`. Changed after reports/Fräsa POM på Onefinity.md: 12000 rpm, F1200, 8 mm wide
//! outline slot, climb finish on every wall, no idle return laps, tabs without steep ramps, 18 mm bridge between parts.
//! Speeds and feeds are SYNTHETIC starting values until the coupon has been cut.
use crate::edges::{dag_chamfer, dag_edge, dag_slope, fals_chamfer, fals_edge, fals_slope, Place, Steps};
use crate::math::{arc, dist, length, reversed, Point, PI};
use crate::shared::{
    bore, first_ring, fixture, groove, inner_rings, levels, pick, ring, write_jobs, Job, Level, Nc, Rect, Shop, ALLOW,
    PLUNGE, R, STEP,
};
use crate::split::{
    dag_outline, fals_outline, Half, DAG_HOLE, DAG_START, FALS_END, FALS_HOLE, HOLE_DIAMETER,
};
use crate::Files;
use millroom_py::{format_g, Res};
use serde_json::json;

const FEED: u32 = 1200;
const TAB_Z: f64 = 7.5;
/// Half length of the raised path, leaves 12 mm tabs.
const TAB: f64 = 9.0;
const FALS_TABS: [Point; 4] = [(-3.0, 60.0), (-3.0, 130.0), (22.0, 171.0), (68.0, 171.0)];
const DAG_TABS: [Point; 4] = [(141.0, 60.0), (141.0, 130.0), (88.0, 171.0), (126.0, 171.0)];

/// The fixture and groove programs use the new pocket path, speed and pins.
const SHOP: Shop = Shop { rpm: 12000, pins: [(12.0, 60.0), (418.0, 60.0)], clear };

fn run(nc: &mut Nc, path: &[Point], level: Level) {
    let total = length(path);
    let mut along = 0.0;
    for side in path.windows(2) {
        along += dist(side[0], side[1]);
        nc.cut_to(side[1], level.z(along, total), FEED);
    }
}

/// Rapid over `p`, then down to `z`; below the surface the first part goes through an open slot.
fn down(nc: &mut Nc, p: Point, z: f64) {
    nc.rapid_to(p);
    nc.feed_z((z + 1.0).min(1.0), if z < 0.0 { FEED } else { PLUNGE });
    nc.feed_z(z, PLUNGE);
}

/// True when the wall lies right of the travel direction (climb with a clockwise spindle).
fn climb(finish: &[Point], rough: &[Point]) -> bool {
    let mut longest = (finish[0], finish[1]);
    for side in finish.windows(2) {
        if dist(side[0], side[1]) > dist(longest.0, longest.1) {
            longest = (side[0], side[1]);
        }
    }
    let (a, b) = longest;
    let middle = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let mut nearest: Option<Point> = None;
    for side in rough.windows(2) {
        let (p, q) = (side[0], side[1]);
        let d = dist(p, q);
        if d < 1e-9 {
            continue;
        }
        let t = ((middle.0 - p.0) * (q.0 - p.0) + (middle.1 - p.1) * (q.1 - p.1)) / d / d;
        let t = t.clamp(0.0, 1.0);
        let c = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
        if nearest.is_none_or(|n| dist(middle, c) < dist(middle, n)) {
            nearest = Some(c);
        }
    }
    let n = nearest.expect("a rough path has a length");
    (b.0 - a.0) * (n.1 - middle.1) - (b.1 - a.1) * (n.0 - middle.0) > 0.0
}

/// The share of a side, from 0 to 1, that lies in the box of a tab.
fn in_tab(a: Point, b: Point, tab: Point) -> Option<(f64, f64)> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (a, b, t) in [(a.0, b.0, tab.0), (a.1, b.1, tab.1)] {
        let d = b - a;
        if d.abs() < 1e-9 {
            if (a - t).abs() >= TAB {
                return None;
            }
        } else {
            let (u, v) = ((t - TAB - a) / d, (t + TAB - a) / d);
            from = from.max(u.min(v));
            to = to.min(u.max(v));
        }
    }
    (from < to).then_some((from, to))
}

/// Pieces of an open path outside the tab boxes.
fn split(path: &[Point], tabs: &[Point]) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    let mut piece = vec![path[0]];
    for side in path.windows(2) {
        let (a, b) = (side[0], side[1]);
        let at = |u: f64| (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
        let mut cuts: Vec<_> = tabs.iter().filter_map(|&t| in_tab(a, b, t)).collect();
        cuts.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        for (from, to) in cuts {
            piece.push(at(from));
            out.push(std::mem::replace(&mut piece, vec![at(to)]));
        }
        piece.push(b);
    }
    out.push(piece);
    out
}

/// 8 mm slot: ramp along lane `a`, clean back, lane `b` once; the next level starts from the far end.
fn lanes(nc: &mut Nc, a: &[Point], b: &[Point], top: f64, bottom: f64, step: f64) {
    down(nc, a[0], top);
    let there = (a.to_vec(), b.to_vec());
    let back = (reversed(a), reversed(b));
    for (i, (from, z)) in levels(top, bottom, step).into_iter().enumerate() {
        let ((a, b), (a_back, _)) = if i % 2 == 0 { (&there, &back) } else { (&back, &there) };
        if nc.position() != Some(a[0]) {
            nc.feed_to(a[0], FEED);
        }
        run(nc, a, Level::Ramp(from, z));
        run(nc, a_back, Level::Flat(z));
        nc.feed_to(b[0], FEED);
        run(nc, b, Level::Flat(z));
    }
}

/// Slot along a wall with two lanes, then the wall itself as one climb cut at full depth. `path` gives the tool centre
/// at a distance from the wall. Below `TAB_Z` the slot is cut in pieces between the tabs.
fn slot(nc: &mut Nc, path: impl Fn(f64) -> Vec<Point>, depth: f64, tabs: &[Point]) {
    let (mut far, mut near, mut wall) = (path(2.0), path(ALLOW), path(0.0));
    if !climb(&wall, &near) {
        far.reverse();
        near.reverse();
        wall.reverse();
    }
    let whole = if tabs.is_empty() { depth } else { depth.min(TAB_Z) };
    lanes(nc, &far, &near, 0.0, -whole, STEP);
    let (far, near, wall) = (split(&far, tabs), split(&near, tabs), split(&wall, tabs));
    assert!([&far, &near, &wall].iter().all(|p| p.len() == tabs.len() + 1), "each tab must cut each lane once");
    if !tabs.is_empty() {
        for (a, b) in far.iter().zip(&near) {
            lanes(nc, a, b, -TAB_Z, -depth, STEP);
        }
    }
    nc.rapid_to(near[0][0]);
    nc.feed_z(if tabs.is_empty() { -depth + 1.0 } else { -TAB_Z }, FEED);
    for (i, (b, c)) in near.iter().zip(&wall).enumerate() {
        if nc.position() != Some(b[0]) {
            nc.feed_to(c[0], FEED);
            nc.feed_to(b[0], FEED);
        }
        nc.feed_z(-depth, FEED);
        nc.feed_to(c[0], FEED);
        run(nc, c, Level::Flat(-depth));
        if i + 1 < wall.len() {
            nc.feed_z(-TAB_Z, FEED);
        }
    }
    nc.up();
}

/// Flat pocket without the idle lap at each level.
fn clear(nc: &mut Nc, r: Rect, depth: f64, top: f64) {
    let lap = |nc: &mut Nc, corners: &[Point], level: Level| {
        let mut path = corners.to_vec();
        path.push(corners[0]);
        run(nc, &path, level);
    };
    let first = first_ring(r);
    down(nc, first[0], -top);
    for (from, z) in levels(-top, -depth, STEP) {
        lap(nc, &first, Level::Ramp(from, z));
        for q in inner_rings(r) {
            nc.feed_to(q[0], FEED);
            lap(nc, &q, Level::Flat(z));
        }
        nc.feed_to(first[0], FEED);
    }
    lap(nc, &first, Level::Flat(-depth));
    let wall = ring(r, R).expect("a pocket at least as wide as the cutter");
    nc.feed_to(wall[0], FEED);
    lap(nc, &wall, Level::Flat(-depth));
    nc.up();
}

/// Round pocket without a loose core: two ramped turns in the middle, rings outwards, one full-depth finish lap.
fn hole(nc: &mut Nc, c: Point, diameter: f64, depth: f64) {
    let circle = |a: f64| arc(c, a, 0.0, 2.0 * PI, 73);
    let right = |a: f64| (c.0 + a, c.1);
    let end = diameter / 2.0 - R;
    down(nc, right(2.5), 0.0);
    for (from, z) in levels(0.0, -depth, STEP) {
        let half = (from + z) / 2.0;
        run(nc, &circle(2.5), Level::Ramp(from, half));
        run(nc, &circle(2.5), Level::Ramp(half, z));
        if z == -depth {
            run(nc, &circle(2.5), Level::Flat(z));
        }
        for a in [4.9, 7.2, end - ALLOW] {
            nc.feed_to(right(a), FEED);
            run(nc, &circle(a), Level::Flat(z));
        }
        if z > -depth {
            nc.feed_to(right(2.5), FEED);
        }
    }
    nc.feed_to(right(end), FEED);
    run(nc, &circle(end), Level::Flat(-depth));
    nc.feed_to(c, FEED);
    nc.up();
}

/// Slope or chamfer as terraces; `flip` reverses the paths so that the front is climb cut too.
fn terraces(nc: &mut Nc, steps: Steps, half: Half, flip: bool) {
    for (path, depth) in steps {
        let mut path = half.traced(&path);
        if flip {
            path.reverse();
        }
        nc.rapid_to_rounded(path.points[0], path.numpy[0]);
        nc.feed_z(1.0, PLUNGE);
        nc.feed_z(0.0, PLUNGE);
        nc.feed_z(-depth, PLUNGE);
        for (&p, &numpy) in path.points.iter().zip(&path.numpy).skip(1) {
            nc.feed_to_rounded(p, numpy, FEED);
        }
        nc.feed_z(1.0, FEED);
    }
    nc.up();
}

fn pocket(nc: &mut Nc, name: &str, r: Rect, depth: f64) {
    nc.say(name);
    clear(nc, r, depth, 0.0);
}

fn side(back: bool) -> String {
    let fals = Half { ox: 30.0, oy: 15.0, w0: 0.0, back };
    let dag = Half { ox: 232.0, oy: 30.0, w0: 79.0, back };
    let mut n;
    if back {
        let notes =
            ["TURN STRIP ABOUT ITS LONG AXIS ONTO THE TWO PINS", "KEEP G54 X Y, Z0 = 20.000 ABOVE FIXTURE PLATE"];
        n = Nc::new(SHOP.rpm, "5 BACK SIDE UP", &notes);
        pocket(&mut n, "SIDE LIP, FALS HALF", fals.rect(-4.0, 17.0, -4.0, 172.0), 10.0);
        pocket(&mut n, "SIDE LIP, DAG HALF", dag.rect(125.0, 142.0, -4.0, 172.0), 10.0);
        n.say("BACK CHAMFER, FALS HALF");
        terraces(&mut n, fals_chamfer(FALS_END), fals, false);
        n.say("BACK CHAMFER, DAG HALF");
        terraces(&mut n, dag_chamfer(DAG_START), dag, false);
    } else {
        let notes = ["POM-C STRIP 1000 X 120 X 20 ON FIXTURE PLATE", "KEEP G54 X Y FROM PROGRAM 1, Z0 STRIP TOP"];
        n = Nc::new(SHOP.rpm, "4 FRONT UP", &notes);
        for c in SHOP.pins {
            n.say("PIN HOLE THROUGH INTO FIXTURE HOLE");
            bore(&mut n, c, 8.0, 22.5);
        }
        n.say("SLOPE, FALS HALF");
        terraces(&mut n, fals_slope(FALS_END), fals, true);
        n.say("SLOPE, DAG HALF");
        terraces(&mut n, dag_slope(DAG_START), dag, true);
    }
    pocket(&mut n, "TONGUE", fals.rect(79.0, 94.0, 37.5, 172.0), 6.5);
    let depth = if back { 8.5 } else { 12.0 };
    n.say("PULL HOLE 25 MM, FALS HALF");
    hole(&mut n, fals.point(FALS_HOLE), HOLE_DIAMETER, depth);
    n.say("PULL HOLE 25 MM, DAG HALF");
    hole(&mut n, dag.point(DAG_HOLE), HOLE_DIAMETER, depth);
    n.say("OPENING, FALS HALF");
    slot(&mut n, |a| fals.path(&fals_edge(-a, FALS_END)), depth, &[]);
    n.say("OPENING, DAG HALF");
    slot(&mut n, |a| dag.path(&dag_edge(-a, DAG_START)), depth, &[]);
    // The tabs are made from the front; from the back the outline stops above them.
    let tabs = |half: Half, centres: &[Point]| if back { vec![] } else { half.path(centres) };
    n.say("OUTLINE, FALS HALF");
    slot(&mut n, |a| fals.path(&fals_outline(a)), depth, &tabs(fals, &FALS_TABS));
    n.say("OUTLINE, DAG HALF");
    slot(&mut n, |a| dag.path(&dag_outline(a)), depth, &tabs(dag, &DAG_TABS));
    n.text()
}

/// Grooves of three widths to try the tongue in, as X and width.
const COUPON: [(f64, f64); 3] = [(35.0, 7.1), (51.0, 7.2), (67.0, 7.3)];

fn coupon_front() -> String {
    let notes = ["OTHER END OF THE POM STRIP AT X0, LONG EDGE AT Y0", "KEEP G54 X Y FROM PROGRAM 1, Z0 STRIP TOP"];
    let mut n = Nc::new(SHOP.rpm, "2 TEST COUPON, FIRST SIDE", &notes);
    let line = |x: f64| vec![(x, 12.0), (x, 72.0)];
    n.say("WIDTH SLOT, ONE CUTTER WIDE, 2 DEEP");
    let path = line(88.0);
    down(&mut n, path[0], 0.0);
    run(&mut n, &path, Level::Ramp(0.0, -2.0));
    run(&mut n, &reversed(&path), Level::Flat(-2.0));
    for (x, step) in [(100.0, 1.5), (115.0, 2.0)] {
        n.say(&format!("DEPTH SLOT 8 WIDE, {} PER PASS", format_g(step)));
        lanes(&mut n, &line(x), &line(x + 2.0), 0.0, -12.0, step);
    }
    pocket(&mut n, "TONGUE, FIRST SIDE", (-4.0, 11.0, -4.0, 124.0), 6.5);
    for (x, w) in COUPON {
        pocket(&mut n, &format!("GROOVE {} X 11.5 DEEP", format_g(w)), (x, x + w, -4.0, 124.0), 11.5);
    }
    n.text()
}

fn coupon_back() -> String {
    let notes = ["TURN STRIP ABOUT ITS LONG AXIS, SAME END AT X0", "KEEP G54 X Y, Z0 = 20.000 ABOVE FIXTURE PLATE"];
    let mut n = Nc::new(SHOP.rpm, "3 TEST COUPON, SECOND SIDE", &notes);
    pocket(&mut n, "TONGUE, SECOND SIDE", (-4.0, 11.0, -4.0, 124.0), 6.5);
    n.text()
}

/// The groove program is number 6 in this list.
fn last_groove() -> String {
    groove(&SHOP).replace("(DIPLOMAT 4 DAGPLATTA", "(DIPLOMAT 6 DAGPLATTA")
}

pub fn make(args: &[String]) -> Res<(Files, Vec<String>)> {
    let strip = json!([0, 0, -20, 1000, 120, 0]);
    let (plate_size, coupon_size, strip_size) = ((440.0, 200.0), (140.0, 120.0), (430.0, 120.0));
    let jobs = [
        Job {
            key: "1-fixtur",
            program: || fixture(&SHOP),
            material: "flat board, not chosen",
            stock: json!([0, 0, -18, 440, 200, 0]),
            size: plate_size,
        },
        Job {
            key: "2-prov-fram",
            program: coupon_front,
            material: "POM-C natural, coupon end",
            stock: strip.clone(),
            size: coupon_size,
        },
        Job {
            key: "3-prov-bak",
            program: coupon_back,
            material: "POM-C natural, coupon end turned",
            stock: strip.clone(),
            size: coupon_size,
        },
        Job {
            key: "4-framsida",
            program: || side(false),
            material: "POM-C natural",
            stock: strip.clone(),
            size: strip_size,
        },
        Job {
            key: "5-baksida",
            program: || side(true),
            material: "POM-C natural, turned about Y60",
            stock: strip,
            size: strip_size,
        },
        Job {
            key: "6-spar",
            program: last_groove,
            material: "POM-C natural, dag half standing",
            stock: json!([71.5, 140, -59, 198, 160, 0]),
            size: plate_size,
        },
    ];
    Ok(write_jobs(&pick(&jobs, args)?, "Diplomat", 1))
}
