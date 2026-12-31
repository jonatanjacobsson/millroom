//! A finishing pass that the brief asks for is in the job when an operation states `finish`.
use serde_json::{json, Value};

fn missing(brief: &str, finish: Value) -> bool {
    let mut op = json!({"kind": "contour", "x": 10, "y": 10, "width": 60, "height": 40, "depth": 9});
    op["finish"] = finish;
    let found = millroom_intake::brief_conflicts(Some(&json!(brief)), &json!({"operations": [op]})).unwrap_or_else(|_| panic!("{brief}"));
    found.iter().any(|t| t.starts_with("finishing pass"))
}

#[test]
fn a_finishing_pass_is_not_missed_when_the_job_has_one() {
    assert!(missing("cut it out with a finishing pass", Value::Null));
    assert!(missing("cut it out with a finishing pass", json!(false)));
    assert!(!missing("cut it out with a finishing pass", json!(true)));
    assert!(!missing("cut it out with a finish cut", json!(0.4)));
    // a milling direction or a spring pass is something else
    assert!(missing("cut it out with climb milling", json!(true)));
    assert!(missing("cut it out with a spring pass", json!(true)));
}
