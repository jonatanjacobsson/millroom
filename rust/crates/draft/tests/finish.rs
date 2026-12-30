//! The older kinds have no finishing pass and say where to find one.
use serde_json::{json, Value};

#[test]
fn the_older_kinds_refuse_a_finishing_pass() {
    let tool = json!({"shape": "upcut", "diameter": 6, "flute": 22, "center_cut": true});
    for kind in ["rectangle", "pocket", "circle", "profile", "sheet"] {
        let own = |f: Value| json!({"kind": kind, "finish": f});
        let say = |f: Value| millroom_draft::draft_shape(&own(f), &tool, "shape", None, None).err().map(|e| e.text().to_string()).unwrap_or_default();
        assert!(say(json!(true)).contains("use area"), "{kind}: {}", say(json!(true)));
        assert!(!say(json!(false)).contains("use area") && !say(Value::Null).contains("use area"), "{kind}");
    }
}
