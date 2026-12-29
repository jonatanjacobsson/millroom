//! Files, folders and small accessors.
use millroom_py::{item, loads, number, os_error, type_error, type_name, Kind, PyError, Res};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub fn read(path: &Path) -> Res<Vec<u8>> {
    fs::read(path).map_err(|e| os_error(&e, path))
}

pub fn read_text(path: &Path) -> Res<String> {
    decode(read(path)?)
}

pub fn decode(raw: Vec<u8>) -> Res<String> {
    String::from_utf8(raw).map_err(|e| PyError::new(Kind::Value, decode_text(&e.utf8_error(), e.as_bytes())))
}

/// `raw.decode("utf-8-sig")`
pub fn decode_sig(raw: &[u8]) -> Result<String, String> {
    let body = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    std::str::from_utf8(body).map(str::to_owned).map_err(|e| decode_text(&e, body))
}

/// The text of a UnicodeDecodeError.
fn decode_text(e: &std::str::Utf8Error, raw: &[u8]) -> String {
    let at = e.valid_up_to();
    let byte = raw[at];
    match e.error_len() {
        None if raw.len() - at == 1 => {
            format!("'utf-8' codec can't decode byte 0x{byte:02x} in position {at}: unexpected end of data")
        }
        None => format!("'utf-8' codec can't decode bytes in position {at}-{}: unexpected end of data", raw.len() - 1),
        Some(1) => {
            let reason = if matches!(byte, 0xc2..=0xf4) { "invalid continuation byte" } else { "invalid start byte" };
            format!("'utf-8' codec can't decode byte 0x{byte:02x} in position {at}: {reason}")
        }
        Some(n) => {
            format!("'utf-8' codec can't decode bytes in position {at}-{}: invalid continuation byte", at + n - 1)
        }
    }
}

pub fn read_json(path: &Path) -> Res<Value> {
    loads(&read(path)?)
}

pub fn write(path: &Path, data: impl AsRef<[u8]>) -> Res<()> {
    fs::write(path, data).map_err(|e| os_error(&e, path))
}

pub fn mkdirs(path: &Path) -> Res<()> {
    fs::create_dir_all(path).map_err(|e| os_error(&e, path))
}

pub fn rename(from: &Path, to: &Path) -> Res<()> {
    fs::rename(from, to).map_err(|e| os_error(&e, from))
}

/// The value of a mutex, also after a thread panicked while it held it.
pub fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn random_name() -> String {
    // std seeds every RandomState from the random numbers of the system.
    let raw = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), std::process::id()).to_le_bytes();
    raw.iter().map(|b| b"abcdefghijklmnopqrstuvwxyz0123456789_"[*b as usize % 37] as char).collect()
}

/// `tempfile.mkdtemp(prefix=prefix, dir=base)`
pub fn mkdtemp(base: &Path, prefix: &str) -> Res<PathBuf> {
    loop {
        let path = base.join(format!("{prefix}{}", random_name()));
        match crate::os::private_dir(&path, false) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(os_error(&e, &path)),
        }
    }
}

/// A new folder `name`, or `name-1`, `name-2` when it is taken.
pub fn unique_dir(base: &Path, name: &str) -> Res<PathBuf> {
    mkdirs(base)?;
    let mut path = base.join(name);
    for n in 1.. {
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => path = base.join(format!("{name}-{n}")),
            Err(e) => return Err(os_error(&e, &path)),
        }
    }
    unreachable!()
}

/// `str(path.relative_to(root))`, or the whole path outside root.
pub fn relative(path: &Path, root: &Path) -> String {
    let text = path.strip_prefix(root).unwrap_or(path).to_string_lossy().into_owned();
    if cfg!(windows) { text.replace('\\', "/") } else { text }
}

/// `v[key]` as a number.
pub fn num(v: &Value, key: &str) -> Res<f64> {
    float(item(v, key)?)
}

pub fn float(v: &Value) -> Res<f64> {
    match number(v) {
        Some(n) => Ok(n.f()),
        None => type_error(format!("a number is required, not '{}'", type_name(v))),
    }
}

pub fn text<'a>(v: &'a Value, key: &str) -> Res<&'a str> {
    match item(v, key)? {
        Value::String(s) => Ok(s),
        other => type_error(format!("{key} must be text, not '{}'", type_name(other))),
    }
}

/// Six numbers of a box.
pub fn six(v: &Value) -> Res<[f64; 6]> {
    let a = v.as_array().filter(|a| a.len() == 6).ok_or_else(|| PyError::new(Kind::Type, "six numbers are required"))?;
    let mut out = [0.0; 6];
    for (o, v) in out.iter_mut().zip(a) {
        *o = float(v)?;
    }
    Ok(out)
}

pub fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// `v.setdefault(key, [])` as a list.
pub fn list_mut<'a>(v: &'a mut Value, key: &str) -> &'a mut Vec<Value> {
    if !v[key].is_array() {
        v[key] = Value::Array(Vec::new());
    }
    v[key].as_array_mut().expect("just made a list")
}

/// The object without some keys.
pub fn without(v: &Value, keys: &[&str]) -> Value {
    match v {
        Value::Object(m) => {
            Value::Object(m.iter().filter(|(k, _)| !keys.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect())
        }
        _ => v.clone(),
    }
}

/// Removes the folder when dropped.
pub struct TempDir(pub PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn dist(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// `path.resolve()`: links followed as far as the path exists.
pub fn resolve(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()).components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            part => {
                out.push(part);
                if let Ok(full) = out.canonicalize() {
                    out = full;
                }
            }
        }
    }
    out
}
