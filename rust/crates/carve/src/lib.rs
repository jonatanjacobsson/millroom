//! Toolpaths for sculpted parts from a closed mesh. See rust/CARVE.md.
use serde_json::Value;

mod bins;
mod dropc;
mod follow;
mod input;
mod par;
mod plan;
mod reach;
mod tool;
mod trace;

pub fn carve(request: &Value) -> Result<Value, String> {
    let req = input::parse(request)?;
    let ix = dropc::Index::build(&req.mesh.positions, &req.mesh.indices);
    plan::run(&req, &ix)
}
