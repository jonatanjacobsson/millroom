//! The local web API of MASSO Link 3: one request on each connection, to 127.0.0.1 only.
//!
//! The port and the token are new each time MASSO Link starts, so `api.json` is read for every request. The token is
//! never part of a text that leaves this file.
use millroom_py::{loads, PyError};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

/// Shown in MASSO Link's queue and log. Only the same name can cancel a transfer.
const CLIENT: &str = "millroom/1.0";
const CONNECT: Duration = Duration::from_secs(2);
const ANSWER_MAX: u64 = 64_000_000;
const LONGEST_WAIT: u64 = 5;

pub struct Api {
    pub file: PathBuf,
}

struct Access {
    port: u16,
    token: String,
}

#[derive(Debug)]
pub enum Failure {
    /// MASSO Link does not run, or does not answer at the address in `api.json`.
    NoEngine(String),
    /// An answer with an error id.
    Refused { status: u16, id: String, message: String, wait: Option<u64> },
    /// The connection ended without a whole answer.
    Lost(String),
}

impl Failure {
    /// The machine or MASSO Link is only busy: the next question may be answered.
    pub fn passing(&self) -> bool {
        match self {
            Failure::Refused { status, id, .. } => *status == 429 || (*status == 503 && id != "machine_offline"),
            Failure::Lost(_) => true,
            Failure::NoEngine(_) => false,
        }
    }

    pub fn is(&self, name: &str) -> bool {
        matches!(self, Failure::Refused { id, .. } if id == name)
    }

    pub fn text(&self) -> String {
        let Failure::Refused { status, id, message, .. } = self else {
            let (Failure::NoEngine(text) | Failure::Lost(text)) = self else { unreachable!() };
            return text.clone();
        };
        let said = |text: &str| if message.is_empty() { text.to_string() } else { format!("{text} · {message}") };
        match (id.as_str(), status) {
            ("pin_required" | "pin_needed", _) => NEEDS_CODE.into(),
            ("machine_offline" | "not_connected", _) => OFFLINE.into(),
            ("machine_busy", _) => "MASSO Link is sending another file to the machine. Try again when it is done".into(),
            ("queue_full", _) => "Too many files already wait to be sent to the machine".into(),
            ("file_type_not_allowed", _) => "MASSO Link does not send this kind of file".into(),
            ("machine_not_found", _) => "MASSO Link no longer has this machine. Connect again".into(),
            ("firmware_too_old" | "not_supported", _) | (_, 501) => {
                "The software in the machine does not have this. It needs V6".into()
            }
            (_, 401) => "MASSO Link did not accept the token in api.json. Is the file from the MASSO Link that runs now?".into(),
            (_, 429) => "MASSO Link gets too many questions. Try again in a moment".into(),
            (_, 503) => said("MASSO Link or the machine is busy. Try again"),
            _ => said(&format!("MASSO Link refused, code {status}")),
        }
    }
}

pub const NEEDS_CODE: &str = "The machine needs its access code. It is set on the MASSO screen in F1 > Network. Type it \
    under Connection in Millroom, or use: millroom link3 add";
pub const OFFLINE: &str = "The machine is off or not on the network";

impl From<Failure> for PyError {
    fn from(f: Failure) -> PyError {
        PyError::from(f.text())
    }
}

/// The body of an answer, with a stated length, in chunks, or to the end of the connection.
struct Body {
    from: BufReader<TcpStream>,
    chunked: bool,
    /// Bytes left of the body or of the chunk. None: to the end.
    left: Option<u64>,
    first: bool,
}

impl Read for Body {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.chunked && self.left == Some(0) {
            let mut line = String::new();
            if !self.first {
                self.from.read_line(&mut line)?;
                line.clear();
            }
            self.first = false;
            self.from.read_line(&mut line)?;
            let size = line.split(';').next().unwrap_or("").trim();
            match u64::from_str_radix(size, 16) {
                Ok(0) => {
                    (self.chunked, self.left) = (false, Some(0));
                }
                Ok(n) => self.left = Some(n),
                Err(_) => return Err(io::Error::new(ErrorKind::InvalidData, "bad chunk")),
            }
        }
        let most = self.left.map_or(out.len(), |n| out.len().min(usize::try_from(n).unwrap_or(usize::MAX)));
        if most == 0 {
            return Ok(0);
        }
        let n = self.from.read(&mut out[..most])?;
        match &mut self.left {
            Some(_) if n == 0 => return Err(ErrorKind::UnexpectedEof.into()),
            Some(left) => *left -= n as u64,
            None => {}
        }
        Ok(n)
    }
}

struct Answer {
    status: u16,
    wait: Option<u64>,
    body: Body,
}

fn open(access: &Access, method: &str, path: &str, body: Option<&Value>, wait: Duration) -> io::Result<Answer> {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, access.port));
    let mut stream = TcpStream::connect_timeout(&at, CONNECT)?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(wait))?;
    let body = body.map(Value::to_string);
    let mut head = format!(
        "{method} /v1{path} HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\nAuthorization: Bearer {}\r\nX-Masso-Client: {CLIENT}\r\n",
        access.token
    );
    if let Some(body) = &body {
        head += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len());
    }
    stream.write_all((head + "\r\n" + body.as_deref().unwrap_or("")).as_bytes())?;
    let bad = |what: &str| io::Error::new(ErrorKind::InvalidData, what.to_string());
    let mut from = BufReader::new(stream);
    let mut line = String::new();
    from.read_line(&mut line)?;
    let status = line.split(' ').nth(1).and_then(|s| s.trim().parse().ok()).ok_or_else(|| bad("no HTTP answer"))?;
    let (mut length, mut chunked, mut wait) = (None, false, None);
    for _ in 0..100 {
        line.clear();
        if from.read_line(&mut line)? == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let Some((name, value)) = line.split_once(':') else { break };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().ok(),
            "transfer-encoding" => chunked = value.eq_ignore_ascii_case("chunked"),
            "retry-after" => wait = value.parse().ok(),
            _ => {}
        }
    }
    let left = if chunked { Some(0) } else { length };
    Ok(Answer { status, wait, body: Body { from, chunked, left, first: true } })
}

impl Api {
    fn access(&self) -> Result<Access, Failure> {
        let none = |why: String| Failure::NoEngine(format!("MASSO Link is not running on this computer · {why}"));
        let at = self.file.display();
        let raw = std::fs::read(&self.file).map_err(|e| match e.kind() {
            ErrorKind::NotFound => none(format!("there is no {at}")),
            ErrorKind::PermissionDenied => {
                Failure::NoEngine(format!("Millroom may not read {at}. MASSO Link must run as the same user"))
            }
            _ => none(format!("{at} could not be read")),
        })?;
        // It is rewritten at each start, so a half written file is possible. Its text is never shown.
        let v: Value = serde_json::from_slice(&raw).map_err(|_| none(format!("{at} is not complete")))?;
        let port = v["port"].as_u64().and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0);
        let token = v["token"].as_str().filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()));
        match (port, token) {
            (Some(port), Some(token)) => Ok(Access { port, token: token.into() }),
            _ => Err(none(format!("{at} has no port and token"))),
        }
    }

    fn once(&self, method: &str, path: &str, body: Option<&Value>, wait: Duration) -> Result<Answer, Failure> {
        let access = self.access()?;
        let mut answer = open(&access, method, path, body, wait).map_err(|e| match e.kind() {
            ErrorKind::ConnectionRefused => Failure::NoEngine(
                "MASSO Link is not running on this computer · nothing answers at the port in api.json".into(),
            ),
            ErrorKind::WouldBlock | ErrorKind::TimedOut => Failure::Lost("MASSO Link did not answer in time".into()),
            _ => Failure::Lost("The connection to MASSO Link was lost".into()),
        })?;
        if answer.status < 300 {
            return Ok(answer);
        }
        let mut raw = Vec::new();
        // The status says enough when the body does not.
        let _ = answer.body.by_ref().take(100_000).read_to_end(&mut raw);
        let said: Value = serde_json::from_slice(&raw).unwrap_or_default();
        let word = |key: &str| said[key].as_str().unwrap_or("").replace(&access.token, "…");
        Err(Failure::Refused { status: answer.status, id: word("error"), message: word("message"), wait: answer.wait })
    }

    /// Asks again after a new token, and after the wait that MASSO Link asks for. A question that changes something is
    /// asked again only when the first one was surely not taken.
    fn ask(&self, method: &str, path: &str, body: Option<&Value>, wait: Duration) -> Result<Answer, Failure> {
        let (mut renewed, mut waited) = (false, 0);
        loop {
            let failure = match self.once(method, path, body, wait) {
                Ok(answer) => return Ok(answer),
                Err(failure) => failure,
            };
            let Failure::Refused { status, id, wait: asked, .. } = &failure else { return Err(failure) };
            let pause = match status {
                401 if !renewed => {
                    renewed = true;
                    Duration::from_millis(200)
                }
                429 if id != "queue_full" && waited < 3 => Duration::from_secs(asked.unwrap_or(1).min(LONGEST_WAIT)),
                503 if waited < 2 && failure.passing() && (method == "GET" || id == "too_many_clients") => {
                    Duration::from_millis(400)
                }
                _ => return Err(failure),
            };
            waited += usize::from(*status != 401);
            std::thread::sleep(pause);
        }
    }

    pub fn call(&self, method: &str, path: &str, body: Option<&Value>, wait: Duration) -> Result<Value, Failure> {
        let mut answer = self.ask(method, path, body, wait)?;
        let mut raw = Vec::new();
        answer.body.by_ref().take(ANSWER_MAX).read_to_end(&mut raw).map_err(|_| Failure::Lost("The answer of MASSO Link ended early".into()))?;
        loads(&raw).map_err(|_| Failure::Lost("The answer of MASSO Link could not be read".into()))
    }

    /// The event stream, and a handle that ends it from another thread.
    pub fn events(&self, silence: Duration) -> Result<(TcpStream, impl BufRead), Failure> {
        let answer = self.ask("GET", "/events", None, silence)?;
        let handle = answer.body.from.get_ref().try_clone().map_err(|e| Failure::Lost(e.to_string()))?;
        Ok((handle, BufReader::new(answer.body)))
    }
}

/// One path segment. Ids come from MASSO Link, so nothing else than letters, digits, - and _ is expected.
pub fn segment(id: &str) -> Result<&str, Failure> {
    let ok = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    if ok { Ok(id) } else { Err(Failure::Lost("MASSO Link gave an id that is not known".into())) }
}

/// One event: its name and data. None at the end of the stream.
pub fn next_event(from: &mut impl BufRead) -> Option<(String, Value)> {
    let (mut name, mut data) = (String::new(), String::new());
    loop {
        let mut line = String::new();
        if from.by_ref().take(1_000_000).read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        let field = |key: &str| line.strip_prefix(key).map(|v| v.strip_prefix(' ').unwrap_or(v));
        if let Some(v) = field("event:") {
            name = v.into();
        } else if let Some(v) = field("data:") {
            data += v;
        } else if line.is_empty() && !name.is_empty() {
            return Some((name, serde_json::from_str(&data).unwrap_or_default()));
        }
    }
}
