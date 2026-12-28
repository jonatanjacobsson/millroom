//! Names and codes of cutter sizes after ISO 13399. A tool may be stated with the codes (DC, APMX, RE, SIG, …)
//! or with the field names of this program. `from_codes` makes field names of them, `sizes` shows both.
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

static STANDARD: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("standard.json")).expect("standard.json"));

pub fn standard() -> &'static Value {
    &STANDARD
}

const TIP_AND_WIDEST: [&str; 7] = ["tapered_ball", "vee", "engraving", "chamfer", "roundover", "cove", "ogee"];
const HEAD_AND_NECK: [&str; 2] = ["tslot", "keyhole"];
const EDGE: [&str; 4] = ["roundover", "cove", "ogee", "chamfer"];

/// The code of a field, which can depend on the shape. None when the standard has none.
fn code(shape: &str, key: &str) -> Option<&'static str> {
    match key {
        "diameter" if TIP_AND_WIDEST.contains(&shape) => Some("DCX"),
        "flute" if HEAD_AND_NECK.contains(&shape) || EDGE.contains(&shape) => Some("LU"),
        _ => STANDARD["terms"].as_array()?.iter().find(|t| t["key"] == key)?["code"].as_str(),
    }
}

/// The code of every field for one shape.
pub(crate) fn codes(shape: &str) -> Value {
    let keys = STANDARD["terms"].as_array().unwrap().iter().filter_map(|t| t["key"].as_str());
    keys.map(|k| (k.to_string(), code(shape, k).map_or(Value::Null, Value::from))).collect::<Map<_, _>>().into()
}

/// The field that a code stands for in a cutter of this shape.
fn field(shape: &str, code: &str) -> Option<&'static str> {
    Some(match code {
        "DC" | "DCX" => "diameter",
        "RE" if shape == "bull" => "corner_radius",
        "RE" => "tip_radius",
        "SIG" if shape == "drill" => "point_angle_deg",
        "SIG" => "included_angle_deg",
        "DCN" if ["vee", "engraving"].contains(&shape) => "tip_diameter",
        "DCN" => "pilot_diameter",
        "APMX" if HEAD_AND_NECK.contains(&shape) => "head_height",
        "APMX" | "LU" => "flute",
        _ => return STANDARD["terms"].as_array()?.iter().find(|t| t["code"] == code)?["key"].as_str(),
    })
}

fn is_code(key: &str) -> bool {
    key.len() > 1 && key.starts_with(|c: char| c.is_ascii_uppercase()) && key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Whether a tool states sizes with codes.
pub fn has_codes(tool: &Value) -> bool {
    tool.as_object().is_some_and(|t| t.keys().any(|k| is_code(k)))
}

/// The tool with every code replaced by its field. An unknown code, or two different values for one size, is an error.
pub fn from_codes(tool: &Value) -> Result<Value, String> {
    let Some(t) = tool.as_object().filter(|_| has_codes(tool)) else { return Ok(tool.clone()) };
    let shape = t.get("shape").and_then(Value::as_str).unwrap_or("straight");
    let mut out: Map<String, Value> = t.iter().filter(|(k, _)| !is_code(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    for (k, v) in t.iter().filter(|(k, _)| is_code(k)) {
        let name = STANDARD["also"][k].as_str().unwrap_or(k);
        // a catalog may state the length of the chip flutes beside the cutting edge: the edge is what cuts
        if k == "LCF" && t.contains_key("APMX") {
            continue;
        }
        let key = field(shape, name).ok_or(format!("tool.{k} is not a size this program uses · codes follow ISO 13399, see list_cutters"))?;
        // The cutting edge of an edge cutter begins above its bearing; `flute` counts from the tip.
        let below = if name == "APMX" && EDGE.contains(&shape) { t.get("bearing_height").and_then(Value::as_f64).unwrap_or(0.0) } else { 0.0 };
        let raised = v.as_f64().filter(|_| below > 0.0).map(|v| Value::from(((v + below) * 1e6).round() / 1e6));
        let v = raised.as_ref().unwrap_or(v);
        match out.get(key) {
            Some(old) if !old.is_null() && old.as_f64() != v.as_f64() => {
                return Err(format!("tool.{k} says {v} and tool.{key} says {old}: they are the same size"));
            }
            _ => out.insert(key.into(), v.clone()),
        };
    }
    Ok(out.into())
}

/// Every stated size with its code and name, in the order of the standard list.
pub fn sizes(tool: &Value) -> Value {
    let shape = tool["shape"].as_str().unwrap_or("straight");
    let mut out = vec![];
    for term in STANDARD["terms"].as_array().unwrap() {
        let key = term["key"].as_str().unwrap();
        if term["code"].as_str() != code(shape, key) {
            continue;
        }
        if let Some(v) = tool.get(key).filter(|v| !v.is_null()) {
            out.push(json!({"key": key, "code": term["code"], "name": term["name"], "unit": term["unit"], "value": v}));
        }
    }
    out.into()
}

/// What has to be measured or looked up before the cutter can be used in a job.
pub fn unknown(tool: &Value) -> Value {
    let shape = tool["shape"].as_str().unwrap_or("straight");
    ["stickout", "holder", "rpm_limit", "center_cut", "shank"]
        .into_iter()
        .filter(|k| tool.get(*k).is_none_or(Value::is_null))
        .map(|k| {
            let term = STANDARD["terms"].as_array().unwrap().iter().find(|t| t["key"] == k).unwrap();
            json!({"key": k, "code": code(shape, k), "name": term["name"]})
        })
        .collect::<Vec<_>>()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library, resolve};

    #[test]
    fn a_cutter_stated_with_codes_is_the_same_cutter() {
        let coded = json!({"shape": "vee", "DCX": 12.7, "APMX": 12, "SIG": 60, "DCN": 0.1, "DMM": 6.35, "NOF": 2});
        let named = json!({"shape": "vee", "diameter": 12.7, "flute": 12, "included_angle_deg": 60, "tip_diameter": 0.1, "shank": 6.35, "teeth": 2});
        assert_eq!(resolve(&coded).unwrap(), resolve(&named).unwrap());
        assert_eq!(from_codes(&json!({"DC": 6, "LCF": 25, "APMX": 22})).unwrap(), json!({"diameter": 6, "flute": 22}));
    }

    #[test]
    fn a_code_means_what_the_shape_makes_of_it() {
        assert_eq!(from_codes(&json!({"shape": "bull", "RE": 1})).unwrap()["corner_radius"], 1);
        assert_eq!(from_codes(&json!({"shape": "tapered_ball", "RE": 1})).unwrap()["tip_radius"], 1);
        let t = from_codes(&json!({"shape": "roundover", "APMX": 7.35, "bearing_diameter": 12.7, "bearing_height": 5})).unwrap();
        assert_eq!(t["flute"], 12.35);
        let t = from_codes(&json!({"shape": "tslot", "APMX": 8, "LU": 20, "DN": 8})).unwrap();
        assert_eq!((&t["head_height"], &t["flute"], &t["neck_diameter"]), (&json!(8), &json!(20), &json!(8)));
    }

    #[test]
    fn a_wrong_code_or_two_answers_are_refused() {
        assert!(from_codes(&json!({"DC": 6, "XYZ": 1})).unwrap_err().contains("XYZ"));
        assert!(from_codes(&json!({"DC": 6, "diameter": 8})).unwrap_err().contains("same size"));
    }

    #[test]
    fn every_library_cutter_survives_the_way_there_and_back() {
        for c in library().unwrap()["cutters"].as_array().unwrap() {
            let t = &c["tool"];
            let mut coded = json!({"shape": t["shape"]});
            for s in sizes(t).as_array().unwrap() {
                coded[s["code"].as_str().or(s["key"].as_str()).unwrap()] = s["value"].clone();
            }
            let back = from_codes(&coded).unwrap();
            for s in sizes(t).as_array().unwrap() {
                let key = s["key"].as_str().unwrap();
                assert_eq!(back[key], t[key], "{} {key}", c["id"]);
            }
            let known = standard()["shapes"].as_array().unwrap().iter().any(|s| s["shape"] == t["shape"] && s["group"] == c["group"]);
            assert!(known, "{}", c["id"]);
        }
    }
}
