//! Common cutters for a hobby router with a collet up to 1/2 inch. Usual catalog sizes, no particular
//! maker: measure the cutter at hand. Stickout, collet nut and the maker's speed limit are not known here.
use crate::{cutter, resolve, silhouette, sizes, standard, standard::codes};
use serde_json::{json, Value};

const TEXT: &str = include_str!("library.json");

pub fn library() -> Result<Value, String> {
    let mut all: Value = serde_json::from_str(TEXT).map_err(|e| e.to_string())?;
    let rows = all["cutters"].as_array_mut().ok_or("library.json has no cutters")?;
    for row in rows {
        let at = |e: String| format!("{}: {e}", row["id"]);
        let t = resolve(&row["tool"]).map_err(at)?;
        let c = cutter(&t).map_err(at)?;
        row["outline"] = json!(silhouette(&c));
        row["undercut"] = c.undercut().into();
        row["sizes"] = sizes(&row["tool"]);
    }
    for k in ["standard", "terms", "shapes"] {
        all[k] = standard()[k].clone();
    }
    for s in all["shapes"].as_array_mut().unwrap() {
        s["codes"] = codes(s["shape"].as_str().unwrap());
    }
    all["standard_note"] = standard()["note"].clone();
    Ok(all)
}
