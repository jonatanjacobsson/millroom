//! Remaining stock for reviewed paths. Illustrative, never machine clearance.
//!
//! `simulate` chooses the method: `planar` (exact outlines), `heightfield` (3-axis Z columns) or
//! `dexel` (rotary X lines). The planar engine, request parsing and JSON output live here. The
//! other engines are separate crates and their errors are passed on unchanged.
//!
//! Both commands take `moves` as `report["moves"]`, exactly as the review produces them, and
//! derive the straight segments here (port of `scripts.cad_stock.segments`).
mod input;
mod planar;

use input::{Request, Slot};
use millroom_geom::{Mesh, Options, Solid};
use serde::{ser::SerializeSeq, Serialize, Serializer};
use serde_json::Value;
use std::io::Write;

/// Peak memory so far, printed to stderr when MILLROOM_DEBUG is set.
pub(crate) fn mark(stage: &str) {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(std::time::Instant::now);
    if std::env::var_os("MILLROOM_DEBUG").is_some() {
        eprint!("[{:.2}s] ", start.elapsed().as_secs_f64());
        let peak = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmHWM"))
                    .map(str::to_string)
            });
        eprintln!("{stage}: {}", peak.unwrap_or_default());
    }
}

/// Optional `gridMm` asks the grid engines for a cell size. It is bounded here, the engines apply
/// their own budgets on top.
fn options(req: &Request) -> Result<Options, String> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    let grid_mm = match req.grid_mm {
        Slot::Missing | Slot::Null => None,
        Slot::Num(g) if g.is_finite() && (1e-3..=1e3).contains(&g) => Some(g),
        _ => return Err("gridMm must be between 0.001 and 1000 mm".into()),
    };
    Ok(Options { grid_mm, threads })
}

/// Optional `planarTolerance`: chord error in mm for the volume tessellation. Tests use it to show convergence.
fn planar_tol(req: &Request) -> Result<Option<f64>, String> {
    match req.planar_tolerance {
        Slot::Missing | Slot::Null => Ok(None),
        Slot::Num(t) if t.is_finite() && (1e-7..=0.05).contains(&t) => Ok(Some(t)),
        _ => Err("planarTolerance must be between 1e-7 and 0.05 mm".into()),
    }
}

/// Positions rounded to 1e-6 mm, written without an intermediate tree.
struct Rounded<'a>(&'a [f64]);

impl Serialize for Rounded<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.0.len()))?;
        for v in self.0 {
            seq.serialize_element(&((v * 1e6).round() / 1e6))?;
        }
        seq.end()
    }
}

#[derive(Serialize)]
struct MeshOut<'a> {
    positions: Rounded<'a>,
    indices: &'a [u32],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StockOut<'a> {
    kernel: &'static str,
    method: &'static str,
    planar: bool,
    mesh: MeshOut<'a>,
    initial_volume: f64,
    remaining_volume: f64,
    removed_volume: f64,
    mesh_volume: f64,
    segments: usize,
    cutters: usize,
    resolution: Option<f64>,
    limitations: Vec<String>,
}

fn check_mesh(mesh: &Mesh) -> Result<f64, String> {
    if mesh.indices.is_empty() || mesh.positions.iter().any(|v| !v.is_finite()) {
        return Err("engine returned an invalid mesh".into());
    }
    let n = (mesh.positions.len() / 3) as u32;
    if !mesh.positions.len().is_multiple_of(3)
        || !mesh.indices.len().is_multiple_of(3)
        || mesh.indices.iter().any(|i| *i >= n)
    {
        return Err("engine returned an invalid mesh".into());
    }
    Ok(mesh.volume())
}

fn grid_stock(
    method: &'static str,
    segments: usize,
    solid: Solid,
    initial: f64,
    out: &mut dyn Write,
) -> Result<(), String> {
    let mesh_volume = check_mesh(&solid.mesh)?;
    if !solid.remaining_volume.is_finite() || !mesh_volume.is_finite() {
        return Err("engine returned a non-finite volume".into());
    }
    write(
        out,
        &StockOut {
            kernel: "millroom-rust",
            method,
            planar: false,
            mesh: MeshOut {
                positions: Rounded(&solid.mesh.positions),
                indices: &solid.mesh.indices,
            },
            initial_volume: initial,
            remaining_volume: solid.remaining_volume,
            removed_volume: (initial - solid.remaining_volume).max(0.0),
            mesh_volume,
            segments,
            cutters: solid.cuts,
            resolution: solid.resolution,
            limitations: solid.limitations,
        },
    )
}

fn write<T: Serialize>(out: &mut dyn Write, value: &T) -> Result<(), String> {
    serde_json::to_writer(out, value).map_err(|e| e.to_string())
}

/// Request and response are specified in rust/CONTRACT.md. The response is streamed to `out`.
pub fn run_to(command: &str, text: &str, out: &mut dyn Write) -> Result<(), String> {
    match command {
        "stock" => stock_to(text, out),
        "rotary" => rotary_to(text, out),
        _ => Err("usage: stock|rotary".into()),
    }
}

/// The cutters of the request when a move names one. `job.tools` is validated either way.
fn cutters(req: &Request, tool: &input::Tool) -> Result<Option<input::Table>, String> {
    let table = input::Table::new(&req.job, tool)?;
    let used = req
        .moves
        .iter()
        .any(|m| !matches!(m.tool, Slot::Missing | Slot::Null));
    Ok(used.then_some(table))
}

fn stock_to(text: &str, out: &mut dyn Write) -> Result<(), String> {
    let req = input::parse(text)?;
    mark("parsed");
    let rotary = req.rotary.truthy();
    let tool = input::tool(&req.job);
    let stock = input::stock_array(&req.job)?;
    let opts = options(&req)?;
    let mut table = cutters(&req, &tool)?;
    if rotary {
        let round = input::round_stock(&stock, req.job.section.as_ref())?;
        let (segs, ids) = input::segments_with(&req.moves, &tool, table.as_mut())?;
        drop(req);
        let mut solid = match &table {
            Some(t) => {
                millroom_dexel::simulate_tools(&round, &segs, &t.cutters, &t.shank, &ids, &opts)?
            }
            None => millroom_dexel::simulate(&round, &segs, tool.flute, &opts)?,
        };
        solid
            .limitations
            .extend(table.iter().flat_map(|t| t.notes.clone()));
        let initial = round.section.volume(round.radius, round.x1 - round.x0);
        return grid_stock("dexel", segs.len(), solid, initial, out);
    }
    let boxed = input::box_stock(&stock)?;
    if let Some(sweeps) = input::planar_sweeps(&stock, &tool, &req.moves) {
        mark("sweeps");
        let n = input::segments(&req.moves, &tool)?.len();
        mark("segments");
        if let Some(p) = planar::simulate(&boxed, &tool, &sweeps, planar_tol(&req)?, opts.threads)?
        {
            let mesh_volume = check_mesh(&p.mesh)?;
            return write(
                out,
                &StockOut {
                    kernel: "millroom-rust",
                    method: "planar",
                    planar: true,
                    mesh: MeshOut {
                        positions: Rounded(&p.mesh.positions),
                        indices: &p.mesh.indices,
                    },
                    initial_volume: p.initial,
                    remaining_volume: p.remaining,
                    removed_volume: (p.initial - p.remaining).max(0.0),
                    mesh_volume,
                    segments: n,
                    cutters: p.sweeps,
                    resolution: None,
                    limitations: p.limitations(),
                },
            );
        }
    }
    let (segs, ids) = input::segments_with(&req.moves, &tool, table.as_mut())?;
    drop(req);
    let count = segs.len();
    let (segs, ids) = match table.as_mut() {
        Some(t) => input::expand(segs, ids, t, stock[5])?,
        None => (segs, ids),
    };
    let mut solid = match &table {
        Some(t) => {
            millroom_heightfield::simulate_tools(&boxed, &segs, &t.cutters, &t.shank, &ids, &opts)?
        }
        None => millroom_heightfield::simulate(&boxed, &segs, tool.flute, &opts)?,
    };
    solid
        .limitations
        .extend(table.iter().flat_map(|t| t.notes.clone()));
    let initial = (boxed.max[0] - boxed.min[0])
        * (boxed.max[1] - boxed.min[1])
        * (boxed.max[2] - boxed.min[2]);
    grid_stock("heightfield", count, solid, initial, out)
}

/// `simulate` for callers that already hold a JSON value.
pub fn simulate(request: &Value) -> Result<Value, String> {
    through_value("stock", request)
}

/// `rotary` for callers that already hold a JSON value.
pub fn rotary(request: &Value) -> Result<Value, String> {
    through_value("rotary", request)
}

fn through_value(command: &str, request: &Value) -> Result<Value, String> {
    let text = serde_json::to_string(request).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    run_to(command, &text, &mut buf)?;
    serde_json::from_slice(&buf).map_err(|e| e.to_string())
}

fn b64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn f32_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn u32_bytes(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[derive(Serialize)]
struct FrameOut {
    t: usize,
    ids: String,
    yz: String,
}

#[derive(Serialize)]
struct RotaryOut {
    positions: String,
    indices: String,
    frames: Vec<FrameOut>,
    dx: f64,
    degrees: f64,
    volume: f64,
    #[serde(rename = "initialVolume")]
    initial_volume: f64,
    limitations: Vec<String>,
}

/// Progressive radial replay for dense rotary programs.
fn rotary_to(text: &str, out: &mut dyn Write) -> Result<(), String> {
    let req = input::parse(text)?;
    let tool = input::tool(&req.job);
    let round = input::round_stock(&input::stock_array(&req.job)?, req.job.section.as_ref())?;
    let opts = options(&req)?;
    let mut table = cutters(&req, &tool)?;
    let (segs, ids) = input::segments_with(&req.moves, &tool, table.as_mut())?;
    drop(req);
    let (a, mut info) = match &table {
        Some(t) => millroom_replay::simulate_detailed_tools(
            &round, &segs, &t.cutters, &t.shank, &ids, &opts,
        )?,
        None => millroom_replay::simulate_detailed(&round, &segs, &opts)?,
    };
    info.limitations
        .extend(table.iter().flat_map(|t| t.notes.clone()));
    if !a.volume.is_finite() || a.positions.iter().any(|v| !v.is_finite()) {
        return Err("replay returned a non-finite surface".into());
    }
    let frames = a
        .frames
        .iter()
        .map(|f| FrameOut {
            t: f.t,
            ids: b64(&u32_bytes(&f.ids)),
            yz: b64(&f32_bytes(&f.yz)),
        })
        .collect();
    write(
        out,
        &RotaryOut {
            positions: b64(&f32_bytes(&a.positions)),
            indices: b64(&u32_bytes(&a.indices)),
            frames,
            dx: a.dx,
            degrees: a.degrees,
            volume: a.volume,
            initial_volume: info.initial_volume,
            limitations: info.limitations,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(request: Value) -> Result<Value, String> {
        simulate(&request)
    }

    fn slot_job() -> Value {
        json!({"stock": [0, 0, -12, 40, 30, 0], "tool": {"diameter": 6, "flute": 12}})
    }

    fn slot_moves() -> Value {
        json!([
            {"line": 1, "rapid": true, "end": {"X": 10.0, "Y": 15.0, "Z": 5.0}},
            {"line": 2, "rapid": false, "end": {"X": 10.0, "Y": 15.0, "Z": -2.0}},
            {"line": 3, "rapid": false, "end": {"X": 30.0, "Y": 15.0, "Z": -2.0}},
            {"line": 4, "rapid": true, "end": {"X": 30.0, "Y": 15.0, "Z": 5.0}}
        ])
    }

    #[test]
    fn planar_slot_through_the_json_interface() {
        let out = run(json!({"job": slot_job(), "moves": slot_moves(), "rotary": false})).unwrap();
        assert_eq!(out["kernel"], "millroom-rust");
        assert_eq!(out["method"], "planar");
        assert_eq!(out["planar"], true);
        assert!(out["resolution"].is_null());
        let removed = out["removedVolume"].as_f64().unwrap();
        let want =
            (20.0 * 6.0 + std::f64::consts::PI * 9.0) * 2.0 + std::f64::consts::PI * 9.0 * 0.0;
        // The plunge disc at the start lies inside the slot's start cap.
        assert!((removed - want).abs() < 1e-6 * want, "{removed} vs {want}");
        assert_eq!(out["segments"], 3);
    }

    #[test]
    fn malformed_requests_are_errors_not_panics() {
        let job = slot_job();
        let cases = [
            json!({}),
            json!({"job": 5, "moves": []}),
            json!({"job": job, "moves": "x"}),
            json!({"job": job, "moves": [5]}),
            json!({"job": {"stock": [0, 0, 0]}, "moves": []}),
            json!({"job": {"stock": [0, 0, 0, 0, 0, 0]}, "moves": []}),
            json!({"job": {"stock": [0, 0, -1, 5, 5, 0]}, "moves": [], "planarTolerance": 0}),
            json!({"job": {"stock": [0, 0, -1, 5, 5, 0]}, "moves": [], "gridMm": -1}),
            json!({"job": {"stock": [0, 0, -1, 5, 5, "a"]}, "moves": []}),
            json!({"job": {"stock": [0, 0, -1, 5, 5, null]}, "moves": []}),
            json!({"job": {"stock": [0, 0, -1, 5, 5, 0]}, "moves": [{"end": 5}]}),
            json!({"job": {"stock": [0, 0, -1, 5, 5, 0]}, "moves": [{"end": {"X": 1, "Y": 1, "Z": 1}, "diameter": -3}], "rotary": false}),
            json!({"job": {"stock": [0, 0, 0, 10, 0, 0]}, "moves": [], "rotary": true}),
            json!({"job": {"stock": [5, 0, 0, 1, 4, 0]}, "moves": [], "rotary": true}),
        ];
        for case in cases {
            assert!(run(case.clone()).is_err(), "{case}");
        }
    }

    #[test]
    fn empty_program_leaves_the_blank() {
        let out = run(json!({"job": {"stock": [0, 0, -3, 10, 20, 0]}, "moves": []})).unwrap();
        assert_eq!(out["removedVolume"].as_f64().unwrap(), 0.0);
        assert_eq!(out["initialVolume"].as_f64().unwrap(), 600.0);
        assert_eq!(out["mesh"]["indices"].as_array().unwrap().len(), 36);
    }

    #[test]
    fn ramps_arcs_in_other_planes_and_rotation_are_not_planar() {
        let t = input::tool(
            &input::parse(&json!({"job": slot_job(), "moves": []}).to_string())
                .unwrap()
                .job,
        );
        let stock = [0.0, 0.0, -12.0, 40.0, 30.0, 0.0];
        let parse = |moves: Value| {
            input::parse(&json!({"job": slot_job(), "moves": moves}).to_string())
                .unwrap()
                .moves
        };
        let flat = parse(slot_moves());
        assert!(input::planar_sweeps(&stock, &t, &flat).is_some());
        let ramp = parse(json!([
            {"rapid": true, "end": {"X": 0, "Y": 0, "Z": 5}},
            {"rapid": false, "end": {"X": 10, "Y": 0, "Z": -2}}
        ]));
        assert!(input::planar_sweeps(&stock, &t, &ramp).is_none());
        let rotating = parse(json!([{"rapid": true, "end": {"X": 0, "Y": 0, "Z": 5, "A": 0}}]));
        assert!(input::planar_sweeps(&stock, &t, &rotating).is_none());
        let tool_change =
            parse(json!([{"rapid": true, "end": {"X": 0, "Y": 0, "Z": 5}, "diameter": 3}]));
        assert!(input::planar_sweeps(&stock, &t, &tool_change).is_none());
        // Flute shorter than the stock reaches: material above it would stay.
        let short = [0.0, 0.0, -40.0, 40.0, 30.0, 0.0];
        let deep = parse(json!([
            {"rapid": true, "end": {"X": 0, "Y": 0, "Z": -30}},
            {"rapid": false, "end": {"X": 10, "Y": 0, "Z": -30}}
        ]));
        assert!(input::planar_sweeps(&short, &t, &deep).is_none());
    }

    #[test]
    fn segments_follow_the_python_rules() {
        let req = input::parse(
            &json!({"job": slot_job(), "moves": [
                {"line": 1, "end": {"X": 0, "Y": 0}},
                {"line": 2, "rapid": true, "end": {"X": 0, "Y": 0, "Z": 5, "A": 10}},
                {"line": 3, "end": {"X": 1, "Y": 0, "Z": 5, "A": 20}, "path": [
                    {"X": 0.5, "Y": 0, "Z": 5}, {"X": 1, "Y": 0, "Z": 5}], "diameter": 4},
                {"line": 4, "end": {"X": 2, "Y": 0, "Z": 5}}
            ]})
            .to_string(),
        )
        .unwrap();
        let t = input::tool(&req.job);
        let s = input::segments(&req.moves, &t).unwrap();
        // The first move has no Z, so the chain restarts. The second only sets the start.
        assert_eq!(s.len(), 3);
        assert_eq!((s[0].a0, s[0].a1, s[0].radius), (10.0, 20.0, 2.0));
        assert_eq!((s[1].a0, s[1].a1), (20.0, 20.0));
        assert_eq!(s[2].a0, 20.0);
        assert_eq!(s[2].a1, 0.0);
        assert_eq!(s[2].radius, 3.0);
        assert!(!s[0].rapid);
    }
}
