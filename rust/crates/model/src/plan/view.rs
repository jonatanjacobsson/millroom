//! The view of a plan that `scripts/model_loop.py` reads, and the command line.
use super::{plan, read, replace, stem, text, tools::read_json, Context, Request, QUALITIES, UNITS};
use millroom_py::{dumps_as, eq, get_true, item, json as style, repr_str, value, Kind, PyError, Res};
use serde_json::{json, Map, Value};
use std::path::Path;

const VERSION: i64 = 1;

/// Version 1 of the loop's format. `full` is where the full plan, which stays the source, was written.
pub fn loop_view(plan: &Value, full: Option<&Path>) -> Res<Value> {
    let empty = vec![];
    let sets = plan["setups"].as_array().unwrap_or(&empty);
    let first = sets.first().unwrap_or(&Value::Null);
    let model = item(plan, "model")?;
    let path = item(model, "path")?;
    let own = Path::new(path.as_str().unwrap_or_default());
    let coarse = own.with_file_name(format!("{}-coarse.stl", stem(own)));
    let or = |v: &Value, key: &str, other: Value| v.get(key).cloned().unwrap_or(other);
    let tools: Vec<Value> = first["carve"]["tools"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .map(|t| json!({"number": t["number"], "sku": t["sku"], "role": t["role"], "stickout_mm": t["stickout"]}))
        .collect();
    let options = &first["carve"]["options"];
    let mut settings: Map<String, Value> = options
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| *k != "synthetic" && *k != "avoid_regions")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let settings = if settings.is_empty() {
        Value::Null
    } else {
        settings.insert("synthetic".into(), get_true(options, "synthetic").is_some().into());
        settings.into()
    };
    let setups: Vec<Value> = sets
        .iter()
        .map(|s| {
            let a_zero = if s["mode"] == "rotary" { json!(0) } else { Value::Null };
            json!({
                "name": s["id"], "mode": s["mode"], "model": s["model_path"], "stock": s["stock"],
                "fixtures": or(s, "avoid_regions", json!([])), "hold": s["hold"], "rotary": s["rotary"],
                "carve_avoid_regions": or(&s["carve"]["options"], "avoid_regions", json!([])), "work_offset": null,
                "a_zero_deg": a_zero, "plate_height_mm": null, "breakthrough_allowance_mm": null,
            })
        })
        .collect();
    let questions: Vec<Value> = plan["questions"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .map(|q| {
            let choices: Vec<&Value> = q["choices"].as_array().unwrap_or(&empty).iter().map(|c| &c["value"]).collect();
            json!({"id": q["id"], "text": q["text"], "blocking": q["blocking"], "default": q["default"], "choices": choices})
        })
        .collect();
    Ok(json!({
        "version": VERSION, "status": plan["status"], "authorizes_machining": false,
        "part": {
            "name": plan["name"], "model": path, "coarse": coarse.exists().then(|| text(&coarse)),
            "sha256": model["sha256"],
        },
        "mode": first["mode"], "stock": first["stock"], "avoid_regions": or(first, "avoid_regions", json!([])),
        "tolerance_mm": or(plan, "design_tolerance_mm", json!(0.05)), "tools": tools, "setups": setups,
        "settings": settings, "per_tool": true, "questions": questions,
        "unreachable": {
            "percent": plan["expected"]["unreachable_percent"],
            "reasons_mm2": plan["expected"]["unreachable_reasons_mm2"],
        },
        "full_plan": full.map(text),
    }))
}

/// A plan written by the command line (the loop view).
pub fn load(path: &Path) -> Res<Value> {
    let d = read_json(path)?;
    if !d.is_object() {
        let kind = millroom_py::type_name(&d);
        return Err(PyError::new(Kind::Attribute, format!("'{kind}' object has no attribute 'get'")));
    }
    if !eq(&d["version"], &VERSION.into()) || d.get("part").is_none() {
        return value(format!("{} is not a model plan (version {VERSION})", path.display()));
    }
    Ok(d)
}

pub fn dump(path: &Path, plan: &Value) -> Res<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        super::mkdirs(parent)?;
    }
    replace(path, dumps_as(plan, style::INDENT).as_bytes())
}

const USAGE: &str = "\
usage: model_plan.py [-h] [--stock STOCK STOCK STOCK STOCK STOCK STOCK]
                     [--units {cm,inch,m,mm}] [--mode {auto,planar,rotary}]
                     [--answers ANSWERS] [--quality {draft,fine,normal,test}]
                     [--min-wall MIN_WALL] [--out OUT] [--loop-out LOOP_OUT]
                     model
";

const HELP: &str = "
Model in, machining plan out. Offline, never a controller transfer, never
authorizes machining.

positional arguments:
  model

options:
  -h, --help            show this help message and exit
  --stock STOCK STOCK STOCK STOCK STOCK STOCK
  --units {cm,inch,m,mm}
  --mode {auto,planar,rotary}
  --answers ANSWERS     JSON file with answers {question id: value}
  --quality {draft,fine,normal,test}
  --min-wall MIN_WALL
  --out OUT             work directory for the full plan and per set-up STLs
                        (default out/plan/NAME)
  --loop-out LOOP_OUT   where the loop view goes (default NAME.plan.json next
                        to the model)
";

const OPTIONS: [&str; 8] =
    ["--stock", "--units", "--mode", "--answers", "--quality", "--min-wall", "--out", "--loop-out"];

struct Args {
    request: Request,
    answers: Option<String>,
    loop_out: Option<String>,
}

/// The arguments, or None for `--help`. An error is what argparse writes to stderr.
fn arguments(args: &[String]) -> Result<Option<Args>, String> {
    let mut a = Args { request: Request::new(""), answers: None, loop_out: None };
    let is_value = |s: &str| !s.starts_with('-') || s == "-" || s.contains(' ') || s.parse::<f64>().is_ok();
    let (mut model, mut extra) = (None, vec![]);
    let mut rest = args.iter().map(String::as_str).peekable();
    let mut plain = false;
    while let Some(arg) = rest.next() {
        if plain || is_value(arg) {
            if model.is_none() { model = Some(arg) } else { extra.push(arg) }
            continue;
        }
        if arg == "--" {
            plain = true;
            continue;
        }
        if arg == "-h" || (arg.len() > 2 && "--help".starts_with(arg)) {
            return Ok(None);
        }
        let (key, joined) = arg.split_once('=').map_or((arg, None), |(k, v)| (k, Some(v)));
        let near: Vec<&str> = OPTIONS.into_iter().filter(|o| key.len() > 2 && o.starts_with(key)).collect();
        let option = match near[..] {
            _ if OPTIONS.contains(&key) => key,
            [one] => one,
            [] => {
                extra.push(arg);
                continue;
            }
            _ => return Err(format!("ambiguous option: {arg} could match {}", near.join(", "))),
        };
        let wanted = if option == "--stock" { 6 } else { 1 };
        let mut values: Vec<&str> = joined.into_iter().collect();
        while joined.is_none() && values.len() < wanted {
            match rest.next_if(|v| is_value(v)) {
                Some(v) => values.push(v),
                None => break,
            }
        }
        if values.len() < wanted {
            let count = if wanted == 1 { "one argument" } else { "6 arguments" };
            return Err(format!("argument {option}: expected {count}"));
        }
        let number = |v: &str| read::float(v).map_err(|_| format!("argument {option}: invalid float value: {}", repr_str(v)));
        let one_of = |mut all: Vec<&str>| {
            if all.contains(&values[0]) {
                return Ok(values[0].to_string());
            }
            if option != "--mode" {
                all.sort_unstable();
            }
            let all: Vec<String> = all.into_iter().map(repr_str).collect();
            Err(format!("argument {option}: invalid choice: {} (choose from {})", repr_str(values[0]), all.join(", ")))
        };
        let r = &mut a.request;
        match option {
            "--stock" => {
                let v = values.iter().map(|v| number(v)).collect::<Result<Vec<_>, _>>()?;
                r.stock = v.try_into().ok();
            }
            "--units" => r.units = Some(one_of(UNITS.map(|u| u.0).to_vec())?),
            "--mode" => r.mode = one_of(vec!["auto", "planar", "rotary"])?,
            "--quality" => r.quality = one_of(QUALITIES.iter().map(|q| q.name).collect())?,
            "--min-wall" => r.min_wall = Some(number(values[0])?),
            "--answers" => a.answers = Some(values[0].into()),
            "--out" => r.out = Some(values[0].into()),
            _ => a.loop_out = Some(values[0].into()),
        }
    }
    let Some(model) = model else { return Err("the following arguments are required: model".into()) };
    if !extra.is_empty() {
        return Err(format!("unrecognized arguments: {}", extra.join(" ")));
    }
    a.request.path = model.into();
    Ok(Some(a))
}

/// The command line of `scripts/model_plan.py`: exit status and what goes to stdout.
pub fn main(args: &[String], ctx: &Context) -> Res<(i32, String)> {
    let Args { mut request, answers, loop_out } = match arguments(args) {
        Ok(Some(a)) => a,
        Ok(None) => return Ok((0, format!("{USAGE}{HELP}"))),
        Err(e) => {
            eprintln!("{USAGE}model_plan.py: error: {e}");
            return Ok((2, String::new()));
        }
    };
    if let Some(path) = answers.filter(|p| !p.is_empty()) {
        request.answers = read_json(Path::new(&path))?;
    }
    let name = stem(&request.path);
    let out = request.out.take().filter(|o| !o.as_os_str().is_empty()).unwrap_or_else(|| Path::new("out/plan").join(&name));
    request.out = Some(out.clone());
    let full = plan(&request, ctx)?;
    let full_path = out.join("plan.json");
    dump(&full_path, &full)?;
    let view_path = match loop_out.filter(|p| !p.is_empty()) {
        Some(p) => p.into(),
        None => request.path.with_file_name(format!("{name}.plan.json")),
    };
    dump(&view_path, &loop_view(&full, Some(&full_path))?)?;
    let list = |key: &str| full[key].as_array().cloned().unwrap_or_default();
    let setups: Vec<String> =
        list("setups").iter().map(|s| format!("{}:{}", millroom_py::str(&s["id"]), millroom_py::str(&s["mode"]))).collect();
    let open: Vec<Value> = list("questions").iter().filter(|q| q["blocking"] == true).map(|q| q["id"].clone()).collect();
    let short = json!({
        "status": full["status"], "setups": setups, "unreachable_percent": full["expected"]["unreachable_percent"],
        "questions": open,
    });
    let text = dumps_as(&short, style::Style { indent: Some(1), ..style::PLAIN });
    Ok((if full["status"] == "REJECTED" { 2 } else { 0 }, text + "\n"))
}
