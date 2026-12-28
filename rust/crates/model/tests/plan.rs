//! Against the recorded answers of scripts/model_plan.py (`make_plan.py`).
use millroom_model::mesh::binary_stl;
use millroom_model::plan::{self, Context, Request};
use millroom_py::{value, Kind, PyError, Res};
use serde_json::{from_value, json, Value};
use std::io::Read;
use std::path::Path;

/// Where a and b differ: numbers beyond a relative 1e-9, everything else (types and order of keys too) at all.
fn differences(at: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            if !x.keys().eq(y.keys()) {
                out.push(format!("{at}: keys {:?} {:?}", x.keys().collect::<Vec<_>>(), y.keys().collect::<Vec<_>>()));
            }
            x.iter().filter_map(|(k, v)| Some((k, v, y.get(k)?))).for_each(|(k, v, w)| differences(&format!("{at}.{k}"), v, w, out));
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().for_each(|(i, (v, w))| differences(&format!("{at}[{i}]"), v, w, out));
        }
        (Value::Number(x), Value::Number(y)) if x.is_f64() && y.is_f64() => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if (x - y).abs() > 1e-9 * x.abs().max(y.abs()) {
                out.push(format!("{at}: {x} {y}"));
            }
        }
        _ if a == b => {}
        _ => out.push(format!("{at}: {a} {b}")),
    }
}

fn step(path: &Path, _: f64) -> Res<Vec<[[f64; 3]; 3]>> {
    binary_stl(&std::fs::read(path).unwrap()).map_or_else(|| value("STEP file could not be read"), Ok)
}

fn error(e: PyError) -> Value {
    let kind = match e.kind {
        Kind::Key => "KeyError",
        Kind::Os => "OSError",
        Kind::Type => "TypeError",
        _ => "ValueError",
    };
    json!({"error": kind, "text": e.text()})
}

fn request(model: &str, n: usize, r: &Value) -> Request {
    let text = |key: &str| r[key].as_str().map(String::from);
    Request {
        stock: r.get("stock").map(|v| from_value(v.clone()).unwrap()),
        units: text("units"),
        mode: text("mode").unwrap_or("auto".into()),
        answers: r["answers"].clone(),
        quality: text("quality").unwrap(),
        out: Some(format!("out/{n}").into()),
        min_wall: r["min_wall"].as_f64(),
        tool_skus: r.get("tool_skus").map(|v| from_value(v.clone()).unwrap()),
        name: text("name"),
        ..Request::new(format!("m/{model}"))
    }
}

fn decode(text: &str) -> Vec<u8> {
    let digit = |c: u8| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|d| *d == c);
    let bits = |part: &[u8]| part.iter().fold(0, |n, c| n << 6 | digit(*c).unwrap_or(0) as u32);
    let raw: Vec<u8> = text.as_bytes().chunks(4).flat_map(|c| bits(c).to_be_bytes()[1..].to_vec()).collect();
    raw[..raw.len() - text.bytes().rev().take_while(|c| *c == b'=').count()].to_vec()
}

/// One test: the working folder belongs to the whole process.
#[test]
fn plans_like_python() {
    let raw = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/plan.json.gz")).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(&raw[..]).read_to_string(&mut text).unwrap();
    let mut all: Value = serde_json::from_str(&text).unwrap();
    // The sizes of the rotary unit are those of today. After a wanted change MILLROOM_RECORD=1 writes the answers again.
    let record = std::env::var("MILLROOM_RECORD").is_ok();
    let mut answers = all.clone();
    let sizes = "research/rotary/dimensions.json";
    all["files"][sizes] = std::fs::read_to_string(format!("{}/../../../{sizes}", env!("CARGO_MANIFEST_DIR"))).unwrap().into();
    answers["files"][sizes] = all["files"][sizes].clone();
    let folder = std::env::temp_dir().join(format!("millroom-plan-{}", std::process::id()));
    let write = |path: &str, raw: &[u8]| {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, raw).unwrap();
    };
    const EXPORT: &str = "research/masso/controller-settings-2026-12-22.json";
    for (path, text) in all["files"].as_object().unwrap() {
        write(&format!("root/{path}"), text.as_str().unwrap().as_bytes());
        write(&format!("root2/{path}"), text.as_str().unwrap().as_bytes());
    }
    write(&format!("root2/{EXPORT}"), all["controller"].as_str().unwrap().as_bytes());
    write("answers.json", all["answers"].as_str().unwrap().as_bytes());
    for (name, raw) in all["models"].as_object().unwrap() {
        write(&format!("m/{name}"), &decode(raw.as_str().unwrap()));
    }
    std::env::set_current_dir(&folder).unwrap();
    let only = std::env::var("CASE").ok();
    let mut wrong = vec![];
    for (n, case) in all["cases"].as_array().unwrap().iter().enumerate() {
        let label = format!("{n} {} {}", case["model"].as_str().unwrap(), case["request"]);
        if only.as_ref().is_some_and(|o| !label.starts_with(o)) {
            continue;
        }
        let root = if case["controller"] == true { "root2" } else { "root" };
        let ctx = Context { root: Path::new(root), step: &step, threads: 1 + n % 4 };
        let started = std::time::Instant::now();
        let mut made = plan::plan(&request(case["model"].as_str().unwrap(), n, &case["request"]), &ctx).unwrap_or_else(error);
        println!("{:7.2} s {label}", started.elapsed().as_secs_f64());
        let view = if made.get("error").is_some() { Value::Null } else { plan::loop_view(&made, None).unwrap_or_else(error) };
        made.as_object_mut().unwrap().shift_remove("seconds");
        if record {
            answers["cases"][n]["plan"] = made.clone();
            answers["cases"][n]["view"] = view.clone();
        }
        let mut found = vec![];
        differences("plan", &made, &case["plan"], &mut found);
        differences("view", &view, &case["view"], &mut found);
        wrong.extend(found.into_iter().map(|d| format!("{label}: {d}")));
    }
    let ctx = Context { root: Path::new("root"), step: &step, threads: 4 };
    for (n, c) in all["commands"].as_array().unwrap().iter().enumerate().filter(|_| only.is_none()) {
        let args: Vec<String> = from_value(c["args"].clone()).unwrap();
        let (status, stdout) = match plan::main(&args, &ctx) {
            Ok((status, text)) => (status.into(), text),
            Err(e) => (error(e), String::new()),
        };
        if record {
            answers["commands"][n]["status"] = status.clone();
            answers["commands"][n]["stdout"] = stdout.clone().into();
        }
        let mut found = vec![];
        differences("status", &status, &c["status"], &mut found);
        differences("stdout", &stdout.into(), &c["stdout"], &mut found);
        wrong.extend(found.into_iter().map(|d| format!("{args:?}: {d}")));
    }
    if only.is_none() {
        let view = plan::load(Path::new("cli/b.json")).unwrap();
        assert_eq!((&view["full_plan"], &view["part"]["name"]), (&json!("cli/a/plan.json"), &json!("blk")));
        assert_eq!(plan::load(Path::new("answers.json")).unwrap_err().msg, "answers.json is not a model plan (version 1)");
    }
    std::env::set_current_dir("/").unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    if record && only.is_none() {
        let mut out = flate2::write::GzEncoder::new(vec![], flate2::Compression::best());
        std::io::Write::write_all(&mut out, answers.to_string().as_bytes()).unwrap();
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/plan.json.gz"), out.finish().unwrap()).unwrap();
        return;
    }
    assert!(wrong.is_empty(), "{} differences\n{}", wrong.len(), wrong.join("\n"));
}
