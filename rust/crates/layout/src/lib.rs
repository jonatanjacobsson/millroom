//! From a description of a piece of work to the ordinary jobs that make it.
//!
//! Nothing here is a special kind of program. Every step is a job as a person could have written it, so the review,
//! the collision check, the remaining stock and the series know what to do with it.
pub mod bar;
pub mod moves;
pub mod nest;
pub mod pins;
pub mod place;
pub mod relief;
pub mod tiles;

use millroom_cam::check::Taken;
use place::{expand, n};
use serde_json::{json, Map, Value};

/// One program holds this many operations.
const PROGRAM: usize = 100;
pub const KINDS: [&str; 5] = ["nest", "two_sides", "stages", "around", "sides"];

pub struct Step {
    pub job: Value,
    pub name: String,
    /// What the operator does before it.
    pub doing: String,
    /// The board was turned over around this axis since the first step.
    pub turned: Option<char>,
    /// Which board it is cut in, from 0.
    pub board: usize,
}

pub struct Plan {
    pub steps: Vec<Step>,
    pub facts: Value,
}

/// The job's own cutter, and more by name in `plan.cutters`. An operation picks one with `cutter`.
pub struct Cutters {
    own: Option<Value>,
    named: Map<String, Value>,
}

impl Cutters {
    fn read(job: &Value, plan: &Value) -> Result<Cutters, String> {
        let named = match plan.get("cutters") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(m)) => m.clone(),
            _ => return Err("plan.cutters must be cutters by name".into()),
        };
        Ok(Cutters { own: job.get("tool").filter(|t| t.is_object()).cloned(), named })
    }

    fn of(&self, op: &Value) -> Result<&Value, String> {
        match op.get("cutter").and_then(Value::as_str) {
            Some(name) => self.named.get(name).ok_or(format!("plan.cutters has no \"{name}\"")),
            None => self.own.as_ref().ok_or("tool required, or a cutter for every operation".into()),
        }
    }

    pub fn pin(&self, plan: &Value) -> Value {
        plan.get("pin_cutter").filter(|c| c.is_object()).or(self.own.as_ref()).cloned().unwrap_or_default()
    }

    /// The operations of every cutter, in the order in which the cutters come up.
    pub fn groups(&self, ops: &[Value]) -> Result<Vec<(Value, Vec<Value>)>, String> {
        if ops.is_empty() {
            return Ok(vec![(self.own.clone().ok_or("tool required")?, vec![])]);
        }
        let mut out: Vec<(Value, Vec<Value>)> = vec![];
        for op in ops {
            let tool = self.of(op)?;
            let mut op = op.clone();
            op.as_object_mut().ok_or("operations must be objects")?.remove("cutter");
            match out.iter_mut().find(|g| g.0 == *tool) {
                Some(g) => g.1.push(op),
                None => out.push((tool.clone(), vec![op])),
            }
        }
        Ok(out)
    }

    pub fn taken(&self, ops: &[Value], stock: Option<[f64; 6]>) -> Result<Taken, String> {
        let mut out = Taken::default();
        if ops.is_empty() {
            return Ok(out);
        }
        for (tool, own) in self.groups(ops)? {
            let t = Taken::of(&own, &tool, stock)?;
            out.area.extend(t.area);
            out.dots.extend(t.dots);
            out.r = out.r.max(t.r);
        }
        Ok(out)
    }

    fn vacuum(&self, job: &Value) -> bool {
        job.get("vacuum") != Some(&Value::Bool(false))
    }

    /// The flat program of some operations, however many they are.
    pub fn program(&self, ops: &[Value], tool: &Value, stock: &[f64; 6]) -> Result<String, String> {
        let one = |ops: &[Value]| millroom_draft::program_from(&json!({"operations": ops, "tool": tool, "stock": stock, "vacuum": false})).map_err(|e| e.to_string());
        let mut out = String::new();
        for part in ops.chunks(PROGRAM) {
            let program = one(part)?;
            out += program.trim_end().trim_end_matches("M30").trim_end().trim_end_matches("M5");
        }
        Ok(out + "M5\nM30\n")
    }

    /// The job with another cutter and stock, without what the plan has used up.
    pub fn job(&self, job: &Value, tool: &Value, stock: [f64; 6]) -> Value {
        let gone = ["plan", "operations", "back", "source", "shape", "rectangle", "tools", "series"];
        let mut out: Value = job.as_object().into_iter().flatten().filter(|(k, _)| !gone.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect::<Map<_, _>>().into();
        out["tool"] = tool.clone();
        out["stock"] = stock.map(n).to_vec().into();
        out
    }
}

fn list<'a>(job: &'a Value, key: &str) -> Result<Vec<Value>, String> {
    match job.get(key) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => expand(a, key),
        _ => Err(format!("{key} must be a list")),
    }
}

/// Ordinary jobs for some operations: one for each cutter, and more when there are very many of them.
fn plain(cutters: &Cutters, job: &Value, ops: &[Value], stock: [f64; 6], name: &str, doing: &str, turned: Option<char>) -> Result<Vec<Step>, String> {
    let mut out = vec![];
    let groups = cutters.groups(ops)?;
    let many = groups.len() > 1 || ops.len() > PROGRAM;
    for (tool, own) in groups {
        for part in own.chunks(PROGRAM) {
            let mut j = cutters.job(job, &tool, stock);
            j["operations"] = part.to_vec().into();
            let label = tool["name"].as_str().unwrap_or("cutter");
            let first = out.is_empty();
            out.push(Step {
                job: j,
                name: if many { format!("{name} {label}").trim().to_string() } else { name.to_string() },
                doing: if first { doing.to_string() } else { "Leave the board where it is. Change the cutter if it is another one, and set its Z.".into() },
                turned,
                board: 0,
            });
        }
    }
    Ok(out)
}

pub fn plan(job: &Value) -> Result<Plan, String> {
    if !job.is_object() {
        return Err("job must be an object".into());
    }
    let none = json!({});
    let plan = job.get("plan").filter(|p| !p.is_null()).unwrap_or(&none);
    if !plan.is_object() {
        return Err("plan must be an object".into());
    }
    let cutters = Cutters::read(job, plan)?;
    let stock = || millroom_cam::box_of(job.get("stock")).ok_or("stock required: x0, y0, z0, x1, y1, z1".to_string());
    let kind = match plan.get("kind") {
        None | Some(Value::Null) => "",
        Some(Value::String(k)) if KINDS.contains(&k.as_str()) => k.as_str(),
        _ => return Err(format!("plan.kind must be one of {}, or left out", KINDS.join(", "))),
    };
    let ops = list(job, "operations")?;
    if ops.is_empty() && !matches!(kind, "nest" | "sides") && !(kind == "stages" && job.get("source").is_some()) {
        return Err("operations required".into());
    }
    let (steps, facts) = match kind {
        "nest" => {
            let l = nest::nest(job, plan, &cutters)?;
            let mut steps = vec![];
            let many = l.boards.len();
            for (i, (name, stock, ops)) in l.boards.iter().enumerate() {
                let stock = millroom_cam::box_of(Some(stock)).ok_or("stock")?;
                let doing = format!("Put {name} on the table ({} of {many}).", i + 1);
                let own = plain(&cutters, job, ops, stock, "parts", &doing, None)?;
                steps.extend(own.into_iter().map(|s| Step { board: i, ..s }));
            }
            (steps, l.facts)
        }
        "two_sides" => two_sides(job, plan, &cutters, &ops, stock()?)?,
        "stages" => tiles::tiles(job, plan, &cutters, &ops)?,
        "around" => bar::wrap(job, plan, &cutters, &ops)?,
        "sides" => bar::sides(job, plan, &cutters)?,
        _ => {
            let mut facts = json!({"operations": ops.len()});
            if plan["fill"] == true {
                facts["fill_ml"] = n((fill(&cutters, &ops, stock()?)? / 100.0).round() / 10.0);
            }
            (plain(&cutters, job, &ops, stock()?, "", "Put the board on the table.", None)?, facts)
        }
    };
    if steps.len() > 99 {
        return Err("more than 99 programs. Divide the work".into());
    }
    Ok(Plan { steps, facts })
}

/// What it takes to fill the pockets level with the surface, cubic mm. What goes through the board is not filled.
fn fill(cutters: &Cutters, ops: &[Value], stock: [f64; 6]) -> Result<f64, String> {
    let (w, h) = (stock[3] - stock[0], stock[4] - stock[1]);
    let c = (w.max(h) / 2500.0).max(0.2);
    let (nx, ny) = ((w / c).ceil() as usize, (h / c).ceil() as usize);
    let mut low = vec![0f32; nx * ny];
    for (tool, own) in cutters.groups(ops)? {
        if ["included_angle_deg", "tip_radius", "corner_radius"].iter().any(|k| tool[*k].as_f64().unwrap_or(0.0) > 0.0) {
            return Err("plan.fill counts only what flat cutters take".into());
        }
        let r = tool["diameter"].as_f64().ok_or("tool.diameter required")? / 2.0;
        for m in moves::read(&cutters.program(&own, &tool, &stock)?)? {
            let moves::Item::Move(a, b, Some(_)) = m else { continue };
            let count = ((b[0] - a[0]).hypot(b[1] - a[1]) / (c * 0.7)).ceil().max(1.0) as usize;
            for i in 0..=count {
                let p = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * i as f64 / count as f64);
                let (x, y) = ((p[0] - stock[0]) / c, (p[1] - stock[1]) / c);
                let clip = |v: f64, n: usize| v.clamp(0.0, n as f64) as usize;
                for j in clip((y - r / c).floor(), ny)..clip((y + r / c).ceil(), ny) {
                    let dy = j as f64 + 0.5 - y;
                    let half = (r / c).powi(2) - dy * dy;
                    if half > 0.0 {
                        let (from, to) = (clip((x - half.sqrt() - 0.5).ceil(), nx), clip((x + half.sqrt() + 0.5).floor(), nx));
                        low[j * nx + from..j * nx + to.max(from)].iter_mut().for_each(|v| *v = v.min(p[2] as f32));
                    }
                }
            }
        }
    }
    let through = (stock[2] - stock[5]) as f32 + 1e-3;
    Ok(low.iter().filter(|z| **z > through).map(|z| -*z as f64).sum::<f64>() * c * c)
}

fn two_sides(job: &Value, plan: &Value, cutters: &Cutters, front: &[Value], stock: [f64; 6]) -> Result<(Vec<Step>, Value), String> {
    let axis = match plan["axis"].as_str() {
        Some("x") => 'x',
        Some("y") => 'y',
        _ => return Err("plan.axis must be x (the far edge comes towards you) or y (left and right change places), the way you turn the board over".into()),
    };
    let back = list(job, "back")?;
    if back.is_empty() {
        return Err("back required: the operations of the other side, as they lie when the board has been turned over".into());
    }
    let pin = pins::Pin::read(plan)?;
    let at = pins::turned_over(&pin, &stock, axis, &cutters.taken(front, Some(stock))?, &cutters.taken(&back, Some(stock))?)?;
    let tool = cutters.pin(plan);
    let mut holes = cutters.job(job, &tool, stock);
    holes["operations"] = pin.holes(&at, stock[5] - stock[2], plan, &tool)?.into();
    holes["breakthrough_allowance_mm"] = n(pin.table);
    let mut steps = vec![Step { job: holes, name: "pin holes".into(), doing: "Put the board on the table. Do not move the zero in X and Y until both sides are done.".into(), turned: None, board: 0 }];
    steps.extend(plain(cutters, job, front, stock, "front", "Leave the board where it is.", None)?);
    let over = if axis == 'x' { "so that the far edge comes towards you" } else { "so that left and right change places" };
    steps.extend(plain(cutters, job, &back, stock, "back", &format!("Turn the board over {over}. Put the two pins through the board into the holes in the table. They fit one way only. Set only Z again."), Some(axis))?);
    let apart = millroom_cam::flat::dist(at[0], at[1]);
    Ok((steps, json!({"pins": at.map(|p| [n(p[0]), n(p[1])]), "apart_mm": n(apart.round())})))
}
