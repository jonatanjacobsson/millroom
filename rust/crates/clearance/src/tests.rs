use crate::clearance;
use serde_json::{json, Value};

fn tool(shank: f64, stickout: f64) -> Value {
    custom(shank, stickout, 20.0, 20.0)
}

fn custom(shank: f64, stickout: f64, flute: f64, nut: f64) -> Value {
    json!({"number": 1, "tip": "flat", "diameter": 6, "flute": flute, "shank": shank,
           "stickout": stickout,
           "collet_nut": {"diameter": nut, "length": 15}, "body": {"diameter": 60, "length": 60}})
}

fn mv(line: u64, rapid: bool, x: f64, y: f64, z: f64) -> Value {
    json!({"line": line, "rapid": rapid, "tool": 1, "x": x, "y": y, "z": z, "a": 0})
}

fn block() -> Value {
    json!({"kind": "box", "min": [-30, -30, -20], "max": [30, 30, 0]})
}

fn run(stock: Value, tool: Value, start: Value, moves: Vec<Value>, margin: f64) -> Value {
    clearance(&json!({
        "stock": stock, "tools": [tool], "start": start, "moves": moves,
        "margin_mm": margin, "cell_mm": 0.5, "rapid_models": ["straight"],
    }))
    .unwrap()
}

fn s(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z, "a": 0})
}

fn total(r: &Value) -> f64 {
    r["error_mm"]["total"].as_f64().unwrap()
}

#[test]
fn approach_gap_matches_closed_form() {
    // Flat tip 2 mm above the block top: the gap is 2 mm.
    let r = run(
        block(),
        tool(6.0, 40.0),
        s(0.0, 0.0, 20.0),
        vec![mv(1, true, 0.0, 0.0, 2.0)],
        1.0,
    );
    assert_eq!(r["findings_total"], 0, "{r}");
    let c = &r["closest"]["T1"];
    let lb = c["gap_lower_bound_mm"].as_f64().unwrap();
    assert!(lb <= 2.0 && lb >= 2.0 - total(&r) - 1e-9, "{c}");
    // 0.5 mm above is inside the margin of 1 mm.
    let r = run(
        block(),
        tool(6.0, 40.0),
        s(0.0, 0.0, 20.0),
        vec![mv(1, true, 0.0, 0.0, 0.5)],
        1.0,
    );
    assert_eq!(r["verdict"], "WITHIN MARGIN", "{r}");
    assert_eq!(r["findings"][0]["kind"], "within_margin");
    // Closer than the grid error: contact cannot be excluded.
    let r = run(
        block(),
        tool(6.0, 40.0),
        s(0.0, 0.0, 20.0),
        vec![mv(1, true, 0.0, 0.0, 0.1)],
        1.0,
    );
    assert_eq!(r["verdict"], "CONTACT NOT EXCLUDED", "{r}");
    // Below the top is a rapid through material.
    let r = run(
        block(),
        tool(6.0, 40.0),
        s(0.0, 0.0, 20.0),
        vec![mv(1, true, 0.0, 0.0, -1.0)],
        1.0,
    );
    assert_eq!(r["verdict"], "FINDINGS", "{r}");
    let f = &r["findings"][0];
    assert_eq!(
        (f["kind"].as_str(), f["part"].as_str(), f["move"].as_str()),
        (Some("collision"), Some("flute"), Some("rapid"))
    );
    assert!((f["depth_mm"].as_f64().unwrap() - 1.0).abs() < 1.0, "{f}");
}

#[test]
fn feed_cuts_and_rapid_out_of_the_cut_is_allowed() {
    let moves = vec![
        mv(1, false, 0.0, 0.0, -3.0),
        mv(2, false, 10.0, 0.0, -3.0),
        mv(3, true, 10.0, 0.0, 10.0),
    ];
    let r = run(block(), tool(6.0, 40.0), s(0.0, 0.0, 5.0), moves, 1.0);
    // Shank and flute have the same diameter, so the shank sits in the slot with no gap: it is
    // reported as within margin, never as a collision, and the rapid out of the slot is not.
    assert!(
        r["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["kind"] != "collision"),
        "{r}"
    );
    assert!(
        r["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["move"] == "feed" || f["line"] != 3),
        "{r}"
    );
}

#[test]
fn feed_into_material_with_a_wider_shank_is_a_collision() {
    // The flute (6) cuts a slot to 2 mm below the top; the shank (12) is wider and the tip is
    // 2 mm down with the flute 20 mm long, so the shank starts 18 mm up. Cut deeper than the
    // flute and the shank meets the material.
    let r = run(
        block(),
        custom(12.0, 40.0, 5.0, 20.0),
        s(0.0, 0.0, 5.0),
        vec![mv(1, false, 0.0, 0.0, -8.0)],
        1.0,
    );
    let f = r["findings"].as_array().unwrap();
    assert!(
        f.iter()
            .any(|f| f["part"] == "shank" && f["kind"] == "collision"),
        "{r}"
    );
}

#[test]
fn collet_nut_hits_a_wall() {
    // A wall 10 mm from the axis, tool 1 low enough for the nut (radius 10) to reach it.
    let wall = json!({"kind": "box", "min": [10.0, -30, -20], "max": [30, 30, 0]});
    let low = run(
        wall.clone(),
        custom(6.0, 3.0, 2.5, 24.0),
        s(0.0, 0.0, 5.0),
        vec![mv(1, true, 0.0, 0.0, -5.0)],
        1.0,
    );
    // The nut starts 3 mm above the tip, at z 2 now; the wall tops at 0, so the nut is 0.. below the top.
    assert!(
        low["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["part"] == "collet_nut"),
        "{low}"
    );
    let high = run(
        wall,
        custom(6.0, 30.0, 2.5, 24.0),
        s(0.0, 0.0, 5.0),
        vec![mv(1, true, 0.0, 0.0, -5.0)],
        1.0,
    );
    assert!(
        high["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["part"] != "collet_nut"),
        "{high}"
    );
}

#[test]
fn missing_dimensions() {
    let mut t = tool(6.0, 40.0);
    t.as_object_mut().unwrap().remove("collet_nut");
    let r = run(
        block(),
        t,
        s(0.0, 0.0, 20.0),
        vec![mv(1, true, 0.0, 0.0, 10.0)],
        1.0,
    );
    assert_eq!(
        r["verdict"], "NO FINDINGS IN CHECKED PARTS (INCOMPLETE)",
        "{r}"
    );
    assert!(r["not_checked"].as_array().unwrap().len() >= 2);
    let mut t = tool(6.0, 40.0);
    t.as_object_mut().unwrap().remove("stickout");
    let e = clearance(&json!({"stock": block(), "tools": [t], "moves": [], "margin_mm": 1}))
        .unwrap_err();
    assert!(e.contains("stickout"), "{e}");
}

#[test]
fn rotary_uses_the_angle() {
    // Square bar 10 x 10 about the X axis. A flat 2 mm tool at y = 7 is 1 mm off the face at A 0
    // and inside the corner at A 45 (the corner reaches 7.07).
    let bar = json!({"kind": "box", "min": [0, -5, -5], "max": [50, 5, 5]});
    let t = json!({"number": 1, "tip": "flat", "diameter": 2, "flute": 10, "shank": 2, "stickout": 30,
                   "collet_nut": {"diameter": 10, "length": 10}, "body": {"diameter": 20, "length": 20}});
    let m = |a: f64| json!({"line": 1, "rapid": true, "tool": 1, "x": 25, "y": 7, "z": 0, "a": a});
    let go = |a: f64| {
        clearance(
            &json!({"stock": bar, "tools": [t], "start": {"x": 25, "y": 7, "z": 20, "a": a},
                          "moves": [m(a)], "margin_mm": 0.5, "cell_mm": 0.25,
                          "rapid_models": ["straight"]}),
        )
        .unwrap()
    };
    let r0 = go(0.0);
    let g = r0["closest"]["T1"]["gap_lower_bound_mm"].as_f64().unwrap();
    assert!(g <= 1.0, "{r0}");
    // At A 0 the nearest part is 1 mm away (the flute side), at 45 it overlaps.
    let est = r0["closest"]["T1"]["gap_estimate_mm"].as_f64().unwrap();
    assert!((est - 1.0).abs() <= total(&r0), "{r0}");
    let r45 = go(45.0);
    assert_eq!(r45["verdict"], "FINDINGS", "{r45}");
}

#[test]
fn dog_leg_rapid() {
    // A pillar between start and end. The straight line clears it, Z first does not.
    let pillar = json!({"kind": "box", "min": [8.0, -5.0, -20.0], "max": [12.0, 5.0, 0.0]});
    let t = json!({"number": 1, "tip": "flat", "diameter": 2, "flute": 10, "shank": 2, "stickout": 20,
                   "collet_nut": {"diameter": 6, "length": 10}, "body": {"diameter": 10, "length": 20}});
    let go = |models: Vec<&str>| {
        clearance(&json!({"stock": pillar, "tools": [t],
            "start": {"x": 0, "y": 0, "z": 10, "a": 0},
            "moves": [{"line": 1, "rapid": true, "tool": 1, "x": 30, "y": 0, "z": -5, "a": 0}],
            "margin_mm": 0.5, "cell_mm": 0.25, "rapid_models": models}))
        .unwrap()
    };
    assert_eq!(go(vec!["straight"])["findings_total"], 0);
    let r = go(vec!["straight", "z_first", "z_last"]);
    let f = r["findings"].as_array().unwrap();
    assert!(
        !f.is_empty() && f.iter().all(|f| f["path_model"] == "z_first"),
        "{r}"
    );
}

#[test]
fn closed_mesh_stock_matches_the_box() {
    let p = [
        0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 10.0, 10.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 10.0, 0.0,
        10.0, 10.0, 10.0, 10.0, 0.0, 10.0, 10.0,
    ];
    let i = [
        0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6, 1, 2, 6, 1, 6, 5,
        3, 0, 4, 3, 4, 7,
    ];
    let mesh = json!({"kind": "mesh", "positions": &p[..], "indices": &i[..]});
    let t = json!({"number": 1, "tip": "flat", "diameter": 2, "flute": 10, "shank": 2, "stickout": 20,
                   "collet_nut": {"diameter": 6, "length": 10}, "body": {"diameter": 10, "length": 20}});
    let r = run(
        mesh,
        t,
        s(5.0, 5.0, 30.0),
        vec![mv(1, true, 5.0, 5.0, 10.7)],
        0.5,
    );
    let g = r["closest"]["T1"]["gap_estimate_mm"].as_f64().unwrap();
    assert!((g - 0.7).abs() <= total(&r), "{r}");
    let r = run(
        json!({"kind": "mesh", "positions": &p[..], "indices": &i[..], "offset": [0, 0, 2]}),
        json!({
        "number": 1, "tip": "flat", "diameter": 2, "flute": 10, "shank": 2, "stickout": 20,
        "collet_nut": {"diameter": 6, "length": 10}, "body": {"diameter": 10, "length": 20}}),
        s(5.0, 5.0, 30.0),
        vec![mv(1, true, 5.0, 5.0, 10.7)],
        0.5,
    );
    assert_eq!(r["verdict"], "FINDINGS", "{r}");
}

#[test]
fn protected_tube() {
    // A tube wall at radius 10 to 12. The flute (radius 3) is at x 4: its edge is 3 from the wall.
    let tube = json!({"name": "wall", "kind": "tube_z", "center": [0, 0], "r_in": 10, "r_out": 12, "z0": -20, "z1": 0});
    let stock = json!({"kind": "box", "min": [-30, -30, -40], "max": [30, 30, -30]});
    let t = tool(6.0, 40.0);
    let go = |x: f64, margin: f64| {
        clearance(&json!({"stock": stock, "tools": [t], "start": {"x": x, "y": 0, "z": -10, "a": 0},
            "moves": [{"line": 1, "rapid": false, "tool": 1, "x": x, "y": 0.0, "z": -10, "a": 0}],
            "protected": [tube], "margin_mm": margin, "cell_mm": 0.5, "rapid_models": ["straight"]}))
        .unwrap()
    };
    let r = go(4.0, 1.0);
    assert_eq!(r["findings_total"], 0, "{r}");
    let c = r["closest"]["T1"]["gap_estimate_mm"].as_f64().unwrap();
    assert!((c - 3.0).abs() <= total(&r) + 0.5, "{r}");
    assert_eq!(r["closest"]["T1"]["target"], "wall");
    let r = go(6.5, 1.0);
    assert!(r["findings_total"].as_u64().unwrap() > 0, "{r}");
}

#[test]
fn safe_height_and_route() {
    let wall = json!({"kind": "box", "min": [10.0, -30, -20], "max": [12.0, 30, 0]});
    let t = json!({"number": 1, "tip": "flat", "diameter": 2, "flute": 10, "shank": 2, "stickout": 20,
                   "collet_nut": {"diameter": 6, "length": 10}, "body": {"diameter": 10, "length": 20}});
    let base = |op: &str| {
        json!({"op": op, "stock": wall, "tools": [t], "tool": 1,
            "from": {"x": 0, "y": 0, "z": -10, "a": 0}, "to": {"x": 22, "y": 0, "z": -10, "a": 0},
            "z_min": -15, "z_max": 30, "margin_mm": 1.0, "cell_mm": 0.5})
    };
    let r = clearance(&base("safe_height")).unwrap();
    let z = r["safe_z_mm"].as_f64().unwrap();
    let err = r["error_mm"].as_f64().unwrap();
    // The flat tip passes the wall top at z 0 with the margin: z in [margin, margin + error + grid].
    assert!(z >= 1.0 - 1e-6 && z <= 1.0 + err + 0.5, "{r}");
    let r = clearance(&base("route")).unwrap();
    let w = r["route"].as_array().unwrap();
    assert_eq!(w.len(), 4, "{r}");
    assert!(w[1]["z"].as_f64().unwrap() >= 1.0);
}

#[test]
fn deterministic_and_fast_on_a_long_program() {
    let t = tool(6.0, 40.0);
    let mut moves = Vec::new();
    for i in 0..20000u64 {
        let a = i as f64 * 0.01;
        moves.push(mv(
            i + 1,
            false,
            20.0 * a.cos(),
            20.0 * a.sin(),
            -1.0 - (i % 7) as f64 * 0.1,
        ));
    }
    let req = json!({"stock": {"kind": "box", "min": [-30, -30, -20], "max": [30, 30, 0]},
        "tools": [t], "start": {"x": 20, "y": 0, "z": 5, "a": 0}, "moves": moves,
        "margin_mm": 1.0, "cell_mm": 0.5, "rapid_models": ["straight"]});
    let a = clearance(&req).unwrap();
    let b = clearance(&req).unwrap();
    assert_eq!(a["findings"], b["findings"]);
    assert_eq!(a["closest"], b["closest"]);
}
