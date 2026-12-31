//! Common router cutters. A tool states its `shape` and the sizes that belong to it. `resolve` turns
//! that into `tip` (flat, ball, bull, tapered_ball, vee) or `tip: "profile"` with the outline
//! [[radius, height], …] from the tip up. Nothing is guessed: a size that is missing is an error that
//! names it. Sizes that are derived from others are listed in `notes`.
use millroom_geom::{outline, Cutter, Tip};
use serde_json::{json, Value};

mod carving;
mod library;
mod load;
mod speeds;
mod standard;
pub use carving::{carving, carving_tip, library_row};
pub use library::library;
pub use load::{advice, material_of};
pub use speeds::speeds;
pub use standard::{from_codes, has_codes, sizes, standard, unknown};

/// Largest distance between an arc and its chords in an outline.
const CHORD_MM: f64 = 0.01;

fn num(t: &Value, k: &str) -> Option<f64> {
    t.get(k).and_then(Value::as_f64).filter(|v| v.is_finite())
}

fn above(t: &Value, k: &str) -> Option<f64> {
    num(t, k).filter(|v| *v > 0.0)
}

fn need(t: &Value, k: &str, shape: &str) -> Result<f64, String> {
    above(t, k).ok_or(format!("Unsupported cutter geometry · {shape} needs tool.{k} above 0"))
}

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

/// The `profile` of a tool as a tip.
pub fn profile(t: &Value, diameter: f64, flute: f64) -> Result<Tip, String> {
    outline(&points(t)?, diameter, flute)
}

fn points(t: &Value) -> Result<Vec<[f64; 2]>, String> {
    let bad = "a cutter profile is a list of [radius, height] pairs in mm";
    t.get("profile")
        .and_then(Value::as_array)
        .ok_or(bad)?
        .iter()
        .map(|p| {
            let p = p.as_array().filter(|p| p.len() == 2)?;
            Some([p[0].as_f64()?, p[1].as_f64()?])
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(bad.into())
}

/// Quarter arc from (r, z) out to (r + radius, z + radius). `round` leaves a rounded edge in the wood,
/// otherwise a hollow one.
fn arc(out: &mut Vec<[f64; 2]>, r: f64, z: f64, radius: f64, round: bool) {
    let step = 2.0 * (1.0 - (CHORD_MM / radius).min(0.5)).acos();
    let n = ((std::f64::consts::FRAC_PI_2 / step).ceil() as usize).clamp(4, 48);
    for i in 1..=n {
        let (s, c) = (std::f64::consts::FRAC_PI_2 * i as f64 / n as f64).sin_cos();
        out.push(if round { [r + radius * (1.0 - c), z + radius * s] } else { [r + radius * s, z + radius * (1.0 - c)] });
    }
}

/// Angle per side from the axis. `included_angle_deg` is the whole angle of the point.
fn per_side(t: &Value, shape: &str, notes: &mut Vec<String>) -> Result<f64, String> {
    let a = if let Some(a) = above(t, "included_angle_deg") {
        a / 2.0
    } else if let Some(a) = above(t, "angle_deg") {
        a
    } else if let Some(a) = above(t, "catalog_angle_deg") {
        notes.push(format!("The catalog says {a} degrees and is read as the whole angle of the point, {} per side", a / 2.0));
        a / 2.0
    } else {
        return Err(format!("Unsupported cutter geometry · {shape} needs tool.included_angle_deg or tool.angle_deg (per side)"));
    };
    if a >= 90.0 {
        return Err("tool.angle_deg must be below 90 degrees per side".into());
    }
    Ok(a)
}

/// Radius and height of the plain part at the tip: a bearing or a pilot.
fn pilot(t: &Value, shape: &str) -> Result<(f64, f64), String> {
    let bearing = above(t, "bearing_diameter");
    let d = bearing.or(num(t, "pilot_diameter").filter(|d| *d >= 0.0)).ok_or(format!(
        "Unsupported cutter geometry · {shape} needs tool.pilot_diameter (width at the tip) or tool.bearing_diameter"
    ))?;
    let h = if bearing.is_some() { need(t, "bearing_height", "a cutter with a bearing")? } else { num(t, "pilot_height").unwrap_or(0.0).max(0.0) };
    Ok((d / 2.0, h))
}

/// The largest cutting diameter of a tapered ball: the sphere of radius r blends into the cone at height
/// r(1 - sin a), and the cone widens by tan(a) per mm up to the end of the flute.
fn tapered_width(r: f64, angle: f64, flute: f64) -> f64 {
    let a = angle.to_radians();
    let wide = 2.0 * (r * a.cos() + (flute - r * (1.0 - a.sin())) * a.tan());
    (wide * 1e4).round() / 1e4
}

/// A cutter whose shape needs no working out.
pub fn plain(t: &Value) -> bool {
    matches!(t.get("shape").and_then(Value::as_str), None | Some("straight"))
        && !has_codes(t)
        && t.get("tip").and_then(Value::as_str) != Some("profile")
}

/// Adds `tip` and what follows from the stated sizes. A plain straight cutter comes back unchanged.
pub fn resolve(tool: &Value) -> Result<Value, String> {
    if !tool.is_object() {
        return Err("tool must be an object".into());
    }
    let mut t = from_codes(tool)?;
    let tool = &t.clone();
    let shape = match tool.get("shape") {
        None | Some(Value::Null) => {
            if tool.get("tip").and_then(Value::as_str) != Some("profile") {
                return Ok(t);
            }
            "profile"
        }
        Some(Value::String(s)) => s.as_str(),
        Some(o) => return Err(format!("Unsupported cutter geometry · tool.shape {o}")),
    };
    if shape == "straight" {
        return Ok(t);
    }
    let mut notes: Vec<String> = Vec::new();
    let diameter = need(tool, "diameter", "a cutter")?;
    let mut flute = need(tool, "flute", "a cutter")?;
    let r = diameter / 2.0;
    let mut own: Vec<[f64; 2]> = Vec::new();
    let tip = match shape {
        "upcut" | "downcut" | "compression" | "face" => "flat",
        "drill" => {
            t["angle_deg"] = r6(above(tool, "point_angle_deg").unwrap_or(118.0) / 2.0).into();
            t["tip_radius"] = 0.0.into();
            if above(tool, "point_angle_deg").is_none() {
                notes.push("The point of the drill is taken as 118 degrees".into());
            }
            "vee"
        }
        "ball" => {
            if above(tool, "tip_radius").is_some_and(|v| (v - r).abs() > 1e-3) {
                return Err("tool.tip_radius of a ball cutter must be half of tool.diameter".into());
            }
            t["tip_radius"] = r.into();
            "ball"
        }
        "bull" => {
            if need(tool, "corner_radius", "a bull-nose cutter")? > r {
                return Err("tool.corner_radius must not exceed half of tool.diameter".into());
            }
            "bull"
        }
        "tapered_ball" => {
            let what = "Unsupported cutter geometry · a tapered ball needs tool.tip_radius and tool.angle_deg";
            let angle = above(tool, "angle_deg").or(above(tool, "catalog_angle_deg")).filter(|a| *a < 90.0);
            let (tr, angle) = above(tool, "tip_radius").zip(angle).ok_or(what)?;
            if diameter < 2.0 * tr - 0.01 {
                return Err("tool.diameter must be the widest cutting diameter of a tapered ball cutter, not its tip".into());
            }
            if diameter <= 2.0 * tr + 0.01 {
                // A catalog names the cutter by its tip. How wide it gets follows from the angle and the flute.
                let wide = tapered_width(tr, angle, flute);
                t["diameter"] = wide.into();
                notes.push(format!("tool.diameter {diameter} mm is the tip: the widest cutting diameter is {wide} mm"));
            }
            t["angle_deg"] = angle.into();
            "tapered_ball"
        }
        "vee" | "engraving" | "chamfer" if above(tool, "bearing_diameter").is_none() && above(tool, "pilot_diameter").is_none() => {
            let a = per_side(tool, "a V cutter", &mut notes)?;
            let k = a.to_radians().tan();
            let stated = num(tool, "tip_radius").or(num(tool, "tip_diameter").map(|d| d / 2.0)).filter(|v| *v >= 0.0);
            let mut tr = stated.unwrap_or(0.0);
            if tr >= r {
                return Err("the point of a V cutter must be narrower than tool.diameter".into());
            }
            if (r - tr) / k > flute + 1e-6 {
                let fits = r - flute * k;
                if stated.is_some() || fits > 0.1 * r {
                    return Err(format!(
                        "tool.flute {flute} mm is shorter than the cone: {} degrees per side reach Ø{diameter} mm after {} mm",
                        r6(a),
                        ((r - tr) / k * 100.0).round() / 100.0
                    ));
                }
                // rounded up, so that the cone surely ends inside the flute
                tr = (fits * 1e4).ceil() / 1e4;
                notes.push(format!("The point is taken as {} mm wide: then angle, diameter and flute agree", r6(2.0 * tr)));
            }
            t["angle_deg"] = r6(a).into();
            t["tip_radius"] = tr.into();
            "vee"
        }
        "vee" | "engraving" | "chamfer" => {
            let (p, h) = pilot(tool, "a chamfer cutter")?;
            let a = per_side(tool, "a chamfer cutter", &mut notes)?;
            t["angle_deg"] = r6(a).into();
            own.extend([[p, 0.0], [p, h], [r, h + (r - p) / a.to_radians().tan()]]);
            "profile"
        }
        "roundover" | "cove" | "ogee" => {
            let (p, h) = pilot(tool, shape)?;
            let radius = need(tool, "profile_radius", shape)?;
            own.extend([[p, 0.0], [p, h]]);
            if shape == "ogee" {
                arc(&mut own, p, h, radius, true);
                arc(&mut own, p + radius, h + radius, radius, false);
            } else {
                arc(&mut own, p, h, radius, shape == "roundover");
            }
            let end = own[own.len() - 1];
            if end[0] > r + 1e-3 {
                return Err(format!("tool.diameter {diameter} mm is too small: tip and radius together make {} mm", r6(2.0 * end[0])));
            }
            own.push([r, end[1]]);
            "profile"
        }
        "dovetail" => {
            let a = per_side(tool, "a dovetail cutter", &mut notes)?;
            let neck = r - flute * a.to_radians().tan();
            if neck <= 0.2 {
                return Err("tool.flute is too long for this dovetail: angle and diameter leave no neck".into());
            }
            t["angle_deg"] = r6(a).into();
            own.extend([[r, 0.0], [neck, flute]]);
            "profile"
        }
        "tslot" | "keyhole" => {
            let head = need(tool, "head_height", shape)?;
            let neck = need(tool, "neck_diameter", shape)? / 2.0;
            if neck >= r {
                return Err("tool.neck_diameter must be smaller than tool.diameter".into());
            }
            if let Some(l) = above(tool, "neck_length") {
                flute = r6(head + l);
            }
            if head >= flute {
                return Err("tool.flute must reach above tool.head_height: it is head and neck together, or give tool.neck_length".into());
            }
            t["neck_cuts"] = (shape == "keyhole").into();
            own.extend([[r, 0.0], [r, head], [neck, head], [neck, flute]]);
            "profile"
        }
        "profile" => {
            own = points(tool)?;
            "profile"
        }
        other => return Err(format!("Unsupported cutter geometry · tool.shape {other}")),
    };
    if tip == "profile" {
        let top = own.last().map_or(0.0, |p| p[1]);
        if top > flute + 1e-6 {
            return Err(format!("tool.flute {flute} mm is shorter than the profile, which is {} mm high", r6(top)));
        }
        if top < flute - 1e-6 {
            let edge = own[own.len() - 1][0];
            own.push([edge, flute]);
        }
        own.dedup_by(|b, a| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
        let own: Vec<[f64; 2]> = own.iter().map(|p| [r6(p[0]), r6(p[1])]).collect();
        let c = Cutter { tip: outline(&own, diameter, flute)?, diameter, flute };
        t["profile"] = json!(own);
        t["flute"] = flute.into();
        if c.undercut() {
            t["undercut"] = true.into();
        }
    }
    t["tip"] = tip.into();
    if !notes.is_empty() {
        t["notes"] = json!(notes);
    }
    Ok(t)
}

/// The resolved tool as the cutter of the calculations. Without `tip` it is a flat endmill.
pub fn cutter(t: &Value) -> Result<Cutter, String> {
    let diameter = need(t, "diameter", "a cutter")?;
    let flute = need(t, "flute", "a cutter")?;
    let get = |k: &str| num(t, k).ok_or(format!("tool.{k} is missing"));
    let tip = match t.get("tip").and_then(Value::as_str) {
        None | Some("flat") => Tip::Flat,
        Some("ball") => Tip::Ball,
        Some("bull") => Tip::Bull(get("corner_radius")?),
        Some("tapered_ball") => Tip::TaperedBall { tip_radius: get("tip_radius")?, angle: get("angle_deg")? },
        Some("vee") => Tip::Vee { tip_radius: num(t, "tip_radius").unwrap_or(0.0), angle: get("angle_deg")? },
        Some("profile") => profile(t, diameter, flute)?,
        Some(o) => return Err(format!("unknown tip {o}")),
    };
    Ok(Cutter { tip, diameter, flute })
}

/// Half of the side view [[radius, height], …], from the tip to the end of the flute, for drawings.
pub fn silhouette(c: &Cutter) -> Vec<[f64; 2]> {
    if let Tip::Profile(p) = c.tip {
        return p.to_vec();
    }
    let mut out = vec![];
    let n = if matches!(c.tip, Tip::Flat) { 1 } else { 24 };
    for i in 0..=n {
        let r = c.radius() * i as f64 / n as f64;
        out.push([r6(r), r6(c.height(r).unwrap_or(0.0).min(c.flute))]);
    }
    out.push([c.radius(), c.flute]);
    out
}

/// One request from outside: `{}` lists the library, `{tool, material}` answers for one cutter.
pub fn answer(request: &Value) -> Result<Value, String> {
    if let Some(tool) = request.get("resolve") {
        return Ok(json!({"tool": resolve(tool)?}));
    }
    if let Some(tool) = request.get("codes") {
        let tool = from_codes(tool)?;
        return Ok(json!({"sizes": sizes(&tool), "unknown": unknown(&tool), "tool": tool}));
    }
    let Some(tool) = request.get("tool").filter(|t| !t.is_null()) else {
        return library();
    };
    let t = resolve(tool)?;
    let c = cutter(&t)?;
    let material = request.get("material").and_then(Value::as_str).unwrap_or("softwood");
    Ok(json!({"outline": silhouette(&c), "undercut": c.undercut(), "sizes": sizes(&t), "unknown": unknown(&t), "speeds": speeds(&t, &c, material)?, "tool": t}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_straight_cutter_is_left_alone() {
        let t = json!({"name": "x", "shape": "straight", "diameter": 6, "flute": 20});
        assert_eq!(resolve(&t).unwrap(), t);
    }

    #[test]
    fn a_missing_size_is_named_not_guessed() {
        for (t, word) in [
            (json!({"shape": "vee", "diameter": 6, "flute": 9}), "angle"),
            (json!({"shape": "roundover", "diameter": 30, "flute": 14}), "pilot_diameter"),
            (json!({"shape": "roundover", "diameter": 30, "flute": 14, "pilot_diameter": 10}), "profile_radius"),
            (json!({"shape": "tslot", "diameter": 16, "flute": 14, "head_height": 6}), "neck_diameter"),
            (json!({"shape": "bull", "diameter": 6, "flute": 9}), "corner_radius"),
            (json!({"shape": "wobble", "diameter": 6, "flute": 9}), "wobble"),
        ] {
            let e = resolve(&t).unwrap_err();
            assert!(e.contains(word), "{e}");
        }
    }

    #[test]
    fn roundover_and_cove_are_quarter_circles() {
        let t = |shape: &str| resolve(&json!({"shape": shape, "diameter": 22.7, "flute": 13, "bearing_diameter": 12.7, "bearing_height": 5, "profile_radius": 5})).unwrap();
        for (shape, at) in [("roundover", 5.0 * (1.0f64 - 0.36).sqrt()), ("cove", 5.0 - 5.0 * (1.0f64 - 0.16).sqrt())] {
            let c = cutter(&t(shape)).unwrap();
            assert_eq!(c.height(6.0), Some(0.0));
            // 2 mm out from the bearing
            let h = c.height(6.35 + 2.0).unwrap() - 5.0;
            assert!((h - at).abs() < 0.03, "{shape} {h} {at}");
            assert!(!c.undercut());
        }
    }

    #[test]
    fn undercut_cutters() {
        let d = resolve(&json!({"shape": "dovetail", "diameter": 12.7, "flute": 12.7, "included_angle_deg": 28})).unwrap();
        assert_eq!(d["undercut"], true);
        assert!((cutter(&d).unwrap().top_radius() - (6.35 - 12.7 * 14f64.to_radians().tan())).abs() < 1e-5);
        let k = json!({"shape": "keyhole", "diameter": 9.5, "flute": 5, "head_height": 4.8, "neck_diameter": 4.8, "neck_length": 6.2});
        let k = resolve(&k).unwrap();
        assert_eq!((k["flute"].as_f64(), &k["neck_cuts"]), (Some(11.0), &json!(true)));
        assert_eq!(resolve(&k).unwrap(), k, "a resolved cutter stays the same");
    }

    #[test]
    fn the_owners_lettering_cutter_has_a_point_that_fits() {
        let t = resolve(&json!({"shape": "engraving", "diameter": 6, "flute": 9, "catalog_angle_deg": 35})).unwrap();
        assert_eq!(t["angle_deg"], 17.5);
        assert!((t["tip_radius"].as_f64().unwrap() - 0.1624).abs() < 1e-3, "{t}");
    }

    #[test]
    fn every_cutter_of_the_library_works() {
        let all = library().unwrap();
        let rows = all["cutters"].as_array().unwrap();
        assert!(rows.len() >= 50, "{}", rows.len());
        let mut ids = std::collections::HashSet::new();
        for r in rows {
            assert!(ids.insert(r["id"].as_str().unwrap()), "{r}");
            assert!(r["outline"].as_array().unwrap().len() > 1);
            for k in ["stickout", "holder", "rpm_limit"] {
                assert!(r["tool"].get(k).is_none_or(Value::is_null), "{k} is not known from a table");
            }
        }
    }
}
