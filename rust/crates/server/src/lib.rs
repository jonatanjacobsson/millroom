//! The Millroom backend: HTTP API, MCP server, review hooks and command line. Offline calculation and local storage;
//! nothing here authorizes machining.
pub mod agent_hook;
pub mod agents;
pub mod app;
mod archive;
mod bar_picture;
mod blank;
pub mod bundle;
pub mod cad;
pub mod carve_job;
pub mod carve_mesh;
pub mod carve_post;
pub mod client;
pub mod core;
mod db;
mod evidence;
mod export;
mod frame;
mod geometry;
mod handoff;
pub mod http;
pub mod job_hook;
pub mod link;
mod live;
pub mod lua;
pub mod mcp;
mod mcp_feed;
mod measures;
pub mod model_loop;
mod models;
mod picture;
pub mod runs;
pub mod os;
pub mod plan;
mod playbook;
mod process;
mod render;
mod replay_cache;
mod program_cutters;
pub mod routes;
pub mod series;
mod shot;
mod stl;
pub mod stock;
pub mod sunk;
pub mod util;
mod validate_loop;
pub mod validate_service;
pub mod window;
mod workshop;

use serde_json::{json, Value};

/// The calculation core in this binary, as `millroom-core version` states it.
pub fn version() -> Value {
    json!({"name": "millroom-core", "version": env!("CARGO_PKG_VERSION")})
}
