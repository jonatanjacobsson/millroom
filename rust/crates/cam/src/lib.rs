//! Tool paths for flat boards. One operation in, one program out. Nothing here authorizes machining:
//! every program goes through review and the collision check like any other.
mod adaptive;
pub mod check;
mod dxf;
pub mod figures;
pub mod flat;
pub mod font;
pub mod middle;
mod ops;
pub mod post;
mod svg;
pub mod tabs;

pub use millroom_geom as geom;
pub use ops::{finish::stated as finish, post, posted, KINDS};
use serde_json::{json, Value};

/// `{shape, tool, stock, at}` gives `{source}`.
pub fn answer(request: &Value) -> Result<Value, String> {
    let shape = &request["shape"];
    let kind = shape.get("kind").and_then(Value::as_str).ok_or("shape.kind is missing")?;
    let at = request.get("at").and_then(Value::as_str).unwrap_or("shape");
    Ok(json!({"source": post(kind, shape, &request["tool"], at, box_of(request.get("stock")), &[])?}))
}

pub fn box_of(v: Option<&Value>) -> Option<[f64; 6]> {
    let a = v?.as_array().filter(|a| a.len() == 6)?;
    let mut o = [0.0; 6];
    for (o, v) in o.iter_mut().zip(a) {
        *o = v.as_f64()?;
    }
    Some(o)
}
