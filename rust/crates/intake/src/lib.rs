//! Port of `scripts/intake.py`. Plain-language part intake: brief to labeled spec to exact job, or NEEDS INPUT.
//!
//! A dimension the user states is never replaced. Values the user did not state are labeled assumed or
//! missing. Nothing here authorizes machining.
mod answer;
mod build;
mod conflicts;
mod rx;
mod spec;
mod talk;
mod toolbox;
mod turn;
mod words;

pub use answer::intake;
pub use conflicts::brief_conflicts;
pub use talk::{conversation_turns, parse_box_mm, wants_sheet, wants_toolbox};

use millroom_py::format_g;
use serde_json::Value;

/// A value as the lists for the user print it: floats with `:g`, the rest with `str()`.
fn show(value: &Value) -> String {
    match value.as_f64() {
        Some(v) if value.is_f64() => format_g(v),
        _ => millroom_py::str(value),
    }
}

/// Repeats removed, first ones kept.
fn unique(list: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter().filter(|text| seen.insert(text.clone())).collect()
}
