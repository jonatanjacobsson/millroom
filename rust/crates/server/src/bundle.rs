//! One file with everything: the app's own files are packed into the program and laid out in the user's data folder at
//! the first start and after an update. What the user makes there (out/, my-machine.json) is never touched.
use crate::util::{mkdirs, read, read_json, write};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use millroom_model::machine::{self, INSTALLED};
use millroom_py::{dumps_as, json::INDENT, sha256, value, Res};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// Made by `millroom pack`, named by MILLROOM_BUNDLE when the program is built with the feature `bundle`.
#[cfg(feature = "bundle")]
static PACKED: Option<&[u8]> = Some(include_bytes!(env!("MILLROOM_BUNDLE")));
#[cfg(not(feature = "bundle"))]
static PACKED: Option<&[u8]> = None;

const PARTS: [&str; 6] = ["web", "docs", "research", "examples", "inventory", "lua"];
/// Files of the project folder itself. machine.json is written blank.
const TOP: [&str; 4] = ["README.md", "LICENSE", "THIRD_PARTY.md", "RUST_LICENSES.txt"];

pub fn is_bundled() -> bool {
    PACKED.is_some()
}

/// The files of a project folder as one packed file: (length, name, length, bytes) for each.
/// `programs` is a folder with the window for one system, which ends up in bin/.
pub fn pack(source: &Path, programs: Option<&Path>) -> Res<Vec<u8>> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<String>) -> Res<()> {
        let rows = std::fs::read_dir(at).map_err(|e| millroom_py::os_error(&e, at))?;
        for row in rows.flatten() {
            let path = row.path();
            let kind = row.file_type().map_err(|e| millroom_py::os_error(&e, &path))?;
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file() {
                out.push(crate::util::relative(&path, root).replace('\\', "/"));
            }
        }
        Ok(())
    }
    if !source.join("web/next/index.html").is_file() {
        return value("web/next is missing. Run: npm --prefix frontend run build");
    }
    let mut names: Vec<String> = TOP.iter().filter(|n| source.join(n).is_file()).map(|n| n.to_string()).collect();
    for part in PARTS.iter().filter(|p| source.join(p).is_dir()) {
        walk(source, &source.join(part), &mut names)?;
    }
    // Pictures for the README page only, and samples by others that keep their own licences.
    names.retain(|n| !n.starts_with("docs/images/") && !n.starts_with("examples/open-gcode/"));
    names.sort();
    names.dedup();
    let mut files: Vec<(String, Vec<u8>)> =
        names.into_iter().map(|n| read(&source.join(&n)).map(|raw| (n, raw))).collect::<Res<_>>()?;
    files.push(("machine.json".into(), dumps_as(&machine::blank(), INDENT).into_bytes()));
    if let Some(folder) = programs {
        let mut own = Vec::new();
        walk(folder, folder, &mut own)?;
        own.sort();
        for name in own {
            files.push((format!("bin/{name}"), read(&folder.join(&name))?));
        }
    }
    let mut out = GzEncoder::new(Vec::new(), Compression::best());
    for (name, raw) in &files {
        for piece in [name.as_bytes(), raw] {
            let done = out.write_all(&(piece.len() as u64).to_le_bytes()).and_then(|()| out.write_all(piece));
            done.map_err(|e| e.to_string())?;
        }
    }
    Ok(out.finish().map_err(|e| e.to_string())?)
}

fn unpack(packed: &[u8]) -> Res<Vec<(String, Vec<u8>)>> {
    let mut all = Vec::new();
    GzDecoder::new(packed).read_to_end(&mut all).map_err(|e| e.to_string())?;
    let (mut rest, mut files) = (&all[..], Vec::new());
    let mut piece = || -> Option<Vec<u8>> {
        let (length, after) = rest.split_first_chunk::<8>()?;
        let (own, after) = after.split_at_checked(usize::try_from(u64::from_le_bytes(*length)).ok()?)?;
        rest = after;
        Some(own.to_vec())
    };
    while let Some(name) = piece() {
        let name = String::from_utf8(name).map_err(|e| e.to_string())?;
        if !Path::new(&name).components().all(|c| matches!(c, Component::Normal(_))) {
            return value(format!("Bad name in the packed files: {name}"));
        }
        files.push((name, piece().ok_or("The packed files are cut short")?));
    }
    Ok(files)
}

/// Lays the files out in `folder`, unless this very version is there already. Returns true when it wrote.
fn lay_out(packed: &[u8], folder: &Path) -> Res<bool> {
    let (marker, digest) = (folder.join(INSTALLED), sha256(packed));
    let before = read_json(&marker).unwrap_or(Value::Null);
    if before["digest"] == digest.as_str() {
        return Ok(false);
    }
    let files = unpack(packed)?;
    mkdirs(folder)?;
    // A stop halfway leaves the old digest, so the next start does it again.
    for (name, raw) in &files {
        let path = folder.join(name);
        mkdirs(path.parent().unwrap_or(folder))?;
        // Unchanged files stay: on Windows a program that still runs cannot be written.
        if std::fs::read(&path).is_ok_and(|now| now == *raw) {
            continue;
        }
        let _ = std::fs::remove_file(&path);
        write(&path, raw)?;
        if name.starts_with("bin/") {
            crate::os::make_program(&path).map_err(|e| millroom_py::os_error(&e, &path))?;
        }
    }
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    for old in before["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let plain = Path::new(old).components().all(|c| matches!(c, Component::Normal(_)));
        if plain && !names.contains(&old) {
            let _ = std::fs::remove_file(folder.join(old));
        }
    }
    write(&marker, dumps_as(&json!({"version": env!("CARGO_PKG_VERSION"), "digest": digest, "files": names}), INDENT))?;
    Ok(true)
}

/// The data folder of this user, with the files of this version in it. MILLROOM_HOME names another one.
pub fn home() -> Res<PathBuf> {
    let Some(packed) = PACKED else { return value("This program has no packed files. Use --root") };
    let given = std::env::var_os("MILLROOM_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    let folder = given.or_else(crate::os::data_folder).ok_or("The folder for this user's data was not found")?;
    lay_out(packed, &folder)?;
    // The AI programs start this one. A download can be moved, and macOS runs it from a hidden place.
    if let Err(e) = keep_program(&crate::agents::program(&folder)) {
        eprintln!("The copy of the program for AI agents could not be made · {e}");
    }
    Ok(folder)
}

fn keep_program(at: &Path) -> std::io::Result<()> {
    let own = std::env::current_exe()?;
    let raw = std::fs::read(&own)?;
    if own == at || std::fs::metadata(at).is_ok_and(|m| m.len() == raw.len() as u64) && std::fs::read(at)? == raw {
        return Ok(());
    }
    std::fs::create_dir_all(at.parent().unwrap_or(at))?;
    let (new, old) = (at.with_extension(format!("new{}", std::process::id())), at.with_extension("old"));
    std::fs::write(&new, raw)?;
    crate::os::make_program(&new)?;
    // On Windows a program that runs cannot be replaced, only renamed.
    if cfg!(windows) {
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(at, &old);
    }
    std::fs::rename(&new, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_keeps_what_the_user_made() {
        let base = std::env::temp_dir().join(format!("millroom-bundle-{}", std::process::id()));
        let (source, home) = (base.join("source"), base.join("home"));
        let put = |name: &str, text: &str| {
            let path = source.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put("web/next/index.html", "one");
        put("web/old.mjs", "gone later");
        put("machine.json", r#"{"controller": "the author's"}"#);
        put("docs/images/big.png", "x");
        assert!(lay_out(&pack(&source, None).unwrap(), &home).unwrap());
        assert!(!lay_out(&pack(&source, None).unwrap(), &home).unwrap());
        assert!(read_json(&home.join("machine.json")).unwrap()["controller"].is_null());
        assert!(!home.join("docs/images").exists());
        std::fs::create_dir_all(home.join("out")).unwrap();
        for own in ["out/mine", "my-machine.json"] {
            std::fs::write(home.join(own), "{}").unwrap();
        }
        put("web/next/index.html", "two");
        std::fs::remove_file(source.join("web/old.mjs")).unwrap();
        assert!(lay_out(&pack(&source, None).unwrap(), &home).unwrap());
        assert_eq!(std::fs::read_to_string(home.join("web/next/index.html")).unwrap(), "two");
        assert!(!home.join("web/old.mjs").exists());
        assert!(home.join("out/mine").exists() && home.join("my-machine.json").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
