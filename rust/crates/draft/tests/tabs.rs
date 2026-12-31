//! Cuts that take away the holding tabs of a part, with the programs that are really posted.
use serde_json::{json, Value};

const STOCK: [f64; 6] = [0.0, 0.0, -12.0, 300.0, 160.0, 0.0];

fn tool(more: Value) -> Value {
    with(json!({"name": "t", "shape": "upcut", "diameter": 6, "flute": 22, "shank": 6, "stickout": 32, "center_cut": true}), more)
}

fn with(mut a: Value, more: Value) -> Value {
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

fn op(kind: &str, more: Value) -> Value {
    with(json!({"kind": kind, "depth": 12.3, "stepdown": 3, "clearance": 5, "rpm": 16000, "feed": 2000, "plunge": 500}), more)
}

fn part(kind: &str, x: f64, y: f64, more: Value) -> Value {
    with(op(kind, json!({"x": x, "y": y, "width": 100, "height": 60})), more)
}

fn findings(ops: &[Value], tool: &Value) -> Vec<String> {
    let named: Vec<(String, &Value)> = ops.iter().enumerate().map(|(i, v)| (format!("operations[{i}]"), v)).collect();
    millroom_cam::tabs::findings(&named, tool, &[], &|i| Some(millroom_draft::with_tabs(ops, i, tool, Some(&json!(STOCK))).expect("posts")))
}

/// The cut of one posted program below `z`, as straight pieces. Reads G0 to G3 by itself; arcs become chords.
fn low(nc: &str, z: f64) -> Vec<[f64; 4]> {
    let (mut p, mut out) = ([0.0, 0.0, 50.0], vec![]);
    for l in nc.lines().filter(|l| ["G0 ", "G1 ", "G2 ", "G3 "].iter().any(|g| l.starts_with(g))) {
        let word = |k: char| l.split(' ').find_map(|w| w.strip_prefix(k)).and_then(|n| n.parse::<f64>().ok());
        let q = [word('X').unwrap_or(p[0]), word('Y').unwrap_or(p[1]), word('Z').unwrap_or(p[2])];
        let mut way = vec![p, q];
        if let (Some(i), Some(j)) = (word('I'), word('J')) {
            let (c, r) = ([p[0] + i, p[1] + j], i.hypot(j));
            let (a, b) = ((-j).atan2(-i), (q[1] - c[1]).atan2(q[0] - c[0]));
            let turn = if l.starts_with("G3") { (b - a).rem_euclid(std::f64::consts::TAU) } else { -(a - b).rem_euclid(std::f64::consts::TAU) };
            way = (0..=40).map(|k| k as f64 / 40.0).map(|t| [c[0] + r * (a + turn * t).cos(), c[1] + r * (a + turn * t).sin(), p[2] + (q[2] - p[2]) * t]).collect();
        }
        for w in way.windows(2) {
            // in steps, so that a slope counts from where it is low enough
            let n = if w[0][2] == w[1][2] { 1 } else { 20 };
            for k in 0..n {
                let on = |t: f64| [0, 1, 2].map(|i| w[0][i] + (w[1][i] - w[0][i]) * t);
                let (a, b) = (on(k as f64 / n as f64), on((k + 1) as f64 / n as f64));
                if a[2].max(b[2]) < z {
                    out.push([a[0], a[1], b[0], b[1]]);
                }
            }
        }
        p = q;
    }
    out
}

fn gone(path: &[[f64; 4]], x: f64, y: f64) -> bool {
    path.iter().any(|[a, b, c, d]| {
        let l = (c - a).powi(2) + (d - b).powi(2);
        let t = if l > 0.0 { (((x - a) * (c - a) + (y - b) * (d - b)) / l).clamp(0.0, 1.0) } else { 0.0 };
        (x - a - t * (c - a)).hypot(y - b - t * (d - b)) < 2.995
    })
}

#[test]
fn the_finding_agrees_with_the_wood_that_is_left() {
    let t = tool(json!({}));
    let (mut hit, mut quiet) = (0, 0);
    for gap in [6.0, 7.0, 9.0, 13.0, 16.0] {
        for shift in [0.0, 2.0, 5.0, 8.0, 14.0, 20.0, 33.0, 50.0] {
            let ops = [part("contour", 15.0, 20.0, json!({"name": "A"})), part("contour", 115.0 + gap, 20.0 + shift, json!({"name": "B"}))];
            let nc = millroom_draft::program_from(&json!({"tool": t, "stock": STOCK, "operations": ops})).unwrap();
            let path = low(&nc, -10.0);
            // the tab on the right of A: X115 to X121, Y46 to Y54 where it is narrowest
            let left = (0..=30).map(|i| 115.0 + 0.1 + 5.8 * i as f64 / 30.0).map(|x| (0..160).filter(|k| !gone(&path, x, 42.0 + (*k as f64 + 0.5) * 0.1)).count() as f64 * 0.1).fold(f64::INFINITY, f64::min);
            let found = findings(&ops, &t);
            assert!((left - 4.8).abs() > 0.4, "too near the limit to say · gap {gap} shift {shift}: {left}");
            assert_eq!(found.len(), usize::from(left < 4.8), "gap {gap} shift {shift}: {left} mm left, {found:?}");
            if left < 4.8 { hit += 1 } else { quiet += 1 }
        }
    }
    assert!(hit > 12 && quiet > 15, "{hit} {quiet}");
    // 0.3 mm between the two cuts holds nothing, 1 mm counts as wood
    let two = |gap: f64| findings(&[part("contour", 15.0, 20.0, json!({})), part("contour", 115.0 + gap, 40.0, json!({}))], &t).len();
    assert_eq!((two(12.3), two(13.0)), (1, 0));
}

#[test]
fn every_kind_that_reaches_a_tab_is_found_and_no_other() {
    let t = tool(json!({}));
    let a = part("contour", 15.0, 20.0, json!({"name": "A"}));
    let slot = |depth: f64| op("engrave", json!({"points": [[118, 10], [118, 95]], "depth": depth}));
    let field = |x: f64, depth: f64| op("area", json!({"x": x, "y": 30, "width": 40, "height": 40, "depth": depth, "stepover": 2.5}));
    let hit = |by: Value, words: &str| {
        for ops in [[a.clone(), by.clone()], [by.clone(), a.clone()]] {
            let found = findings(&ops, &t);
            assert_eq!(found.len(), usize::from(!words.is_empty()), "{by}: {found:?}");
            assert!(found.iter().all(|f| f.contains(words) && f.contains("contour \"A\"") && f.contains("operations[0]") && f.contains("operations[1]")), "{found:?}");
        }
    };
    hit(slot(12.3), "0 of 8 mm of wood is left at X118 Y50");
    hit(slot(9.0), "");
    // 0.5 mm of 2.5 mm stays under it
    hit(slot(11.5), "1.6 of 8 mm");
    hit(field(116.0, 12.0), "0 of 8 mm");
    hit(field(116.0, 9.4), "");
    // beside the cut of A: with a strip that a tab can hold on to, and without
    hit(field(122.0, 12.0), "");
    hit(field(121.1, 12.0), "area cuts away 1 of the 4 tabs");
    // a drill in the middle of a tab leaves two ends of 1 mm; one at its end takes 1 mm
    hit(op("drill", json!({"points": [[118, 50]]})), "2.1 of 8 mm");
    hit(op("drill", json!({"points": [[118, 56]]})), "");
    hit(op("pocket", json!({"x": 116, "y": 30, "width": 40, "height": 40, "stepover": 2.5})), "0 of 8 mm");
    hit(op("circle", json!({"x": 128, "y": 50, "diameter": 24, "stepover": 2.5})), "circle cuts away 1 of the 4 tabs");
    hit(op("rectangle", json!({"x": 118, "y": 30, "width": 40, "height": 40})), "rectangle cuts away");
    hit(part("profile", 122.0, 40.0, json!({})), "tabs");
    let sheet = |y: f64| with(op("sheet", json!({"thickness": 12, "parts": [{"x": 122, "y": y, "width": 60, "height": 60}]})), json!({}));
    hit(sheet(45.0), "tabs");
    hit(op("surface", json!({"depth": 2, "stepover": 2.5})), "");
    hit(part("contour", 122.0, 40.0, json!({"side": "inside"})), "");
    hit(part("contour", 116.0, 40.0, json!({"side": "inside", "tabs": false})), "contour cuts away 1 of the 4 tabs that hold");
    let loose = [part("contour", 15.0, 20.0, json!({"tabs": false})), slot(12.3)];
    assert!(findings(&loose, &t).is_empty());
    // two of the older outlines
    let old = |shift: f64| findings(&[part("profile", 15.0, 20.0, json!({})), part("profile", 121.0, 20.0 + shift, json!({}))], &t);
    assert!(old(0.0).is_empty(), "{:?}", old(0.0));
    assert_eq!(old(20.0).len(), 1);
    // a plug that is cut through its board is held by tabs as well
    let plug = op("inlay", json!({"part": "plug", "x": 15, "y": 20, "width": 100, "height": 60, "depth": 5, "breakthrough": 0.3}));
    assert!(findings(&[plug, slot(12.3)], &t)[0].contains("inlay: 0 of 8 mm"));
}

#[test]
fn a_v_cutter_and_a_lead_are_read_from_their_path() {
    // the V is 13.9 mm wide at the top of the board but narrow where the tabs are
    let v = tool(json!({"shape": "vee", "diameter": 20, "included_angle_deg": 60, "tip_diameter": 0, "flute": 18}));
    let a = part("contour", 30.0, 30.0, json!({}));
    let text = |x: f64| op("vcarve", json!({"x": x, "y": 20, "width": 20, "height": 80, "depth": 12}));
    assert_eq!(findings(&[a.clone(), text(127.0)], &v).len(), 1);
    assert!(findings(&[a, text(145.0)], &v).is_empty());
    // the lead of the second part goes down in the wood beside it, on a tab of the first; its outline stays clear of that
    let t = tool(json!({}));
    let ops = |lead: bool| {
        let beside = |x: f64| part("contour", x, 20.0, json!({"width": 60}));
        [beside(15.0), op("contour", json!({"x": 89, "y": 5, "width": 40, "height": 90, "tabs": false, "lead": lead})), beside(143.0)]
    };
    assert!(findings(&ops(false), &t).is_empty());
    assert_eq!(findings(&ops(true), &t).len(), 1);
}

#[test]
fn shapes_of_one_operation_and_what_is_no_part() {
    let t = tool(json!({}));
    let two = |gap: f64, shift: f64| op("contour", json!({"svg": format!("M0 0H90V60H0Z M{} {shift}h90v60h-90Z", 90.0 + gap), "scale": 1, "x": 20, "y": 20}));
    let found = findings(&[two(8.0, 20.0)], &t);
    assert!(found.len() == 1 && found[0].contains("2 of the 8 tabs that it leaves itself"), "{found:?}");
    assert!(findings(&[two(8.0, 0.0)], &t).is_empty());
    assert!(findings(&[two(13.0, 20.0)], &t).is_empty());
    // a hole that is cleared first and then followed once more: nothing hangs on its tabs
    let hole = json!({"x": 60, "y": 60, "diameter": 60});
    let clear = with(op("area", json!({"stepover": 2.5})), hole.clone());
    assert!(findings(&[clear, with(op("contour", json!({"side": "inside"})), hole)], &t).is_empty());
}

#[test]
fn an_earlier_step_can_have_taken_the_wood() {
    let t = tool(json!({}));
    let a = part("contour", 15.0, 20.0, json!({}));
    let ask = |z: f64| {
        let c = millroom_cam::geom::Cutter { tip: millroom_cam::geom::Tip::Flat, diameter: 3.0, flute: 20.0 };
        let before = millroom_cam::tabs::Earlier { name: "088-01-slot".into(), c, moves: vec![[118.0, 10.0, z, 118.0, 90.0, z]] };
        let ops = [a.clone()];
        millroom_cam::tabs::findings(&[("operations[0]".into(), &a)], &t, &[before], &|i| millroom_draft::with_tabs(&ops, i, &t, Some(&json!(STOCK))))
    };
    assert!(ask(-12.0)[0].starts_with("088-01-slot cuts away 1 of the 4 tabs that hold the part of operations[0] contour: 0 of 8 mm"), "{:?}", ask(-12.0));
    assert!(ask(-9.0).is_empty());
}

#[test]
fn a_tab_taller_than_the_board_is_checked_as_the_board() {
    let start = std::time::Instant::now();
    let found = findings(&[part("contour", 40.0, 40.0, json!({"tab_height": 1e5, "finish": true}))], &tool(json!({})));
    assert!(found.is_empty(), "{found:?}");
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}
