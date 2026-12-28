//! What the programs cut, read back from the G-code: from tests/test_test_plate.py and tests/test_track_fit.py.
//! Their checks through the review (`analyze`, `run_job`) need other modules and are not here.
use millroom_job_plates::nc::{dist, P2, SAFE};
use millroom_job_plates::outline::{dims, rigid, Edge, Piece};
use millroom_job_plates::plate;
use millroom_job_plates::track::{self, single, Pace, Single, CAREFUL, SKIN, SLOPE};
use std::f64::consts::TAU;

struct Move<'a> {
    text: &'a str,
    /// G0 to G3.
    kind: u8,
    length: f64,
    z0: f64,
    z1: f64,
    /// Along the move, arcs exact, about 2 mm apart.
    points: Vec<[f64; 3]>,
}

fn word(text: &str, letter: char) -> Option<f64> {
    text.split(' ').find_map(|w| w.strip_prefix(letter)?.parse().ok())
}

/// The lines that begin with G0 to G3, in absolute coordinates and the XY plane.
fn moves(source: &str) -> Vec<Move<'_>> {
    let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
    let mut out = vec![];
    for text in source.lines() {
        let kind = match text.as_bytes() {
            [b'G', k @ b'0'..=b'3', b' ', ..] => k - b'0',
            _ => continue,
        };
        let get = |c, old| word(text, c).unwrap_or(old);
        let (nx, ny, nz) = (get('X', x), get('Y', y), get('Z', z));
        let line = move |u: f64| (x + (nx - x) * u, y + (ny - y) * u);
        let (length, at): (f64, Box<dyn Fn(f64) -> P2>) = match (kind, word(text, 'I'), word(text, 'J')) {
            (2 | 3, Some(i), Some(j)) => {
                let (cx, cy, r) = (x + i, y + j, i.hypot(j));
                let a = (y - cy).atan2(x - cx);
                let mut turn = ((ny - cy).atan2(nx - cx) - a).rem_euclid(TAU);
                if turn == 0.0 {
                    turn = TAU;
                }
                if kind == 2 {
                    turn = if turn < TAU - 1e-9 { turn - TAU } else { -TAU };
                }
                let at = move |u: f64| (cx + r * (a + turn * u).cos(), cy + r * (a + turn * u).sin());
                (turn.abs() * r, Box::new(at))
            }
            _ => (dist((x, y), (nx, ny)), Box::new(line)),
        };
        let k = ((length / 2.0) as usize).max(1);
        let point = |i: usize| {
            let u = i as f64 / k as f64;
            let p = at(u);
            [p.0, p.1, z + (nz - z) * u]
        };
        out.push(Move { text, kind, length, z0: z, z1: nz, points: (0..=k).map(point).collect() });
        (x, y, z) = (nx, ny, nz);
    }
    out
}

fn close(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} is not {b}");
}

/// Never straight down, and no rapid into the wood.
fn check_entries(moves: &[Move]) {
    for m in moves {
        if m.z1 < m.z0.min(0.0) - 1e-9 {
            assert!(m.z0 - m.z1 <= SLOPE * m.length + 2e-3, "{}", m.text);
        }
        assert!(m.kind != 0 || m.z1 >= 2.0, "{}", m.text);
    }
}

/// Points about 0.4 mm apart along an outline.
fn samples(edges: &[Edge]) -> Vec<P2> {
    let along = |e: &Edge| {
        let (e, k) = (*e, ((e.length() / 0.4) as usize).max(4));
        (0..k).map(move |i| e.point(e.length() * i as f64 / k as f64))
    };
    edges.iter().flat_map(along).collect()
}

fn nearest(p: &[f64; 3], outline: &[P2]) -> f64 {
    outline.iter().map(|q| dist((p[0], p[1]), *q)).fold(f64::MAX, f64::min)
}

fn check_outlets(source: &str) {
    let lines: Vec<&str> = source.split('\n').collect();
    let router = lines.iter().position(|l| *l == "S19500 M3").expect("the router is started");
    assert_eq!(lines[router - 1], "M8");
    assert_eq!(lines[lines.len() - 4..], ["M9", "M5", "M30", ""]);
}

// ---- the test plate

/// Ends of all moves with X, Y and Z known: also relative ones, arcs in other planes and drill cycles.
fn ends(source: &str) -> Vec<[f64; 3]> {
    let (mut at, mut relative, mut out) = ([None; 3], false, vec![]);
    for text in source.lines().filter(|l| !l.starts_with('(')) {
        relative = (relative || text == "G91") && text != "G90";
        let words = ['X', 'Y', 'Z'].map(|c| word(text, c));
        for (axis, v) in words.iter().enumerate() {
            if let Some(v) = v {
                at[axis] = Some(if relative { at[axis].expect("a start") + v } else { *v });
            }
        }
        if let ([Some(x), Some(y), Some(z)], true) = (at, words.iter().any(Option::is_some)) {
            out.push([x, y, z]);
        }
    }
    out
}

#[test]
fn plate_stays_inside_the_clear_area() {
    for (name, make) in plate::PROGRAMS {
        let ends = ends(&make());
        assert!(ends.len() > 5);
        for [x, y, _] in &ends {
            assert!((43.0..=457.0).contains(x) && (43.0..=207.0).contains(y), "{name} {x} {y}");
        }
        let low = ends.iter().map(|e| e[2]).fold(f64::MAX, f64::min);
        // the programs without a cutter stay high above the board
        let floor = if name.starts_with(['1', '7']) { SAFE as f64 } else { -8.0 };
        assert!(low >= floor, "{name} {low}");
    }
}

#[test]
fn plate_outlets() {
    for (_, make) in plate::PROGRAMS {
        check_outlets(&make());
    }
}

#[test]
fn plate_entries_are_shallow() {
    for make in [plate::light, plate::shapes, plate::curves, plate::wave] {
        let source = make();
        for m in moves(&source) {
            if m.kind != 0 && m.z1 < m.z0.min(-1e-9) {
                assert!((m.z0 - m.z1) / m.length <= 0.125, "{}", m.text);
            }
        }
    }
}

// ---- the track

#[test]
fn track_outline_ramps_and_depth() {
    let d = dims().unwrap();
    let [(first, calib), (second, set)] = track::PROGRAMS;
    for (name, pieces, thickness) in [(first, calib, 12.0), (first, calib, 18.0), (second, set, 12.0)] {
        let p = track::program(name, pieces, thickness).unwrap();
        let placed = |(piece, off): &(Piece, P2)| rigid(&piece.edges(&d).unwrap(), 0.0, *off);
        let outline = samples(&p.placed.iter().flat_map(placed).collect::<Vec<_>>());
        let moves = moves(&p.text);
        check_entries(&moves);
        let cutting = moves.iter().filter(|m| m.kind != 0).flat_map(|m| m.points.iter().step_by(2));
        let near = cutting.filter(|q| q[2] < -d.groove_depth - 0.01).map(|q| nearest(q, &outline)).fold(f64::MAX, f64::min);
        close(near, 3.0, 0.02);
        close(moves.iter().map(|m| m.z1).fold(0.0, f64::min), -(thickness - SKIN), 5e-4);
        assert!(p.tabs.iter().all(|t| t.1 >= 2), "{:?}", p.tabs);
    }
}

#[test]
fn track_header_order() {
    let [(name, pieces), _] = track::PROGRAMS;
    check_outlets(&track::program(name, pieces, 12.0).unwrap().text);
}

const MEDIUM: Single = Single {
    piece: Piece::Medium,
    x_left: 280.0,
    board: (500, 250),
    thickness: 19.0,
    height: 11.0,
    below: 0.2,
    hole: 12.8,
    tab_width: 5.0,
    tab_height: 2.0,
    feed: 1400,
    throat: None,
    pace: CAREFUL,
};

#[test]
fn single_piece_stays_in_its_area() {
    let p = single(&Single { x_left: 430.0, below: 0.0, ..MEDIUM }).unwrap();
    let edge = samples(&p.outline);
    let moves = moves(&p.text);
    check_entries(&moves);
    let cut: Vec<_> = moves.iter().filter(|m| m.kind != 0).flat_map(|m| &m.points).filter(|q| q[2] < 0.0).collect();
    let low = |axis: usize| cut.iter().map(|q| q[axis]).fold(f64::MAX, f64::min);
    close(low(0) - 3.0, 430.0, 5e-3);
    close(cut.iter().map(|q| q[0]).fold(f64::MIN, f64::max) + 3.0, 482.0, 5e-3);
    close(low(2), -19.0, 5e-4);
    close(cut.iter().filter(|q| q[2] < -11.01).map(|q| nearest(q, &edge)).fold(f64::MAX, f64::min), 3.0, 0.02);
    assert_eq!(p.tabs, 1);
    let end = &p.text[p.text.find("(REMOVE THE TAB").unwrap()..];
    let last: Vec<&str> = end.lines().skip(1).take(3).map(|l| l.split(" F").next().unwrap()).collect();
    assert_eq!(last, ["G1 X479 Y108.3", "G1 X479 Y123.3", "G0 Z15"]);
}

#[test]
fn faster_piece_keeps_the_slope_and_one_tab() {
    let p = single(&Single { feed: 4000, pace: Pace { step: 3.0, ramp: 1000 }, ..MEDIUM }).unwrap();
    assert_eq!((p.area[0], p.area[2], p.tabs), (280.0, 332.0, 1));
    assert!(p.text.contains("F4000"));
    assert!(!p.text.contains("F400\n"));
    let moves = moves(&p.text);
    assert!(moves.iter().any(|m| m.kind == 1 && (m.z1 + 19.2).abs() < 5e-4));
    check_entries(&moves);
}

#[test]
fn opening_length() {
    let p = single(&Single { height: 12.0, throat: Some(6.3), ..MEDIUM }).unwrap();
    let count = |f: &dyn Fn(&Edge) -> bool| p.outline.iter().filter(|e| f(e)).count();
    assert_eq!(count(&|e| e.arc.is_none() && (e.length() - 6.3).abs() < 1e-6), 2);
    assert_eq!(count(&|e| e.arc.is_some_and(|a| (a.r - 6.4).abs() < 1e-6)), 1);
}

#[test]
fn a_hole_narrower_than_its_opening_is_refused() {
    assert!(single(&Single { hole: 7.0, ..MEDIUM }).is_err());
}
