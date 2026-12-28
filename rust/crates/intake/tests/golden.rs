//! Replays tests/golden/intake.json, written by tests/make_golden.py from scripts/intake.py.
//! MILLROOM_CASES names a larger generated file to compare as well.
use millroom_intake::{brief_conflicts, conversation_turns, intake, parse_box_mm, wants_sheet, wants_toolbox};
use millroom_py::{dumps, Res};
use serde_json::Value;

fn run(case: &Value, jobs: &[Value]) -> Res<Value> {
    let brief = case.get("brief");
    let text = || brief.and_then(Value::as_str).unwrap();
    let job = &jobs[case["job"].as_u64().unwrap() as usize];
    let history = case.get("history");
    Ok(match case["fn"].as_str().unwrap() {
        "intake" => intake(brief, Some(job), history, case.get("synthetic").is_some())?,
        "brief_conflicts" => brief_conflicts(brief, job)?.into(),
        "conversation_turns" => conversation_turns(brief, history)?.into(),
        "wants_toolbox" => wants_toolbox(text()).into(),
        "wants_sheet" => wants_sheet(text()).into(),
        "parse_box_mm" => parse_box_mm(text()),
        name => panic!("unknown function {name}"),
    })
}

/// The serialized text also compares key order and int against float.
fn wrong(case: &Value, jobs: &[Value]) -> Option<String> {
    let result = run(case, jobs);
    let same = match &result {
        Ok(out) if case.get("sha").is_some() => case["sha"] == millroom_py::sha256(dumps(out).as_bytes()),
        Ok(out) => case.get("out").is_some_and(|want| dumps(want) == dumps(out)),
        // Every error here is an accident of Python, so only its kind is compared.
        Err(e) => case.get("err").is_some_and(|want| want[0] == format!("{:?}", e.kind)),
    };
    (!same).then(|| {
        let got = result.map(|v| dumps(&v)).unwrap_or_else(|e| format!("{e:?}"));
        format!("{case}\n  got {got}")
    })
}

fn compare(path: &str) {
    let mut file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let (jobs, cases) = (file["jobs"].take(), file["cases"].take());
    let (jobs, cases) = (jobs.as_array().unwrap(), cases.as_array().unwrap());
    let bad: Vec<String> = cases.iter().filter_map(|c| wrong(c, jobs)).collect();
    if let Ok(out) = std::env::var("MILLROOM_WRONG") {
        std::fs::write(out, bad.join("\n\n")).unwrap();
    }
    for text in bad.iter().take(5) {
        eprintln!("{}\n", text.chars().take(1500).collect::<String>());
    }
    assert!(bad.is_empty(), "{} of {} cases differ", bad.len(), cases.len());
    println!("{} cases equal", cases.len());
}

#[test]
fn same_as_python() {
    compare(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/intake.json"));
}

#[test]
fn same_as_python_generated() {
    if let Ok(path) = std::env::var("MILLROOM_CASES") {
        compare(&path);
    }
}
