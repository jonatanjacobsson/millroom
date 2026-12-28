//! Cutters for a 3D surface: catalog rows and library cutters as the carving engine wants them.
use crate::{library, resolve, tapered_width};
use serde_json::{json, Value};

/// The tip a shape carves with, or None for a cutter that cannot carve a surface.
pub fn carving_tip(shape: &str) -> Option<&'static str> {
    Some(match shape {
        "straight" | "upcut" | "downcut" | "compression" | "face" => "flat",
        "ball" => "ball",
        "bull" => "bull",
        "tapered_ball" => "tapered_ball",
        "vee" | "engraving" => "vee",
        _ => return None,
    })
}

/// `tip`, `diameter`, `tip_radius`, `corner_radius` and `angle_deg` (per side) of a row.
pub fn carving(row: &Value) -> Result<Value, String> {
    let shape = row["shape"].as_str().unwrap_or("");
    let tip = carving_tip(shape).ok_or(format!("({shape}) cannot carve a surface"))?;
    let mut out = json!({"tip": tip, "diameter": row["diameter"], "tip_radius": row["tip_radius"], "corner_radius": null, "angle_deg": null});
    match tip {
        "flat" => {}
        "tapered_ball" => {
            let of = |k: &str| row[k].as_f64().filter(|v| *v > 0.0);
            let r = of("tip_radius").ok_or("has no tip radius")?;
            let angle = of("angle_deg").or(of("catalog_angle_deg")).ok_or("has no taper angle")?;
            let flute = of("flute").ok_or("has no flute length")?;
            out["angle_deg"] = angle.into();
            out["diameter"] = tapered_width(r, angle, flute).into();
        }
        _ => {
            let t = resolve(row)?;
            for k in ["tip_radius", "corner_radius", "angle_deg"] {
                out[k] = t[k].clone();
            }
        }
    }
    Ok(out)
}

/// The row of a library cutter, with its id as `sku`.
pub fn library_row(id: &str) -> Option<Value> {
    let all = library().ok()?;
    let mut row = all["cutters"].as_array()?.iter().find(|c| c["id"] == id)?["tool"].clone();
    row["sku"] = id.into();
    Some(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_convex_library_cutter_carves() {
        let all = library().unwrap();
        for c in all["cutters"].as_array().unwrap() {
            let row = library_row(c["id"].as_str().unwrap()).unwrap();
            let can = ["flat", "face", "ball", "vee"].contains(&c["group"].as_str().unwrap());
            let t = carving(&row);
            if can {
                assert!(t.unwrap()["diameter"].as_f64().unwrap() > 0.0, "{row}");
            } else if c["group"] != "edge" {
                assert!(t.is_err(), "{row}");
            }
        }
    }

    #[test]
    fn the_catalog_angle_of_an_engraving_cutter_is_the_whole_angle() {
        let t = carving(&json!({"shape": "engraving", "diameter": 6, "flute": 9, "catalog_angle_deg": 35})).unwrap();
        assert_eq!(t["angle_deg"], 17.5);
        let t = carving(&json!({"shape": "tapered_ball", "diameter": 1.6, "flute": 25, "catalog_angle_deg": 4.5, "tip_radius": 0.8})).unwrap();
        assert!((t["diameter"].as_f64().unwrap() - 5.41).abs() < 0.1, "{t}");
    }
}
