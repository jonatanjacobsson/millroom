//! The versions of MASSO Link that Millroom knows. The archives and their checksums are the maker's own, from
//! SHA256SUMS.txt beside them. MASSO's terms do not let others pass the program on, so it is never part of Millroom:
//! each user fetches it from MASSO (research/masso/v6-support.md, May MASSO Link be passed on).
use crate::util::read_json;
use millroom_py::{value, Res};
use serde_json::Value;
use std::path::Path;

pub const VERSION: &str = "3.00";
pub const MAKER: &str = "Hind Technology Australia (MASSO)";
pub const TERMS: &str = "https://www.masso.com.au/terms-and-conditions/";

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub size: u64,
    /// Of the archive.
    pub sha256: String,
    /// The program without a window, inside the archive.
    pub program: String,
    pub program_sha256: String,
}

macro_rules! at {
    ($name:literal) => {
        concat!("https://www.masso.com.au/downloads/MASSO%20Link/08%20-%20v3.00/", $name)
    };
}

/// (system, processor, address, size, checksum, program, its checksum). The Mac program is for both processors.
const KNOWN: [(&str, &str, &str, u64, &str, &str, &str); 4] = [
    (
        "linux", "x86_64", at!("MASSO-Link-3.00-Linux-x64.tar.gz"), 14_094_001,
        "01ea2676e9fa0a242f7ec2f9abcfdccfb5b4b9782706caac90bb4e8e578565b7",
        "MASSO-Link-3.00-Linux-x64/masso-link", "6fe0dddd59be8495722aa4083b2e1a11f45f16e827aa1b0708490f041cf7bf21",
    ),
    (
        "windows", "x86_64", at!("MASSO-Link-3.00-Windows.zip"), 13_956_261,
        "686ca9dcfbef27d0ff354d15586f3f4a891fa2d8720c0220d0f25d20c0552685",
        "MASSO-Link-3.00-Windows/masso-link.exe", "9cc19f1df3558ed9e7c423925e3584b5f9bf90718ee27d80ef7ff91d7c1a965c",
    ),
    ("macos", "x86_64", MAC.0, MAC.1, MAC.2, MAC.3, MAC.4),
    ("macos", "aarch64", MAC.0, MAC.1, MAC.2, MAC.3, MAC.4),
];
const MAC: (&str, u64, &str, &str, &str) = (
    at!("MASSO-Link-3.00-macOS.zip"), 27_741_443, "99864fc8763b735dd72d84de87473811037b1eaf9acecc897e3421df9eaf68dd",
    "MASSO Link.app/Contents/MacOS/masso-link", "bcd3276376a5f9c943cfd6ed26bddaef5d87ed61a3a9248ad176772cf2300396",
);

/// The archive for this computer. None: MASSO makes no MASSO Link for it, as for Linux on ARM.
pub fn here() -> Option<Release> {
    let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
    KNOWN.iter().find(|k| (k.0, k.1) == (system, processor)).map(|k| Release {
        version: VERSION.into(),
        url: k.2.into(),
        size: k.3,
        sha256: k.4.into(),
        program: k.5.into(),
        program_sha256: k.6.into(),
    })
}

/// Another archive, named by MILLROOM_LINK3_RELEASE: for a newer version or a copy inside a closed network, and for
/// tests. Whoever sets the variables of this program decides already what runs here. Pages and agents cannot.
pub fn read(path: &Path) -> Res<Release> {
    let v = read_json(path)?;
    let word = |key: &str| v[key].as_str().filter(|s| !s.is_empty()).map(String::from).ok_or(format!("{} has no {key}", path.display()));
    let url = word("url")?;
    if !(url.starts_with("https://") || url.starts_with("http://127.0.0.1:")) {
        return value("The address of MASSO Link must begin with https://");
    }
    let plain = |s: &String| Path::new(s).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let (version, program) = (word("version")?, word("program")?);
    if !plain(&version) || !plain(&program) {
        return value("The version and the program of MASSO Link must be plain names");
    }
    let size = v["size"].as_u64().filter(|n| (1..=500_000_000).contains(n)).ok_or("MASSO Link needs a size in bytes")?;
    Ok(Release { version, url, size, sha256: word("sha256")?, program, program_sha256: word("program_sha256")? })
}

/// For the page. Not the whole address of the file: the place it comes from is what a person can judge.
pub fn offer(r: &Release) -> Value {
    let host = r.url.split("://").nth(1).and_then(|s| s.split('/').next()).unwrap_or("");
    serde_json::json!({
        "version": r.version, "bytes": r.size, "from": host, "url": r.url, "sha256": r.sha256, "maker": MAKER, "terms": TERMS,
    })
}

/// (archive, program in it, checksum of the program) of every system.
#[cfg(test)]
pub fn programs() -> Vec<(&'static str, &'static str, &'static str)> {
    KNOWN.iter().map(|k| (k.2.rsplit('/').next().unwrap(), k.5, k.6)).collect()
}
