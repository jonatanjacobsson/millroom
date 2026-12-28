//! The named Castor-style template. Unstated sizes are labeled defaults.
use crate::spec::{r, tool_diameter, Spec, Stock, TAB};
use crate::talk::State;
use millroom_draft::sheet::nest_toolbox;
use millroom_py::{number, Kind, Num, Res};
use serde_json::{json, Map, Value};

pub struct Toolbox {
    pub shape: Value,
    pub stock: Stock,
    pub nested: Value,
}

pub fn toolbox(state: &State, job: &Value, tool: &Map<String, Value>, spec: &mut Spec) -> Res<Option<Toolbox>> {
    for f in &state.features {
        if f.kind != "hole" || f.keys().iter().any(|k| *k != "corners") {
            spec.need(
                "features",
                format!("custom {} features are not supported on the toolbox layout: {}", f.kind, f.text),
            );
        }
    }
    let mut dims = [0.0; 3];
    for (slot, (key, default)) in dims.iter_mut().zip([("length", 300), ("width", 150), ("height", 100)]) {
        let field = format!("toolbox.{key}");
        *slot = match state.sizes.iter().find(|(k, _)| *k == key) {
            Some((_, (size, source))) => {
                spec.supplied(field, *size, source);
                size.f()
            }
            None => {
                spec.add(field, default, "assumed", "default example size");
                f64::from(default)
            }
        };
    }
    let thickness = match state.stock.get('z') {
        Some((z, source)) => {
            spec.supplied("stock.z", *z, source);
            *z
        }
        None => {
            spec.add("stock.z", 12, "assumed", "default example sheet");
            Num::I(12)
        }
    };
    let form = job.get("rectangle").filter(|v| v.is_object());
    let mut values = Vec::new();
    for (key, fallback) in [("clearance", 5), ("rpm", 8000), ("feed", 300), ("plunge", 90), ("stepdown", 4)] {
        let value = if let Some((value, source)) = state.cut.get(key) {
            spec.supplied(key, *value, source);
            *value
        } else {
            let from_form = form.filter(|_| key != "stepdown").and_then(|f| f.get(key)).and_then(number);
            let value = from_form.unwrap_or(Num::I(fallback));
            spec.add(key, value.json(), "assumed", "example value, not a cutting recipe");
            value
        };
        values.push((key, value));
    }
    let nested = match nest_toolbox([dims[0], dims[1], dims[2], thickness.f(), tool_diameter(tool).f()]) {
        Ok(nested) => nested,
        Err(e) if e.kind == Kind::Value => {
            spec.need("toolbox", e.msg);
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let sheet = [0, 1, 2].map(|i| number(&nested["sheet"][i]).unwrap_or(Num::I(0)));
    let mut stock = [Num::I(0), Num::I(0), r(-sheet[2].f()), sheet[0], sheet[1], Num::I(0)];
    for (i, axis) in ['x', 'y'].into_iter().enumerate() {
        let key = format!("stock.{axis}");
        let need = sheet[i];
        match state.stock.get(axis) {
            Some((size, source)) => {
                if *size < need {
                    let ask = format!(
                        "the toolbox layout needs {} mm in {}; you gave {}",
                        need.g(),
                        axis.to_ascii_uppercase(),
                        size.g()
                    );
                    spec.need(&key, ask);
                }
                spec.supplied(key, *size, source);
                stock[3 + i] = *size;
            }
            None => spec.add(key, r(need.f()).json(), "assumed", "nested layout size"),
        }
    }
    let breakthrough = match &state.allowance {
        Some((value, source)) => {
            spec.supplied("toolbox.breakthrough", *value, source);
            *value
        }
        None => {
            let source = "synthetic template value; review stays blocked";
            spec.add("toolbox.breakthrough", 0.4, "assumed", source);
            Num::F(0.4)
        }
    };
    let mut shape = Map::new();
    shape.insert("kind".into(), "sheet".into());
    shape.insert("thickness".into(), nested["sheet"][2].clone());
    shape.insert("breakthrough".into(), breakthrough.json());
    shape.extend(values.into_iter().map(|(k, v)| (k.to_string(), v.json())));
    shape.extend(TAB.map(|(k, v)| (k.to_string(), v.into())));
    shape.insert("parts".into(), nested["parts"].clone());
    shape.insert("synthetic".into(), json!(true));
    shape.insert("defaults_used".into(), state.sizes.is_empty().into());
    for key in ["length", "width", "height"] {
        shape.insert(key.into(), nested[key].clone());
    }
    Ok(Some(Toolbox { shape: Value::Object(shape), stock, nested }))
}
