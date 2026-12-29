//! The machine, the cutters of the inventory and the underside of a tool.
use crate::np;
use millroom_py::{get_true, item, loads, number, os_error, round, type_error, value, Num, Res};
use serde_json::{json, Map, Value};
use std::f64::consts::PI;
use std::path::Path;

const AXIS_LIMITS: &str = "docs/axis-limits.json";

pub fn read_json(path: &Path) -> Res<Value> {
    loads(&std::fs::read(path).map_err(|e| os_error(&e, path))?)
}

/// The reach is the one the checks use: what the user stated, or docs/axis-limits.json. An old controller export
/// gives it only where that file is missing. Defaults are listed under `not_checked`.
pub struct Machine {
    pub x: [Num; 2],
    pub y: [Num; 2],
    pub z: [Num; 2],
    plate_height: f64,
    pub plate_front: f64,
    pub collet_width: f64,
    pub axis_height: f64,
    pub grip: f64,
    pub source: &'static str,
    /// What nobody stated, so that a default is used.
    pub assumed: Vec<&'static str>,
    /// Largest radius that keeps the part off the Z plate with the cutter at the silhouette.
    pub rotary_r_max: f64,
    pub planar_height_max: f64,
}

impl Machine {
    pub fn read(root: &Path) -> Machine {
        let pair = |a: f64, b: f64| [Num::F(a), Num::F(b)];
        let mut m = Machine {
            x: pair(0.0, 1250.0),
            y: pair(0.0, 816.0),
            z: pair(-160.0, 0.0),
            plate_height: 64.0,
            plate_front: 73.75,
            collet_width: 25.0,
            axis_height: 65.0,
            grip: 10.0,
            source: "defaults (controller export not found)",
            assumed: vec![],
            rotary_r_max: 0.0,
            planar_height_max: 0.0,
        };
        if m.controller(root).is_some() {
            m.source = "research/masso/controller-settings-2026-12-22.json (settings and owner statements, not measured by this tool)";
        }
        if let Some(own) = crate::machine::limits(root) {
            m.stated(root, &own["travel"]);
        } else {
            m.reach_of_the_checks(root);
        }
        m.unit(root);
        m.rotary_r_max = round((m.plate_front - 1.0) / 2.0, 2);
        m.planar_height_max = round(m.plate_height - 2.0, 2);
        m
    }

    /// A copy of the program for somebody else's machine, or one that the start guide has described.
    fn stated(&mut self, root: &Path, travel: &Value) {
        self.source = "the start guide and the measuring steps, as stated by the user";
        let mut assumed = vec![];
        let ends = |axis: &str| Some([number(&travel[axis][0])?, number(&travel[axis][1])?]);
        for (axis, to) in [("X", &mut self.x), ("Y", &mut self.y), ("Z", &mut self.z)] {
            match ends(axis) {
                Some(v) => *to = v,
                None => assumed.push(axis),
            }
        }
        match crate::machine::geometry(root).ok().flatten().and_then(|g| g["plate"]["height"].as_f64()) {
            Some(h) => self.plate_height = h,
            None => assumed.push("the height of the Z plate"),
        }
        self.assumed = assumed;
    }

    fn reach_of_the_checks(&mut self, root: &Path) -> Option<()> {
        let d = read_json(&root.join(AXIS_LIMITS)).ok()?;
        let ends = |axis: &str| {
            let v = &d["axes"][axis]["travel_mm"];
            Some([number(&v[0])?, number(&v[1])?])
        };
        (self.x, self.y, self.z) = (ends("X")?, ends("Y")?, ends("Z")?);
        self.source = "docs/axis-limits.json (stated by the owner, not measured by this tool)";
        Some(())
    }

    fn controller(&mut self, root: &Path) -> Option<()> {
        let d = read_json(&root.join("research/masso/controller-settings-2026-12-22.json")).ok()?;
        let travel = |axis: &str| {
            let v = &d["axes"][axis]["travel_mm"];
            Some([number(&v[0])?, number(&v[1])?])
        };
        (self.x, self.y, self.z) = (travel("X")?, travel("Y")?, travel("Z")?);
        let own = &d["owner_confirmed_2026_12_22"];
        let set = |v: &Value, to: &mut f64| {
            if !v.is_null() {
                *to = v.as_f64()?;
            }
            Some(())
        };
        set(&own["z_plate_mm"]["height_above_table"], &mut self.plate_height)?;
        set(&own["z_plate_mm"]["cutter_centre_to_front_edge"], &mut self.plate_front)?;
        set(&own["collet_nut_mm"]["width"], &mut self.collet_width)
    }

    fn unit(&mut self, root: &Path) -> Option<()> {
        let d = read_json(&root.join(super::rotary::DIMENSIONS)).ok()?;
        self.axis_height = d["centerHeight"]["v"].as_f64()?;
        d["chuckDia"]["v"].as_f64()?;
        self.grip = d["gripLength"]["v"].as_f64()?;
        Some(())
    }

    pub fn travel_x(&self) -> f64 {
        (self.x[1] - self.x[0]).f()
    }

    /// The longer and the shorter side of the cutting area.
    pub fn area(&self) -> [f64; 2] {
        let (x, y) = (self.travel_x(), (self.y[1] - self.y[0]).f());
        [x.max(y), x.min(y)]
    }
}

/// `inventory/cmt.json` by article number.
pub fn inventory(root: &Path) -> Res<Map<String, Value>> {
    let rows = read_json(&root.join("inventory/cmt.json"))?;
    let Value::Array(rows) = rows else { return type_error("inventory/cmt.json is not a list") };
    let mut out = Map::new();
    for r in rows {
        out.insert(millroom_py::str(item(&r, "sku")?), r);
    }
    Ok(out)
}

pub struct Cutter {
    /// The cutter as rust/CARVE.md has it, plus `role`.
    pub json: Value,
    pub number: usize,
    pub diameter: f64,
    pub flute: Option<f64>,
    pub shank: Option<f64>,
    pub stickout: Num,
    /// Tip radius and half angle in radians of a tapered ball.
    pub ball: Option<(f64, f64)>,
}

impl Cutter {
    pub fn new(row: &Value, number: usize, role: &str, stickout: Num) -> Res<Cutter> {
        let sku = millroom_py::str(&row["sku"]);
        let of = millroom_cutters::carving(row).or_else(|e| value(format!("Cutter {sku} {e}")))?;
        let diameter = of["diameter"].clone();
        let ball = match of["tip"].as_str() {
            Some("tapered_ball") => of["tip_radius"].as_f64().zip(of["angle_deg"].as_f64().map(f64::to_radians)),
            Some("ball") => of["tip_radius"].as_f64().map(|r| (r, 0.0)),
            _ => None,
        };
        let size = |key: &str| get_true(row, key).and_then(Value::as_f64);
        Ok(Cutter {
            number,
            diameter: diameter.as_f64().unwrap_or(0.0),
            flute: size("flute"),
            shank: size("shank"),
            stickout,
            ball,
            json: json!({
                "number": number, "sku": row["sku"], "tip": of["tip"], "diameter": diameter, "tip_radius": of["tip_radius"],
                "corner_radius": of["corner_radius"], "angle_deg": of["angle_deg"], "flute": row["flute"],
                "shank": row["shank"], "length": row["length"], "stickout": stickout.json(), "role": role,
            }),
        })
    }

    pub fn sku(&self) -> &str {
        self.json["sku"].as_str().unwrap_or_default()
    }

    pub fn tip_radius(&self) -> Option<f64> {
        get_true(&self.json, "tip_radius").and_then(Value::as_f64)
    }

    /// Points of the underside: offset from the tool axis, height above the tip, and 0 flute, 1 shank or 2 holder.
    /// Rings of points, as far apart as the cells of the height field.
    pub fn rings(&self, collet_width: f64, cell: f64) -> Vec<Ring> {
        let shank = self.shank.unwrap_or(self.diameter) / 2.0;
        let flute = self.flute.unwrap_or(10.0);
        let stickout = self.stickout.f();
        let cut = self.diameter / 2.0;
        let mut out = vec![];
        let mut ring = |rho: f64, h: f64, zone: u8| {
            let apart = [cell, cell * 1.5, 2.0][zone as usize];
            let k = if rho < 1e-9 { 1 } else { ((2.0 * PI * rho / apart).ceil() as usize).max(6) };
            // One cell inward: the grid cannot place a wall closer than that (optimistic by up to a cell).
            let r = (rho - cell).max(0.0);
            for i in 0..k {
                let t = (2 * i) as f64 * PI / k as f64;
                let (sin, cos) = super::trig::sin_cos(t);
                out.push(Ring { da: r * cos, db: r * sin, h, zone });
            }
        };
        match self.ball {
            Some((r, a)) => {
                let (rho_j, h_j) = (r * a.cos(), r * (1.0 - a.sin()));
                for rho in np::arange(0.0, cut + 1e-9, 0.25) {
                    let h = if rho <= rho_j {
                        r - (r * r - rho * rho).max(0.0).sqrt()
                    } else {
                        h_j + (rho - rho_j) / a.tan()
                    };
                    ring(rho, h.min(flute), 0);
                }
            }
            None => np::arange(0.0, cut + 1e-9, 0.5).into_iter().for_each(|rho| ring(rho, 0.0, 0)),
        }
        np::arange(cut + 0.25, shank + 1e-9, 0.25).into_iter().for_each(|rho| ring(rho, flute, 1));
        let holder = np::arange(shank.max(cut) + 0.5, collet_width / 2.0 + 1e-9, 1.5);
        holder.into_iter().for_each(|rho| ring(rho, stickout, 2));
        out
    }
}

pub struct Ring {
    pub da: f64,
    pub db: f64,
    pub h: f64,
    pub zone: u8,
}

/// `"%.4g" % v` for a number of `digits` digits.
pub fn general(v: f64, digits: usize) -> String {
    let text = format!("{:.*e}", digits - 1, v);
    let (number, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let e: i32 = exponent.parse().unwrap_or(0);
    let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.into() };
    if e < -4 || e >= digits as i32 {
        return format!("{}e{}{:02}", trim(number), if e < 0 { '-' } else { '+' }, e.abs());
    }
    trim(&format!("{:.*}", (digits as i32 - 1 - e) as usize, v))
}

/// Python's `max` keeps the first of equals, with its type.
pub fn stickout(asked: Option<f64>, row: &Value) -> Num {
    let flute = get_true(row, "flute").and_then(number);
    let own = asked.unwrap_or_else(|| round(flute.map_or(10.0, Num::f) + 3.0, 1));
    Num::F(own).max(flute.unwrap_or(Num::I(0)) + Num::I(1))
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    #[test]
    fn the_plan_uses_the_same_reach_as_the_checks() {
        let root = std::env::temp_dir().join(format!("millroom-reach-{}", std::process::id()));
        let write = |path: &str, v: Value| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, v.to_string()).unwrap();
        };
        let axes = |x: f64| json!({"axes": {"X": {"travel_mm": [0, x]}, "Y": {"travel_mm": [0, 815]}, "Z": {"travel_mm": [-160, 0]}}});
        write("research/masso/controller-settings-2026-12-22.json", axes(1250.0));
        assert_eq!(Machine::read(&root).travel_x(), 1250.0);
        write(AXIS_LIMITS, axes(1220.0));
        let m = Machine::read(&root);
        assert_eq!((m.travel_x(), m.area(), m.assumed.len()), (1220.0, [1220.0, 815.0], 0));
        // Somebody else's machine: never the owner's reach where theirs is stated, and said where it is not.
        write("web/setup-geometry.json", json!({"plate": {"height": 64}}));
        write(crate::machine::OWN, json!({"setup": {"area_mm": [813, 813], "plate_height_mm": 90}}));
        let m = Machine::read(&root);
        assert_eq!((m.area(), m.planar_height_max, m.assumed), ([813.0, 813.0], 88.0, vec!["Z"]));
        write(crate::measures::FILE, json!({"machine": {"ends_mm": {"X": [0, 800], "Z": [-133, 0]}}}));
        let m = Machine::read(&root);
        assert_eq!((m.travel_x(), m.z[0].f(), m.assumed.len()), (800.0, -133.0, 0));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
