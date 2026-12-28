//! `millroom-cad PART.step OUT.stl [TOLERANCE]` writes the triangles of a STEP file (mm) as binary STL, meshed like
//! `_tess_step` in scripts/model_plan.py. `millroom-cad prepare` only prepares the kernel.
//!
//! The kernel is Open CASCADE as WebAssembly. The first use turns it into machine code, which takes some 20 seconds and
//! 1.5 GB of memory. The result is kept next to the program (or as MILLROOM_CAD_KERNEL) and read in milliseconds later.
use occt_wasm::wasmtime::{Engine, Module};
use occt_wasm::OcctKernel;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs, process};

type Res<T> = Result<T, Box<dyn Error>>;

fn kernel_path() -> Res<PathBuf> {
    match env::var_os("MILLROOM_CAD_KERNEL") {
        Some(p) => Ok(p.into()),
        None => Ok(env::current_exe()?.with_extension("kernel")),
    }
}

/// Writes under another name first, so that no reader meets half a file.
fn write_whole(path: &Path, data: &[u8]) -> Res<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.tmp", process::id()));
    fs::write(&name, data).and_then(|()| fs::rename(&name, path)).inspect_err(|_| {
        let _ = fs::remove_file(&name);
    })?;
    Ok(())
}

fn kernel(engine: &Engine, path: &Path) -> Res<Module> {
    if path.exists() {
        // SAFETY: the file is machine code that this program wrote. Whoever can replace it can replace the program too.
        // A file of another version or processor is refused by wasmtime, and written again below.
        if let Ok(module) = unsafe { Module::deserialize_file(engine, path) } {
            return Ok(module);
        }
    }
    let module = OcctKernel::compile(engine)?;
    if let Err(e) = write_whole(path, &module.serialize()?) {
        eprintln!("The prepared kernel could not be kept as {}: {e}", path.display());
    }
    Ok(module)
}

fn stl(positions: &[f32], indices: &[u32]) -> Res<Vec<u8>> {
    let count = indices.len() / 3;
    let mut out = Vec::with_capacity(84 + 50 * count);
    out.extend([0; 80]);
    out.extend(u32::try_from(count)?.to_le_bytes());
    for triangle in indices.as_chunks::<3>().0 {
        out.extend([0; 12]);
        for corner in triangle {
            let at = *corner as usize * 3;
            for v in positions.get(at..at + 3).ok_or("the kernel returned a broken mesh")? {
                out.extend(v.to_le_bytes());
            }
        }
        out.extend([0; 2]);
    }
    Ok(out)
}

fn run(args: &[String]) -> Res<()> {
    let engine = Engine::new(&OcctKernel::engine_config())?;
    let (part, out, tolerance) = match args {
        [a] if a == "prepare" => return kernel(&engine, &kernel_path()?).map(drop),
        [part, out] => (part, out, 0.05),
        [part, out, tolerance] => (part, out, tolerance.parse()?),
        _ => return Err("usage: millroom-cad PART.step OUT.stl [TOLERANCE] | millroom-cad prepare".into()),
    };
    // Names in old files can be in any encoding; the geometry is plain ASCII.
    let text = String::from_utf8_lossy(&fs::read(part)?).into_owned();
    let mut kernel = OcctKernel::from_module(&kernel(&engine, &kernel_path()?)?)?;
    let shape = kernel.import_step(&text).map_err(|e| format!("STEP file could not be read: {e}"))?;
    let b = kernel.get_bounding_box_loose(shape, true)?;
    let size = [b.max.x - b.min.x, b.max.y - b.min.y, b.max.z - b.min.z];
    let diagonal = size.iter().map(|v| v * v).sum::<f64>().sqrt();
    let mesh = kernel.tessellate(shape, (diagonal * 5e-4).max(tolerance), 0.3)?;
    if mesh.indices.is_empty() {
        return Err("STEP file has no surfaces".into());
    }
    write_whole(Path::new(out), &stl(&mesh.positions, &mesh.indices)?)
}

fn main() {
    if let Err(e) = run(&env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("{e}");
        process::exit(1);
    }
}
