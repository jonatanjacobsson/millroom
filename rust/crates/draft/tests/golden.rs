//! Replays tests/golden/draft.json, written by tests/make_golden.py from the Python modules.
//! MILLROOM_CASES names a larger generated file to compare as well.
use millroom_draft::{comment_text, draft_shape, group_findings, program_from, sheet, svg};
use millroom_py::{dumps, number, Num, Res};
use serde_json::{json, Value};

fn run(name: &str, args: &[Value]) -> Res<Value> {
    let text = || args[0].as_str().unwrap();
    Ok(match name {
        "program_from" => program_from(&args[0])?.into(),
        "draft_shape" => draft_shape(&args[0], &args[1], args[2].as_str().unwrap(), number(&args[3]), None)?.into(),
        "group_findings" => group_findings(args[0].as_array().unwrap()),
        "svg" => svg(args[0].as_array().unwrap()).into(),
        "comment_text" => comment_text(text()).into(),
        "parse_length_mm" => json!(sheet::parse_length_mm(text(), args.get(1).map_or("mm", |u| u.as_str().unwrap()))),
        "parse_box_mm" => sheet::parse_box_mm(text()),
        "wants_toolbox" => sheet::wants_toolbox(text()).into(),
        "wants_sheet" => sheet::wants_sheet(text()).into(),
        "nest_toolbox" => sheet::nest_toolbox([0, 1, 2, 3, 4].map(|i| number(&args[i]).map_or(f64::NAN, Num::f)))?,
        "toolbox_shape" => {
            let (shape, stock, nested) = sheet::toolbox_shape(text(), &args[1], &args[2])?;
            json!([shape, stock, nested])
        }
        _ => panic!("unknown function {name}"),
    })
}

fn wrong(case: &Value) -> Option<String> {
    let result = run(case["fn"].as_str().unwrap(), case["in"].as_array().unwrap());
    let same = match &result {
        Ok(out) if case.get("sha").is_some() => case["sha"] == millroom_py::sha256(out.as_str().unwrap().as_bytes()),
        // The serialized text also compares key order and int against float.
        Ok(out) => case.get("out").is_some_and(|want| dumps(want) == dumps(out)),
        // Only messages raised on purpose have to be the same; those are all ValueErrors.
        Err(e) => case.get("err").is_some_and(|want| {
            want[0] == format!("{:?}", e.kind) && (want[0] != "Value" || want[1] == e.text())
        }),
    };
    (!same).then(|| format!("{case}\n  got {result:?}"))
}

fn compare(path: &str) {
    let cases: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let bad: Vec<String> = cases.iter().filter_map(wrong).collect();
    for text in bad.iter().take(8) {
        eprintln!("{}\n", text.chars().take(3000).collect::<String>());
    }
    assert!(bad.is_empty(), "{} of {} cases differ", bad.len(), cases.len());
    println!("{} cases equal", cases.len());
}

#[test]
fn same_as_python() {
    compare(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/draft.json"));
}

#[test]
fn same_as_python_generated() {
    if let Ok(path) = std::env::var("MILLROOM_CASES") {
        compare(&path);
    }
}
