//! Request parsing and validation. A missing or unusable value is an error, never a guess.
use crate::tool::{parse_tool, ToolIn};
use millroom_geom::Mesh;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Planar,
    Rotary,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Follow {
    Auto,
    Off,
    Always,
}

#[derive(Clone, Debug)]
pub struct Opt {
    pub tol: f64,
    pub scallop: f64,
    /// Per tool: height above the stock top for rapids.
    pub clearance: Vec<f64>,
    /// Regions a tool must not cut in.
    pub avoid: Vec<Region>,
    /// Region limits: a smaller stepdown (whole tool) or a depth cap in the region.
    pub limits: Vec<Region>,
    /// Per tool: ramp in instead of plunging.
    pub entry_ramp: Vec<bool>,
    /// Largest drop per mm of path for ramps.
    pub ramp_slope: f64,
    pub ramp_length: f64,
    /// Cutting feed and plunge feed per tool (mm/min).
    pub feed: Vec<f64>,
    pub plunge: Vec<f64>,
    /// Lower the feed of a move so that the A rate it implies stays inside max_feed.a.
    pub cap_a_feed: bool,
    /// Largest |y| of the tool in an indexed pass (rotary): the router, collet nut and Z plate must stay clear of the chuck.
    pub y_limit: f64,
    pub allowance: Vec<f64>,
    pub stepdown: Vec<f64>,
    pub rpm: Vec<f64>,
    /// Optional per tool; None lets roughing use 0.4 of the cutting diameter, reported in stats.
    pub stepover: Vec<Option<f64>>,
    pub threads: usize,
    pub index_step: f64,
    pub max_angles: usize,
    /// Rows along X at fixed A come before the rotary passes.
    pub rows_first: bool,
    /// The request names the strategy itself.
    pub strategy_given: bool,
    pub max_row_angles: usize,
    /// Rotary parts that twist may be cut with X, Y, Z and A in one move, where that is faster.
    pub follow: Follow,
    /// Axis limits x, y, z (mm/min) and a (deg/min); infinite when not given.
    pub max_feed: [f64; 4],
    /// Machine step x, y, z (mm) and a (deg); 0 when not given.
    pub step: [f64; 4],
}

/// A region the tool, with its holder, must stay out of.
#[derive(Clone, Debug)]
pub struct Region {
    /// None = every tool.
    pub tool: Option<usize>,
    pub x: (f64, f64),
    /// A in degrees (rotary, may wrap) or y in mm (planar).
    pub w: (f64, f64),
    pub reason: String,
    /// Extra reach of the tool assembly beyond the axis: x (mm) and A (deg, rotary) or y (mm).
    pub pad: (f64, f64),
    /// Region limits only.
    pub max_depth: Option<f64>,
    pub stepdown: Option<f64>,
}

fn parse_avoid(o: &Value, keys: &[Vec<String>], mode: Mode, name: &str) -> Result<Vec<Region>, String> {
    let Some(list) = o.get(name).filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let list = list.as_array().ok_or(format!("options.{name} must be a list"))?;
    let pair = |r: &Value, key: &str, i: usize| -> Result<(f64, f64), String> {
        let a = r
            .get(key)
            .and_then(Value::as_array)
            .filter(|a| a.len() == 2)
            .ok_or(format!("options.{name}[{i}].{key} must be [from, to]"))?;
        Ok((finite(&a[0], key)?, finite(&a[1], key)?))
    };
    let mut out = Vec::new();
    for (i, r) in list.iter().enumerate() {
        let tool = match r.get("tool").filter(|v| !v.is_null()) {
            None => None,
            Some(t) => {
                let name = match t {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => return Err(format!("options.{name}[{i}].tool must be a tool number")),
                };
                Some(
                    keys.iter()
                        .position(|ks| ks.iter().skip(1).any(|k| *k == name))
                        .or_else(|| keys.iter().position(|ks| ks[0] == name))
                        .ok_or(format!("options.{name}[{i}].tool {name} is not in tools"))?,
                )
            }
        };
        let x = pair(r, "x", i)?;
        let w = match mode {
            Mode::Rotary => pair(r, "a_deg", i)?,
            Mode::Planar => pair(r, "y", i)?,
        };
        if x.0 > x.1 {
            return Err(format!("options.{name}[{i}].x must be ascending"));
        }
        let reason = r.get("reason").and_then(Value::as_str).unwrap_or("").to_string();
        let opt_num = |key: &str| -> Result<Option<f64>, String> {
            match r.get(key).filter(|v| !v.is_null()) {
                None => Ok(None),
                Some(v) => {
                    let n = finite(v, key)?;
                    if n < 0.0 {
                        return Err(format!("options.{name}[{i}].{key} must not be negative"));
                    }
                    Ok(Some(n))
                }
            }
        };
        let pad = (
            opt_num("pad_mm")?.unwrap_or(0.0),
            if matches!(mode, Mode::Rotary) { opt_num("pad_a_deg")?.unwrap_or(0.0) } else { opt_num("pad_mm")?.unwrap_or(0.0) },
        );
        out.push(Region { tool, x, w, reason, pad, max_depth: opt_num("max_depth_mm")?, stepdown: opt_num("stepdown_mm")? });
    }
    Ok(out)
}

pub struct Req {
    pub mode: Mode,
    pub mesh: Mesh,
    pub stock: [f64; 6],
    pub tools: Vec<ToolIn>,
    pub opt: Opt,
}

fn finite(v: &Value, what: &str) -> Result<f64, String> {
    match v.as_f64() {
        Some(f) if f.is_finite() => Ok(f),
        _ => Err(format!("{what} must be a finite number")),
    }
}

fn scalar(o: &Value, key: &str, positive: bool) -> Result<f64, String> {
    let v = o
        .get(key)
        .filter(|v| !v.is_null())
        .ok_or(format!("options.{key} is missing"))?;
    let f = finite(v, &format!("options.{key}"))?;
    if positive && f <= 0.0 || f < 0.0 {
        return Err(format!("options.{key} must be {}", if positive { "positive" } else { "not negative" }));
    }
    Ok(f)
}

/// An optional object `{x, y, z, a}` of positive numbers.
fn axes(o: &Value, key: &str, missing: f64, positive: bool) -> Result<[f64; 4], String> {
    let mut out = [missing; 4];
    match o.get(key) {
        None | Some(Value::Null) => {}
        Some(Value::Object(m)) => {
            for (i, k) in ["x", "y", "z", "a"].iter().enumerate() {
                if let Some(v) = m.get(*k) {
                    let n = finite(v, &format!("options.{key}.{k}"))?;
                    if positive && n <= 0.0 {
                        return Err(format!("options.{key}.{k} must be positive"));
                    }
                    out[i] = n;
                }
            }
        }
        Some(_) => return Err(format!("options.{key} must be an object with x, y, z and a")),
    }
    Ok(out)
}

/// Names a tool answers to in per-tool objects: its number and its 1-based position.
fn tool_keys(tools: &[ToolIn]) -> Vec<Vec<String>> {
    tools
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut v = vec![(i + 1).to_string()];
            match &t.number {
                Value::String(s) => v.push(s.clone()),
                Value::Number(n) => v.push(n.to_string()),
                _ => {}
            }
            v
        })
        .collect()
}

/// One value per tool: a number for all, an array in tool order, or an object keyed by tool
/// number or position (with an optional "default").
/// `entry`: "plunge" (default) or "ramp", for all tools, as a list or keyed by tool.
fn entry_types(o: &Value, keys: &[Vec<String>]) -> Result<Vec<bool>, String> {
    let name = |v: &Value| match v.as_str() {
        Some("plunge") => Ok(false),
        Some("ramp") => Ok(true),
        _ => Err("options.entry must be \"plunge\" or \"ramp\"".to_string()),
    };
    match o.get("entry").filter(|v| !v.is_null()) {
        None => Ok(vec![false; keys.len()]),
        Some(Value::Array(a)) if a.len() == keys.len() => a.iter().map(name).collect(),
        Some(Value::Array(_)) => Err("options.entry needs one value per tool".into()),
        Some(Value::Object(m)) => keys
            .iter()
            .map(|ks| match ks.iter().find_map(|k| m.get(k)).or_else(|| m.get("default")) {
                Some(v) => name(v),
                None => Ok(false),
            })
            .collect(),
        Some(v) => Ok(vec![name(v)?; keys.len()]),
    }
}

/// A region limit with a stepdown caps the whole tool: the levels are not planned per region.
fn capped_stepdown(mut sd: Vec<f64>, limits: &[Region]) -> Vec<f64> {
    for r in limits {
        if let Some(v) = r.stepdown.filter(|v| *v > 0.0) {
            for (k, s) in sd.iter_mut().enumerate() {
                if r.tool.is_none_or(|t| t == k) {
                    *s = s.min(v);
                }
            }
        }
    }
    sd
}

fn per_tool(o: &Value, key: &str, keys: &[Vec<String>], positive: bool) -> Result<Vec<f64>, String> {
    let n = keys.len();
    let v = o
        .get(key)
        .filter(|v| !v.is_null())
        .ok_or(format!("options.{key} is missing (one value per tool)"))?;
    let list: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(m) => {
            let mut out = Vec::new();
            for (i, ks) in keys.iter().enumerate() {
                let hit = ks.iter().find_map(|k| m.get(k)).or_else(|| m.get("default"));
                out.push(hit.ok_or(format!("options.{key} has no value for tool {} and no default", i + 1))?);
            }
            out
        }
        _ => vec![v; n],
    };
    if list.len() != n {
        return Err(format!("options.{key} needs {n} values, one per tool"));
    }
    list.iter()
        .enumerate()
        .map(|(i, x)| {
            let f = finite(x, &format!("options.{key}[{i}]"))?;
            if positive && f <= 0.0 || f < 0.0 {
                return Err(format!(
                    "options.{key}[{i}] must be {}",
                    if positive { "positive" } else { "not negative" }
                ));
            }
            Ok(f)
        })
        .collect()
}

pub fn parse(request: &Value) -> Result<Req, String> {
    let mode = match request.get("mode").and_then(Value::as_str) {
        Some("planar") => Mode::Planar,
        Some("rotary") => Mode::Rotary,
        _ => return Err("mode must be \"planar\" or \"rotary\"".into()),
    };
    let model = request.get("model").ok_or("model is missing")?;
    let positions = model
        .get("positions")
        .and_then(Value::as_array)
        .ok_or("model.positions is missing")?
        .iter()
        .map(|v| finite(v, "model.positions"))
        .collect::<Result<Vec<_>, _>>()?;
    let indices = model
        .get("indices")
        .and_then(Value::as_array)
        .ok_or("model.indices is missing")?
        .iter()
        .map(|v| {
            v.as_u64()
                .filter(|i| *i <= u32::MAX as u64)
                .map(|i| i as u32)
                .ok_or("model.indices must be unsigned integers".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if positions.len() % 3 != 0 || indices.len() % 3 != 0 || indices.is_empty() {
        return Err("model needs xyz positions and triangle indices".into());
    }
    let nv = positions.len() / 3;
    if indices.iter().any(|i| *i as usize >= nv) {
        return Err("model.indices point past the vertices".into());
    }
    let mesh = Mesh { positions, indices };
    if !mesh.is_closed() {
        return Err("model is open: every edge must be shared by two facets with opposite directions".into());
    }
    if mesh.volume() <= 0.0 {
        return Err("model is inverted: facets must wind counter-clockwise seen from outside".into());
    }
    let stock = request
        .get("stock")
        .and_then(Value::as_array)
        .filter(|a| a.len() == 6)
        .ok_or("stock must be six numbers")?
        .iter()
        .map(|v| finite(v, "stock"))
        .collect::<Result<Vec<_>, _>>()?;
    let stock: [f64; 6] = stock.try_into().map_err(|_| "stock must be six numbers")?;
    match mode {
        Mode::Planar if !(stock[3] > stock[0] && stock[4] > stock[1] && stock[5] > stock[2]) => {
            return Err("planar stock must have positive size".into())
        }
        Mode::Rotary if !(stock[3] > stock[0] && stock[4] > 0.0) => {
            return Err("rotary stock needs x1 > x0 and a positive radius".into())
        }
        _ => {}
    }
    let tools = request
        .get("tools")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or("tools must be a non-empty list")?;
    let tools = tools
        .iter()
        .enumerate()
        .map(|(i, t)| parse_tool(t, i))
        .collect::<Result<Vec<_>, _>>()?;
    let n = tools.len();
    let keys = tool_keys(&tools);
    let o = request.get("options").ok_or("options is missing")?;
    let stepover = match o.get("stepover_mm") {
        None | Some(Value::Null) => vec![None; n],
        Some(_) => per_tool(o, "stepover_mm", &keys, true)?.into_iter().map(Some).collect(),
    };
    let limits = parse_avoid(o, &keys, mode, "region_limits")?;
    let opt = Opt {
        tol: scalar(o, "tolerance_mm", true)?,
        scallop: scalar(o, "scallop_mm", true)?,
        clearance: per_tool(o, "clearance_mm", &keys, true)?,
        avoid: parse_avoid(o, &keys, mode, "avoid_regions")?,
        limits: limits.clone(),
        entry_ramp: entry_types(o, &keys)?,
        ramp_slope: match o.get("ramp_slope") {
            None | Some(Value::Null) => 0.1,
            Some(v) => {
                let f = finite(v, "options.ramp_slope")?;
                if f <= 0.0 || f > 0.1 {
                    return Err("options.ramp_slope must be above 0 and at most 0.1 mm per mm of path".into());
                }
                f
            }
        },
        ramp_length: match o.get("ramp_length_mm") {
            None | Some(Value::Null) => 10.0,
            Some(v) => finite(v, "options.ramp_length_mm")?.clamp(1.0, 200.0),
        },
        feed: per_tool(o, "feed_mm_min", &keys, true)?,
        plunge: per_tool(o, "plunge_mm_min", &keys, true)?,
        y_limit: match o.get("y_limit_mm").filter(|v| !v.is_null()) {
            None => f64::INFINITY,
            Some(v) => {
                let f = finite(v, "options.y_limit_mm")?;
                if f <= 0.0 {
                    return Err("options.y_limit_mm must be positive".into());
                }
                f
            }
        },
        cap_a_feed: o.get("cap_a_feed").and_then(Value::as_bool).unwrap_or(false),
        allowance: per_tool(o, "allowance_mm", &keys, false)?,
        stepdown: capped_stepdown(per_tool(o, "stepdown_mm", &keys, true)?, &limits),
        rpm: per_tool(o, "spindle_rpm", &keys, true)?,
        stepover,
        threads: match o.get("threads") {
            None | Some(Value::Null) => std::thread::available_parallelism().map_or(1, |n| n.get()),
            Some(v) => finite(v, "options.threads")?.max(1.0) as usize,
        },
        index_step: match o.get("index_step_deg") {
            None | Some(Value::Null) => 5.0,
            Some(v) => finite(v, "options.index_step_deg")?.clamp(1.0, 90.0),
        },
        strategy_given: o.get("strategy").is_some_and(|v| !v.is_null()),
        rows_first: match o.get("strategy") {
            None | Some(Value::Null) => false,
            Some(Value::String(t)) if t == "rows" => true,
            Some(Value::String(t)) if t == "rings" => false,
            Some(_) => return Err("options.strategy must be \"rows\" or \"rings\"".into()),
        },
        follow: match o.get("follow") {
            None | Some(Value::Null) => Follow::Auto,
            Some(Value::String(t)) if t == "auto" => Follow::Auto,
            Some(Value::String(t)) if t == "off" => Follow::Off,
            Some(Value::String(t)) if t == "always" => Follow::Always,
            Some(_) => return Err("options.follow must be \"auto\", \"off\" or \"always\"".into()),
        },
        max_row_angles: match o.get("max_row_angles") {
            None | Some(Value::Null) => 24,
            Some(v) => finite(v, "options.max_row_angles")?.clamp(0.0, 72.0) as usize,
        },
        max_feed: axes(o, "max_feed", f64::INFINITY, true)?,
        step: axes(o, "step", 0.0, true)?,
        max_angles: match o.get("max_index_angles") {
            None | Some(Value::Null) => 16,
            Some(v) => finite(v, "options.max_index_angles")?.clamp(0.0, 72.0) as usize,
        },
    };
    // The part has to be inside the stock.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut rmax = 0.0f64;
    for p in mesh.positions.as_chunks::<3>().0.iter() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
        rmax = rmax.max(p[1].hypot(p[2]));
    }
    let slack = 1e-6;
    let fits = match mode {
        Mode::Planar => (0..3).all(|k| lo[k] >= stock[k] - slack && hi[k] <= stock[k + 3] + slack),
        Mode::Rotary => lo[0] >= stock[0] - slack && hi[0] <= stock[3] + slack && rmax <= stock[4] + slack,
    };
    if !fits {
        return Err("model does not fit inside the stock".into());
    }
    Ok(Req { mode, mesh, stock, tools, opt })
}
