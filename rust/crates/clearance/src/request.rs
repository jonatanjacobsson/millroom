//! JSON in, JSON out.
use crate::body::{Body, Shape};
use crate::grid::Grid;
use crate::part::{flute, Part};
use crate::world::{r6, Move, Options, Pose, Report, Tool, World};
use millroom_geom::{Cutter, Mesh, Tip};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

fn num(v: &Value, key: &str, at: &str) -> Result<f64, String> {
    v.get(key)
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .ok_or(format!("{at}: {key} must be a number"))
}

fn pos(v: &Value, key: &str, at: &str) -> Result<f64, String> {
    num(v, key, at).and_then(|x| {
        if x > 0.0 {
            Ok(x)
        } else {
            Err(format!("{at}: {key} must be above 0"))
        }
    })
}

fn opt_num(v: &Value, key: &str, at: &str) -> Result<Option<f64>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => num(v, key, at).map(Some),
    }
}

fn vec3(v: &Value, key: &str, at: &str) -> Result<[f64; 3], String> {
    let a = v
        .get(key)
        .and_then(Value::as_array)
        .filter(|a| a.len() == 3)
        .ok_or(format!("{at}: {key} must be three numbers"))?;
    let mut out = [0.0; 3];
    for (o, x) in out.iter_mut().zip(a) {
        *o = x
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or(format!("{at}: {key} must be three numbers"))?;
    }
    Ok(out)
}

pub fn pose(v: &Value, at: &str) -> Result<Pose, String> {
    Ok(Pose {
        x: num(v, "x", at)?,
        y: num(v, "y", at)?,
        z: num(v, "z", at)?,
        a: opt_num(v, "a", at)?.unwrap_or(0.0),
    })
}

/// A tool: the cutter in the carve format, plus the stack above it. A missing size is an
/// error for the cutter, shank and stickout; a missing nut or body is listed as not checked.
fn tool(v: &Value) -> Result<Tool, String> {
    let n = v
        .get("number")
        .and_then(Value::as_i64)
        .ok_or("tools: every tool needs an integer number")?;
    let at = format!("tool T{n}");
    let diameter = pos(v, "diameter", &at)?;
    let flute_len = pos(v, "flute", &at)?;
    let shank = pos(v, "shank", &at)?;
    let stick = pos(v, "stickout", &at)?;
    let r = diameter / 2.0;
    let tr = opt_num(v, "tip_radius", &at)?;
    let angle = opt_num(v, "angle_deg", &at)?;
    let tip = match v.get("tip").and_then(Value::as_str) {
        Some("flat") => Tip::Flat,
        Some("ball") => Tip::Ball,
        Some("bull") => {
            let c = pos(v, "corner_radius", &at)?;
            if c > r {
                return Err(format!("{at}: corner_radius exceeds the radius"));
            }
            Tip::Bull(c)
        }
        Some("tapered_ball") => {
            let t = tr.filter(|t| *t > 0.0 && *t < r).ok_or(format!(
                "{at}: a tapered ball needs 0 < tip_radius < diameter / 2"
            ))?;
            let a = angle
                .filter(|a| *a > 0.0 && *a < 90.0)
                .ok_or(format!("{at}: a tapered ball needs 0 < angle_deg < 90"))?;
            Tip::TaperedBall {
                tip_radius: t,
                angle: a,
            }
        }
        Some("vee") => {
            let a = angle
                .filter(|a| *a > 0.0 && *a < 90.0)
                .ok_or(format!("{at}: a vee needs 0 < angle_deg < 90"))?;
            let t = tr.unwrap_or(0.0);
            if !(0.0..r).contains(&t) {
                return Err(format!("{at}: a vee tip_radius must be below diameter / 2"));
            }
            Tip::Vee {
                tip_radius: t,
                angle: a,
            }
        }
        Some("profile") => millroom_cutters::profile(v, diameter, flute_len).map_err(|e| format!("{at}: {e}"))?,
        _ => {
            return Err(format!(
                "{at}: tip must be flat, ball, bull, tapered_ball, vee or profile"
            ))
        }
    };
    if stick < flute_len {
        return Err(format!("{at}: stickout is shorter than the flute"));
    }
    if let Some(l) = opt_num(v, "length", &at)? {
        if l < stick {
            return Err(format!("{at}: length is shorter than the stickout"));
        }
    }
    let cutter = Cutter {
        tip,
        diameter,
        flute: flute_len,
    };
    let mut parts = vec![flute(&cutter).map_err(|e| format!("{at}: {e}"))?];
    parts.push(Part::cylinder("shank", shank / 2.0, flute_len, stick));
    let mut not_checked = Vec::new();
    let mut top = stick;
    let stack = |key: &'static str, name: &'static str, parts: &mut Vec<Part>, top: &mut f64| {
        let nc = format!("T{n} {name}: no {key} diameter and length given, not checked");
        let Some(s) = v.get(key).filter(|s| !s.is_null()) else {
            return Ok(Some(nc));
        };
        let d = pos(s, "diameter", &format!("{at} {key}"))?;
        let l = pos(s, "length", &format!("{at} {key}"))?;
        parts.push(Part::cylinder(name, d / 2.0, *top, *top + l));
        *top += l;
        Ok::<_, String>(None)
    };
    match stack("collet_nut", "collet_nut", &mut parts, &mut top)? {
        Some(m) => {
            not_checked.push(m);
            // The body sits above the nut, so its position is unknown too.
            if v.get("body").is_some_and(|b| !b.is_null()) {
                not_checked.push(format!(
                    "T{n} body: its height above the tip needs the collet nut length, not checked"
                ));
            } else {
                not_checked.push(format!(
                    "T{n} body: no body diameter and length given, not checked"
                ));
            }
        }
        None => {
            if let Some(m) = stack("body", "body", &mut parts, &mut top)? {
                not_checked.push(m);
            }
        }
    }
    let mut notes = Vec::new();
    if matches!(tip, Tip::TaperedBall { .. } | Tip::Vee { .. }) {
        notes.push(format!(
            "T{n}: angle_deg is the angle per side from the axis; if the catalog angle is the included angle, give half of it"
        ));
    }
    Ok(Tool {
        number: n,
        parts,
        not_checked,
        notes,
    })
}

fn mesh_of(v: &Value, at: &str) -> Result<(Mesh, [f64; 3]), String> {
    let nums = |k: &str| -> Result<Vec<f64>, String> {
        v.get(k)
            .and_then(Value::as_array)
            .ok_or(format!("{at}: {k} must be a list"))?
            .iter()
            .map(|x| {
                x.as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or(format!("{at}: {k} has a bad number"))
            })
            .collect()
    };
    let off = if v.get("offset").is_some() {
        vec3(v, "offset", at)?
    } else {
        [0.0; 3]
    };
    let mut positions = nums("positions")?;
    for p in positions.as_chunks_mut::<3>().0 {
        for k in 0..3 {
            p[k] += off[k];
        }
    }
    let indices: Vec<u32> = nums("indices")?.into_iter().map(|x| x as u32).collect();
    if !positions.len().is_multiple_of(3) || !indices.len().is_multiple_of(3) || indices.is_empty()
    {
        return Err(format!(
            "{at}: mesh needs 3 numbers per vertex and 3 indices per triangle"
        ));
    }
    let n = (positions.len() / 3) as u32;
    if indices.iter().any(|i| *i >= n) {
        return Err(format!("{at}: mesh index out of range"));
    }
    let mesh = Mesh { positions, indices };
    if !mesh.is_closed() {
        return Err(format!("{at}: mesh is not closed"));
    }
    if mesh.volume() <= 0.0 {
        return Err(format!("{at}: mesh must have outward winding"));
    }
    Ok((mesh, off))
}

fn mesh_bounds(m: &Mesh) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in m.positions.as_chunks::<3>().0 {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

struct Grids {
    cell: f64,
    coarsened: bool,
}

fn pick_cell(lo: [f64; 3], hi: [f64; 3], want: f64, max_cells: usize) -> Grids {
    let mut cell = want;
    loop {
        let d = Grid::dims_for(lo, hi, cell);
        if d[0] * d[1] * d[2] <= max_cells {
            return Grids {
                cell,
                coarsened: cell > want,
            };
        }
        cell *= 1.1;
    }
}

fn stock_grid(v: &Value, want: f64, max_cells: usize) -> Result<(Grid, bool), String> {
    let at = "stock";
    match v.get("kind").and_then(Value::as_str) {
        Some("box") => {
            let (lo, hi) = (vec3(v, "min", at)?, vec3(v, "max", at)?);
            if (0..3).any(|k| hi[k] <= lo[k]) {
                return Err("stock: max must be above min".into());
            }
            let g = pick_cell(lo, hi, want, max_cells);
            let d = Grid::dims_for(lo, hi, g.cell);
            Ok((Grid::from_fn(lo, g.cell, d, |_, _| true), g.coarsened))
        }
        Some("cylinder_x") => {
            let (x0, x1, r) = (num(v, "x0", at)?, num(v, "x1", at)?, pos(v, "radius", at)?);
            if x1 <= x0 {
                return Err("stock: x1 must be above x0".into());
            }
            let (lo, hi) = ([x0, -r, -r], [x1, r, r]);
            let g = pick_cell(lo, hi, want, max_cells);
            let d = Grid::dims_for(lo, hi, g.cell);
            let f = move |l: [f64; 3], h: [f64; 3]| {
                let far = |a: usize| {
                    if l[a] > 0.0 {
                        l[a]
                    } else if h[a] < 0.0 {
                        -h[a]
                    } else {
                        0.0
                    }
                };
                far(1).hypot(far(2)) <= r
            };
            Ok((Grid::from_fn(lo, g.cell, d, f), g.coarsened))
        }
        Some("mesh") => {
            let (mesh, _) = mesh_of(v, at)?;
            let (lo, hi) = mesh_bounds(&mesh);
            let g = pick_cell(lo, hi, want, max_cells);
            let d = Grid::dims_for(lo, hi, g.cell);
            Ok((Grid::from_mesh(&mesh, lo, g.cell, d)?, g.coarsened))
        }
        _ => Err("stock.kind must be box, cylinder_x or mesh".into()),
    }
}

fn protected(v: &Value, i: usize, cell: f64, max_cells: usize) -> Result<Body, String> {
    let at = format!("protected[{i}]");
    let name = v
        .get("name")
        .and_then(Value::as_str)
        .map_or_else(|| format!("protected {i}"), str::to_string);
    let shape = match v.get("kind").and_then(Value::as_str) {
        Some("box") => {
            let (lo, hi) = (vec3(v, "min", &at)?, vec3(v, "max", &at)?);
            if (0..3).any(|k| hi[k] <= lo[k]) {
                return Err(format!("{at}: max must be above min"));
            }
            Shape::Box { lo, hi }
        }
        Some("tube_z") => {
            let c = vec3(v, "center", &at).or_else(|_| {
                let a = v
                    .get("center")
                    .and_then(Value::as_array)
                    .filter(|a| a.len() == 2)
                    .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?, 0.0]))
                    .ok_or(format!("{at}: center must be two numbers"));
                a
            })?;
            let r_in = opt_num(v, "r_in", &at)?.unwrap_or(0.0);
            let r_out = pos(v, "r_out", &at)?;
            let (z0, z1) = (num(v, "z0", &at)?, num(v, "z1", &at)?);
            if r_in < 0.0 || r_in >= r_out || z1 <= z0 {
                return Err(format!("{at}: need 0 <= r_in < r_out and z1 > z0"));
            }
            Shape::Tube {
                c: [c[0], c[1]],
                r_in,
                r_out,
                z0,
                z1,
            }
        }
        Some("mesh") => {
            let (mesh, _) = mesh_of(v, &at)?;
            let (lo, hi) = mesh_bounds(&mesh);
            let g = pick_cell(lo, hi, cell, max_cells);
            let d = Grid::dims_for(lo, hi, g.cell);
            Shape::Mesh(Grid::from_mesh(&mesh, lo, g.cell, d)?)
        }
        _ => return Err(format!("{at}: kind must be box, tube_z or mesh")),
    };
    Ok(Body {
        name,
        shape,
        leaf: cell,
    })
}

fn options(v: &Value, cell: f64) -> Result<Options, String> {
    let margin = num(v, "margin_mm", "request")?;
    if margin < 0.0 {
        return Err("margin_mm must be 0 or more".into());
    }
    let step = opt_num(v, "sample_step_mm", "request")?.unwrap_or(cell);
    if step <= 0.0 {
        return Err("sample_step_mm must be above 0".into());
    }
    let models = match v.get("rapid_models") {
        None | Some(Value::Null) => [
            "straight",
            "independent",
            "z_first",
            "z_last",
            "x_then_y",
            "y_then_x",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect(),
        Some(a) => {
            let list: Vec<String> = a
                .as_array()
                .ok_or("rapid_models must be a list")?
                .iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect();
            for m in &list {
                if ![
                    "straight",
                    "independent",
                    "z_first",
                    "z_last",
                    "x_then_y",
                    "y_then_x",
                ]
                .contains(&m.as_str())
                {
                    return Err(format!("unknown rapid model {m}"));
                }
            }
            list
        }
    };
    let rapid_feed = match v.get("rapid_feed") {
        None | Some(Value::Null) => None,
        Some(f) => {
            let g = |k| pos(f, k, "rapid_feed");
            Some([g("x")?, g("y")?, g("z")?, g("a")?])
        }
    };
    Ok(Options {
        margin,
        sample_step: step,
        track: opt_num(v, "track_mm", "request")?.unwrap_or(5.0).max(0.0),
        models,
        rapid_feed,
        max_findings: opt_num(v, "max_findings", "request")?.map_or(500, |x| x as usize),
        budget: 20000,
    })
}

pub struct Built {
    pub world: World,
    pub coarsened: bool,
    pub build_ms: f64,
    pub not_checked: Vec<String>,
    pub notes: Vec<String>,
}

pub fn build(req: &Value) -> Result<Built, String> {
    let t0 = Instant::now();
    let want = opt_num(req, "cell_mm", "request")?.unwrap_or(0.5);
    if want <= 0.0 {
        return Err("cell_mm must be above 0".into());
    }
    let max_cells = opt_num(req, "max_cells", "request")?.map_or(40_000_000, |x| x as usize);
    let (stock, coarsened) = stock_grid(
        req.get("stock").ok_or("stock is required")?,
        want,
        max_cells,
    )?;
    let cell = stock.cell;
    let opt = options(req, cell)?;
    let mut prot = Vec::new();
    if let Some(list) = req.get("protected").and_then(Value::as_array) {
        for (i, p) in list.iter().enumerate() {
            prot.push(protected(p, i, cell, max_cells)?);
        }
    }
    let mut tools = BTreeMap::new();
    let mut not_checked = Vec::new();
    let mut notes = Vec::new();
    for t in req
        .get("tools")
        .and_then(Value::as_array)
        .ok_or("tools is required")?
    {
        let t = tool(t)?;
        if tools.contains_key(&t.number) {
            return Err(format!("tool T{} is listed twice", t.number));
        }
        not_checked.extend(t.not_checked.iter().cloned());
        notes.extend(t.notes.iter().cloned());
        tools.insert(t.number, t);
    }
    if tools.is_empty() {
        return Err("tools is empty".into());
    }
    Ok(Built {
        world: World {
            stock,
            protected: prot,
            tools,
            opt,
            poses: 0,
            truncated: 0,
        },
        coarsened,
        build_ms: t0.elapsed().as_secs_f64() * 1000.0,
        not_checked,
        notes,
    })
}

pub fn moves(req: &Value) -> Result<(Option<Pose>, Vec<Move>), String> {
    let start = match req.get("start") {
        None | Some(Value::Null) => None,
        Some(s) => Some(pose(s, "start")?),
    };
    let list = req
        .get("moves")
        .and_then(Value::as_array)
        .ok_or("moves is required")?;
    let mut out = Vec::with_capacity(list.len());
    for m in list {
        let line = m
            .get("line")
            .and_then(Value::as_u64)
            .ok_or("move: line must be a whole number")?;
        let at = format!("line {line}");
        let tool = m
            .get("tool")
            .and_then(Value::as_i64)
            .ok_or(format!("{at}: the move has no tool number"))?;
        let rapid = m
            .get("rapid")
            .and_then(Value::as_bool)
            .ok_or(format!("{at}: rapid must be true or false"))?;
        let via = match m.get("via").and_then(Value::as_array) {
            Some(a) => a
                .iter()
                .map(|p| pose(p, &at))
                .collect::<Result<Vec<_>, _>>()?,
            None => Vec::new(),
        };
        out.push(Move {
            line,
            rapid,
            tool,
            to: pose(m, &at)?,
            via,
        });
    }
    Ok((start, out))
}

fn report_json(b: &Built, rep: &Report, req: &Value, total_ms: f64) -> Value {
    let w = &b.world;
    let (half, sag, samp) = w.error_budget(None);
    let total = half + sag + samp;
    let mut not_checked = b.not_checked.clone();
    not_checked.extend(rep.not_checked.iter().cloned());
    if w.opt.rapid_feed.is_none() && w.opt.models.iter().any(|m| m == "independent") {
        not_checked.push("independent-axis rapid path: no rapid_feed given, not checked".into());
    }
    let has = |k: &str| rep.findings.iter().any(|f| f.kind == k);
    let verdict = if has("collision") {
        "FINDINGS"
    } else if has("contact_not_excluded") {
        "CONTACT NOT EXCLUDED"
    } else if rep.total > 0 {
        "WITHIN MARGIN"
    } else if not_checked.is_empty() {
        "NO FINDINGS (stated geometry, stated error)"
    } else {
        "NO FINDINGS IN CHECKED PARTS (INCOMPLETE)"
    };
    let findings: Vec<Value> = rep
        .findings
        .iter()
        .map(|f| {
            json!({
                "line": f.line, "tool": f.tool, "part": f.part, "kind": f.kind,
                "target": f.target, "move": if f.rapid {"rapid"} else {"feed"},
                "path_model": f.model, "position": f.at.json(),
                "material_point": [r6(f.centre[0]), r6(f.centre[1]), r6(f.centre[2])],
                "gap_lower_bound_mm": r6(f.gap_lb), "gap_estimate_mm": r6(f.gap_est),
                "depth_mm": if f.gap_est < 0.0 { json!(r6(-f.gap_est)) } else { Value::Null },
            })
        })
        .collect();
    let closest: BTreeMap<String, Value> = rep
        .closest
        .iter()
        .map(|(t, c)| {
            (
                format!("T{t}"),
                json!({
                    "gap_lower_bound_mm": r6(c.gap_lb), "gap_estimate_mm": r6(c.gap_est),
                    "part": c.part, "target": c.target, "line": c.line,
                    "move": if c.rapid {"rapid"} else {"feed"}, "position": c.at.json(),
                }),
            )
        })
        .collect();
    json!({
        "verdict": verdict,
        "authorizes_machining": false,
        "findings": findings,
        "findings_total": rep.total,
        "closest": closest,
        "margin_mm": w.opt.margin,
        "error_mm": {
            "cell_half_diagonal": r6(half), "arc_sag": r6(sag), "sampling": r6(samp), "total": r6(total),
            "meaning": "gap_lower_bound subtracts these; a nominal gap must exceed margin + total to count as clear",
        },
        "margin_with_error_mm": r6(w.opt.margin + total),
        "not_checked": not_checked,
        "notes": b.notes,
        "grid": {
            "cell_mm": r6(w.stock.cell), "cells": w.stock.cells(), "dims": w.stock.dims,
            "coarsened": b.coarsened, "requested_cell_mm": req.get("cell_mm").cloned().unwrap_or(json!(0.5)),
        },
        "search_truncated_poses": w.truncated,
        "moves": rep.moves, "poses": rep.poses,
        "timing_ms": {"build": r6(b.build_ms), "total": r6(total_ms)},
    })
}

fn route_json(b: &Built, route: &[Pose]) -> Value {
    json!({
        "authorizes_machining": false,
        "route": route.iter().map(Pose::json).collect::<Vec<_>>(),
        "margin_mm": b.world.opt.margin,
        "grid_cell_mm": r6(b.world.stock.cell),
    })
}

pub fn clearance(req: &Value) -> Result<Value, String> {
    let t0 = Instant::now();
    let mut b = build(req)?;
    let op = req.get("op").and_then(Value::as_str).unwrap_or("check");
    match op {
        "check" => {
            let (start, mv) = moves(req)?;
            let rep = b.world.check(start, &mv)?;
            Ok(report_json(
                &b,
                &rep,
                req,
                t0.elapsed().as_secs_f64() * 1000.0,
            ))
        }
        "safe_height" | "route" => {
            // The stock is the material left after the moves given, if any.
            if req.get("moves").is_some() {
                let (start, mv) = moves(req)?;
                b.world.check(start, &mv)?;
            }
            let tool = req
                .get("tool")
                .and_then(Value::as_i64)
                .ok_or("tool must be a tool number")?;
            let from = pose(req.get("from").ok_or("from is required")?, "from")?;
            let to = pose(req.get("to").ok_or("to is required")?, "to")?;
            let zhi = num(req, "z_max", "request")?;
            if op == "route" {
                let r = b.world.route(tool, from, to, zhi)?;
                Ok(route_json(&b, &r))
            } else {
                let zlo = num(req, "z_min", "request")?;
                let z = b.world.safe_height(tool, from, to, zlo, zhi)?;
                let (half, sag, samp) = b.world.error_budget(Some(tool));
                Ok(json!({
                    "authorizes_machining": false,
                    "safe_z_mm": r6(z), "margin_mm": b.world.opt.margin,
                    "error_mm": r6(half + sag + samp),
                    "grid_cell_mm": r6(b.world.stock.cell),
                }))
            }
        }
        _ => Err("op must be check, safe_height or route".into()),
    }
}
