//! Long programs are checked in parts on several threads, and the exact stock is only followed where it is asked for.
//! None of that may show: the answers are those of the program that walked every position in order.
use serde_json::{json, Value};

fn plain(mut answer: Value) -> Value {
    answer["core"]["version"] = json!("any"); // the answers are older than the version of today
    for key in ["seconds", "phases", "peak_mb"] {
        answer["stats"].as_object_mut().unwrap().remove(key);
    }
    answer
}

#[test]
fn the_same_findings_on_any_number_of_threads() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("long.json")).unwrap();
    for case in cases {
        for threads in [0, 1, 3] {
            let mut request = case["request"].clone();
            request["options"]["threads"] = json!(threads);
            let answer = plain(millroom_validate::validate(&request).unwrap());
            assert!(answer == plain(case["answer"].clone()), "{} differs on {threads} threads", case["name"]);
        }
    }
}
