//! The machine and the job as the check sees them: tool assembly bodies, plate, stock, fixtures.
//! Every number comes from the request (web/setup-geometry.json, the job); nothing is defaulted silently.
use millroom_geom::{Cutter, Tip};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    /// Revolved about the tool axis.
    Cyl(f64),
    /// Axis aligned in X and Y, relative to the tool axis: x in [-hx, hx], y in [y0, y1].
    Rect { x0: f64, x1: f64, y0: f64, y1: f64 },
}

#[derive(Clone, Debug)]
pub struct Body {
    pub part: &'static str,
    pub est: bool,
    pub shape: Shape,
    /// Heights above the tip.
    pub z0: f64,
    pub z1: f64,
}

#[derive(Clone, Debug)]
pub struct Tool {
    pub number: u32,
    pub cutter: Cutter,
    pub stickout: f64,
    /// Everything above the flute, nearest to the tip first (shank first).
    pub bodies: Vec<Body>,
    pub center_cut: Option<bool>,
    pub max_plunge: Option<f64>,
}

pub struct Plate {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub z0: f64,
    pub z1: f64,
}

pub struct Job {
    pub stock: [f64; 6],
    /// Of a bar on the A axis.
    pub section: millroom_geom::Section,
    pub fixtures: Vec<[f64; 6]>,
    pub allowance: f64,
    pub tools: BTreeMap<u32, Result<Tool, String>>,
    pub plate: Option<Plate>,
    pub plate_note: Option<String>,
    pub table_z: f64,
    pub start: Option<[f64; 3]>,
    /// Cuts of earlier jobs in the same board, already placed in this job's coordinates.
    pub prior: Vec<Prior>,
    /// Z assembly: height of the nut above the table with Z at its top, and the travel (mm).
    pub z_reach: Option<(f64, f64)>,
}

pub struct Prior {
    pub cutter: Cutter,
    /// Feed moves [x0, y0, z0, a0, x1, y1, z1, a1]. On a flat board they are given without A.
    pub moves: Vec<[f64; 8]>,
}

fn prior_of(job: &Value) -> Result<Vec<Prior>, String> {
    let Some(list) = job.get("prior").filter(|p| !p.is_null()) else { return Ok(vec![]) };
    let list = list.as_array().ok_or("job.prior must be a list")?;
    list.iter()
        .enumerate()
        .map(|(i, p)| {
            let name = format!("prior[{}]", i + 1);
            let t = p.get("tool").ok_or(format!("{name} needs a tool"))?;
            let need = |k: &str| num(t, &[k]).filter(|v| *v > 0.0).ok_or(format!("{name}: tool.{k} is not given"));
            let cutter = Cutter { tip: tip_of(t, need("diameter")?, need("flute")?).map_err(|e| format!("{name}: {e}"))?, diameter: need("diameter")?, flute: need("flute")? };
            let moves = p.get("moves").and_then(Value::as_array).ok_or(format!("{name} needs moves"))?;
            let moves = moves
                .iter()
                .map(|m| {
                    let a = m.as_array().filter(|a| a.len() == 6 || a.len() == 8)?;
                    let mut o = [0.0; 8];
                    for (k, v) in a.iter().enumerate() {
                        o[k + usize::from(a.len() == 6 && k > 2)] = v.as_f64().filter(|v| v.is_finite() && v.abs() < 1e6)?;
                    }
                    Some(o)
                })
                .collect::<Option<Vec<_>>>()
                .ok_or(format!("{name} has a move that is not six numbers, or eight with A"))?;
            Ok(Prior { cutter, moves })
        })
        .collect()
}

fn num(v: &Value, path: &[&str]) -> Option<f64> {
    let mut c = v;
    for k in path {
        c = c.get(k)?;
    }
    c.as_f64().filter(|x| x.is_finite())
}

fn box6(v: &Value, name: &str) -> Result<[f64; 6], String> {
    let a = v.as_array().filter(|a| a.len() == 6).ok_or(format!("{name} needs [x0, y0, z0, x1, y1, z1]"))?;
    let mut o = [0.0; 6];
    for (i, x) in a.iter().enumerate() {
        o[i] = x.as_f64().filter(|x| x.is_finite() && x.abs() < 1e6).ok_or(format!("{name} has a non-numeric value"))?;
    }
    if (0..3).any(|i| o[i] >= o[i + 3]) {
        return Err(format!("{name} needs each minimum below its maximum"));
    }
    Ok(o)
}

fn tip_of(t: &Value, diameter: f64, flute: f64) -> Result<Tip, String> {
    let r = |k: &str| num(t, &[k]);
    match t.get("tip").and_then(Value::as_str) {
        None | Some("flat") => Ok(Tip::Flat),
        Some("ball") => Ok(Tip::Ball),
        Some("bull") => Ok(Tip::Bull(r("corner_radius").ok_or("a bull tip needs corner_radius")?)),
        Some("tapered_ball") => Ok(Tip::TaperedBall {
            tip_radius: r("tip_radius").ok_or("a tapered ball tip needs tip_radius")?,
            angle: r("angle_deg").ok_or("a tapered ball tip needs angle_deg")?,
        }),
        Some("vee") => Ok(Tip::Vee { tip_radius: r("tip_radius").unwrap_or(0.0), angle: r("angle_deg").ok_or("a vee needs angle_deg")? }),
        Some("profile") => millroom_cutters::profile(t, diameter, flute),
        Some(o) => Err(format!("unknown tip {o}")),
    }
}

/// Router and holder bodies above the flute for this stickout, from web/setup-geometry.json. The flute
/// is the cutter itself, the shank runs from the flute to the collet nut underside at `stickout`.
fn bodies(geo: Option<&Value>, t: &Value, cutter: &Cutter, stickout: f64, shank: f64) -> Vec<Body> {
    let mut b = vec![];
    // parts of the cutter itself that do not cut: the bearing at the tip, the neck above a T-slot head
    if let (Some(d), Some(h)) = (num(t, &["bearing_diameter"]), num(t, &["bearing_height"])) {
        b.push(Body { part: "bearing", est: false, shape: Shape::Cyl(d / 2.0), z0: 0.0, z1: h });
    }
    if let (Some(d), Some(h)) = (num(t, &["neck_diameter"]), num(t, &["head_height"])) {
        if cutter.undercut() && h < cutter.flute && t.get("neck_cuts") != Some(&Value::Bool(true)) {
            b.push(Body { part: "neck", est: false, shape: Shape::Cyl(d / 2.0), z0: h, z1: cutter.flute });
        }
    }
    let widest = if cutter.undercut() { 2.0 * cutter.top_radius() } else { cutter.diameter };
    if stickout > cutter.flute {
        b.push(Body { part: "shank", est: false, shape: Shape::Cyl(shank.max(widest) / 2.0), z0: cutter.flute, z1: stickout });
    }
    // the job's holder diameter is the collet nut when the geometry has one: never test the same part twice
    let nut_d = geo.and_then(|g| num(g, &["nut", "diameter"]));
    if let Some(h) = num(t, &["holder"]).filter(|h| nut_d.is_none_or(|n| *h > n + 1e-6)) {
        // the job's holder diameter; its length is not given by the job unless holder_length is
        let len = num(t, &["holder_length"]).unwrap_or(40.0);
        b.push(Body { part: "holder", est: true, shape: Shape::Cyl(h / 2.0), z0: stickout, z1: stickout + len });
    }
    let Some(g) = geo else { return b };
    let v = g.get("visual");
    let nut_h = v.and_then(|v| num(v, &["nut_height"]));
    if let (Some(d), Some(h)) = (num(g, &["nut", "diameter"]), nut_h) {
        b.push(Body { part: "collet_nut", est: true, shape: Shape::Cyl(d / 2.0), z0: stickout, z1: stickout + h });
    }
    let start = num(g, &["body", "start_above_nut"]);
    let clamp0 = num(g, &["clamp", "start_above_nut"]);
    // without a known clamp the body goes all the way up
    let top = v.and_then(|v| num(v, &["router_total_above_nut", "value"]));
    if let (Some(d), Some(s), Some(c)) = (num(g, &["body", "diameter"]), start, clamp0.or(top)) {
        b.push(Body { part: "router_body", est: true, shape: Shape::Cyl(d / 2.0), z0: stickout + s, z1: stickout + c });
    }
    if let (Some(c0), Some(v)) = (clamp0, v) {
        if let (Some(w), Some(dy), Some(h)) = (num(v, &["clamp", "width_x"]), num(v, &["clamp", "depth_y"]), num(v, &["clamp", "height"])) {
            b.push(Body { part: "clamp", est: true, shape: Shape::Rect { x0: -w / 2.0, x1: w / 2.0, y0: -dy / 2.0, y1: dy / 2.0 }, z0: stickout + c0, z1: stickout + c0 + h });
            if let (Some(d), Some(top)) = (num(v, &["housing", "diameter"]), num(v, &["router_total_above_nut", "value"])) {
                b.push(Body { part: "router_housing", est: true, shape: Shape::Cyl(d / 2.0), z0: stickout + c0 + h, z1: stickout + top });
            }
        }
    }
    b
}

/// A neck that does not cut clears no wood: only the head does.
fn without_neck(cutter: Cutter, bodies: &[Body]) -> Result<Cutter, String> {
    let (Some(neck), Tip::Profile(p)) = (bodies.iter().find(|b| b.part == "neck"), cutter.tip) else { return Ok(cutter) };
    let mut own: Vec<[f64; 2]> = p.iter().copied().filter(|q| q[1] <= neck.z0 + 1e-9).collect();
    own.extend([[0.0, neck.z0], [0.0, cutter.flute]]);
    Ok(Cutter { tip: millroom_geom::outline(&own, cutter.diameter, cutter.flute)?, ..cutter })
}

/// A bearing does not cut either: what it passes over stays as high as its top, and is found when the bearing gets there.
fn without_bearing(cutter: Cutter, bodies: &[Body]) -> Result<Cutter, String> {
    let (Some(b), Tip::Profile(p)) = (bodies.iter().find(|b| b.part == "bearing"), cutter.tip) else { return Ok(cutter) };
    let Shape::Cyl(r) = b.shape else { return Ok(cutter) };
    let mut own = vec![[0.0, 0.0], [0.0, b.z1], [r, b.z1]];
    own.extend(p.iter().copied().filter(|q| q[0] > r + 1e-9 && q[1] >= b.z1 - 1e-9));
    Ok(Cutter { tip: millroom_geom::outline(&own, cutter.diameter, cutter.flute)?, ..cutter })
}

fn tool_from(n: u32, t: &Value, geo: Option<&Value>) -> Result<Tool, String> {
    // A shape without its worked out tip must not be taken for a flat end mill.
    let whole = match t.get("tip").and_then(Value::as_str) {
        None if !millroom_cutters::plain(t) => Some(millroom_cutters::resolve(t).map_err(|e| format!("tool T{n}: {e}"))?),
        _ => None,
    };
    let t = whole.as_ref().unwrap_or(t);
    let need = |k: &str| num(t, &[k]).filter(|v| *v > 0.0).ok_or(format!("tool T{n}: {k} is not given"));
    let diameter = need("diameter")?;
    let stickout = need("stickout")?;
    let flute = need("flute")?;
    if flute > stickout {
        return Err(format!("tool T{n}: stickout is shorter than the flute"));
    }
    let shank = num(t, &["shank"]).unwrap_or(diameter);
    let cutter = Cutter { tip: tip_of(t, diameter, flute).map_err(|e| format!("tool T{n}: {e}"))?, diameter, flute };
    let bodies = bodies(geo, t, &cutter, stickout, shank);
    Ok(Tool {
        number: n,
        cutter: without_neck(cutter, &bodies).and_then(|c| without_bearing(c, &bodies)).map_err(|e| format!("tool T{n}: {e}"))?,
        stickout,
        bodies,
        center_cut: t.get("center_cut").and_then(Value::as_bool),
        max_plunge: num(t, &["max_plunge_mm"]),
    })
}

impl Job {
    pub fn parse(job: &Value, geo: Option<&Value>) -> Result<Job, String> {
        let stock = box6(job.get("stock").ok_or("job.stock is required")?, "stock")?;
        let mut fixtures = vec![];
        if let Some(Value::Array(a)) = job.get("fixtures") {
            for (i, f) in a.iter().enumerate() {
                fixtures.push(box6(f, &format!("fixtures[{}]", i + 1))?);
            }
        }
        let allowance = num(job, &["breakthrough_allowance_mm"]).unwrap_or(0.0).max(0.0);
        let mut tools = BTreeMap::new();
        if let Some(Value::Object(m)) = job.get("tools") {
            for (k, t) in m {
                if let Ok(n) = k.parse::<u32>() {
                    tools.insert(n, tool_from(n, t, geo));
                }
            }
        }
        if let (false, Some(t)) = (tools.contains_key(&1), job.get("tool")) {
            tools.insert(1, tool_from(1, t, geo));
        }
        let table_z = stock[2];
        let (plate, plate_note) = plate(job, geo, table_z);
        let start = job.get("start").and_then(Value::as_array).filter(|a| a.len() == 3).and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?]));
        let z_reach = geo.and_then(|g| {
            let top = num(g, &["z", "nut_to_table_at_top"])?;
            let travel = num(g, &["z", "travel"])?;
            // plate_height_mm moves the plate and the router together
            let shift = num(job, &["plate_height_mm"]).zip(num(g, &["plate", "height"])).map_or(0.0, |(h, h0)| h - h0);
            Some((top + shift, travel))
        });
        let section = millroom_geom::Section::read(job.get("section"), stock[4])?;
        Ok(Job { stock, section, fixtures, allowance, tools, plate, plate_note, table_z, start, prior: prior_of(job)?, z_reach })
    }
}

impl Job {
    /// The bar lies along the machine's Y, its chuck at the back, and is judged along X: what follows the cutter
    /// turns with it. Machine X is then Y here, and machine Y is -X.
    pub fn turn_head(&mut self) {
        let turn = |x0: f64, x1: f64, y0: f64, y1: f64| (-y1, -y0, x0, x1);
        if let Some(p) = &mut self.plate {
            (p.x0, p.x1, p.y0, p.y1) = turn(p.x0, p.x1, p.y0, p.y1);
        }
        for body in self.tools.values_mut().flatten().flat_map(|t| &mut t.bodies) {
            if let Shape::Rect { x0, x1, y0, y1 } = &mut body.shape {
                (*x0, *x1, *y0, *y1) = turn(*x0, *x1, *y0, *y1);
            }
        }
    }
}

/// The Z plate keeps its height above the table and follows X and Y. plate_height_mm moves it (and the
/// router) like scripts/workshop.py setup_geometry().
fn plate(job: &Value, geo: Option<&Value>, table_z: f64) -> (Option<Plate>, Option<String>) {
    let Some(g) = geo else { return (None, Some("geometry not given".into())) };
    let (Some(h0), Some(w), Some(front), Some(depth)) = (
        num(g, &["plate", "height"]),
        num(g, &["plate", "width_x"]),
        num(g, &["plate", "front_from_cutter_centre"]),
        num(g, &["plate", "depth_y"]),
    ) else {
        if num(g, &["plate", "height"]).is_some() {
            return (None, Some("only its height above the table is known, not its width and depth; the review warns about everything that reaches that height".into()));
        }
        return (None, Some("plate dimensions missing in geometry".into()));
    };
    let Some(t) = g.get("visual").and_then(|v| num(v, &["plate", "thickness"])) else {
        return (None, Some("plate thickness missing in geometry".into()));
    };
    let h = num(job, &["plate_height_mm"]).unwrap_or(h0);
    (Some(Plate { x0: -w / 2.0, x1: w / 2.0, y0: front, y1: front + depth, z0: table_z + h, z1: table_z + h + t }), None)
}
