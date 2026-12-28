//! Small bounded disk cache for derived, read-only archive previews. The same slots and file form as Python,
//! with other keys: neither backend reads what the other calculated.
use crate::app::App;
use crate::util::{mkdtemp, TempDir};
use millroom_py::{dumps_as, json::COMPACT, loads, sha256};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::DirBuilderExt;

pub fn fingerprint(inputs: &[&[u8]]) -> String {
    let mut all = Vec::new();
    for item in inputs {
        all.extend((item.len() as u64).to_le_bytes());
        all.extend(*item);
    }
    sha256(&all)
}

impl App {
    pub fn cache_read(&self, slot: &str, key: &str) -> Option<Value> {
        let raw = fs::read(self.root.join("out/replay-cache").join(slot)).ok()?;
        let mut parts = raw.splitn(3, |b| *b == b'\n');
        let (found, digest, payload) = (parts.next()?, parts.next()?, parts.next()?);
        if found != key.as_bytes() || digest != sha256(payload).as_bytes() {
            return None;
        }
        loads(payload).ok()
    }

    /// Readers see only complete files. A full or read-only cache must not prevent replay.
    pub fn cache_write(&self, slot: &str, key: &str, value: &Value) {
        let folder = self.root.join("out/replay-cache");
        let _ = fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder);
        let payload = dumps_as(value, COMPACT);
        let Ok(temp) = mkdtemp(&folder, "tmp").map(TempDir) else { return };
        let file = temp.0.join("snapshot");
        if fs::write(&file, format!("{key}\n{}\n{payload}", sha256(payload.as_bytes()))).is_ok() {
            let _ = fs::rename(&file, folder.join(slot));
        }
    }
}
