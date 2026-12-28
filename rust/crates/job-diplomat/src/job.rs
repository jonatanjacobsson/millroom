//! Diplomat dagplatta + fals in POM-C 1000x120x20.
//!
//! Dimensions come from the final bodies in models/Diplomat *.f3d (CAD: x thickness, text face x = 0; y width;
//! z length). NC: X = 30/222 + z. Front: Y = off + y, Z = -x. Back: turned about the X axis at Y60, Y = 120 - Yfront.
use crate::math::{arc, Point, PI};
use crate::shared::{
    bore, clear, fixture, groove, outline, simulate, Cut, Nc, Rect, CELL, FEED, PLUNGE, R, SHOP,
};
use crate::Files;
use millroom_py::json::{Style, INDENT};
use millroom_py::{dumps_as, round};
use serde_json::{json, Map, Value};

/// Front and back overlap 0.5 mm; tabs stay between 7.5 and 11.5 mm.
const DEEP_FRONT: f64 = 12.0;
const DEEP_BACK: f64 = 8.5;
const TAB_Z: f64 = 7.5;
const LENGTH: f64 = 168.0;
const THICK: f64 = 20.0;

/// Place of a part on the strip.
#[derive(Clone, Copy)]
struct Part {
    x: f64,
    y: f64,
    width: f64,
}
const DAG: Part = Part { x: 222.0, y: 30.0, width: 59.0 };
const FALS: Part = Part { x: 30.0, y: 15.0, width: 90.0 };

/// Openings as y0, y1, z0, z1.
const DAG_OPEN: [Rect; 1] = [(-4.0, 44.3, -4.0, 41.5)];
const FALS_OPEN: [Rect; 2] = [(20.0, 94.0, -4.0, 28.0), (72.3, 94.0, -4.0, 41.5)];

impl Part {
    /// y0, y1, z0, z1 of the part on the strip with its front up.
    fn front(self, (y0, y1, z0, z1): Rect) -> Rect {
        (self.x + z0, self.x + z1, self.y + y0, self.y + y1)
    }

    fn back(self, (y0, y1, z0, z1): Rect) -> Rect {
        (self.x + z0, self.x + z1, 120.0 - self.y - y1, 120.0 - self.y - y0)
    }

    fn whole(self) -> Rect {
        (0.0, self.width, 0.0, LENGTH)
    }
}

/// Tool centre for the sloped lead-in of dagplatta at offset `o`, as (y, z).
fn dag_slope(o: f64) -> Vec<Point> {
    let mut path = vec![(-4.0, 38.5 + o)];
    path.extend(arc((41.3, 38.5), o, PI / 2.0, 0.0, 13));
    path.push((41.3 + o, -4.0));
    path
}

fn fals_slope(o: f64) -> Vec<Point> {
    let mut path = vec![(23.0 - o, -4.0)];
    path.extend(arc((23.0, 25.0), o, PI, PI / 2.0, 13));
    let from = if o < 13.5 {
        path.push((75.3 - o, 25.0 + o));
        PI
    } else {
        PI - ((o - 13.5) / o).asin()
    };
    path.extend(arc((75.3, 38.5), o, from, PI / 2.0, 13));
    path.push((94.0, 38.5 + o));
    path
}

/// Terraces 1 mm apart, down to 3 mm at the edge.
fn slope(nc: &mut Nc, path: fn(f64) -> Vec<Point>, width: u32, part: Part) {
    for k in 0..=width {
        let d = f64::from(width - k);
        let h = 3.0 * (1.0 - d / f64::from(width));
        if h < 0.05 {
            continue;
        }
        let points: Vec<Point> = path(d).into_iter().map(|(y, z)| (part.x + z, part.y + y)).collect();
        nc.rapid_to(points[0]);
        nc.feed_z(1.0, PLUNGE);
        nc.feed_z(-h, PLUNGE);
        for &q in &points[1..] {
            nc.feed_to(q, FEED);
        }
        nc.feed_z(1.0, FEED);
    }
    nc.up();
}

/// Named pocket down from the surface.
fn pocket(nc: &mut Nc, name: &str, r: Rect, depth: f64) {
    nc.say(name);
    clear(nc, r, depth, 0.0);
}

fn front() -> String {
    let notes = ["POM-C STRIP 1000 X 120 X 20 ON FIXTURE PLATE", "KEEP G54 X Y FROM PROGRAM 1, Z0 STRIP TOP"];
    let mut nc = Nc::new(SHOP.rpm, "2 FRONT, TEXT SIDE UP", &notes);
    let n = &mut nc;
    for c in SHOP.pins {
        n.say("PIN HOLE THROUGH, ENDS INSIDE FIXTURE HOLE");
        bore(n, c, 8.0, 21.0);
    }
    n.say("DAGPLATTA SLOPED EDGE");
    slope(n, dag_slope, 12, DAG);
    n.say("FALS SLOPED EDGE");
    slope(n, fals_slope, 18, FALS);
    pocket(n, "FALS TONGUE FRONT", FALS.front((79.0, 94.0, 37.5, 172.0)), 6.5);
    pocket(n, "FALS FRONT CHANNEL", FALS.front((-4.0, 94.0, 121.0, 130.0)), 9.0);
    pocket(n, "FALS SLOT", FALS.front((40.0, 70.0, 118.0, 128.0)), DEEP_FRONT);
    pocket(n, "DAGPLATTA SLOT", DAG.front((14.0, 44.0, 118.0, 128.0)), DEEP_FRONT);
    for r in FALS_OPEN {
        pocket(n, "FALS OPENING", FALS.front(r), DEEP_FRONT);
    }
    for r in DAG_OPEN {
        pocket(n, "DAGPLATTA OPENING", DAG.front(r), DEEP_FRONT);
    }
    n.say("FALS OUTLINE WITH TABS");
    let (x, y) = (FALS.x, FALS.y);
    let tabs = [(x - R, y + 9.0), (x + 171.0, y + 28.0), (x + 171.0, y + 62.0), (x + 75.0, y - R)];
    outline(n, FALS.front(FALS.whole()), DEEP_FRONT, &tabs, TAB_Z);
    n.say("DAGPLATTA OUTLINE WITH TABS");
    let (x, y) = (DAG.x, DAG.y);
    let tabs = [(x - R, y + 52.0), (x + 171.0, y + 30.0), (x + 60.0, y + 62.0), (x + 115.0, y + 62.0)];
    outline(n, DAG.front(DAG.whole()), DEEP_FRONT, &tabs, TAB_Z);
    nc.text()
}

fn back() -> String {
    let notes = ["TURN STRIP ABOUT ITS LONG AXIS ONTO THE TWO PINS", "KEEP G54 X Y, Z0 = 20.000 ABOVE FIXTURE PLATE"];
    let mut nc = Nc::new(SHOP.rpm, "3 BACK SIDE UP", &notes);
    let n = &mut nc;
    pocket(n, "DAGPLATTA REBATE", DAG.back((46.0, 63.0, -4.0, 172.0)), 10.0);
    pocket(n, "DAGPLATTA CHANNEL", DAG.back((-4.0, 50.0, 143.0, 152.0)), 9.0);
    pocket(n, "FALS REBATE", FALS.back((-4.0, 17.0, -4.0, 172.0)), 10.0);
    pocket(n, "FALS TONGUE BACK", FALS.back((79.0, 94.0, 37.5, 172.0)), 6.5);
    n.say("FALS TONGUE NOTCH");
    clear(n, FALS.back((79.0, 94.0, 143.0, 152.0)), 10.75, 6.5);
    pocket(n, "FALS SLOT", FALS.back((40.0, 70.0, 118.0, 128.0)), DEEP_BACK);
    pocket(n, "DAGPLATTA SLOT, OPEN INTO REBATE", DAG.back((14.0, 50.0, 118.0, 128.0)), 10.0);
    for r in FALS_OPEN {
        pocket(n, "FALS OPENING", FALS.back(r), DEEP_BACK);
    }
    for r in DAG_OPEN {
        pocket(n, "DAGPLATTA OPENING", DAG.back(r), DEEP_BACK);
    }
    n.say("FALS OUTLINE, LEAVES TABS");
    outline(n, FALS.back(FALS.whole()), DEEP_BACK, &[], TAB_Z);
    n.say("DAGPLATTA OUTLINE, LEAVES TABS");
    outline(n, DAG.back(DAG.whole()), DEEP_BACK, &[], TAB_Z);
    nc.text()
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Front,
    Back,
}

/// Allowed depth of removal at y, z of a finished part, from the CAD numbers.
fn target(fals: bool, side: Side, y: f64, z: f64) -> f64 {
    let inside = |(y0, y1, z0, z1): Rect| y > y0 && y < y1 && z > z0 && z < z1;
    // Distance outside a corner of the opening, where the 3 mm radius of the cutter ends.
    let beyond = |dy: f64, dz: f64| dy.max(0.0).hypot(dz.max(0.0));
    let sloped = |e: f64, width: f64| if e < width { (3.0 * (1.0 - e / width)).min(3.0) } else { 0.0 };
    let (boxes, slope): (&[(Rect, f64)], f64) = match (fals, side) {
        (false, Side::Front) => (
            &[((-1.0, 44.3, -1.0, 41.5), 20.0), ((14.0, 44.0, 118.0, 128.0), 20.0)],
            sloped(beyond(y - 41.3, z - 38.5) - 3.0, 12.0),
        ),
        (false, Side::Back) => (
            &[
                ((-1.0, 44.3, -1.0, 41.5), 20.0),
                ((14.0, 44.0, 118.0, 128.0), 20.0),
                ((46.0, 60.0, -1.0, 169.0), 10.0),
                ((-1.0, 46.0, 143.0, 152.0), 9.0),
                ((43.0, 46.0, 118.0, 128.0), 10.0),
            ],
            0.0,
        ),
        (true, Side::Front) => (
            &[
                ((20.0, 72.3, -1.0, 28.0), 20.0),
                ((72.3, 91.0, -1.0, 41.5), 20.0),
                ((40.0, 70.0, 118.0, 128.0), 20.0),
                ((79.0, 91.0, 41.5, 169.0), 6.5),
                ((-1.0, 91.0, 121.0, 130.0), 9.0),
            ],
            sloped(beyond(23.0 - y, z - 25.0).min(beyond(75.3 - y, z - 38.5)) - 3.0, 18.0),
        ),
        (true, Side::Back) => (
            &[
                ((20.0, 72.3, -1.0, 28.0), 20.0),
                ((72.3, 91.0, -1.0, 41.5), 20.0),
                ((40.0, 70.0, 118.0, 128.0), 20.0),
                ((79.0, 91.0, 41.5, 169.0), 6.5),
                ((-1.0, 17.0, -1.0, 169.0), 10.0),
                ((79.0, 91.0, 143.0, 152.0), 10.75),
            ],
            0.0,
        ),
    };
    boxes.iter().filter(|(r, _)| inside(*r)).fold(slope, |d, (_, h)| d.max(*h))
}

/// Removed depth and allowed depth in each cell of a part.
fn compare(cut: &Cut, part: Part, side: Side) -> Vec<(f64, f64)> {
    let (nz, ny) = ((LENGTH / CELL) as usize, (part.width / CELL) as usize);
    let (x0, y0) = ((part.x / CELL) as usize, (part.y / CELL) as usize);
    let mut out = Vec::with_capacity(nz * ny);
    for iz in 0..nz {
        for iy in 0..ny {
            let row = if side == Side::Front { y0 + iy } else { cut.ny - 1 - (y0 + iy) };
            let removed = -cut.height[(x0 + iz) * cut.ny + row];
            let (y, z) = ((iy as f64 + 0.5) * CELL, (iz as f64 + 0.5) * CELL);
            out.push((removed, target(part.width == FALS.width, side, y, z)));
        }
    }
    out
}

/// Gouges and leftovers of one side, outside the openings.
fn side_check(cells: &[(f64, f64)]) -> Value {
    let solid = || cells.iter().filter(|(_, allowed)| *allowed < THICK);
    // total_cmp puts -0.0 below 0.0: untouched stock alone gives the -0.0 that Python writes.
    let largest = |values: &mut dyn Iterator<Item = f64>| round(values.max_by(f64::total_cmp).unwrap_or(0.0), 3);
    json!({
        "max_gouge": largest(&mut solid().map(|(got, allowed)| got - allowed)),
        "cells_gouged": solid().filter(|(got, allowed)| got - allowed > 0.05).count(),
        "left_over_cells": solid().filter(|(got, allowed)| allowed - got > 0.3).count(),
        "left_max": largest(&mut solid().map(|(got, allowed)| allowed - got)),
    })
}

/// Whether the two sides together open what should be open, and nothing else.
fn through_check(front: &[(f64, f64)], back: &[(f64, f64)]) -> Value {
    let (mut meant, mut open, mut wrong) = (0, 0, 0);
    for ((f, allowed), (b, _)) in front.iter().zip(back) {
        let through = f + b >= THICK;
        if *allowed >= THICK {
            meant += 1;
            open += usize::from(through);
        } else {
            wrong += usize::from(through);
        }
    }
    json!({ "open": round(open as f64 / meant as f64, 4), "wrongly_open": wrong })
}

fn check(front: &Cut, back: &Cut) -> Value {
    let mut out = Map::new();
    for (name, part) in [("dag", DAG), ("fals", FALS)] {
        let f = compare(front, part, Side::Front);
        let b = compare(back, part, Side::Back);
        out.insert(format!("{name} front"), side_check(&f));
        out.insert(format!("{name} back"), side_check(&b));
        out.insert(format!("{name} through"), through_check(&f, &b));
    }
    Value::Object(out)
}

pub fn make() -> (Files, Vec<String>) {
    let (plate, strip) = ((440.0, 200.0), (420.0, 120.0));
    let programs = [
        ("1-fixtur", fixture(&SHOP), plate),
        ("2-framsida", front(), strip),
        ("3-baksida", back(), strip),
        ("4-spar", groove(&SHOP), plate),
    ];
    let (mut files, mut lines, mut cuts) = (Files::new(), Vec::new(), Vec::new());
    for (key, text, size) in programs {
        let cut = simulate(&text, size);
        lines.push(format!("{key} {} lines; {}", text.lines().count(), cut.report(" ; ")));
        cuts.push(cut);
        files.push((format!("{key}.nc"), text.into_bytes()));
    }
    let report = dumps_as(&check(&cuts[1], &cuts[2]), Style { indent: Some(1), ..INDENT });
    lines.extend(report.lines().map(String::from));
    files.push(("check.json".into(), report.into_bytes()));
    (files, lines)
}
