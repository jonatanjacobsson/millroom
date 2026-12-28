//! Every operation with a cutter of the library, through the review and the collision check.
use serde_json::{json, Value};

fn root(file: &str) -> Value {
    let path = format!("{}/../../../{file}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn tool(id: &str, centre: bool) -> Value {
    let mut t = millroom_cutters::library_row(id).unwrap();
    t["holder"] = 20.into();
    t["rpm_limit"] = 30000.into();
    t["stickout"] = json!((t["flute"].as_f64().unwrap() + 15.0).max(30.0));
    if t["center_cut"].is_null() {
        t["center_cut"] = centre.into();
    }
    millroom_cutters::resolve(&t).unwrap()
}

/// The program and the codes of what the collision check finds.
fn check(id: &str, centre: bool, stock: [f64; 6], shape: Value) -> (String, Vec<String>) {
    let tool = tool(id, centre);
    let mut own = json!({"clearance": 10, "rpm": 18000, "feed": 2000, "plunge": 400});
    own.as_object_mut().unwrap().extend(shape.as_object().unwrap().clone());
    let source = millroom_cam::answer(&json!({"shape": own, "tool": tool, "stock": stock})).unwrap()["source"].as_str().unwrap().to_string();
    let request = json!({
        "nc": source, "job": {"stock": stock, "fixtures": [], "tool": tool}, "geometry": root("web/setup-geometry.json"),
        "index": root("docs/gcodes.json"), "machine": root("machine.json"),
    });
    let answer = millroom_validate::validate(&request).unwrap();
    let codes = answer["groups"].as_array().unwrap().iter().map(|g| g["code"].as_str().unwrap().to_string()).collect();
    (source, codes)
}

const BOARD: [f64; 6] = [0.0, 0.0, -18.0, 200.0, 120.0, 0.0];

#[test]
fn every_operation_is_free_of_collisions() {
    let edge = json!({"kind": "edge", "x": 0, "y": 0, "width": 200, "height": 120, "stepdown": 3});
    let with = |k: &str, v: Value| {
        let mut e = edge.clone();
        e[k] = v;
        e
    };
    let cases = [
        ("face-25.4", false, json!({"kind": "surface", "depth": 1.5, "stepdown": 0.75, "stepover": 16})),
        ("up-6", false, json!({"kind": "contour", "x": 30, "y": 30, "width": 120, "height": 60, "radius": 8, "depth": 18, "stepdown": 3})),
        ("down-3.175", false, json!({"kind": "area", "svg": "M0 0 L60 0 L60 40 L30 20 L0 40 Z", "width": 80, "x": 40, "y": 30, "depth": 5, "stepdown": 1.5, "stepover": 1.4})),
        ("bull-6", false, json!({"kind": "area", "x": 100, "y": 60, "diameter": 50, "depth": 6, "stepdown": 2, "stepover": 2.5})),
        ("v60-12.7", true, json!({"kind": "vcarve", "text": "\u{c5}sa & Bo", "height": 22, "x": 15, "y": 45, "font": "serif-bold", "stepdown": 3})),
        ("engrave-30", false, json!({"kind": "vcarve", "text": "Hej!", "height": 12, "x": 30, "y": 45, "depth": 2, "stepdown": 1})),
        ("v90-12.7", false, json!({"kind": "engrave", "text": "Millroom 88", "height": 14, "x": 15, "y": 45, "depth": 0.6, "font": "sans"})),
        ("ball-3.175", false, json!({"kind": "engrave", "points": [[20, 20], [180, 20], [180, 100]], "depth": 2, "stepdown": 1})),
        ("round-r6.35", false, edge.clone()),
        ("ogee-r4", false, edge.clone()),
        ("v90-31.75", false, with("size", 5.into())),
        ("dove-12.7-14", false, json!({"kind": "groove", "points": [[60, 0], [60, 70]], "depth": 10, "width": 18})),
        ("dove-12.7-14", false, json!({"kind": "groove", "points": [[60, 0], [60, 120]], "depth": 10})),
        ("keyhole-9.5", true, json!({"kind": "keyhole", "x": 60, "y": 40, "length": 20, "depth": 9})),
        ("up-6", false, json!({"kind": "contour", "x": 30, "y": 30, "width": 120, "height": 60, "depth": 18, "stepdown": 3, "lead": true})),
        ("up-6", false, json!({"kind": "contour", "x": 100, "y": 60, "diameter": 60, "side": "inside", "depth": 18, "stepdown": 3, "lead": 5})),
        ("up-6", false, json!({"kind": "inlay", "part": "pocket", "text": "L", "height": 60, "x": 60, "y": 30, "depth": 4, "stepdown": 2, "stepover": 2.4})),
        ("up-6", false, json!({"kind": "inlay", "part": "plug", "text": "L", "height": 60, "x": 60, "y": 30, "depth": 4, "stepdown": 3})),
        ("v60-12.7", true, json!({"kind": "inlay", "part": "pocket", "text": "Ab", "height": 40, "x": 40, "y": 40, "depth": 5, "stepdown": 3})),
        ("v60-12.7", true, json!({"kind": "inlay", "part": "plug", "text": "Ab", "height": 40, "x": 40, "y": 40, "depth": 5, "stepdown": 3, "cleared_by": 6})),
        ("up-6", false, json!({"kind": "inlay", "part": "plug", "text": "Ab", "height": 40, "x": 40, "y": 40, "depth": 5, "stepdown": 3, "stepover": 2.4, "vee_angle": 60})),
        ("drill-5", true, json!({"kind": "drill", "points": [[20, 20], [180, 100]], "depth": 15, "stepdown": 5})),
    ];
    for (id, centre, shape) in cases {
        let (source, codes) = check(id, centre, BOARD, shape.clone());
        assert!(codes.is_empty(), "{id} {shape}: {codes:?}");
        assert!(source.ends_with("M5\nM30\n") && source.lines().count() > 8, "{id}");
        assert!(!source.contains("-0 ") && !source.contains("NaN"), "{id}");
    }
}

#[test]
fn what_cannot_work_is_found() {
    // no groove for the neck, and no free edge for the bearing
    let (_, codes) = check("tslot-16", false, BOARD, json!({"kind": "groove", "points": [[60, 0], [60, 120]], "depth": 14}));
    assert!(codes.contains(&"neck_stock".to_string()), "{codes:?}");
    let (_, codes) = check("round-r6.35", false, BOARD, json!({"kind": "edge", "x": 50, "y": 40, "width": 80, "height": 40, "stepdown": 3}));
    assert!(codes.contains(&"bearing_stock".to_string()), "{codes:?}");
}

#[test]
fn a_wrong_job_is_refused_in_words() {
    let ask = |id: &str, shape: Value| {
        let mut own = json!({"clearance": 10, "rpm": 18000, "feed": 2000, "plunge": 400, "depth": 5, "stepdown": 2, "stepover": 1});
        own.as_object_mut().unwrap().extend(shape.as_object().unwrap().clone());
        millroom_cam::answer(&json!({"shape": own, "tool": tool(id, false), "stock": BOARD})).unwrap_err()
    };
    for (id, shape, word) in [
        ("dove-12.7-14", json!({"kind": "area", "x": 50, "y": 50, "diameter": 40}), "wider at the bottom"),
        ("dove-12.7-14", json!({"kind": "groove", "points": [[60, 30], [60, 70]]}), "through the edge"),
        ("up-6", json!({"kind": "vcarve", "text": "A", "height": 20}), "V or engraving cutter"),
        ("up-6", json!({"kind": "contour", "x": 150, "y": 50, "width": 80, "height": 20}), "outside the board"),
        ("up-6", json!({"kind": "area", "x": 50, "y": 50, "diameter": 5}), "does not fit"),
        ("up-6", json!({"kind": "area"}), "what to cut"),
        ("up-6", json!({"kind": "spiral"}), "unknown"),
        ("up-6", json!({"kind": "contour", "x": 50, "y": 50, "diameter": 6.5, "side": "inside", "lead": 3}), "no room beside"),
        ("up-6", json!({"kind": "contour", "x": 50, "y": 50, "diameter": 40, "side": "on", "lead": 3}), "no side to come in from"),
        ("up-6", json!({"kind": "contour", "x": 50, "y": 50, "diameter": 40, "lead": "yes"}), "lead must be"),
        ("up-6", json!({"kind": "inlay", "x": 50, "y": 50, "diameter": 40}), "pocket or plug"),
        ("up-6", json!({"kind": "inlay", "part": "pocket", "x": 50, "y": 50, "diameter": 40, "corner_radius": 1}), "at least the radius"),
        ("up-6", json!({"kind": "contour", "dxf": "drawing.dxf"}), "no drawing in it"),
    ] {
        let e = ask(id, shape);
        assert!(e.contains(word), "{e}");
    }
}

#[test]
fn a_part_cut_free_keeps_a_tab_on_every_side() {
    let shape = json!({"kind": "contour", "x": 30, "y": 30, "width": 120, "height": 60, "depth": 18, "stepdown": 3});
    let (source, _) = check("up-6", false, BOARD, shape.clone());
    // the last lap lifts to 2.5 mm above the bottom
    let lifts = source.lines().filter(|l| l.contains("Z-15.5")).count();
    assert!(lifts >= 4, "{lifts}");
    let mut loose = shape;
    loose["tabs"] = false.into();
    assert!(!check("up-6", false, BOARD, loose).0.contains("Z-15.5"));
}

/// Every G line as (word, from, to, middle of the arc).
fn moves(nc: &str) -> Vec<(u32, [f64; 3], [f64; 3], [f64; 2])> {
    let mut p = [0.0, 0.0, 50.0];
    let mut out = vec![];
    for l in nc.lines() {
        let mut w = l.split(' ');
        let Some(g) = w.next().and_then(|g| g.strip_prefix('G')).and_then(|g| g.parse::<u32>().ok()).filter(|g| *g < 4) else { continue };
        let (mut q, mut c) = (p, [p[0], p[1]]);
        for t in w {
            let n: f64 = t[1..].parse().unwrap_or(0.0);
            match &t[..1] {
                "X" => q[0] = n,
                "Y" => q[1] = n,
                "Z" => q[2] = n,
                "I" => c[0] += n,
                "J" => c[1] += n,
                _ => {}
            }
        }
        out.push((g, p, q, c));
        p = q;
    }
    out
}

#[test]
fn round_work_is_written_as_arcs_that_close() {
    let (source, _) = check("up-6", false, BOARD, json!({"kind": "contour", "x": 100, "y": 60, "diameter": 60, "depth": 18, "stepdown": 3}));
    assert!(source.lines().count() < 80, "{}", source.lines().count());
    let arcs: Vec<_> = moves(&source).into_iter().filter(|m| m.0 > 1).collect();
    assert!(arcs.len() > 10);
    for (g, a, b, c) in arcs {
        let (r, end) = ((a[0] - c[0]).hypot(a[1] - c[1]), (b[0] - c[0]).hypot(b[1] - c[1]));
        assert!((r - end).abs() < 0.005, "{a:?} {b:?} {c:?}");
        // the arc itself keeps to the circle that was asked for, all the way
        let (from, to) = ((a[1] - c[1]).atan2(a[0] - c[0]), (b[1] - c[1]).atan2(b[0] - c[0]));
        let turn = if g == 3 { (to - from).rem_euclid(std::f64::consts::TAU) } else { -(from - to).rem_euclid(std::f64::consts::TAU) };
        for k in 0..=20 {
            let at = from + turn * f64::from(k) / 20.0;
            let off = (c[0] + r * at.cos() - 100.0).hypot(c[1] + r * at.sin() - 60.0) - 33.0;
            assert!(off.abs() < 0.02, "{off} at {at}: {a:?} {b:?} {c:?}");
        }
    }
}

#[test]
fn a_lead_never_goes_down_at_the_part() {
    let shape = json!({"kind": "contour", "x": 30, "y": 30, "width": 120, "height": 60, "depth": 18, "stepdown": 3, "lead": 4, "tabs": false});
    let (source, _) = check("up-6", false, BOARD, shape);
    let gap = |p: [f64; 3]| (30.0 - p[0]).max(p[0] - 150.0).max(0.0).hypot((30.0 - p[1]).max(p[1] - 90.0).max(0.0));
    for (g, a, b, _) in moves(&source).into_iter().filter(|m| m.0 > 0) {
        assert!(gap(b) > 2.99, "G{g} {b:?}");
        assert!(b[2] >= a[2] - 1e-9 || a[2] > 0.0 || gap(a) > 3.5 || gap(b) > 3.5, "down at the part: {a:?} {b:?}");
    }
}

#[test]
fn a_small_corner_of_a_v_carving_is_cut_to_its_end() {
    let shape = json!({"kind": "vcarve", "x": 50, "y": 40, "width": 60, "height": 30, "radius": 0.4, "stepdown": 20});
    let (source, _) = check("v60-12.7", true, BOARD, shape);
    // close to every corner the point comes up to where the rounding begins
    for corner in [[50.0, 40.0], [110.0, 40.0], [50.0, 70.0], [110.0, 70.0]] {
        assert!(moves(&source).iter().any(|m| (m.2[0] - corner[0]).hypot(m.2[1] - corner[1]) < 0.8 && m.2[2] < 0.0), "{corner:?}");
    }
}

#[test]
fn cuts_that_spoil_each_other_are_found() {
    let tool = tool("up-6", false);
    let ask = |ops: Vec<Value>| {
        let named: Vec<(String, &Value)> = ops.iter().enumerate().map(|(i, v)| (format!("operations[{i}]"), v)).collect();
        millroom_cam::check::findings(&named, &tool, Some(BOARD))
    };
    let round = |x: f64, d: f64| json!({"kind": "contour", "x": x, "y": 60, "diameter": d, "depth": 18});
    let hole = json!({"kind": "area", "x": 60, "y": 60, "diameter": 20, "depth": 18});
    let pocket = json!({"kind": "pocket", "x": 50, "y": 50, "width": 20, "height": 20, "depth": 5});
    let drill = json!({"kind": "drill", "points": [[60, 60]], "depth": 5});
    let shallow = json!({"kind": "contour", "x": 60, "y": 60, "diameter": 50, "depth": 5});
    let neck = |w: f64| json!({"kind": "area", "depth": 4, "points": [[20, 20], [60, 20], [60, 40.0 - w / 2.0], [80, 40.0 - w / 2.0], [80, 20], [120, 20], [120, 60], [80, 60], [80, 40.0 + w / 2.0], [60, 40.0 + w / 2.0], [60, 60], [20, 60]]});
    let mut left = neck(4.0);
    left["leave_narrow"] = true.into();
    for (ops, words) in [
        (vec![round(60.0, 50.0), round(116.1, 50.0)], vec![]),
        (vec![round(60.0, 50.0), round(113.0, 50.0)], vec!["3 mm between them"]),
        (vec![round(60.0, 50.0), json!({"kind": "profile", "x": 88, "y": 40, "width": 40, "height": 40, "depth": 18})], vec!["between them"]),
        (vec![round(60.0, 50.0), round(60.0, 50.0)], vec!["same as operations[0]"]),
        (vec![round(60.0, 50.0), json!({"kind": "contour", "x": 60.0, "y": 60.0, "diameter": 50.0, "depth": 18.0, "feed": 900})], vec![]),
        (vec![pocket.clone(), pocket.clone()], vec!["same as"]),
        (vec![hole.clone(), round(60.0, 50.0)], vec![]),
        (vec![round(60.0, 50.0), hole.clone()], vec!["comes after"]),
        (vec![round(60.0, 50.0), pocket.clone()], vec!["comes after"]),
        (vec![round(60.0, 50.0), drill.clone()], vec!["comes after"]),
        (vec![shallow, drill], vec![]),
        (vec![neck(8.0)], vec![]),
        (vec![neck(4.0)], vec!["narrower than the cutter"]),
        (vec![left], vec![]),
        (vec![json!({"kind": "area", "x": 30, "y": 30, "width": 40, "height": 30, "depth": 4})], vec![]),
        // two letters closer than the cutter stay joined
        (vec![json!({"kind": "contour", "svg": "M0 0H20V30H0Z M23 0H43V30H23Z", "x": 30, "y": 30, "depth": 18})], vec!["narrower than the cutter"]),
    ] {
        let found = ask(ops.clone());
        assert_eq!(found.len(), words.len(), "{ops:?}: {found:?}");
        assert!(found.iter().zip(&words).all(|(f, w)| f.contains(w)), "{found:?}");
    }
}
