//! Whose machine it is. In the workshop's own project folder that is machine.json with web/setup-geometry.json. The
//! start guide of the app writes my-machine.json, which then takes the place of both: what the user did not state is
//! absent, never taken from the author's machine, and the checks say that they left it out.
use millroom_py::{loads, value, Res};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const OWN: &str = "my-machine.json";
/// Written beside the files of an installed copy, where the author's sizes must never be used in a check.
pub const INSTALLED: &str = "installed.json";
/// Fields of the profile that need measuring at the machine. The measuring steps ask for them (measures.rs).
const LATER: [&str; 9] = [
    "lua_enabled", "setup_source", "g54_tool_center_bounds_mm", "clearance_z_mm", "lowest_tip_z_mm", "max_feed_mm_min",
    "max_plunge_mm_min", "rpm_range", "installed_tool",
];
/// Taken for a router whose length is not known, in mm above its nut. Longer than those in common use.
const TALL: f64 = 300.0;

fn read(path: &Path) -> Res<Value> {
    loads(&std::fs::read(path).map_err(|e| millroom_py::os_error(&e, path))?)
}

pub fn is_installed(root: &Path) -> bool {
    root.join(INSTALLED).is_file()
}

/// The file with the machine profile that the reviews use.
pub fn profile_path(root: &Path) -> PathBuf {
    let own = root.join(OWN);
    if own.is_file() { own } else { root.join("machine.json") }
}

/// What the user stated in the guide, or null.
pub fn setup(root: &Path) -> Value {
    read(&root.join(OWN)).map_or(Value::Null, |mut p| p["setup"].take())
}

/// The profile of a machine that nobody has described.
pub fn blank() -> Value {
    let mut out = json!({"controller": null, "type": "Mill", "dashboard_level": null, "firmware": null});
    for key in LATER {
        out[key] = Value::Null;
    }
    for key in ["model", "nominal_cut_area_mm", "router"] {
        out[key] = Value::Null;
    }
    out
}

/// Whether the machine is stated to stand on the QCW frame.
fn on_frame(setup: &Value) -> bool {
    setup["frame"] == "qcw"
}

/// The frame of web/table-frame.json is the one for the Journeyman. Those for other sizes have not been measured.
fn frame_measured(setup: &Value) -> bool {
    on_frame(setup) && setup["model"].as_str().is_some_and(|m| m.to_lowercase().contains("journeyman"))
}

/// Whether web/table-frame.json holds for what this machine stands on.
pub fn frame_known(root: &Path) -> bool {
    if root.join(OWN).is_file() { frame_measured(&setup(root)) } else { !is_installed(root) }
}

/// Sizes of the router and the Z assembly for the checks. None: none are known.
pub fn geometry(root: &Path) -> Res<Option<Value>> {
    let author = root.join("web/setup-geometry.json");
    if !root.join(OWN).is_file() && !is_installed(root) {
        return Ok(read(&author).ok());
    }
    Ok(stated(&known(root), &read(&author)?))
}

/// The answers of the start guide with the measures of the Z axis, where there are any.
fn known(root: &Path) -> Value {
    let mut out = setup(root);
    if out.is_null() {
        out = json!({});
    }
    let m = crate::measures::read(root)["machine"].take();
    out["ends_mm"] = m["ends_mm"].clone();
    out["nut_height_mm"] = m["nut_height_mm"].clone();
    if let (Some(lo), Some(hi)) = (m["ends_mm"]["Z"][0].as_f64(), m["ends_mm"]["Z"][1].as_f64()) {
        out["z_travel_mm"] = (hi - lo).into();
    }
    out
}

/// Only what `setup` states. The Makita is a product with fixed sizes, so those of the author's hold for it.
fn stated(setup: &Value, author: &Value) -> Option<Value> {
    let mut out = Map::new();
    match setup["router"].as_str() {
        Some("makita") => {
            out.insert("nut".into(), author["nut"].clone());
            out.insert("body".into(), author["body"].clone());
            let v = &author["visual"];
            out.insert(
                "visual".into(),
                json!({"nut_height": v["nut_height"], "router_total_above_nut": v["router_total_above_nut"]}),
            );
        }
        Some("other") => {
            let d = setup["router_diameter_mm"].as_f64()?;
            let how = "diameter stated in the start guide; taken to begin at the collet nut, which is the widest it can be";
            out.insert("nut".into(), json!({"diameter": d, "status": how}));
            out.insert("body".into(), json!({"diameter": d, "start_above_nut": 0, "status": how}));
            out.insert("visual".into(), json!({"nut_height": 0, "router_total_above_nut": {"value": TALL}}));
        }
        _ => {}
    }
    // How wide and deep the plate is, is not asked: the checks use its height alone and say what they could not tell.
    if let Some(h) = setup["plate_height_mm"].as_f64() {
        out.insert("plate".into(), json!({"height": h, "status": "stated in the start guide"}));
    }
    if let Some(t) = setup["z_travel_mm"].as_f64() {
        let mut z = json!({"travel": t, "status": "stated in the start guide"});
        if let Some(top) = setup["nut_height_mm"].as_f64() {
            z["nut_to_table_at_top"] = top.into();
        }
        out.insert("z".into(), z);
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// The sizes the 3D picture is drawn with. It always shows the author's kind of machine; `unknown` names the parts
/// that are only drawn, so that nothing is reported as hitting them. `frame` false: it stands on a plain table.
pub fn drawing(root: &Path) -> Res<Value> {
    let mut out = read(&root.join("web/setup-geometry.json"))?;
    if !is_installed(root) && !root.join(OWN).is_file() {
        return Ok(out);
    }
    let known = geometry(root)?;
    out["source"] = "Drawn as an Onefinity Elite Journeyman with a Makita router. Parts in `unknown` are not this machine's.".into();
    let router = known.as_ref().is_some_and(|g| g.get("body").is_some());
    out["unknown"] = if router { json!(["plate", "z", "clamp"]) } else { json!(["plate", "z", "clamp", "router"]) };
    out["frame"] = on_frame(&setup(root)).into();
    if let (Some(g), Some("other")) = (known, setup(root)["router"].as_str()) {
        // the shape stays the Makita's, as wide as stated; the check of the server takes the whole length as wide
        out["body"]["diameter"] = g["body"]["diameter"].clone();
        out["visual"]["housing"]["diameter"] = g["body"]["diameter"].clone();
    }
    Ok(out)
}

/// Travel and feed limits. None: use those of the author's controller. Otherwise only what the user stated.
pub fn limits(root: &Path) -> Option<Value> {
    if !is_installed(root) && !root.join(OWN).is_file() {
        return None;
    }
    let setup = known(root);
    let mut travel = json!({});
    for (i, axis) in ["X", "Y"].into_iter().enumerate() {
        if let Some(mm) = setup["area_mm"][i].as_f64() {
            travel[axis] = json!([0.0, mm]);
        }
    }
    if let Some(mm) = setup["z_travel_mm"].as_f64() {
        travel["Z"] = json!([-mm, 0.0]);
    }
    // The ends read from the controller count before the sizes in the start guide.
    for (axis, ends) in setup["ends_mm"].as_object().into_iter().flatten() {
        travel[axis] = ends.clone();
    }
    Some(json!({"feed": {}, "travel": travel, "manual": {}, "source": "the start guide: working area and Z travel as stated by the user"}))
}

/// The answers of the start guide as the content of my-machine.json. Every answer may be left out.
pub fn from_guide(data: &Value) -> Res<Value> {
    if !data.is_object() {
        return value("The machine must be an object");
    }
    let text = |key: &str| match &data[key] {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) if s.chars().count() <= 80 && !s.chars().any(char::is_control) => Ok(Some(s.trim().to_string())),
        _ => value(format!("{key} must be a text of at most 80 characters")),
    };
    let choice = |key: &str, known: &[&str]| match text(key)? {
        Some(s) if !known.contains(&s.as_str()) => value(format!("{key} must be one of {}", known.join(", "))),
        other => Ok(other),
    };
    let area = match &data["area_mm"] {
        Value::Null => Value::Null,
        v => match v.as_array().map(|a| a.iter().map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some([Some(x), Some(y)]) if [x, y].iter().all(|n| (50.0..=10000.0).contains(*n)) => json!([x, y]),
            _ => return value("area_mm must be two numbers from 50 to 10000, X and Y"),
        },
    };
    let router = choice("router", &["makita", "other", "unknown"])?;
    let size = |key: &str, low: f64, high: f64| match &data[key] {
        Value::Null => Ok(None),
        v => match v.as_f64() {
            Some(d) if (low..=high).contains(&d) => Ok(Some(d)),
            _ => value(format!("{key} must be a number from {low} to {high}")),
        },
    };
    let diameter = size("router_diameter_mm", 20.0, 200.0)?;
    let plate = size("plate_height_mm", 1.0, 299.0)?;
    let z_travel = size("z_travel_mm", 10.0, 1000.0)?;
    if router.as_deref() == Some("other") && diameter.is_none() {
        return value("router_diameter_mm is needed for another router. Choose unknown to leave the router out of the check");
    }
    let controller = choice("controller", &["masso5", "masso6", "other"])?;
    let frame = choice("frame", &["qcw", "other"])?;
    let model = text("model")?;
    let mut out = blank();
    out["controller"] = match controller.as_deref() {
        Some("masso5" | "masso6") => "MASSO G3".into(),
        Some(_) => "Not a MASSO".into(),
        None => Value::Null,
    };
    out["firmware"] = match controller.as_deref() {
        Some("masso5") => "v5".into(),
        Some("masso6") => "v6".into(),
        _ => Value::Null,
    };
    out["model"] = json!(model);
    out["nominal_cut_area_mm"] = area.clone();
    out["router"] = match (router.as_deref(), diameter) {
        (Some("makita"), _) => "Makita RT0700 / RT0701 family".into(),
        (Some("other"), Some(d)) => format!("Router with a body of {} mm", millroom_py::format_g(d)).into(),
        _ => Value::Null,
    };
    out["setup"] = json!({
        "model": model, "area_mm": area, "router": router, "controller": controller, "frame": frame,
        "router_diameter_mm": diameter.filter(|_| router.as_deref() == Some("other")),
        "plate_height_mm": plate, "z_travel_mm": z_travel,
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn author() -> Value {
        read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../web/setup-geometry.json")).unwrap()
    }

    #[test]
    fn the_authors_plate_and_height_are_never_passed_on() {
        for setup in [json!({"router": "makita"}), json!({"router": "other", "router_diameter_mm": 80})] {
            let g = stated(&setup, &author()).unwrap();
            assert!(g.get("plate").is_none() && g.get("z").is_none() && g.get("clamp").is_none());
        }
        assert!(stated(&json!({"router": "unknown"}), &author()).is_none());
        assert!(stated(&Value::Null, &author()).is_none());
        // a stated height and travel are used as they are, and bring nothing of the author's with them
        let g = stated(&json!({"plate_height_mm": 90, "z_travel_mm": 133}), &author()).unwrap();
        assert!(g["z"].get("nut_to_table_at_top").is_none());
        let up = stated(&json!({"nut_height_mm": 150, "z_travel_mm": 133}), &author()).unwrap();
        assert_eq!(up["z"]["nut_to_table_at_top"].as_f64(), Some(150.0));
        assert!(stated(&json!({"nut_height_mm": 150}), &author()).is_none()); // of no use without the travel
        let names = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!((names(&g), names(&g["plate"]), names(&g["z"])),
            (vec!["plate".into(), "z".into()], vec!["height".into(), "status".into()], vec!["travel".into(), "status".into()]));
        assert_eq!((g["plate"]["height"].as_f64(), g["z"]["travel"].as_f64()), (Some(90.0), Some(133.0)));
    }

    #[test]
    fn only_the_frame_of_the_journeyman_is_checked() {
        let of = |model: Value, frame: Value| frame_measured(&from_guide(&json!({"model": model, "frame": frame})).unwrap()["setup"]);
        assert!(of(json!("Onefinity Journeyman 48 × 32"), json!("qcw")));
        assert!(!of(json!("Onefinity Foreman 48 × 48"), json!("qcw")) && !of(Value::Null, json!("qcw")));
        assert!(!of(json!("Onefinity Journeyman 48 × 32"), json!("other")) && !of(json!("Onefinity Journeyman 48 × 32"), Value::Null));
        assert!(!frame_measured(&Value::Null));
    }

    #[test]
    fn answers_may_be_left_out_but_not_be_wrong() {
        let empty = from_guide(&json!({})).unwrap();
        assert!(empty["controller"].is_null() && empty["nominal_cut_area_mm"].is_null());
        assert_eq!(from_guide(&json!({"controller": "masso6", "area_mm": [813, 813]})).unwrap()["firmware"], "v6");
        for bad in [
            json!([]), json!({"router": "other"}), json!({"router": "x"}), json!({"frame": "x"}), json!({"area_mm": [1, 2]}),
            json!({"area_mm": [800]}), json!({"model": "a\nb"}), json!({"router": "other", "router_diameter_mm": "80"}),
            json!({"plate_height_mm": 0}), json!({"plate_height_mm": "64"}), json!({"z_travel_mm": 5}),
        ] {
            assert!(from_guide(&bad).is_err(), "{bad}");
        }
    }
}
