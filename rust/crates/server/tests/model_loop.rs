//! The model loop against the answers of `scripts/model_loop.py` and `scripts/carve_job.py`: the pure functions and
//! whole loops with made-up rounds. `rust/crates/server/tests/make_model_loop.py` writes the recording,
//! `rust/parity/model_loop.py` compares real rounds.
use flate2::read::GzDecoder;
use millroom_model::mesh::{stl_bytes, Mesh};
use millroom_py::{dumps, dumps_as, json::INDENT, sha256, PyError, Res};
use millroom_server::app::App;
use millroom_server::carve_mesh::{check_closed, grid_solid, heightmap, read_stl, signed_volume, Heights};
use millroom_server::{carve_job as job, model_loop as ml};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::PathBuf;

struct Project(PathBuf);

impl Project {
    fn new(name: &str, data: &Value) -> Project {
        let root = std::env::temp_dir().join(format!("millroom-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (file, key) in [("inventory/cmt.json", "inventory"), ("research/rotary/dimensions.json", "unit")] {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), data[key].as_str().unwrap()).unwrap();
        }
        Project(root)
    }

    fn put(&self, name: &str, text: &str) -> PathBuf {
        std::fs::write(self.0.join(name), text).unwrap();
        self.0.join(name)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn recording() -> Value {
    let raw = &include_bytes!("fixtures/model_loop.json.gz")[..];
    let mut text = String::new();
    GzDecoder::new(raw).read_to_string(&mut text).unwrap();
    millroom_py::loads(text.as_bytes()).unwrap()
}

fn answer(app: &App, project: &Project, call: &str, a: &[Value]) -> Res<Value> {
    let catalog = app.json(job::INVENTORY)?;
    let all = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let text = |v: &Value| project.put("input", v.as_str().unwrap());
    Ok(match call {
        "load_plan" => ml::load_plan(&text(&a[0]), a[1].as_str())?,
        "initial_state" => ml::initial_state(&a[0], a[1].as_i64().unwrap())?,
        "carve_overrides" => app.carve_overrides(&a[0]),
        "propose" => {
            let tabu: BTreeSet<[String; 3]> = serde_json::from_value(a[4].clone()).unwrap();
            let p = ml::propose(&catalog, &all(&a[0]), &a[1], &a[2], &all(&a[3]), &tabu)?;
            json!([p.changes, p.questions, p.unavailable])
        }
        "apply_changes" => ml::apply_changes(&a[0], &all(&a[1])),
        "merge_questions" => ml::merge_questions(all(&a[0])).into(),
        "findings_key" => json!(ml::findings_key(&all(&a[0]))),
        "keep" => json!(ml::keep(&a[0], &a[1], &a[2])?),
        "final_answer" => ml::final_answer(&catalog, &a[0], &a[1], &all(&a[2]), a[3].as_str().unwrap(), &all(&a[4]))?,
        "validate_job" => ml::validate_job(&a[0], &all(&a[1])),
        "rotary_unit" => app.rotary_unit_for(&a[0])?,
        "make_options" => json!(job::make_options(a[0].as_u64().unwrap() as usize, &a[1])?),
        "load_cutters" => {
            let skus = all(&a[0]);
            let numbers = a[1].as_array().cloned().unwrap_or_else(|| (1..=skus.len()).map(Value::from).collect());
            json!(job::load_cutters(&catalog, &skus, &numbers)?)
        }
        "controller_notes" => {
            let n = job::controller_notes(&text(&a[0]), &catalog, &all(&a[1]), a[2] == true)?;
            json!([n.blockers, n.conflicts, n.missing])
        }
        "a_travel_notes" => {
            let path: Vec<_> = all(&a[1]).iter().map(|v| [1.0, 0.0, 0.0, 0.0, 0.0, v.as_f64().unwrap(), 0.0]).collect();
            json!(job::a_travel_notes(&path, &text(&a[0])))
        }
        "program_stops" => json!(job::program_stops(a[0].as_str().unwrap(), a[1].as_f64())),
        "nc_tools" => json!(job::nc_tools(a[0].as_str().unwrap())),
        "tag_moves" => {
            let mut moves = all(&a[0]);
            let changes: Vec<(u64, i64)> = serde_json::from_value(a[1].clone()).unwrap();
            job::tag_moves(&mut moves, &changes, &all(&a[2]))?;
            moves.into()
        }
        "path_rows" => {
            let rows = job::path_rows(&mut json!({"path": a[0]}), &all(&a[1]))?;
            json!(rows) // NaN, the feed of a rapid, is null
        }
        "sequence_nc" => {
            let programs: Vec<Value> = (all(&a[0]).iter().zip(all(&a[1])).enumerate())
                .map(|(i, (nc, digest))| {
                    let nc = nc.as_str().unwrap();
                    let digest = digest.as_str().map_or_else(|| sha256(nc.as_bytes()), String::from);
                    json!({"name": format!("p{i}"), "nc": project.put(&format!("p{i}.nc"), nc), "digest": digest})
                })
                .collect();
            json!(ml::sequence_nc(&programs.into())?)
        }
        other => panic!("{other}"),
    })
}

#[test]
fn functions_answer_as_python() {
    let data = recording();
    let project = Project::new("loop-cases", &data);
    let app = App::new(project.0.clone(), false);
    let mut wrong = 0;
    for case in data["cases"].as_array().unwrap() {
        let call = case["call"].as_str().unwrap();
        let (got, want) = match answer(&app, &project, call, case["args"].as_array().unwrap()) {
            Ok(v) => (dumps(&v), case.get("result").map_or_else(|| format!("error {}", case["error"]), dumps)),
            Err(e) => (e.msg, case["error"].as_str().map_or_else(|| dumps(&case["result"]), String::from)),
        };
        // Rust knows more cutters than the recording: the angle of an engraving cutter is the whole angle, a face
        // cutter carves like any flat one, and the ids of the library are cutters too.
        let newer = call == "load_cutters"
            && match case["args"][0].as_array().unwrap().last().and_then(Value::as_str) {
                Some("758.002.11") => got.contains(r#""angle_deg": 17.5"#),
                Some("178.702.11") => got.contains(r#""tip": "flat", "diameter": 34.9"#),
                Some("0.0") => got == format!("{want} and not one of the common cutters"),
                _ => false,
            };
        if got != want && !newer {
            wrong += 1;
            println!("{call}{}\n  python {want}\n  rust   {got}", dumps(&case["args"]));
        }
    }
    assert_eq!(wrong, 0, "of {} cases", data["cases"].as_array().unwrap().len());
}

/// The files of a loop, with the text of every one of them.
#[test]
fn loops_decide_and_write_as_python() {
    let data = recording();
    let project = Project::new("loop-files", &data);
    let app = App::new(project.0.clone(), false);
    for (i, case) in data["loops"].as_array().unwrap().iter().enumerate() {
        let plan = project.put("plan.json", &dumps(&case["plan"]));
        let out = project.0.join(format!("loop{i}"));
        let rounds = case["rounds"].as_u64().unwrap() as usize;
        for (script, want) in case["runs"].as_array().unwrap().iter().zip(case["answers"].as_array().unwrap()) {
            let mut left = script.as_array().unwrap().iter();
            let own = ml::Loop::new(&app, &plan, &out, 4, rounds, false, None).unwrap();
            let done = own.run_with(&mut |r| {
                let Some(found) = left.next() else { return Err(PyError::from("no round left").into()) };
                if found.get(2).is_some() {
                    std::fs::write(out.join("demo/STOP"), "x").unwrap();
                }
                let groups = found[0].as_array().unwrap();
                Ok(json!({
                    "options": app.carve_overrides(r.state),
                    "validate": {"result": if groups.is_empty() { "CLEAN" } else { "FINDINGS" }, "backend": "fake",
                                 "groups": groups, "checked": [], "not_checked": []},
                    "findings": ml::findings_key(groups), "deviation_mm": found[1], "estimated_seconds": 60.0,
                    "seconds": {"round": 1.0}, "statuses": ["BLOCKED"], "sequence": {}, "bench": [],
                }))
            });
            match done {
                Ok(result) => assert_eq!(dumps(&result), dumps(want), "loop {i}"),
                Err(ml::End::Stopped) => assert!(want.is_null(), "loop {i} stopped"),
                Err(ml::End::Error(e)) => panic!("loop {i}: {}", e.text()),
            }
        }
        for (name, text) in case["files"].as_object().unwrap() {
            let got = std::fs::read_to_string(out.join(name)).unwrap();
            let v = millroom_py::loads(got.as_bytes()).unwrap();
            let mut want = millroom_py::loads(text.as_str().unwrap().as_bytes()).unwrap();
            if name.ends_with("state.json") {
                // Python wrote the state of the start here. The changes of the last kept round are in it now.
                let last = v["rounds"].as_array().unwrap().last().unwrap();
                assert!(v["pending"] == json!([]) || v["pending"] == last["proposed"], "loop {i} {name}");
                for key in ["state", "pending", "tabu"] {
                    want[key] = v[key].clone();
                }
            }
            assert_eq!(got, dumps_as(&want, INDENT), "loop {i} {name}");
            assert!(v.get("authorizes_machining").is_none_or(|a| *a == false));
            assert_eq!(dumps_as(&v, INDENT), got);
        }
    }
}

/// A closed cylinder about X.
fn cylinder(radius: f64, x0: f64, x1: f64) -> Mesh {
    let n = 24;
    let ring = |x: f64| {
        (0..n).map(move |i| {
            let (sin, cos) = (i as f64 * std::f64::consts::TAU / n as f64).sin_cos();
            [x, sin * radius, cos * radius]
        })
    };
    let positions = ring(x0).chain(ring(x1)).chain([[x0, 0.0, 0.0], [x1, 0.0, 0.0]]).collect();
    let faces = (0..n).flat_map(|i| {
        let j = (i + 1) % n;
        [[i, n + i, n + j], [i, n + j, j], [2 * n, i, j], [2 * n + 1, n + j, n + i]]
    });
    Mesh { positions, faces: faces.map(|f| f.map(|i| i as _)).collect() }
}

#[test]
fn models_are_read_and_refused() {
    let project = Project::new("loop-models", &recording());
    let read = |mesh: &Mesh| {
        let path = project.0.join("m.stl");
        std::fs::write(&path, stl_bytes(mesh).unwrap()).unwrap();
        read_stl(&path).unwrap()
    };
    let bar = cylinder(7.0, 5.0, 25.0);
    let good = read(&bar);
    check_closed(&good).unwrap();
    let area = 0.5 * 24.0 * 49.0 * (std::f64::consts::TAU / 24.0).sin();
    assert!((signed_volume(&good) - area * 20.0).abs() < 1e-3);
    let mut inward = cylinder(7.0, 5.0, 25.0);
    inward.faces.iter_mut().for_each(|f| f.reverse());
    assert!(check_closed(&read(&inward)).unwrap_err().msg.contains("inward"));
    let mut open = cylinder(7.0, 5.0, 25.0);
    open.faces.pop();
    assert!(check_closed(&read(&open)).unwrap_err().msg.contains("not a closed mesh"));
    assert!(read_stl(&project.put("text.stl", "solid x\n")).is_err());
}

#[test]
fn height_grids_become_closed_solids() {
    let top = Heights { rows: 41, cols: 81, z: vec![-2.0; 41 * 81] };
    let stock = [0.0, 0.0, -5.0, 20.0, 10.0, 0.0];
    let (whole, spacing) = grid_solid(&top, &stock, 0.25, 100000.0, [0.0, 0.0, 20.0, 10.0]).unwrap();
    assert!((signed_volume(&whole) - 600.0).abs() < 0.05);
    assert_eq!(spacing, 0.25);
    let (part, _) = grid_solid(&top, &stock, 0.25, 100000.0, [5.0, 2.0, 15.0, 8.0]).unwrap();
    assert!((signed_volume(&part) - 180.0).abs() < 0.05);
    assert!(part.positions.iter().all(|p| p[0] > 4.99));

    let positions = vec![
        [0.0, 0.0, -1.0],
        [4.0, 0.0, -1.0],
        [0.0, 4.0, -3.0],
        [0.0, 0.0, -5.0],
        [4.0, 0.0, -5.0],
        [0.0, 4.0, -5.0],
    ];
    let wedge = Mesh { positions, faces: vec![[0, 1, 2], [3, 5, 4]] };
    let stock = [0.0, 0.0, -5.0, 4.0, 4.0, 0.0];
    let one = heightmap(&wedge, &stock, 1.0, 2); // every triangle on its own
    let batched = heightmap(&wedge, &stock, 1.0, 16);
    assert!(one.z.iter().zip(&batched.z).all(|(a, b)| (a - b).abs() < 1e-12));
    for (at, z) in [(0, -1.0), (4, -1.0), (20, -3.0), (6, -1.5)] {
        assert!((batched.z[at] - z).abs() < 1e-12);
    }
}
