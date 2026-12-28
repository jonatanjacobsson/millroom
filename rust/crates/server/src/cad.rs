//! Reads STEP files with `millroom-cad` (rust/cad), a program of its own because of the size of the CAD kernel.
use crate::util::{mkdtemp, read, TempDir};
use millroom_model::{mesh::binary_stl, np::P3};
use millroom_py::{value, Res};
use std::path::{Path, PathBuf};
use std::process::Command;

/// `MILLROOM_CAD`, or `millroom-cad` in the folder of this program.
fn program() -> Option<PathBuf> {
    match std::env::var_os("MILLROOM_CAD").filter(|p| !p.is_empty()) {
        Some(p) => Some(p.into()),
        None => std::env::current_exe().ok()?.parent().map(|p| p.join("millroom-cad")).filter(|p| p.exists()),
    }
}

/// `_tess_step` of scripts/model_plan.py
pub fn read_step(path: &Path, tolerance: f64) -> Res<Vec<[P3; 3]>> {
    let Some(program) = program() else {
        return value("STEP needs the program millroom-cad next to millroom; or give an STL");
    };
    let folder = TempDir(mkdtemp(&std::env::temp_dir(), "millroom-cad-")?);
    let out = folder.0.join("part.stl");
    let run = Command::new(&program).arg(path).arg(&out).arg(tolerance.to_string()).output();
    let run = match run {
        Ok(run) => run,
        Err(e) => return value(format!("STEP needs the program {}: {e}", program.display())),
    };
    if !run.status.success() {
        let text = String::from_utf8_lossy(&run.stderr).into_owned();
        // The reason of the kernel follows after a colon; Python says only the first part.
        let reason = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("millroom-cad failed");
        let known = "STEP file could not be read";
        return value(if reason.starts_with(known) { known } else { reason });
    }
    match binary_stl(&read(&out)?) {
        Some(triangles) => Ok(triangles),
        None => value("Not a readable STL"),
    }
}
