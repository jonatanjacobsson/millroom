use crate::DOWNLOAD_UNAVAILABLE;
use serde_json::{json, Value};

pub fn capabilities() -> Value {
    json!({
        "connect": true,
        "monitor": true,
        "upload": true,
        "download": false,
        "list_files": false,
        "motion": false,
        "cycle_start": false,
        "unlock": false,
        "jog": false,
        "home": false,
    })
}

/// The keys of `capabilities`, and what only MASSO Link 3 has.
pub fn link3_capabilities() -> Value {
    let mut all = capabilities();
    all["check_tools"] = true.into();
    all["screen"] = true.into();
    all["position_from_screen"] = true.into();
    all["health"] = true.into();
    all["transfer_progress"] = true.into();
    all["change_tools"] = true.into();
    all["alerts"] = true.into();
    all
}

pub fn link3_notes() -> Value {
    json!([
        "Protocol: the local API of MASSO Link 3 on this computer. research/masso/v6-support.md",
        "MASSO Link holds the connection to the machine and its access code. Disconnect stops the questions of Millroom only.",
        "Upload writes to the USB drive in the controller. It does not load or run the file.",
        "The API has no axis positions. Millroom reads them, and the program line, from the picture of the MASSO screen: only what the page there shows, some seconds old. What it cannot read is null. Between two pictures the place shown is an estimate.",
        "The tool table is changed in two steps: a list of the changes, and after the person's yes the write of exactly that list. Refused while the machine runs or waits in a program.",
        "Seen on the real machine with software 6.00.04B on 2026-12-28, and during one cut on 2026-12-29. The program line has not been read during a cut.",
        "A successful upload or HTTP reply is not mill-review and does not make a program machinable. Archived programs remain BLOCKED.",
        "Start, pause, stop, jog, home, unlock and Cycle Start stay at the controller.",
    ])
}

pub fn notes() -> Value {
    json!([
        "Protocol: MASSO Link UDP, controller port 65535, client replies on 11000. research/masso/controller-link.md",
        "Only one client should talk to the controller at a time. Close the vendor MASSO Link application first.",
        "Connect sends discovery and configuration. Configuration sets the controller clock from this computer.",
        "Upload writes to a FAT32 MBR USB drive in the controller. It does not load or run the file.",
        DOWNLOAD_UNAVAILABLE,
        "The protocol cannot read machine position or offsets. DRO values in Millroom stay simulated.",
        "Byte 7 of the status packet was 0xff in local captures and is not a fault indicator on this firmware.",
        "A successful upload or HTTP reply is not mill-review and does not make a program machinable. Archived programs remain BLOCKED.",
        "Start, pause, stop, jog, home, unlock and Cycle Start stay at the controller.",
    ])
}

/// `base64.b64decode(s, validate=True)`: padding required, unused bits of the last character ignored.
pub fn b64decode(s: &str) -> Option<Vec<u8>> {
    let body = s.strip_suffix("==").or_else(|| s.strip_suffix('=')).unwrap_or(s);
    if !s.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let (mut bits, mut have) = (0u32, 0);
    for c in body.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6 | u32::from(v)) & 0xFFFF;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

/// `urllib.parse.unquote(s)`: each run of ASCII is decoded by itself.
pub fn unquote(s: &str) -> String {
    fn flush(run: &mut Vec<u8>, out: &mut String) {
        out.push_str(&String::from_utf8_lossy(run));
        run.clear();
    }
    let hex = |b: u8| (b as char).to_digit(16);
    let raw = s.as_bytes();
    let (mut out, mut run, mut skip) = (String::new(), Vec::new(), 0);
    for (i, c) in s.char_indices() {
        if skip > 0 {
            skip -= 1;
        } else if !c.is_ascii() {
            flush(&mut run, &mut out);
            out.push(c);
        } else {
            let pair = match raw.get(i + 1..i + 3) {
                Some(&[a, b]) if c == '%' => hex(a).zip(hex(b)),
                _ => None,
            };
            match pair {
                Some((a, b)) => {
                    run.push((a * 16 + b) as u8);
                    skip = 2;
                }
                None => run.push(c as u8),
            }
        }
    }
    flush(&mut run, &mut out);
    out
}

/// `s.isprintable()`: `repr` escapes exactly the characters that are not.
pub fn printable(s: &str) -> bool {
    !millroom_py::repr_str(&s.replace('\\', "")).replace("\\'", "").contains('\\')
}
