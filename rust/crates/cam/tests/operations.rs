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
        ("up-6", false, json!({"kind": "contour", "x": 30, "y": 30, "width": 120, "height": 60, "radius": 8, "depth": 18, "stepdown": 3, "finish": true})),
        ("up-6", false, json!({"kind": "contour", "x": 30, "y": 30, "width": 120, "height": 60, "depth": 18, "stepdown": 3, "lead": true, "tabs": false, "finish": 0.5})),
        ("up-3.175", false, json!({"kind": "contour", "text": "Rg8", "height": 60, "x": 20, "y": 30, "depth": 9, "stepdown": 1.5, "finish": true})),
        ("ball-6", false, json!({"kind": "area", "svg": "M0 0 L60 0 L60 40 L30 20 L0 40 Z", "width": 80, "x": 40, "y": 30, "depth": 5, "stepdown": 2, "stepover": 1.8, "finish": true})),
        ("up-6", false, json!({"kind": "inlay", "part": "pocket", "text": "L", "height": 60, "x": 60, "y": 30, "depth": 4, "stepdown": 2, "stepover": 2.4, "finish": 0.2})),
        ("up-6", false, json!({"kind": "inlay", "part": "plug", "text": "L", "height": 60, "x": 60, "y": 30, "depth": 4, "stepdown": 3, "finish": 0.2})),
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
        ("up-6", json!({"kind": "contour", "x": 50, "y": 50, "diameter": 40, "finish": "fine"}), "finish must be"),
        ("up-6", json!({"kind": "contour", "x": 50, "y": 50, "diameter": 40, "finish": 2}), "0.05 to 1 mm"),
        ("up-1.5", json!({"kind": "contour", "x": 50, "y": 50, "diameter": 40, "finish": 0.8, "depth": 2}), "less than the radius"),
        ("up-1.5", json!({"kind": "contour", "x": 50, "y": 50, "diameter": 40, "finish": true, "depth": 15}), "Take a longer cutter"),
        ("up-6", json!({"kind": "contour", "x": 50, "y": 50, "diameter": 40, "side": "on", "finish": true}), "side"),
        ("up-6", json!({"kind": "surface", "finish": true}), "finish"),
        ("up-6", json!({"kind": "area", "svg": "M0 0H60V60H0Z M20 20V40H40V20Z", "x": 50, "y": 30, "depth": 18, "finish": true}), "would be loose"),
        ("up-6", json!({"kind": "inlay", "part": "pocket", "x": 50, "y": 50, "diameter": 40, "vee_angle": 60, "finish": true}), "finish"),
    ] {
        let e = ask(id, shape);
        assert!(e.contains(word), "{e}");
    }
    // through a thin board without tabs the slope of a V cutter takes more than the allowance
    let shape = json!({"kind": "contour", "x": 50, "y": 50, "diameter": 40, "depth": 4, "finish": 0.1, "tabs": false, "clearance": 10, "rpm": 18000, "feed": 2000, "plunge": 400});
    let e = millroom_cam::answer(&json!({"shape": shape, "tool": tool("v90-12.7", false), "stock": [0, 0, -4, 200, 120, 0]})).unwrap_err();
    assert!(e.contains("straight cutter"), "{e}");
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
fn the_cutter_steps_up_at_the_start_of_every_tab() {
    // a slow climb leaves less wood in the tab than asked for; rounding on a later lap once caused it at most sizes
    for (id, centre) in [("up-6", false), ("up-6", true)] {
        for i in 0..30 {
            let (w, h) = (50.0 + 1.7 * i as f64, 40.0 + 1.3 * i as f64);
            for more in [json!({}), json!({"lead": true}), json!({"tabs": 5, "tab_width": 6}), json!({"side": "inside"})] {
                let mut shape = json!({"kind": "contour", "x": 30, "y": 15, "width": w, "height": h, "depth": 18, "stepdown": 3});
                shape.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                let (nc, _) = check(id, centre, BOARD, shape);
                let mut steps = 0;
                for (g, a, b, _) in moves(&nc) {
                    let up = b[2] - a[2];
                    if g > 0 && up > 0.4 {
                        steps += 1;
                        let run = (b[0] - a[0]).hypot(b[1] - a[1]);
                        assert!(run < 0.01, "{id} {w} x {h} {more}: up {up} mm over {run} mm");
                    }
                }
                assert!(steps >= 4, "{id} {w} x {h} {more}: {steps} steps up");
            }
        }
    }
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
    let finished = |x: f64| json!({"kind": "contour", "x": x, "y": 60, "diameter": 50, "depth": 18, "finish": true});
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
        // a finishing pass makes the kerf wider
        (vec![round(60.0, 50.0), finished(116.1)], vec!["the cutter needs 6.25 mm"]),
        (vec![round(60.0, 50.0), finished(116.3)], vec![]),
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

/// The program in short straight steps, with whether it is in the finishing lap: (from, to, G0, lap).
fn steps(nc: &str) -> Vec<([f64; 3], [f64; 3], bool, bool)> {
    // a comment holds for the lines that follow it
    let mut out: Vec<([f64; 3], [f64; 3], bool, bool)> = vec![];
    let (mut lap, mut text) = (false, String::from("G0 Z50\n"));
    let mut parts: Vec<(bool, String)> = vec![];
    for l in nc.lines() {
        if l.starts_with('(') {
            parts.push((lap, std::mem::take(&mut text)));
            lap = l == "(FINISHING LAP)" || lap && l.contains("NO ROOM");
        }
        text += &format!("{l}\n");
    }
    parts.push((lap, text));
    let mut at = [0.0, 0.0, 50.0];
    for (lap, text) in parts {
        let from = format!("G0 X{} Y{} Z{}\n", at[0], at[1], at[2]);
        for (g, a, b, c) in moves(&(from + &text)).into_iter().skip(1) {
            let r = (a[0] - c[0]).hypot(a[1] - c[1]);
            let (u, v) = ((a[1] - c[1]).atan2(a[0] - c[0]), (b[1] - c[1]).atan2(b[0] - c[0]));
            let turn = if g == 3 { (v - u).rem_euclid(std::f64::consts::TAU) } else { -(u - v).rem_euclid(std::f64::consts::TAU) };
            let long = if g > 1 { turn.abs() * r } else { (b[0] - a[0]).hypot(b[1] - a[1]) };
            let n = (long / 0.25).ceil().max(1.0) as usize;
            let mut last = a;
            for i in 1..=n {
                let t = i as f64 / n as f64;
                let z = a[2] + t * (b[2] - a[2]);
                let q = if i == n { b } else if g > 1 { [c[0] + r * (u + t * turn).cos(), c[1] + r * (u + t * turn).sin(), z] } else { [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), z] };
                out.push((last, q, g == 0, lap));
                last = q;
            }
            at = b;
        }
    }
    out
}

/// How far the outside of the box 30..150 x 30..90 is from a point, below 0 inside it.
fn off_box(p: [f64; 3]) -> f64 {
    let (x, y) = ((30.0 - p[0]).max(p[0] - 150.0), (30.0 - p[1]).max(p[1] - 90.0));
    if x > 0.0 && y > 0.0 { x.hypot(y) } else { x.max(y) }
}

/// Length around the box at which a point lies next to it, corner by corner; None beside a corner.
fn along_box(p: [f64; 3]) -> Option<f64> {
    let (inx, iny) = (p[0] > 30.0 && p[0] < 150.0, p[1] > 30.0 && p[1] < 90.0);
    match (inx, iny) {
        (true, false) if p[1] < 60.0 => Some(p[0] - 30.0),
        (false, true) if p[0] > 90.0 => Some(120.0 + p[1] - 30.0),
        (true, false) => Some(180.0 + 150.0 - p[0]),
        (false, true) => Some(300.0 + 90.0 - p[1]),
        _ => None,
    }
}

/// What a finishing pass promises, read from the program: radius 3 outside the box, board 18 thick.
fn finished_well(nc: &str, f: f64, tabs: bool) -> Result<(), String> {
    let s = steps(nc);
    let (rough, lap): (Vec<_>, Vec<_>) = s.iter().copied().partition(|m| !m.3);
    let deep = |z: f64| z < 0.0;
    let say = |ok: bool, t: String| if ok { Ok(()) } else { Err(t) };
    for (a, b, rapid, last) in &s {
        say(!rapid || a[2].min(b[2]) >= 0.0 || a[..2] == b[..2], format!("G0 in the wood {a:?} {b:?}"))?;
        let least = if *last { 3.0 } else { 3.0 + f };
        say(!deep(b[2]) || off_box(*b) > least - 0.02, format!("{} from the wall at {b:?}", off_box(*b)))?;
        // steep only where it is open: this cutter does not cut at its centre
        let run = (b[0] - a[0]).hypot(b[1] - a[1]);
        if !rapid && b[2] < a[2] - 0.02 && deep(b[2]) && a[2] - b[2] > 0.11 * run {
            let open = rough.iter().any(|m| m.1[2] <= b[2] + 1e-6 && (m.1[0] - b[0]).hypot(m.1[1] - b[1]) < 0.3);
            say(*last && open, format!("straight down {a:?} {b:?}"))?;
        }
    }
    // roughing goes once around at its depth, off the wall by the allowance; the lap goes around at the wall
    let bottom = if tabs { -18.0 } else { -17.0 };
    let low = rough.iter().map(|m| m.1[2]).fold(0.0, f64::min);
    say((low - bottom).abs() < 0.001, format!("roughing goes to {low}"))?;
    say(lap.iter().any(|m| m.1[2] == -18.0), "the lap is not at the bottom".into())?;
    let mut held = 0;
    let mut up = 0.0_f64;
    for k in 0..3600 {
        let s = f64::from(k) / 10.0 + 0.05;
        let here = |list: &[([f64; 3], [f64; 3], bool, bool)], off: f64| {
            list.iter().filter(|m| (off_box(m.1) - off).abs() < 0.02 && along_box(m.1).is_some_and(|x| (x - s).abs() < 0.3)).map(|m| m.1[2]).fold(1.0, f64::min)
        };
        let corner = [0.0, 120.0, 180.0, 300.0, 360.0].iter().any(|c| (s - c).abs() < 1.0);
        if corner {
            continue;
        }
        let z = here(&lap, 3.0);
        say(z <= -15.49, format!("no lap at the wall at {s}: {z}"))?;
        // the wood that is left for the lap is the allowance, where the lap is low
        say(here(&rough, 3.0 + f) <= z + if tabs { 0.3 } else { 1.001 }, format!("no roughing beside the lap at {s}"))?;
        if z > -15.51 {
            up += 0.1;
            say(up < 1.0 || here(&lap, 3.0) < here(&rough, 3.0 + f) + 0.01, format!("roughing cuts the tab at {s}"))?;
        } else if up > 0.0 {
            // the cutter is up over the wood of a tab and a radius on both sides
            say(up > 8.0 + 6.0 - 0.8, format!("a tab of {} mm at {s}", up - 6.0))?;
            (held, up) = (held + 1, 0.0);
        }
    }
    say(if tabs { held >= 4 } else { held == 0 }, format!("{held} tabs"))
}

#[test]
fn a_finishing_pass_takes_what_roughing_left_and_nothing_else() {
    let shape = |f: Value, more: Value| {
        let mut s = json!({"kind": "contour", "x": 30, "y": 30, "width": 120, "height": 60, "depth": 18, "stepdown": 3, "finish": f});
        s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        check("up-6", false, BOARD, s).0
    };
    for (f, mm) in [(json!(true), 0.25), (json!(0.6), 0.6)] {
        for (more, tabs) in [(json!({}), true), (json!({"lead": 4}), true), (json!({"tabs": false}), false), (json!({"tabs": false, "lead": true}), false)] {
            finished_well(&shape(f.clone(), more.clone()), mm, tabs).unwrap_or_else(|e| panic!("{f} {more}: {e}"));
        }
    }
    // not stated, null and false are the program of before
    let plain = shape(Value::Null, json!({}));
    assert_eq!(plain, shape(json!(false), json!({})));
    assert!(!plain.contains("FINISHING"));
    // the check above does see a pass that is broken
    let good = shape(json!(true), json!({}));
    for (what, bad) in [
        ("without the pass", plain.clone()),
        ("tabs cut away", good.replace("Z-15.5", "Z-18")),
        ("roughing at the wall", good.replace("(FINISHING LAP)\n", "")),
        ("no roughing", good.replacen("G0 Z10\n", "(FINISHING LAP)\n", 1)),
    ] {
        assert!(finished_well(&bad, 0.25, true).is_err(), "{what}");
    }
}

#[test]
fn a_neck_too_narrow_for_roughing_is_cut_in_steps() {
    // two rooms with a neck of 6.2 mm: the cutter of 6 goes through, but not with 0.25 mm on both sides
    let rooms = json!({"kind": "area", "depth": 9, "stepdown": 3, "stepover": 2, "finish": true,
        "points": [[20, 20], [60, 20], [60, 36.9], [80, 36.9], [80, 20], [120, 20], [120, 60], [80, 60], [80, 43.1], [60, 43.1], [60, 60], [20, 60]]});
    let (nc, codes) = check("up-6", false, BOARD, rooms);
    assert!(codes.is_empty(), "{codes:?}");
    assert!(nc.contains("(NOT OPENED BY ROUGHING - CUT TO SIZE IN STEPS)"));
    let neck = |m: &&([f64; 3], [f64; 3], bool, bool)| m.1[0] > 62.0 && m.1[0] < 78.0 && m.1[2] < 0.0 && !m.2;
    let s = steps(&nc);
    let mut floor = 0.0_f64;
    for m in s.iter().filter(neck) {
        assert!(m.1[2] >= floor - 3.0 - 1e-6, "{} mm at once in the neck", floor - m.1[2]);
        assert!(!m.3 || floor < -8.99, "the finishing lap goes through fresh wood");
        floor = floor.min(m.1[2]);
    }
    assert_eq!(floor, -9.0);
}

/// Feed moves in short steps, before and after the note of the finishing lap.
fn rough_and_lap(nc: &str) -> [Vec<[f64; 3]>; 2] {
    let at = nc.find("(FINISHING LAP)").expect("a finishing lap");
    let count = moves(&nc[..at]).len();
    let mut out = [vec![], vec![]];
    for (i, (g, a, b, c)) in moves(nc).into_iter().enumerate().filter(|(_, m)| m.0 > 0) {
        let (r, from) = ((a[0] - c[0]).hypot(a[1] - c[1]), (a[1] - c[1]).atan2(a[0] - c[0]));
        let way = if g == 2 { -1.0 } else { 1.0 };
        let turn = way * (way * ((b[1] - c[1]).atan2(b[0] - c[0]) - from)).rem_euclid(std::f64::consts::TAU);
        let long = if g == 1 { (b[0] - a[0]).hypot(b[1] - a[1]) } else { r * turn.abs() };
        let n = (long / 0.1).ceil().max(1.0) as usize;
        let on = |t: f64| {
            let z = a[2] + (b[2] - a[2]) * t;
            if g == 1 { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, z] } else { [c[0] + r * (from + turn * t).cos(), c[1] + r * (from + turn * t).sin(), z] }
        };
        out[usize::from(i >= count)].extend((0..=n).map(|k| on(k as f64 / n as f64)));
    }
    out
}

#[test]
fn the_finishing_lap_meets_no_fresh_wood_beside_the_tabs() {
    // many tabs: close together, and on corners, where roughing is lifted over a longer way than the lap itself needs
    let mut checked = 0;
    for tabs in 2..15 {
        for outline in [json!({"width": 60, "height": 40}), json!({"width": 45, "height": 45, "angle": 20}), json!({"points": [[30, 30], [90, 30], [90, 50], [55, 50], [55, 80], [30, 80]]}),
            json!({"side": "inside", "width": 34, "height": 22, "finish": 1}), json!({"side": "inside", "width": 50, "height": 17, "finish": 1}), json!({"side": "inside", "points": [[30, 30], [90, 30], [60, 75]], "finish": 1})] {
            let mut shape = json!({"kind": "contour", "x": 30, "y": 30, "depth": 18.2, "stepdown": 3, "finish": 0.5, "tabs": tabs, "tab_width": 6,
                "clearance": 8, "rpm": 16000, "feed": 2000, "plunge": 400});
            shape.as_object_mut().unwrap().extend(outline.as_object().unwrap().clone());
            for centre in [true, false] {
                let mut t = tool("up-6", false);
                t["center_cut"] = centre.into();
                let Ok(a) = millroom_cam::answer(&json!({"shape": shape, "tool": t, "stock": [0, 0, -18, 130, 110, 0]})) else { continue };
                let nc = a["source"].as_str().unwrap();
                if !nc.contains("(FINISHING LAP)") {
                    continue;
                }
                checked += 1;
                let [rough, lap] = rough_and_lap(nc);
                for p in lap.iter().filter(|p| p[2] < -15.6) {
                    // a square corner takes 1.41 times the allowance
                    let floor = rough.iter().filter(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 1.6 * shape["finish"].as_f64().unwrap()).map(|q| q[2]).fold(f64::INFINITY, f64::min);
                    // on the slope of 1 in 10 after a tab the lap may be some mm ahead, in a sharp corner most
                    assert!(floor - p[2] < if centre { 0.15 } else { 0.5 }, "{} mm of fresh wood at {p:?}, {shape}", floor - p[2]);
                }
            }
        }
    }
    assert!(checked >= 15, "{checked}");
}

#[test]
fn the_finishing_lap_draws_near_to_the_wall_slowly() {
    let shape = json!({"kind": "contour", "x": 30, "y": 30, "width": 60, "height": 40, "depth": 18.2, "stepdown": 3, "finish": 0.5});
    let (nc, _) = check("up-6", false, BOARD, shape);
    let off = |p: &[f64; 3]| {
        let d = [(30.0 - p[0]).max(p[0] - 90.0).max(0.0), (30.0 - p[1]).max(p[1] - 70.0).max(0.0)];
        d[0].hypot(d[1]) - 3.0
    };
    let [_, lap] = rough_and_lap(&nc);
    let first = lap.iter().position(|p| off(p) < 0.01).unwrap();
    assert!(off(&lap[0]) > 0.4);
    let way: f64 = lap[..=first].windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    assert!(way > 3.0, "0.5 mm nearer within {way} mm");
}

#[test]
fn without_tabs_the_part_comes_loose_at_the_end_of_one_lap() {
    let job = |depth: f64, step: f64| json!({"kind": "contour", "x": 30, "y": 30, "width": 60, "height": 40, "depth": depth, "stepdown": step, "tabs": false, "finish": true,
        "clearance": 8, "rpm": 16000, "feed": 2000, "plunge": 400});
    let post = |shape: Value| millroom_cam::answer(&json!({"shape": shape, "tool": tool("up-6", false), "stock": [0, 0, -18, 130, 110, 0]}));
    for (depth, step) in [(19.0, 1.5), (18.2, 0.5), (18.2, 1.0), (19.0, 3.0), (18.0, 0.3)] {
        let nc = post(job(depth, step)).unwrap()["source"].as_str().unwrap().to_string();
        let [rough, lap] = rough_and_lap(&nc);
        assert!(rough.iter().all(|p| p[2] > -17.7 + 1e-6 - 0.01), "something holds the part until its last lap, {depth} {step}");
        let low: Vec<_> = lap.windows(2).filter(|w| w[1][2] < -17.99).collect();
        let long: f64 = low.iter().map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        // 224 mm around, and the slope down
        assert!(long < 224.0 + 20.0, "{long} mm through the board, {depth} {step}");
    }
    assert!(post(job(19.0, 1.0)).unwrap_err().contains("at least that stepdown"));
}

#[test]
fn no_lead_is_missed_that_was_not_asked_for() {
    let mut t = tool("up-6", false);
    t["center_cut"] = false.into();
    let shape = json!({"kind": "contour", "x": 30, "y": 30, "width": 30, "height": 20, "depth": 6, "stepdown": 3, "finish": 0.5, "clearance": 8, "rpm": 16000, "feed": 2000, "plunge": 400});
    let a = millroom_cam::answer(&json!({"shape": shape, "tool": t, "stock": [0, 0, -6, 100, 80, 0]})).unwrap();
    assert!(!a["source"].as_str().unwrap().contains("LEAD"));
}
