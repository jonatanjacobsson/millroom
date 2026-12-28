//! The six packets this client may send, and the decoding of their replies.
//!
//! packet = [crc16-xmodem little-endian][0x03 0x00][type][payload]
//!
//! `Packet` can only be made by the functions here: discovery, configuration, keepalive, tool request and the two
//! upload packets. Nothing starts, stops, jogs, homes or unlocks the machine.
use millroom_py::time::Local;
use millroom_py::{strip, value, Res};

pub const UPLOAD_CHUNK: usize = 1422;
const NAME_MAX: usize = 254;
const EXTENSIONS: [&str; 6] = [".nc", ".cnc", ".tap", ".eia", ".txt", ".gcode"];

const KEEPALIVE: u8 = 0x01;
const VERSION: u8 = 0x02;
const CONFIGURE: u8 = 0x03;
const TOOL: u8 = 0x08;
const UPLOAD_START: u8 = 0x0A;
const UPLOAD_CHUNK_TYPE: u8 = 0x0B;

/// CRC-16/XMODEM (poly 0x1021, init 0) over the bytes after the CRC.
fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ (u16::from(*byte) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 })
    })
}

pub struct Packet(Vec<u8>);

impl Packet {
    fn new(kind: u8, payload: &[u8]) -> Packet {
        Packet::seal([&[0x03, 0x00, kind], payload].concat())
    }

    fn seal(body: Vec<u8>) -> Packet {
        let mut bytes = crc(&body).to_le_bytes().to_vec();
        bytes.extend(body);
        Packet(bytes)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// The reply carries the type of the request.
    pub fn answered_by(&self, data: &[u8]) -> bool {
        valid(data) && data[4] == self.0[4]
    }
}

pub fn valid(data: &[u8]) -> bool {
    data.len() >= 5 && data[2..4] == [0x03, 0x00] && data[..2] == crc(&data[2..]).to_le_bytes()
}

/// Discovery.
pub fn version(now: &Local) -> Packet {
    Packet::new(VERSION, &[0xF8, 0x2A, 0x00, 0x00, now.month])
}

/// Configuration. Sets the controller clock.
pub fn configure(at: &Local) -> Packet {
    let year = (at.year - 2000) as u8;
    Packet::new(CONFIGURE, &[at.hour, at.minute, at.second, at.day, at.month, year, 0, 0, 0])
}

/// Status request, with the time the link was opened.
pub fn keepalive(opened: &Local) -> Packet {
    Packet::new(KEEPALIVE, &[opened.hour, opened.minute, opened.second, opened.day, opened.month])
}

pub fn tool(index: u8, opened: &Local) -> Packet {
    Packet::new(TOOL, &[index, opened.minute, opened.second, opened.day, opened.month])
}

pub fn upload_start(name: &str, size: u32) -> Res<Packet> {
    let remote = upload_remote_name(name)?;
    let mut body = vec![0x03, 0x00, UPLOAD_START];
    body.extend(size.to_le_bytes());
    body.extend([0x00, 0x00, 0x01, 0x5C, 0x00]);
    body.extend(remote.as_bytes());
    body.extend([0; 4]);
    body.resize(body.len().next_multiple_of(4), 0);
    Ok(Packet::seal(body))
}

/// `pad_full`: a short last chunk filled up to the full chunk size.
pub fn upload_chunk(index: u32, data: &[u8], pad_full: bool) -> Packet {
    let mut payload = index.to_le_bytes().to_vec();
    payload.extend((data.len() as u32).to_le_bytes());
    payload.extend(data);
    let trailer = if pad_full {
        UPLOAD_CHUNK.saturating_sub(data.len()) + 3
    } else {
        4 - (11 + data.len()) % 4
    };
    payload.resize(payload.len() + trailer, 0);
    Packet::new(UPLOAD_CHUNK_TYPE, &payload)
}

/// The name as stored in the USB root, or why it is refused.
pub fn upload_remote_name(name: &str) -> Res<String> {
    let remote = strip(name).replace('/', "\\");
    if remote.is_empty() {
        return value("Remote filename required");
    }
    if remote.contains('\\') {
        return value("Upload writes to the USB root; folder paths are unverified here");
    }
    if !remote.is_ascii() || remote.bytes().any(|c| c < 32) {
        return value("Remote filename must be printable ASCII");
    }
    if remote.len() > NAME_MAX {
        return value("Remote filename longer than 254 characters");
    }
    let lower = remote.to_ascii_lowercase();
    if !EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
        return value("Use a .nc, .cnc, .tap, .eia, .txt or .gcode filename");
    }
    if !remote.bytes().all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c)) {
        return value("Remote filename contains unsupported characters");
    }
    Ok(remote)
}

fn text(data: &[u8]) -> String {
    let end = data.iter().position(|b| *b == 0).unwrap_or(data.len());
    String::from_utf8_lossy(&data[..end]).into_owned()
}

/// The version string, such as `@5-Axis v5.09`.
pub fn read_version(data: &[u8]) -> Option<String> {
    (data.len() >= 13).then(|| text(&data[12..]))
}

/// The numeric serial, for example 12345.
pub fn read_serial(data: &[u8]) -> Option<u16> {
    (data.len() >= 7).then(|| u16::from_le_bytes([data[5], data[6]]))
}

pub fn read_tool(data: &[u8]) -> Option<(u8, String)> {
    (data.len() >= 7).then(|| (data[5], text(&data[6..])))
}

#[derive(Clone, Debug)]
pub struct Status {
    pub progress: u8,
    pub active: u8,
    pub fault: u8,
    pub job_count: u32,
    pub prompt: u8,
    /// One byte of run time in seconds, not a line number.
    pub clock_s: u8,
    pub file: String,
}

impl Status {
    pub fn read(data: &[u8]) -> Option<Status> {
        (data.len() >= 18).then(|| Status {
            progress: data[5],
            active: data[6],
            fault: data[7],
            job_count: u32::from_le_bytes([data[8], data[9], data[10], data[11]]),
            prompt: data[12],
            clock_s: data[13],
            file: text(&data[17..data.len().min(80)]),
        })
    }

    pub fn running(&self) -> bool {
        self.active == 2
    }

    pub fn describe(&self) -> String {
        let state = match (self.running(), self.prompt) {
            (true, _) => "running",
            (_, 0) => "waiting for operator",
            _ => "idle",
        };
        let file = if self.file.is_empty() { String::new() } else { format!("  file={}", self.file) };
        format!("{state}  {}%{file}", self.progress)
    }
}
