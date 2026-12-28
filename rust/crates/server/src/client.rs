//! A small HTTP client for the Millroom page and the local browser. Plain http only.
use millroom_py::{dumps, loads, os_text, value, Kind, PyError, Res};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub struct Url {
    /// As written, for the Host header.
    pub authority: String,
    pub host: String,
    pub port: u16,
    pub path: String,
}

pub fn parse(url: &str, scheme: &str) -> Option<Url> {
    let rest = url.strip_prefix(scheme)?.strip_prefix("://")?;
    let at = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(at);
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.ends_with(']') => (h, p.parse().ok()?),
        _ => (authority, 80),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']').to_string();
    (!host.is_empty()).then(|| Url { authority: authority.into(), host, port, path: path.into() })
}

pub fn connect(url: &Url, timeout: Duration) -> std::io::Result<TcpStream> {
    let mut last = std::io::Error::from(std::io::ErrorKind::AddrNotAvailable);
    for addr in (url.host.as_str(), url.port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                s.set_read_timeout(Some(timeout))?;
                s.set_write_timeout(Some(timeout))?;
                return Ok(s);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Status and body. `Err` with true: nothing answered at the address. HTTP/1.0 keeps the answer in one piece; the
/// local browser answers only `1.1`, and always states a length.
pub fn request(
    url: &Url,
    body: Option<&str>,
    timeout: Duration,
    version: &str,
) -> Result<(u16, Vec<u8>), (bool, std::io::Error)> {
    let mut stream = connect(url, timeout).map_err(|e| (true, e))?;
    let path = if url.path.is_empty() { "/" } else { &url.path };
    let head = match body {
        None => format!("GET {path} HTTP/{version}\r\nHost: {}\r\nConnection: close\r\n\r\n", url.authority),
        Some(b) => format!(
            "POST {path} HTTP/{version}\r\nHost: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n",
            url.authority,
            b.len()
        ),
    };
    let mut raw = Vec::new();
    let mut talk = || {
        stream.write_all(head.as_bytes())?;
        stream.write_all(body.unwrap_or("").as_bytes())?;
        // Chrome keeps the connection open: stop at Content-Length when there is one.
        let mut chunk = [0u8; 65536];
        loop {
            if let Some((_, start, Some(n))) = split(&raw) {
                if raw.len() >= start + n {
                    return Ok(());
                }
            }
            match stream.read(&mut chunk)? {
                0 => return Ok(()),
                n => raw.extend_from_slice(&chunk[..n]),
            }
        }
    };
    talk().map_err(|e| (false, e))?;
    let bad = || (false, std::io::Error::other("no HTTP answer"));
    let (status, start, length) = split(&raw).ok_or_else(bad)?;
    if length.is_some_and(|n| raw.len() < start + n) {
        return Err((false, std::io::Error::other("the answer ended early")));
    }
    let end = length.map_or(raw.len(), |n| start + n);
    Ok((status, raw[start..end].to_vec()))
}

/// Status, where the body starts and its stated length.
fn split(raw: &[u8]) -> Option<(u16, usize, Option<usize>)> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..end]);
    let mut lines = head.split("\r\n");
    let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let length = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length"));
    Some((status, end + 4, length.and_then(|(_, v)| v.trim().parse().ok())))
}

/// JSON to and from the Millroom page at `app`.
pub fn app_request(app: &str, path: &str, data: Option<&Value>, timeout: f64) -> Res<Value> {
    let Some(mut url) = parse(app, "http") else {
        return value(format!("MILLROOM_URL must be an http address · {app}"));
    };
    url.path += path;
    let body = data.map(dumps);
    match request(&url, body.as_deref(), Duration::from_secs_f64(timeout), "1.0") {
        Ok((200..=299, body)) => loads(&body),
        Ok((_, body)) => value(format!("Millroom HTTP error · {}", String::from_utf8_lossy(&body))),
        Err((true, _)) => value(format!(
            "Millroom is not reachable at {app} · set MILLROOM_URL to the UI you open or start millroom serve"
        )),
        Err((false, e)) => Err(PyError::new(Kind::Os, os_text(&e))),
    }
}
