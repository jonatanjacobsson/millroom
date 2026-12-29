//! Port of `scripts/cameras.py`: local Home Assistant go2rtc streams. Inspection only, no machine control.
use crate::url::{quote, Url};
use crate::{http, json, text};
use millroom_py::{get_true, str, strip, truthy, type_error, type_name, value, Kind, PyError, Res};
use serde_json::{json, Value};
use std::net::UdpSocket;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const AGENT: &str = "Millroom-camera-inspect";
const BODY_LIMIT: u64 = 500_000;
const SCAN_THREADS: usize = 64;

/// The first three numbers of the IPv4 addresses to scan.
#[derive(Clone, Debug)]
pub enum Prefix {
    /// Of the address this computer uses in the workshop network.
    Local,
    Fixed(Option<String>),
}

/// The default asks the workshop's real devices. Tests name their own hosts and ports.
#[derive(Clone, Debug)]
pub struct Config {
    pub hosts: Vec<String>,
    pub go2rtc_port: u16,
    pub ha_port: u16,
    pub timeout: Duration,
    pub scan_timeout: Duration,
    pub page_timeout: Duration,
    pub prefix: Prefix,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hosts: vec!["homeassistant.local".into()],
            go2rtc_port: 1984,
            ha_port: 8123,
            timeout: Duration::from_millis(350),
            scan_timeout: Duration::from_millis(200),
            page_timeout: Duration::from_secs(2),
            prefix: Prefix::Local,
        }
    }
}

impl Config {
    fn local_prefix(&self) -> Option<String> {
        if let Prefix::Fixed(p) = &self.prefix {
            return p.clone();
        }
        // Connecting a datagram socket only picks the route; nothing is sent.
        let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
        socket.connect(("10.0.0.1", 80)).ok()?;
        let ip = socket.local_addr().ok()?.ip().to_string();
        ip.rsplit_once('.').map(|(prefix, _)| prefix.to_string())
    }

    fn open(&self, url: &str) -> Res<http::Page> {
        http::open(url, AGENT, self.page_timeout, BODY_LIMIT)
    }

    /// The addresses of the prefix where one of the two ports answers.
    fn scan(&self, prefix: &str) -> Res<Vec<String>> {
        let candidates: Vec<String> = (1..255).map(|i| format!("{prefix}.{i}")).collect();
        let next = AtomicUsize::new(0);
        let work = || {
            let mut found = Vec::new();
            while let Some((i, host)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, candidates.get(i)?))) {
                let answers = |port| http::tcp(host, port, self.scan_timeout);
                if answers(self.go2rtc_port)? || answers(self.ha_port)? {
                    found.push(i);
                }
            }
            Ok(found)
        };
        let results: Vec<Res<Vec<usize>>> = std::thread::scope(|s| {
            let threads: Vec<_> = (0..SCAN_THREADS).map(|_| s.spawn(work)).collect();
            threads
                .into_iter()
                .map(|t| t.join().unwrap_or_else(|_| Err(PyError::new(Kind::Other, "Subnet scan failed"))))
                .collect()
        });
        let mut found = results.into_iter().collect::<Res<Vec<_>>>()?.concat();
        found.sort_unstable();
        Ok(found.into_iter().map(|i| candidates[i].clone()).collect())
    }
}

/// The address without its login.
fn redact(url: &Value) -> Value {
    let Some(text) = url.as_str() else { return Value::Null };
    match text.split_once("://") {
        Some((scheme, rest)) if text.contains('@') => {
            // A password may hold an @ of its own, also one that is written as it is with a / in it.
            format!("{scheme}://***@{}", rest.rsplit_once('@').map_or(rest, |(_, host)| host)).into()
        }
        _ => url.clone(),
    }
}

fn streams(config: &Config, base: &str) -> Res<Vec<Value>> {
    let page = config.open(&format!("{base}/api/streams"))?;
    if page.status != 200 {
        return value("go2rtc streams unavailable");
    }
    let data = json::loads(text::utf8(&page.body)?)?;
    let Value::Object(data) = data else { return value("Unexpected go2rtc stream list") };
    let mut found = Vec::new();
    for (name, info) in &data {
        let producers: Vec<Value> = match get_true(info, "producers") {
            Some(Value::Array(a)) => a.iter().filter_map(|p| get_true(p, "url")).map(redact).collect(),
            Some(v @ (Value::Bool(_) | Value::Number(_))) => {
                return type_error(format!("'{}' object is not iterable", type_name(v)))
            }
            _ => Vec::new(),
        };
        let src = quote(name);
        found.push(json!({
            "name": name,
            "producers": producers,
            "stream_url": format!("{base}/stream.html?src={src}"),
            "jpeg_url": format!("{base}/api/frame.jpeg?src={src}"),
            "mjpeg_url": format!("{base}/api/stream.mjpeg?src={src}"),
        }));
    }
    Ok(found)
}

/// The address without trailing slashes, if it is http(s), names a host and holds no login.
pub fn inspect_base(url: &str) -> Res<String> {
    let parts = Url::split(url)?;
    if !matches!(parts.scheme.as_deref(), Some("http" | "https")) || parts.hostname().is_none() {
        return value("Camera URL must be http(s) with a host");
    }
    if parts.has_login() {
        return value("Do not put camera credentials in the Millroom URL");
    }
    Ok(url.trim_end_matches('/').into())
}

pub fn discover(config: &Config, scan: bool, extra_hosts: &[String]) -> Res<Value> {
    let mut hosts: Vec<String> = Vec::new();
    let mut add = |host: &String| {
        if !host.is_empty() && !hosts.contains(host) {
            hosts.push(host.clone());
        }
    };
    config.hosts.iter().chain(extra_hosts).for_each(&mut add);
    let mut notes = Vec::new();
    if scan {
        match config.local_prefix() {
            Some(prefix) => config.scan(&prefix)?.iter().for_each(&mut add),
            None => notes.push("Local IPv4 prefix unknown; subnet scan skipped"),
        }
    }
    let (mut ha, mut go2rtc) = (Vec::new(), Vec::new());
    for host in &hosts {
        let ha_ok = http::tcp(host, config.ha_port, config.timeout)?;
        let rtc_ok = http::tcp(host, config.go2rtc_port, config.timeout)?;
        if ha_ok {
            let url = format!("http://{host}:{}/", config.ha_port);
            ha.push(match config.open(&url) {
                Ok(page) => json!({
                    "host": host,
                    "url": url,
                    "status": page.status,
                    "content_type": page.content_type,
                    "api": "Home Assistant API requires a local token; go2rtc stream list is used instead",
                }),
                Err(e) if e.kind == Kind::Os => json!({"host": host, "url": url, "error": e.text()}),
                Err(e) => return Err(e),
            });
        }
        if rtc_ok {
            let base = format!("http://{host}:{}", config.go2rtc_port);
            go2rtc.push(match streams(config, &base) {
                Ok(streams) => json!({"host": host, "url": base, "streams": streams}),
                Err(e) if matches!(e.kind, Kind::Os | Kind::Value) => {
                    json!({"host": host, "url": base, "streams": [], "error": e.text()})
                }
                Err(e) => return Err(e),
            });
        }
    }
    if ha.is_empty() && go2rtc.is_empty() {
        notes.push("No Home Assistant or go2rtc listener found. Enter a stream URL manually.");
    }
    notes.push("Camera view is inspection only and is not machine control. Millroom stays on localhost.");
    Ok(json!({
        "ha": ha,
        "go2rtc": go2rtc,
        "notes": notes,
        "localhost_only": true,
        "machine_control": false,
    }))
}

/// `GET` (no data) and `POST /api/cameras`.
pub fn handle(route: &str, data: Option<&Value>) -> Res<Value> {
    handle_with(&Config::default(), route, data)
}

pub fn handle_with(config: &Config, route: &str, data: Option<&Value>) -> Res<Value> {
    if route != "/api/cameras" {
        return value("Unknown camera route");
    }
    let Some(data) = data.filter(|d| !d.is_null()) else { return discover(config, false, &[]) };
    if !data.is_object() {
        return Err(PyError::new(Kind::Attribute, format!("'{}' object has no attribute 'get'", type_name(data))));
    }
    let mut extra = Vec::new();
    if let Some(host) = get_true(data, "host") {
        extra.push(strip(&str(host)).to_string());
    }
    if let Some(url) = get_true(data, "url") {
        let Some(url) = url.as_str() else {
            let kind = if url.is_array() || url.is_object() { Kind::Type } else { Kind::Attribute };
            return Err(PyError::new(kind, format!("url must be a text, not {}", type_name(url))));
        };
        let base = inspect_base(url)?;
        extra.extend(Url::split(&base)?.hostname());
        let mut result = discover(config, get_true(data, "scan").is_some(), &extra)?;
        result["configured"] = json!(base);
        return Ok(result);
    }
    let scan = data.get("scan").is_none_or(truthy);
    discover(config, scan, &extra)
}

#[cfg(test)]
mod login {
    use super::*;

    #[test]
    fn nothing_of_a_password_is_shown() {
        for (url, shown) in [
            ("rtsp://me:se@cr@et@10.0.0.5/a", "rtsp://***@10.0.0.5/a"),
            ("rtsp://me:secret@10.0.0.5:554/a", "rtsp://***@10.0.0.5:554/a"),
            ("rtsp://10.0.0.5/a", "rtsp://10.0.0.5/a"),
        ] {
            assert_eq!(redact(&url.into()), shown);
        }
    }
}
