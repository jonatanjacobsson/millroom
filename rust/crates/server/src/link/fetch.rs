//! Fetches MASSO Link from its maker, compares it with the checksum that Millroom was built with, and unpacks it. What
//! does not match is never written to disk.
use super::release::Release;
use super::Trouble;
use flate2::read::{DeflateDecoder, GzDecoder};
use millroom_py::sha256;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path};
use std::sync::Arc;
use std::time::Duration;

/// No byte for this long: the download has stopped.
const SILENT: Duration = Duration::from_secs(45);
const UNPACKED_MAX: u64 = 400_000_000;

/// The archive in memory, whole and checked. `told` gets the bytes so far and answers false to stop.
pub fn download(from: &Release, told: &dyn Fn(u64) -> bool) -> Result<Vec<u8>, Trouble> {
    let lost = |e: &dyn std::fmt::Display| Trouble::new("no_download", format!("MASSO's website did not give the file · {e}"));
    // Deprecated for want of post-quantum keys. Nothing secret is sent, and the checksum decides about the file.
    #[allow(deprecated)]
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(from.url.starts_with("https://"))
        .user_agent("Millroom")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(SILENT))
        .timeout_global(Some(Duration::from_secs(3600)))
        .build()
        .into();
    let mut answer = agent.get(&from.url).call().map_err(|e| lost(&e))?;
    let mut body = answer.body_mut().with_config().limit(from.size + 1).reader();
    let mut all = Vec::with_capacity(usize::try_from(from.size).unwrap_or(0));
    let mut piece = vec![0; 1 << 16];
    loop {
        if !told(all.len() as u64) {
            return Err(Trouble::new("cancelled", "The download was stopped"));
        }
        match body.read(&mut piece) {
            Ok(0) => break,
            Ok(n) => all.extend_from_slice(&piece[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) if (all.len() as u64) < from.size => {
                return Err(Trouble::new("cut_short", format!("The download stopped after {} of {} bytes", all.len(), from.size)))
            }
            Err(_) => break,
        }
        if all.len() as u64 > from.size {
            break;
        }
    }
    if (all.len() as u64) < from.size {
        return Err(Trouble::new("cut_short", format!("The download stopped after {} of {} bytes", all.len(), from.size)));
    }
    if all.len() as u64 != from.size || sha256(&all) != from.sha256 {
        return Err(Trouble::new("wrong_file", "The file from MASSO is not the one that Millroom knows, so it was thrown away"));
    }
    Ok(all)
}

/// A file or a folder of an archive.
struct Entry {
    name: String,
    folder: bool,
    program: bool,
    raw: Vec<u8>,
}

/// Lays the archive out in `folder`, which must be new.
pub fn unpack(from: &Release, raw: &[u8], folder: &Path) -> Result<(), Trouble> {
    let disk = |e: std::io::Error, at: &Path| Trouble::new("disk", format!("{} could not be written · {}", at.display(), millroom_py::os_text(&e)));
    let entries = if from.url.ends_with(".zip") { zip(raw) } else { tar(raw) };
    let entries = entries.ok_or_else(|| Trouble::new("wrong_file", "The archive from MASSO could not be read"))?;
    std::fs::create_dir_all(folder).map_err(|e| disk(e, folder))?;
    for e in entries {
        if !Path::new(&e.name).components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(Trouble::new("wrong_file", "The archive from MASSO has a file name that is not allowed"));
        }
        let path = folder.join(&e.name);
        if e.folder {
            std::fs::create_dir_all(&path).map_err(|e| disk(e, &path))?;
            continue;
        }
        let parent = path.parent().unwrap_or(folder);
        std::fs::create_dir_all(parent).map_err(|e| disk(e, parent))?;
        std::fs::write(&path, &e.raw).map_err(|e| disk(e, &path))?;
        if e.program {
            crate::os::make_program(&path).map_err(|e| disk(e, &path))?;
        }
    }
    Ok(())
}

/// Plain files and folders of a .tar.gz. Anything else, such as a link, makes it unreadable.
fn tar(raw: &[u8]) -> Option<Vec<Entry>> {
    let mut all = Vec::new();
    GzDecoder::new(raw).take(UNPACKED_MAX).read_to_end(&mut all).ok()?;
    let (mut rest, mut out) = (&all[..], Vec::new());
    while let Some((head, after)) = rest.split_first_chunk::<512>() {
        if head.iter().all(|b| *b == 0) {
            break;
        }
        let text = |from: usize, to: usize| std::str::from_utf8(&head[from..to]).ok().map(|s| s.trim_end_matches('\0'));
        let octal = |from: usize, to: usize| u64::from_str_radix(text(from, to)?.trim_matches([' ', '\0']), 8).ok();
        let size = usize::try_from(octal(124, 136)?).ok()?;
        let (body, _) = after.split_at_checked(size)?;
        let name = match text(345, 500)? {
            before if !before.is_empty() && &head[257..262] == b"ustar" && head[263] != b' ' => format!("{before}/{}", text(0, 100)?),
            _ => text(0, 100)?.to_string(),
        };
        let folder = match head[156] {
            b'0' | 0 => false,
            b'5' => true,
            _ => return None,
        };
        out.push(Entry { name: name.trim_end_matches('/').into(), folder, program: octal(100, 108)? & 0o111 != 0, raw: body.to_vec() });
        rest = after.get(size.next_multiple_of(512)..)?;
    }
    (!out.is_empty()).then_some(out)
}

/// The files of a .zip, read from its list at the end.
fn zip(raw: &[u8]) -> Option<Vec<Entry>> {
    let two = |at: usize| Some(usize::from(u16::from_le_bytes(raw.get(at..at + 2)?.try_into().ok()?)));
    let four = |at: usize| usize::try_from(u32::from_le_bytes(raw.get(at..at + 4)?.try_into().ok()?)).ok();
    let end = (0..=raw.len().checked_sub(22)?).rev().take(66_000).find(|i| raw[*i..].starts_with(b"PK\x05\x06"))?;
    let (count, mut at, mut out, mut total) = (two(end + 10)?, four(end + 16)?, Vec::new(), 0);
    for _ in 0..count {
        if !raw.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (how, packed, size, long) = (two(at + 10)?, four(at + 20)?, four(at + 24)?, two(at + 28)?);
        let (mode, local) = (four(at + 38)? >> 16, four(at + 42)?);
        let name = String::from_utf8(raw.get(at + 46..at + 46 + long)?.to_vec()).ok()?;
        // 0o120000 is a link.
        if mode & 0o170000 == 0o120000 {
            return None;
        }
        let from = local + 30 + two(local + 26)? + two(local + 28)?;
        let body = raw.get(from..from.checked_add(packed)?)?;
        total += size as u64;
        if total > UNPACKED_MAX {
            return None;
        }
        let body = match how {
            0 => body.to_vec(),
            8 => {
                let mut plain = Vec::with_capacity(size);
                DeflateDecoder::new(body).take(size as u64 + 1).read_to_end(&mut plain).ok()?;
                plain
            }
            _ => return None,
        };
        if body.len() != size {
            return None;
        }
        out.push(Entry { folder: name.ends_with('/'), name: name.trim_end_matches('/').into(), program: mode & 0o111 != 0, raw: body });
        at += 46 + long + two(at + 30)? + two(at + 32)?;
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MILLROOM_LINK3_ARCHIVES names a folder with the maker's archives. Without it there is nothing to read here:
    /// they are not ours to keep with the tests.
    #[test]
    fn the_real_archives_can_be_unpacked() {
        let Some(folder) = std::env::var_os("MILLROOM_LINK3_ARCHIVES") else { return };
        for (name, program, digest) in super::super::release::programs() {
            let raw = std::fs::read(Path::new(&folder).join(name)).unwrap();
            let entries = if name.ends_with(".zip") { zip(&raw) } else { tar(&raw) }.unwrap();
            let own = entries.iter().find(|e| e.name == program).unwrap();
            assert_eq!(sha256(&own.raw), digest, "{name}");
            assert!(own.program || name.contains("Windows"));
        }
    }

    #[test]
    fn a_broken_archive_is_refused() {
        for raw in [&b""[..], b"PK\x05\x06", &[0; 600], b"PK\x05\x06\0\0\0\0\x09\0\x09\0\0\0\0\0\xff\xff\xff\xff\0\0"] {
            assert!(zip(raw).is_none() && tar(raw).is_none());
        }
    }
}
