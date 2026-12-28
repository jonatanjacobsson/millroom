//! The labeled values of a part, what blocks drafting, and the values taken from the form or the example.
use crate::talk::State;
use crate::words::DEMO_TOOL_NAME;
use millroom_py::{eq, get, number, Num};
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

pub use crate::rx::r;

pub static DEMO_TOOL: LazyLock<Value> = LazyLock::new(|| {
    json!({"name": DEMO_TOOL_NAME, "diameter": 6, "flute": 12, "stickout": 22, "holder": 32,
           "rpm_limit": 12000, "center_cut": true})
});
pub static DEMO_STOCK: LazyLock<Value> = LazyLock::new(|| json!([0, 0, -12, 80, 55, 0]));
static DEMO_FIXTURES: LazyLock<Value> = LazyLock::new(|| json!([[60, 0, 0, 75, 15, 12]]));
pub const DEMO_CUT: [(&str, i64); 5] =
    [("stepdown", 1), ("clearance", 5), ("rpm", 8000), ("feed", 300), ("plunge", 90)];
pub const TAB: [(&str, i64); 2] = [("tab_width", 10), ("tab_height", 3)];

#[derive(Default)]
pub struct Spec {
    pub fields: Map<String, Value>,
    pub blocking: Vec<String>,
    pub asks: Vec<String>,
}

impl Spec {
    pub fn add(&mut self, key: impl Into<String>, value: impl Into<Value>, status: &str, source: &str) {
        self.fields
            .insert(key.into(), json!({"value": value.into(), "status": status, "source_text": source}));
    }

    /// A value read from the user's words.
    pub fn supplied(&mut self, key: impl Into<String>, value: Num, source: &str) {
        self.add(key, value.json(), "supplied", source);
    }

    pub fn need(&mut self, key: impl Into<String>, ask: impl Into<String>) {
        let key = key.into();
        if !self.blocking.contains(&key) {
            self.blocking.push(key.clone());
            self.asks.push(ask.into());
        }
        self.fields.entry(key).or_insert_with(|| json!({"value": null, "status": "missing", "source_text": ""}));
    }

    pub fn remove(&mut self, key: &str) {
        if let Some(i) = self.blocking.iter().position(|k| k == key) {
            self.blocking.remove(i);
            self.asks.remove(i);
        }
        self.fields.shift_remove(key);
    }

    pub fn status(&self, key: &str) -> Option<&str> {
        self.fields.get(key)?["status"].as_str()
    }
}

/// `{value:g}`, or "?" when it is not a number.
pub fn fmt(value: Option<Num>) -> String {
    value.map_or_else(|| "?".into(), Num::g)
}

pub fn nullable(value: Option<Num>) -> Value {
    value.map_or(Value::Null, Num::json)
}

/// `[x0, y0, z0, x1, y1, z1]` of a stock.
pub type Stock = [Num; 6];

/// The stock of the setup form, when it is a usable box with its top at Z0.
pub fn form_stock(job: &Value) -> Option<Stock> {
    let raw = job.get("stock")?.as_array()?;
    let stock: Stock = raw.iter().map(number).collect::<Option<Vec<Num>>>()?.try_into().ok()?;
    (stock[3] > stock[0] && stock[4] > stock[1] && stock[2] < stock[5] && stock[5].f() == 0.0).then_some(stock)
}

/// A usable form stock that is not the demo's.
pub fn real_form_stock(job: &Value) -> Option<Stock> {
    form_stock(job).filter(|_| !eq(&job["stock"], &DEMO_STOCK))
}

/// Current tool, or a labeled example one with the stated cutter diameter. True when anything in it is assumed.
pub fn example_tool(job: &Value, diameter: Option<Num>) -> (Map<String, Value>, bool) {
    let demo = DEMO_TOOL.as_object().cloned().unwrap_or_default();
    let (mut tool, mut complete) = match job.get("tool") {
        Some(Value::Object(current)) if current.get("diameter").and_then(number).is_some() => {
            let named = current.get("name").and_then(Value::as_str) != Some(DEMO_TOOL_NAME);
            (current.clone(), named)
        }
        _ => (demo.clone(), false),
    };
    for (key, value) in &demo {
        if tool.get(key).is_none_or(|v| v.is_null() || v == "") {
            tool.insert(key.clone(), value.clone());
            complete = false;
        }
    }
    let current = tool_diameter(&tool);
    match diameter {
        Some(d) if d.f() != 0.0 && (current - d).abs().f() > 1e-9 => {
            let mut tool = demo;
            tool.insert("diameter".into(), d.json());
            tool.insert("name".into(), format!("Example {d} mm flat end mill (unverified)").into());
            (tool, true)
        }
        _ => (tool, !complete),
    }
}

pub fn tool_diameter(tool: &Map<String, Value>) -> Num {
    tool.get("diameter").and_then(number).unwrap_or(Num::I(6))
}

pub fn stock_box(state: &State, job: &Value, example: bool, spec: &mut Spec) -> Option<Stock> {
    let said = &state.stock;
    let form = form_stock(job);
    let real = real_form_stock(job).is_some();
    let mut sizes = Vec::new();
    for (axis, index, label) in [('x', 3, "stock width X"), ('y', 4, "stock depth Y"), ('z', 2, "stock thickness Z")] {
        let key = format!("stock.{axis}");
        if let Some((size, source)) = said.get(axis) {
            sizes.push(*size);
            spec.supplied(key, *size, source);
            continue;
        }
        let fill = match form {
            Some(form) if real && said.is_empty() || example => {
                let size = if axis == 'z' { -form[2] } else { form[index] - form[index - 3] };
                Some((size, "current setup form"))
            }
            _ if example => {
                let size = DEMO_STOCK[index].as_i64().unwrap_or(0).abs();
                Some((Num::I(size), "labeled example value"))
            }
            _ => None,
        };
        match fill {
            None => spec.need(key, format!("{label} in mm")),
            Some((size, source)) => {
                let size = r(size.f());
                sizes.push(size);
                spec.add(key, size.json(), "assumed", source);
            }
        }
    }
    let [x, y, z] = sizes[..] else { return None };
    if x.min(y).min(z).f() <= 0.0 {
        spec.need("stock", "positive stock sizes");
        return None;
    }
    Some([Num::I(0), Num::I(0), r(-z.f()), x, y, Num::I(0)])
}

pub fn fixtures(state: &State, job: &Value, example: bool, spec: &mut Spec) -> Value {
    let listed = job.get("fixtures").filter(|f| f.is_array()).cloned().unwrap_or_else(|| json!([]));
    if eq(&listed, &DEMO_FIXTURES) && (!state.stock.is_empty() || !example) {
        let empty = json!([]);
        spec.add("fixtures", empty.clone(), "assumed", "demo clamp not carried into your part; add real clamps");
        return empty;
    }
    let stated = listed.as_array().is_some_and(|f| !f.is_empty());
    let source = if stated { "current setup form" } else { "none stated; add real clamps before review" };
    spec.add("fixtures", listed.clone(), "assumed", source);
    listed
}

/// Cutting values of a draft. None of them is a recipe.
pub struct Cut {
    pub values: Vec<(&'static str, Num)>,
    pub stepover: Num,
}

pub fn cut_values(state: &State, job: &Value, diameter: Num, spec: &mut Spec) -> Cut {
    let mut form = Map::new();
    for key in ["rectangle", "shape"] {
        if let Some(Value::Object(values)) = job.get(key) {
            form.extend(values.clone());
        }
    }
    let mut values = Vec::new();
    for (key, fallback) in DEMO_CUT {
        let (value, source, status) = if let Some((value, source)) = state.cut.get(key) {
            (*value, source.as_str(), "supplied")
        } else if let Some(value) = form.get(key).and_then(number) {
            (value, "current setup form", "assumed")
        } else {
            (Num::I(fallback), "labeled example value, not a cutting recipe", "assumed")
        };
        spec.add(key, value.json(), status, source);
        if value.f() <= 0.0 || key == "rpm" && value.f() != value.f().trunc() {
            spec.need(key, format!("a positive {key}"));
        }
        values.push((key, if key == "rpm" { Num::I(value.f() as i64) } else { value }));
    }
    let (stepover, source, status) = match &state.stepover {
        Some((value, source, true)) => (r((diameter * *value / Num::I(100)).f()), source.as_str(), "supplied"),
        Some((value, source, false)) => (*value, source.as_str(), "supplied"),
        None => (r(diameter.f() * 0.4), "40% of cutter, example value", "assumed"),
    };
    spec.add("stepover", stepover.json(), status, source);
    if !(stepover.f() > 0.0 && stepover <= diameter) {
        spec.need("stepover", format!("a stepover above 0 and at most the {} mm cutter", diameter.g()));
    }
    Cut { values, stepover }
}

/// The geometry of the form when it is of the same kind.
pub fn form_geometry<'a>(job: &'a Value, kind: &str) -> Option<&'a Value> {
    let like = if matches!(kind, "round" | "hole") { "circle" } else { kind };
    let shape = job.get("shape").filter(|s| s.is_object());
    shape
        .filter(|s| get(s, "kind").and_then(Value::as_str) == Some(like))
        .or_else(|| job.get("rectangle").filter(|r| kind == "groove" && r.is_object()))
}
