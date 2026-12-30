//! `urllib.request.urlopen` for a plain http GET: one request per connection, no TLS, no proxy.
//!
//! Error kinds follow the Python classes: `Os` for OSError with URLError, HTTPError and timeouts,
//! `Value` for ValueError, `Other` for http.client.HTTPException, which is not an OSError.
use crate::{text, url};
use millroom_py::{is_space, os_text, value, Kind, PyError, Res};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

const MAX_LINE: usize = 65536;
const MAX_HEADERS: usize = 100;

fn os<T>(msg: impl Into<String>) -> Res<T> {
    Err(PyError::new(Kind::Os, msg))
}

fn protocol<T>(msg: impl Into<String>) -> Res<T> {
    Err(PyError::new(Kind::Other, msg))
}

/// `str(OSError)` of a socket; the texts are glibc's, which musl words differently.
fn socket_text(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => match code {
            11 | 10060 => "timed out".into(), // 10060 is Windows
            101 => "[Errno 101] Network is unreachable".into(),
            110 => "[Errno 110] Connection timed out".into(),
            113 => "[Errno 113] No route to host".into(),
            _ => os_text(e),
        },
        None if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => "timed out".into(),
        None => e.to_string(),
    }
}

fn wrapped<T>(why: &str) -> Res<T> {
    os(format!("<urlopen error {why}>"))
}

/// The IDNA form of a host name that is not ASCII: lower case and punycode, without nameprep's other mappings.
fn idna(host: &str) -> Option<String> {
    if host.is_ascii() {
        return Some(host.into());
    }
    let labels: Vec<&str> = host.split(['.', '\u{3002}', '\u{ff0e}', '\u{ff61}']).collect();
    let mut out = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        let label = if label.is_ascii() { label.to_string() } else { format!("xn--{}", punycode(&label.to_lowercase())?) };
        let trailing_dot = i > 0 && i + 1 == labels.len();
        if label.len() > 63 || (label.is_empty() && !trailing_dot) {
            return None;
        }
        out.push(label);
    }
    Some(out.join("."))
}

/// RFC 3492.
fn punycode(label: &str) -> Option<String> {
    let chars: Vec<u32> = label.chars().map(u32::from).collect();
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias, mut done) = (128u32, 0u32, 72u32, basic);
    while (done as usize) < chars.len() {
        let next = *chars.iter().filter(|c| **c >= n).min()?;
        delta = delta.checked_add((next - n).checked_mul(done + 1)?)?;
        n = next;
        for c in &chars {
            if *c < n {
                delta = delta.checked_add(1)?;
            }
            if *c != n {
                continue;
            }
            let (mut q, mut k) = (delta, 36);
            loop {
                let t = if k <= bias { 1 } else { (k - bias).min(26) };
                let digit = if q < t { q } else { t + (q - t) % (36 - t) };
                out.push(char::from(if digit < 26 { b'a' + digit as u8 } else { b'0' + (digit - 26) as u8 }));
                if q < t {
                    break;
                }
                q = (q - t) / (36 - t);
                k += 36;
            }
            delta = if done == basic { delta / 700 } else { delta / 2 };
            delta += delta / (done + 1);
            let mut k = 0;
            while delta > 455 {
                delta /= 35;
                k += 36;
            }
            bias = k + 36 * delta / (delta + 38);
            delta = 0;
            done += 1;
        }
        delta = delta.checked_add(1)?;
        n += 1;
    }
    Some(out)
}

/// The addresses of a name. The static build reads only the hosts file and DNS, so a `.local` name that it cannot
/// find is asked of the system's `getent`, which also knows mDNS where the system is set up for it.
fn resolve(name: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
    let found = (name, port).to_socket_addrs().map(Vec::from_iter);
    if found.is_ok() || !name.trim_end_matches('.').to_ascii_lowercase().ends_with(".local") || name.starts_with('-') {
        return found;
    }
    let listed = std::process::Command::new("getent").args(["ahosts", name]).output().map(|o| o.stdout).unwrap_or_default();
    let mut out: Vec<SocketAddr> = Vec::new();
    for line in String::from_utf8_lossy(&listed).lines() {
        if let Some(ip) = line.split_whitespace().next().and_then(|ip| ip.parse().ok()) {
            let at = SocketAddr::new(ip, port);
            if !out.contains(&at) {
                out.push(at);
            }
        }
    }
    if out.is_empty() { found } else { Ok(out) }
}

/// Whether something listens at an IPv4 address of the host.
pub fn tcp(host: &str, port: u16, timeout: Duration) -> Res<bool> {
    if host.contains('\0') {
        return Err(PyError::new(Kind::Type, "host name must not contain null character"));
    }
    let Some(name) = idna(host) else { return Err(PyError::new(Kind::Type, "encoding of hostname failed")) };
    let Ok(found) = resolve(&name, port) else { return Ok(false) };
    Ok(found.iter().find(|at| at.is_ipv4()).is_some_and(|at| TcpStream::connect_timeout(at, timeout).is_ok()))
}

/// `host[:port]` of `HTTPConnection`.
fn host_port(authority: &str) -> Res<(&str, i64)> {
    let mut host = authority;
    let mut port = 80;
    if let Some(i) = authority.rfind(':').filter(|i| authority.rfind(']').is_none_or(|j| *i > j)) {
        let digits = &authority[i + 1..];
        host = &authority[..i];
        port = match text::int(digits, 10) {
            Some(n) => n,
            None if digits.is_empty() => 80,
            None => return protocol(format!("nonnumeric port: '{digits}'")),
        };
    }
    let host = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    match host.chars().find(|c| *c <= ' ' || *c == '\x7f') {
        Some(c) => protocol(format!(
            "URL can't contain control characters. {} (found at least {})",
            millroom_py::repr_str(host),
            millroom_py::repr_str(c.encode_utf8(&mut [0; 4]))
        )),
        None => Ok((host, port)),
    }
}

/// `socket.create_connection`: every address in turn, the last error counts.
fn connect(host: &str, port: i64, timeout: Duration) -> Res<TcpStream> {
    let labels: Vec<&str> = host.strip_suffix('.').unwrap_or(host).split('.').collect();
    let bad_label = host.parse::<IpAddr>().is_err() && labels.iter().any(|l| l.is_empty() || l.len() > 63);
    let Some(name) = idna(host).filter(|_| !(host.is_ascii() && bad_label)) else {
        return value("label empty or too long");
    };
    if !(0..1 << 31).contains(&port) {
        return wrapped("[Errno -8] Servname not supported for ai_socktype");
    }
    // The C library keeps the low 16 bits of a port.
    let found = match resolve(&name, (port & 0xffff) as u16) {
        Ok(found) => found,
        // The code itself is lost; glibc and musl word this one so.
        Err(e) if ["Temporary failure", "Try again"].iter().any(|t| e.to_string().contains(t)) => {
            return wrapped("[Errno -3] Temporary failure in name resolution");
        }
        Err(_) => return wrapped("[Errno -2] Name or service not known"),
    };
    let mut last = "getaddrinfo returns an empty list".to_string();
    for at in found {
        match TcpStream::connect_timeout(&at, timeout) {
            Ok(stream) => return Ok(stream),
            Err(e) => last = socket_text(&e),
        }
    }
    wrapped(&last)
}

type Reader = BufReader<TcpStream>;

fn read_error(e: std::io::Error) -> PyError {
    PyError::new(Kind::Os, socket_text(&e))
}

fn line(from: &mut Reader, what: &str) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    from.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', &mut out).map_err(read_error)?;
    if out.len() > MAX_LINE {
        return protocol(format!("got more than {MAX_LINE} bytes when reading {what}"));
    }
    Ok(out)
}

fn is_blank(line: &[u8]) -> bool {
    matches!(line, b"\r\n" | b"\n" | b"")
}

fn header_lines(from: &mut Reader) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    for n in 1.. {
        let line = line(from, "header line")?;
        if n > MAX_HEADERS {
            return protocol(format!("got more than {MAX_HEADERS} headers"));
        }
        out.extend(&line);
        if is_blank(&line) {
            break;
        }
    }
    Ok(out)
}

fn latin1(raw: &[u8]) -> String {
    raw.iter().map(|b| char::from(*b)).collect()
}

/// Header fields as `email.parser` reads them. A lone carriage return ends a line too, and the first
/// line that is no header ends the headers.
struct Headers(Vec<(String, String)>);

impl Headers {
    fn parse(raw: &[u8]) -> Headers {
        let text = latin1(raw);
        let mut lines = Vec::new();
        let mut rest = &text[..];
        while let Some(i) = rest.find(['\r', '\n']) {
            let (line, after) = rest.split_at(i + if rest[i..].starts_with("\r\n") { 2 } else { 1 });
            lines.push(line);
            rest = after;
        }
        lines.extend(Some(rest).filter(|r| !r.is_empty()));
        let mut out: Vec<(String, String)> = Vec::new();
        let mut open = false;
        for line in lines {
            if line.starts_with([' ', '\t']) {
                if let Some((_, value)) = out.last_mut().filter(|_| open) {
                    value.push_str(line);
                }
                continue;
            }
            open = false;
            if line.starts_with("From ") {
                continue;
            }
            let Some((name, value)) = line.split_once(':') else { break };
            if !name.chars().all(|c| c.is_ascii_graphic()) {
                break;
            }
            if !name.is_empty() {
                out.push((name.to_ascii_lowercase(), value.trim_start_matches([' ', '\t', '\r', '\n']).into()));
                open = true;
            }
        }
        for (_, value) in &mut out {
            value.truncate(value.trim_end_matches(['\r', '\n']).len());
        }
        Headers(out)
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.0.iter().filter(move |(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

struct Response {
    status: i64,
    reason: String,
    headers: Headers,
    chunked: bool,
    length: Option<u64>,
    from: Reader,
}

/// `(version, status, reason)`.
fn status_line(from: &mut Reader) -> Res<(String, i64, String)> {
    let line = latin1(&line(from, "status line")?);
    if line.is_empty() {
        return os("Remote end closed connection without response");
    }
    let bad = || protocol(line.clone());
    let word = |s: &str| -> Option<(String, String)> {
        let s = s.trim_start_matches(is_space);
        let end = s.find(is_space).unwrap_or(s.len());
        (end > 0).then(|| (s[..end].into(), s[end..].trim_start_matches(is_space).into()))
    };
    let Some((version, rest)) = word(&line) else { return bad() };
    let Some((status, reason)) = word(&rest).filter(|_| version.starts_with("HTTP/")) else { return bad() };
    match text::int(&status, 10).filter(|n| (100..=999).contains(n)) {
        Some(status) => Ok((version, status, reason.trim_end_matches(is_space).into())),
        None => bad(),
    }
}

fn request(target: &str, agent: &str, timeout: Duration) -> Res<Response> {
    let (target, _) = target.rsplit_once('#').unwrap_or((target, ""));
    let (scheme, rest) = target.split_once(':').unwrap_or(("", target));
    let (authority, path) = match rest.strip_prefix("//") {
        Some(rest) => rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len())),
        None => ("", rest),
    };
    let authority = url::unquote(authority);
    if authority.is_empty() {
        return wrapped("no host given");
    }
    if !scheme.eq_ignore_ascii_case("http") {
        // Python would go on with TLS or FTP here. Only a redirect can lead to this.
        return wrapped(&format!("redirect to {} is not supported", scheme.to_lowercase()));
    }
    let (host, port) = host_port(&authority)?;
    let mut stream = connect(host, port, timeout)?;
    let slash = if path.starts_with('/') { "" } else { "/" };
    let mut raw = format!("GET {slash}{path} HTTP/1.1\r\nAccept-Encoding: identity\r\nHost: ").into_bytes();
    for c in authority.chars() {
        match u8::try_from(u32::from(c)) {
            Ok(b) => raw.push(b),
            Err(_) => return value("'latin-1' codec can't encode the host name"),
        }
    }
    raw.extend(format!("\r\nUser-Agent: {agent}\r\nConnection: close\r\n\r\n").as_bytes());
    let sent = stream
        .set_read_timeout(Some(timeout))
        .and_then(|()| stream.set_write_timeout(Some(timeout)))
        .and_then(|()| stream.write_all(&raw));
    if let Err(e) = sent {
        return wrapped(&socket_text(&e));
    }
    let mut from = BufReader::new(stream);
    let mut interim = 0;
    let (version, status, reason) = loop {
        let first = status_line(&mut from)?;
        if first.1 != 100 {
            break first;
        }
        header_lines(&mut from)?;
        interim += 1;
        if interim == 100 {
            return protocol("got more than 100 interim responses");
        }
    };
    if version != "HTTP/0.9" && !version.starts_with("HTTP/1.") {
        return protocol(version);
    }
    let headers = Headers::parse(&header_lines(&mut from)?);
    let chunked = headers.get("transfer-encoding").is_some_and(|v| v.to_lowercase() == "chunked");
    let mut length = headers.get("content-length").filter(|_| !chunked).and_then(|v| text::int(v, 10));
    if matches!(status, 101..=199 | 204 | 304) {
        length = Some(0);
    }
    let length = length.and_then(|n| u64::try_from(n).ok());
    Ok(Response { status, reason, headers, chunked, length, from })
}

impl Response {
    /// Up to `amount` bytes; fewer only at the end of the stream.
    fn take(&mut self, amount: u64, into: &mut dyn Write) -> Res<u64> {
        std::io::copy(&mut self.from.by_ref().take(amount), into).map_err(read_error)
    }

    fn chunks(&mut self, limit: u64, into: &mut dyn Write) -> Res<()> {
        let mut got = 0;
        let cut_off = |got: u64| protocol(format!("IncompleteRead({got} bytes read)"));
        loop {
            let size = latin1(&line(&mut self.from, "chunk size")?);
            let size = size.split(';').next().filter(|s| s.is_ascii()).and_then(|s| text::int(s, 16));
            let size = match size {
                None | Some(-1) => return cut_off(got),
                Some(n) => match u64::try_from(n) {
                    Ok(n) => n,
                    Err(_) => return value("read length must be non-negative or -1"),
                },
            };
            if size == 0 {
                for n in 0.. {
                    if is_blank(&line(&mut self.from, "trailer line")?) {
                        return Ok(());
                    }
                    if n == MAX_HEADERS {
                        return protocol(format!("got more than {MAX_HEADERS} trailers"));
                    }
                }
            }
            let want = size.min(limit - got);
            if self.take(want, into)? < want {
                return cut_off(got);
            }
            got += want;
            if got == limit {
                return Ok(());
            }
            if self.take(2, &mut std::io::sink())? < 2 {
                return cut_off(got);
            }
        }
    }

    /// `resp.read(limit)`.
    fn read(&mut self, limit: u64) -> Res<Vec<u8>> {
        let mut out = Vec::new();
        if self.chunked {
            self.chunks(limit, &mut out)?;
        } else {
            self.take(limit.min(self.length.unwrap_or(limit)), &mut out)?;
        }
        Ok(out)
    }

    /// `resp.read()` of a body nobody looks at.
    fn skip_body(&mut self) -> Res<()> {
        let sink = &mut std::io::sink();
        if self.chunked {
            return self.chunks(u64::MAX, sink);
        }
        let got = self.take(self.length.unwrap_or(u64::MAX), sink)?;
        match self.length {
            Some(n) if got < n => protocol(format!("IncompleteRead({got} bytes read, {} more expected)", n - got)),
            _ => Ok(()),
        }
    }
}

pub struct Page {
    pub status: i64,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

/// GET with redirects, and at most `limit` bytes of the body.
pub fn open(address: &str, agent: &str, timeout: Duration, limit: u64) -> Res<Page> {
    let mut at = address.to_string();
    let mut visited: HashMap<String, usize> = HashMap::new();
    loop {
        let mut r = request(&at, agent, timeout)?;
        if (200..300).contains(&r.status) {
            let types: Vec<&str> = r.headers.all("content-type").collect();
            let content_type = (!types.is_empty()).then(|| types.join(", "));
            return Ok(Page { status: r.status, content_type, body: r.read(limit)? });
        }
        let refused = |why: &str| os(format!("HTTP Error {}: {why}", r.status));
        let location = r.headers.get("location").or_else(|| r.headers.get("uri"));
        let Some(location) = location.filter(|_| matches!(r.status, 301 | 302 | 303 | 307 | 308)) else {
            return refused(&r.reason);
        };
        let Some(next) = url::redirect(&at, location)? else {
            return refused(&format!("{} - Redirection to url '{location}' is not allowed", r.reason));
        };
        if visited.get(&next).is_some_and(|n| *n >= 4) || visited.len() >= 10 {
            return refused(&format!(
                "The HTTP server returned a redirect error that would lead to an infinite loop.\n\
                 The last 30x error message was:\n{}",
                r.reason
            ));
        }
        *visited.entry(next.clone()).or_default() += 1;
        r.skip_body()?;
        at = next;
    }
}

#[cfg(test)]
mod tests {
    use super::idna;

    #[test]
    fn host_names_outside_ascii() {
        for (name, ascii) in [
            ("cam.local", Some("cam.local")),
            ("Bücher.local", Some("xn--bcher-kva.local")),
            ("åäö", Some("xn--4cab6c")),
            ("日本語。x.", Some("xn--wgv71a119e.x.")),
            ("å..b", None),
        ] {
            assert_eq!(idna(name).as_deref(), ascii);
        }
    }
}
