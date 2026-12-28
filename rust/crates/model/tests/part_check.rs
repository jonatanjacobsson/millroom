//! Against the recorded answers of `carve_job.part_check` (`make_part_check.py`).
use millroom_model::{mesh::Mesh, part_check::check};
use serde_json::{from_value, Value};
use std::io::Read;

fn mesh(v: &Value) -> Mesh {
    let positions: Vec<[Option<f64>; 3]> = from_value(v["positions"].clone()).unwrap();
    Mesh {
        positions: positions.iter().map(|p| p.map(|v| v.unwrap_or(f64::NAN))).collect(),
        faces: from_value(v["faces"].clone()).unwrap(),
    }
}

#[test]
fn like_python() {
    let raw = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/part_check.json.gz")).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(&raw[..]).read_to_string(&mut text).unwrap();
    for case in serde_json::from_str::<Vec<Value>>(&text).unwrap() {
        let (name, want) = (&case["name"], &case["answer"]);
        let x = case["x"].as_array().map(|x| (x[0].as_f64().unwrap(), x[1].as_f64().unwrap()));
        match check(&mesh(&case["design"]), &mesh(&case["remaining"]), case["tolerance"].as_f64().unwrap(), x) {
            Err(e) => assert_eq!(want["error"], e.to_string(), "{name}"),
            Ok(got) => {
                let close = |a: f64, b: &Value, what: &str| {
                    let b = b.as_f64().unwrap_or_else(|| panic!("{name} {what}: {want}"));
                    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{name} {what}: {a} {b}");
                };
                close(got.rms, &want["rms"], "rms");
                close(got.p95, &want["p95"], "p95");
                close(got.excess, &want["excess"], "excess");
                close(got.gouge, &want["gouge"], "gouge");
                let (a, b) = (got.raw.as_object().unwrap(), want["raw"].as_object().unwrap());
                assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
                for (k, v) in a {
                    match v.as_f64() {
                        Some(v) => close(v, &b[k], k),
                        None => assert_eq!(v, &b[k]),
                    }
                }
            }
        }
    }
}
