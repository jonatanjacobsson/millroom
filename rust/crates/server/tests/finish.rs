//! A finishing lap goes down in a kerf that is open already: no plunge, also for a cutter that does not cut at its centre.
use millroom_server::app::App;
use serde_json::{json, Value};

const TEXT: &str = "Descending cut with non-center-cutting tool";

fn review(op: Value, nc: Option<&str>) -> (String, String) {
    let root = std::env::temp_dir().join(format!("millroom-finish-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut full = json!({"x": 30, "y": 30, "width": 60, "height": 40, "depth": 12.2, "stepdown": 3, "clearance": 8, "rpm": 16000, "feed": 2000, "plunge": 400});
    full.as_object_mut().unwrap().extend(op.as_object().unwrap().clone());
    let job = json!({"material": "Pine", "stock": [0, 0, -12, 120, 100, 0], "breakthrough_allowance_mm": 2,
        "tool": {"name": "u6", "shape": "upcut", "diameter": 6, "flute": 30, "stickout": 45, "shank": 6, "holder": 40, "rpm_limit": 24000, "center_cut": false},
        "operations": [full]});
    let a = App::new(root.clone(), false).analyze(&job, &json!({}), nc).unwrap();
    let _ = std::fs::remove_dir_all(root);
    (a["report"]["errors"].to_string(), a["source"].as_str().unwrap().to_string())
}

#[test]
fn going_down_where_the_cutter_has_passed_is_no_plunge() {
    for op in [json!({"kind": "contour"}), json!({"kind": "contour", "tabs": false}), json!({"kind": "contour", "lead": true}), json!({"kind": "contour", "width": null, "height": null, "x": 60, "y": 50, "diameter": 57.3, "tabs": false}),
        json!({"kind": "area", "stepover": 2, "depth": 6})] {
        let mut op = op;
        op["finish"] = true.into();
        let (errors, nc) = review(op.clone(), None);
        assert!(nc.contains("(FINISHING LAP)") && !errors.contains(TEXT), "{op} {errors}");
    }
}

#[test]
fn a_real_plunge_is_still_one() {
    let (_, nc) = review(json!({"kind": "contour", "finish": true}), None);
    let at = nc.find("(FINISHING LAP)").unwrap();
    let (rough, lap) = nc.split_at(at);
    // into the board far from the kerf, 0.05 mm beside the path, and deeper than the path
    let down = lap.lines().find(|l| l.starts_with("G0 X")).unwrap();
    let x: f64 = down.split(' ').find_map(|w| w.strip_prefix('X')).unwrap().parse().unwrap();
    let y: f64 = down.split(' ').find_map(|w| w.strip_prefix('Y')).unwrap().parse().unwrap();
    let beside = |dx: f64, dy: f64| lap.replacen(down, &format!("G0 X{:.3} Y{:.3}", x + dx, y + dy), 1);
    assert!(review(json!({"kind": "contour", "finish": true}), Some(&format!("{rough}{lap}"))).0.contains(TEXT) == false);
    for (dx, dy) in [(0.0, 20.0), (0.05, 0.05)] {
        assert!(review(json!({"kind": "contour", "finish": true}), Some(&format!("{rough}{}", beside(dx, dy)))).0.contains(TEXT), "{dx} {dy}");
    }
    let z = lap.lines().find(|l| l.starts_with("G1 Z-")).unwrap();
    let deeper = lap.replacen(z, "G1 Z-12.9", 1);
    assert!(review(json!({"kind": "contour", "finish": true}), Some(&format!("{rough}{deeper}"))).0.contains(TEXT));
}
