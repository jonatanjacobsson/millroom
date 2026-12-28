//! The calculation crates, called in-process where Python started `millroom-core`.
use crate::app::App;
use millroom_model::mesh::Mesh;
use millroom_py::{loads, value, Kind, PyError, Res};
use serde_json::{json, Map, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(300);

/// Runs a calculation on its own thread. A panic or the time limit is an error of this request only.
/// The thread of a calculation past the limit runs on until it ends: its answer is dropped.
fn run<T: Send + 'static>(name: &'static str, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Res<T> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name(format!("core-{name}")).stack_size(64 << 20).spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| {
            let text = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            Err(format!("\0{text}"))
        });
        let _ = tx.send(result);
    });
    if let Err(e) = spawned {
        return value(format!("Rust core could not start · {e}"));
    }
    match rx.recv_timeout(TIMEOUT) {
        Err(_) => value(format!("Rust core timed out · {name}")),
        Ok(Err(text)) => match text.strip_prefix('\0') {
            Some(panic) => value(format!("Rust core failed · {panic}")),
            None => value(format!("Rust core · {text}")),
        },
        Ok(Ok(v)) => Ok(v),
    }
}

/// The same for a calculation that writes its answer as JSON text.
fn guarded(name: &'static str, work: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static) -> Res<Value> {
    let v = run(name, move || Ok(loads(&work()?)))??;
    if v.is_object() { Ok(v) } else { value("Rust core failed · expected a JSON object") }
}

impl App {
    /// `masso_trace.review(source, cfg, source_path)`
    pub fn review(&self, source: &str, cfg: &Value, path: Option<&Path>) -> Res<Value> {
        let path = path.map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().into_owned());
        let request = json!({"source": source, "cfg": cfg, "source_path": path, "index": self.gcodes()});
        guarded("review", move || {
            let mut out = Vec::new();
            millroom_review::review_to(&request, &mut out)?;
            Ok(out)
        })
    }

    /// `masso_trace.insight(source)`: the Python scan, exactly.
    pub fn insight(&self, source: &str) -> Res<Value> {
        Ok(millroom_review::insight(source, &self.gcodes(), true)?)
    }

    /// docs/gcodes.json, or empty tables when it is missing.
    pub fn gcodes(&self) -> Value {
        crate::util::read_json(&self.root.join("docs/gcodes.json"))
            .unwrap_or_else(|_| json!({"local_subset": [], "documented_but_blocked": []}))
    }

    /// `command` is stock or rotary.
    pub fn core_stock(&self, command: &'static str, request: Value) -> Res<Value> {
        let text = request.to_string();
        drop(request);
        self.core_stock_text(command, text)
    }

    /// The same for a request that the caller wrote, so that the moves of a report need not be copied.
    pub fn core_stock_text(&self, command: &'static str, request: String) -> Res<Value> {
        guarded(command, move || {
            let mut out = Vec::new();
            millroom_stock::run_to(command, &request, &mut out)?;
            Ok(out)
        })
    }

    /// The stock command with its mesh apart as JSON text, null in the answer: a mesh of millions of
    /// triangles is only passed on to the page.
    pub fn core_stock_text_mesh(&self, request: String) -> Res<(Value, String)> {
        let (rest, mesh) = run("stock", move || {
            let mut out = Vec::new();
            millroom_stock::run_to("stock", &request, &mut out)?;
            drop(request);
            let text = String::from_utf8(out).map_err(|e| e.to_string())?;
            // The fields before the mesh are fixed words, and no string can hold a bare quote.
            let parts = text.split_once(r#""mesh":"#).and_then(|(head, rest)| {
                let (mesh, tail) = rest.split_once(r#","initialVolume":"#)?;
                Some((format!(r#"{head}"mesh":null,"initialVolume":{tail}"#), mesh.to_string()))
            });
            parts.ok_or_else(|| "the stock answer has no mesh".into())
        })?;
        let rest = loads(rest.as_bytes())?;
        if rest.is_object() { Ok((rest, mesh)) } else { value("Rust core failed · expected a JSON object") }
    }

    /// The stock command with its mesh apart: as JSON values the mesh of a large board takes gigabytes.
    pub fn core_stock_mesh(&self, request: String) -> Res<(Value, Mesh)> {
        #[derive(serde::Deserialize)]
        struct Flat {
            positions: Vec<f64>,
            indices: Vec<usize>,
        }
        #[derive(serde::Deserialize)]
        struct Answer {
            mesh: Flat,
            #[serde(flatten)]
            rest: Map<String, Value>,
        }
        run("stock", move || {
            let mut out = Vec::new();
            millroom_stock::run_to("stock", &request, &mut out)?;
            drop(request);
            let answer: Answer = serde_json::from_slice(&out).map_err(|e| e.to_string())?;
            drop(out);
            let Flat { positions, indices } = answer.mesh;
            let mesh =
                Mesh { positions: positions.as_chunks::<3>().0.to_vec(), faces: indices.as_chunks::<3>().0.to_vec() };
            if mesh.faces.iter().flatten().any(|i| *i >= mesh.positions.len()) {
                return Err("the stock mesh has an index outside its positions".into());
            }
            Ok((Value::Object(answer.rest), mesh))
        })
    }

    pub fn core_carve(&self, request: Value) -> Res<Value> {
        run("carve", move || millroom_carve::carve(&request))
    }

    pub fn core_clearance(&self, request: Value) -> Res<Value> {
        guarded("clearance", move || {
            let v = millroom_clearance::clearance(&request)?;
            serde_json::to_vec(&v).map_err(|e| e.to_string())
        })
    }
}

/// The program a long check runs in: this binary, or MILLROOM_CORE.
pub fn binary() -> Res<PathBuf> {
    match std::env::var_os("MILLROOM_CORE").filter(|p| !p.is_empty()) {
        Some(p) => Ok(p.into()),
        None => std::env::current_exe().map_err(|e| PyError::new(Kind::Value, format!("Rust core is not available · {e}"))),
    }
}
