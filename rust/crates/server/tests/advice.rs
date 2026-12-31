//! Advice about the load of the cutter stands beside the review and changes nothing in it.
use millroom_server::app::App;
use serde_json::{json, Value};

fn review(app: &App, material: &str, nc: Option<&str>) -> Value {
    let job = json!({"material": material, "stock": [0, 0, -18, 300, 200, 0], "breakthrough_allowance_mm": 0.3,
        "tool": {"name": "Upcut 6", "shape": "upcut", "diameter": 6, "flute": 22, "shank": 6, "stickout": 35, "holder": 25, "rpm_limit": 24000, "center_cut": true},
        "operations": [{"kind": "contour", "name": "part", "x": 40, "y": 40, "width": 120, "height": 80, "depth": 18.2,
            "clearance": 5, "rpm": 18000, "feed": 300, "plunge": 200, "stepdown": 9}]});
    app.analyze(&job, &json!({}), nc).unwrap()
}

#[test]
fn advice_changes_nothing_in_the_review() {
    let root = std::env::temp_dir().join(format!("millroom-advice-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let app = App::new(root.clone(), false);
    let (told, quiet) = (review(&app, "Pine", None), review(&app, "Not known", None));
    assert_eq!(told["advice"]["cuts"][0]["says"].as_array().unwrap().len(), 2, "{}", told["advice"]);
    assert!(quiet.get("advice").is_none());
    assert_eq!(told["source"], quiet["source"]);
    for key in ["status", "errors", "findings", "missing", "limitations", "sha256"] {
        assert_eq!(told["report"][key], quiet["report"][key], "{key}");
    }
    assert!(!told["report"].to_string().contains("start rule"));
    // exact bytes from somewhere else: the cuts of the job may not be what they do
    assert!(review(&app, "Pine", told["source"].as_str()).get("advice").is_none());
    let _ = std::fs::remove_dir_all(root);
}
