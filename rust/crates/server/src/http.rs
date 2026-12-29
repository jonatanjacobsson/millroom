//! The HTTP server: HTTP/1.0, one thread and one answer per connection, as the Python app answers.
use crate::app::App;
use crate::live::seq_of;
use crate::mcp::{self, Mcp};
use crate::routes::Reply;
use millroom_py::{dumps, loads, repr_str, sha256, time::http_date, value, Res};
use regex::Regex;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

const MAX_BODY: i64 = 64_000_000;
const MAX_LINE: u64 = 65_536;
const MAX_HEADERS: usize = 100;
/// A client that stops reading or sending does not hold its thread for ever.
const PATIENCE: Duration = Duration::from_secs(60);
const KEEPALIVE: Duration = Duration::from_secs(15);

/// Files that may be read below web/: the 3D modules, the models, and the pages for pictures and test parts.
const WEB: &[&str] = &[
    "bench.html", "bench.mjs", "bench.worker.mjs", "chess.mjs", "collide.mjs",
    "connect.mjs", "controller.mjs", "draft.mjs", "edges.mjs", "elite.bin", "elite.json", "evidence.mjs",
    "exact.mjs", "export.mjs", "finish.worker.mjs", "follow.mjs", "insight.mjs", "look.mjs",
    "look.worker.mjs", "machine.mjs", "marks.mjs", "marksui.mjs", "placement.mjs",
    "reference.bin", "reference.json", "render.html", "render.mjs", "rotary.mjs", "rotaryart.mjs",
    "rotary-box.json", "rotarydims.mjs", "rotarysteps.mjs", "rotaryunit.mjs", "rotaryview.mjs", "series.mjs", "setup-geometry.json",
    "frameunit.mjs", "table-frame.json", "setupgeo.mjs", "setupunit.mjs", "setupview.mjs", "sim.mjs", "stepart.mjs", "steps.mjs", "stock.mjs",
    "timing.mjs", "tool.mjs", "toolpath.mjs", "toolview.mjs", "validateui.mjs",
    "vendor/OrbitControls.js", "vendor/manifold/manifold.js", "vendor/manifold/manifold.wasm",
    "vendor/three-mesh-bvh.module.js", "vendor/three.core.js", "vendor/three.module.js",
];

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        414 => "URI Too Long",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        _ => "Internal Server Error",
    }
}

fn head(out: &mut impl Write, status: u16, headers: &[(&str, &str)]) -> io::Result<()> {
    let mut text = format!("HTTP/1.0 {status} {}\r\nServer: Millroom\r\nDate: {}\r\n", reason(status), http_date());
    for (k, v) in headers {
        text += &format!("{k}: {v}\r\n");
    }
    out.write_all((text + "\r\n").as_bytes())
}

fn answer(out: &mut impl Write, status: u16, mime: &str, body: &[u8]) -> io::Result<()> {
    let length = body.len().to_string();
    let headers = [
        ("Content-Type", mime),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("Content-Length", &length),
    ];
    head(out, status, &headers)?;
    out.write_all(body)
}

fn refuse(out: &mut impl Write, status: u16) -> io::Result<()> {
    let body = format!(
        "<!DOCTYPE HTML>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Error response</title></head>\
         <body><h1>Error response</h1><p>Error code: {status}</p><p>Message: {}.</p></body></html>\n",
        reason(status)
    );
    let length = body.len().to_string();
    let headers = [("Connection", "close"), ("Content-Type", "text/html;charset=utf-8"), ("Content-Length", &length)];
    head(out, status, &headers)?;
    out.write_all(body.as_bytes())
}

/// The Svelte app, built from frontend/ into web/next/: the page and what lies in its assets folder.
fn next_file(web: &Path, name: &str) -> Option<(PathBuf, &'static str)> {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(assets/)?[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)+$").unwrap());
    let name = if name.is_empty() { "index.html" } else { name };
    let known = matches!(name.rsplit('.').next(), Some("html" | "js" | "css" | "json" | "wasm" | "svg"));
    let file = inside(&web.join("next"), name).filter(|_| known && NAME.is_match(name))?;
    Some((file, mime(name)))
}

/// A module that is newer than the list above.
fn new_module(web: &Path, path: &str) -> Option<PathBuf> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/([A-Za-z0-9_-]+\.mjs)$").unwrap());
    inside(web, &NAME.captures(path)?[1])
}

fn mime(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("") {
        "bin" => "application/octet-stream",
        "html" => "text/html; charset=utf-8",
        "css" => "text/css",
        "json" => "application/json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        _ => "text/javascript",
    }
}

/// A line without its end. `Err(status)` when it is too long.
fn line(reader: &mut impl BufRead, too_long: u16) -> io::Result<Result<Option<String>, u16>> {
    let mut raw = Vec::new();
    reader.by_ref().take(MAX_LINE + 1).read_until(b'\n', &mut raw)?;
    if raw.is_empty() {
        return Ok(Ok(None));
    }
    if raw.len() as u64 > MAX_LINE {
        return Ok(Err(too_long));
    }
    while raw.last().is_some_and(|b| matches!(b, b'\n' | b'\r')) {
        raw.pop();
    }
    // Header bytes are Latin-1.
    Ok(Ok(Some(raw.into_iter().map(char::from).collect())))
}

/// The path of a request target, not decoded: an encoded path never names a file.
fn target_path(target: &str) -> String {
    let target = target.split(['?', '#']).next().unwrap_or("");
    let target = match target.split_once("://") {
        Some((_, rest)) if !target.starts_with('/') => rest.find('/').map_or("", |i| &rest[i..]),
        _ => target,
    };
    if target.starts_with("//") { format!("/{}", target.trim_start_matches('/')) } else { target.to_string() }
}

fn read_request(reader: &mut impl BufRead) -> io::Result<Result<Option<Request>, u16>> {
    let first = match line(reader, 414)? {
        Ok(Some(first)) => first,
        Ok(None) => return Ok(Ok(None)),
        Err(status) => return Ok(Err(status)),
    };
    let words: Vec<&str> = first.split_whitespace().collect();
    let &[method, target, version] = &words[..] else { return Ok(Err(400)) };
    if !version.starts_with("HTTP/1.") {
        return Ok(Err(400));
    }
    let mut headers = Vec::new();
    loop {
        match line(reader, 431)? {
            Err(status) => return Ok(Err(status)),
            Ok(None) => break,
            Ok(Some(l)) if l.is_empty() => break,
            Ok(Some(l)) => match l.split_once(':') {
                Some((k, v)) if !k.is_empty() && !k.contains(char::is_whitespace) => {
                    headers.push((k.to_string(), v.trim().to_string()))
                }
                _ => return Ok(Err(400)),
            },
        }
        if headers.len() > MAX_HEADERS {
            return Ok(Err(431));
        }
    }
    Ok(Ok(Some(Request { method: method.into(), path: target_path(target), headers })))
}

fn read_body(request: &Request, reader: &mut impl Read) -> Res<Value> {
    let stated = request.header("Content-Length").unwrap_or("0").trim();
    let Ok(size) = stated.parse::<i64>() else {
        return value(format!("invalid literal for int() with base 10: {}", repr_str(stated)));
    };
    let kind = request.header("Content-Type").unwrap_or("").split(';').next().unwrap_or("").trim().to_lowercase();
    if kind != "application/json" || !(0 < size && size <= MAX_BODY) {
        return value(format!("Require JSON under {} MB", MAX_BODY / 1_000_000));
    }
    let mut raw = Vec::with_capacity((size as usize).min(1 << 20));
    reader
        .take(size as u64)
        .read_to_end(&mut raw)
        .map_err(|e| millroom_py::PyError::new(millroom_py::Kind::Os, millroom_py::os_text(&e)))?;
    let data = loads(&raw)?;
    if data.is_object() { Ok(data) } else { value("Expected JSON object") }
}

/// A file below `base`, or None. No part of the path may leave the folder, also not through a link.
fn inside(base: &Path, rest: &str) -> Option<PathBuf> {
    let rest = Path::new(rest);
    if rest.as_os_str().as_encoded_bytes().contains(&0) || !rest.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let base = base.canonicalize().ok()?;
    let full = base.join(rest).canonicalize().ok()?;
    (full.starts_with(&base) && full.is_file()).then_some(full)
}

pub struct Server {
    pub app: Arc<App>,
    pub allowed: Vec<String>,
    /// The name a proxy with a login serves over HTTPS, without a port. Its pages send an https origin.
    pub public: Option<String>,
    /// The MCP endpoint for remote clients. None: there is none.
    pub mcp: Option<RemoteMcp>,
}

/// `POST /mcp`: MCP over Streamable HTTP, without sessions and with plain JSON answers. The login of the proxy does
/// not cover it, so every request needs the token.
pub struct RemoteMcp {
    pub server: Mcp,
    token: String,
}

impl RemoteMcp {
    /// Shorter tokens are refused: the endpoint is reachable from the internet.
    pub fn new(server: Mcp, token: &str) -> Res<RemoteMcp> {
        if token.len() < 32 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return value("MILLROOM_MCP_TOKEN must have at least 32 characters without spaces");
        }
        Ok(RemoteMcp { server, token: sha256(token.as_bytes()) })
    }

    /// Compares digests, so the time taken says nothing about the token.
    fn knows(&self, request: &Request) -> bool {
        let given = request.header("Authorization").and_then(|h| h.split_once(' '));
        given.is_some_and(|(scheme, token)| {
            scheme.eq_ignore_ascii_case("bearer") && sha256(token.trim().as_bytes()) == self.token
        })
    }

    fn respond(&self, request: &Request, reader: &mut impl Read, out: &mut impl Write) -> io::Result<()> {
        if !self.knows(request) {
            let body = br#"{"error": "A valid bearer token is required"}"#;
            let length = body.len().to_string();
            let headers = [
                ("WWW-Authenticate", "Bearer"),
                ("Content-Type", "application/json"),
                ("Cache-Control", "no-store"),
                ("Content-Length", &length),
            ];
            head(out, 401, &headers)?;
            return out.write_all(body);
        }
        // No stream to open and no session to end.
        if request.method != "POST" {
            return refuse(out, 405);
        }
        let (status, reply) = match read_body(request, reader) {
            Ok(message) => (200, self.server.reply(&message)),
            Err(e) => (400, Some(mcp::error(Value::Null, -32700, &e.text()))),
        };
        match reply {
            Some(reply) => answer(out, status, "application/json", dumps(&reply).as_bytes()),
            None => head(out, 202, &[("Content-Length", "0")]),
        }
    }
}

impl Server {
    pub fn run(self: Arc<Self>, listener: TcpListener) {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let own = self.clone();
                    let started =
                        std::thread::Builder::new().name("request".into()).stack_size(16 << 20).spawn(move || {
                            let _ = own.connection(stream);
                        });
                    if let Err(e) = started {
                        eprintln!("millroom · request not started · {e}");
                    }
                }
                // Out of file handles or a client that left again: the server goes on.
                Err(e) => {
                    eprintln!("millroom · connection not accepted · {e}");
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }

    fn connection(&self, stream: TcpStream) -> io::Result<()> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        stream.set_nodelay(true)?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut out = io::BufWriter::with_capacity(1 << 16, stream.try_clone()?);
        match read_request(&mut reader)? {
            Err(status) => refuse(&mut out, status)?,
            Ok(None) => return Ok(()),
            Ok(Some(request)) => self.respond(&request, &mut reader, &mut out)?,
        }
        out.flush()?;
        drop(out);
        // Read what is left before closing, so an early refusal is not lost to a reset.
        stream.shutdown(Shutdown::Write)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        io::copy(&mut reader.take(MAX_BODY as u64 * 2), &mut io::sink())?;
        Ok(())
    }

    fn respond(&self, request: &Request, reader: &mut impl Read, out: &mut impl Write) -> io::Result<()> {
        // The token stands in for the origin check below: no page of another site has it.
        if let Some(mcp) = self.mcp.as_ref().filter(|_| request.path == "/mcp") {
            let host = request.header("Host").unwrap_or("");
            if self.public.as_deref() != Some(host) && !self.allowed.iter().any(|a| a == host) {
                return refuse(out, 403);
            }
            return mcp.respond(request, reader, out);
        }
        let get = request.method == "GET";
        if !get && request.method != "POST" {
            return refuse(out, 501);
        }
        let host = request.header("Host").unwrap_or("");
        let public = self.public.as_deref() == Some(host);
        let own = format!("{}://{host}", if public { "https" } else { "http" });
        if !(public || self.allowed.iter().any(|a| a == host)) || request.header("Origin").is_some_and(|o| o != own) {
            return refuse(out, 403);
        }
        if get {
            if let Some(done) = self.file(&request.path, out) {
                return done;
            }
        }
        let body = if get { Ok(None) } else { read_body(request, reader).map(Some) };
        // A defect in one request must not leave the client without an answer.
        let run = || body.and_then(|data| self.app.api(&request.path, data.as_ref()));
        let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
        let (status, text) = match reply {
            Ok(Ok(Reply::Own(v))) => (200, dumps(&v)),
            Ok(Ok(Reply::Shared(v))) => (200, dumps(&v)),
            Ok(Ok(Reply::Text(text))) => (200, text),
            Ok(Err(e)) => {
                let mut body = json!({"error": e.message()});
                millroom_py::update(body.as_object_mut().expect("object"), e.detail);
                (400, dumps(&body))
            }
            Err(_) => (500, dumps(&json!({"error": "Internal error. Nothing was approved."}))),
        };
        answer(out, status, "application/json", text.as_bytes())
    }

    /// Everything of GET that is not JSON of the API.
    fn file(&self, path: &str, out: &mut impl Write) -> Option<io::Result<()>> {
        static BENCH: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^/api/bench/([A-Za-z0-9]+)\.(nc|mesh|stl)$").unwrap());
        let root = &self.app.root;
        if let Some(m) = BENCH.captures(path) {
            return Some(self.bench(&m[1], &m[2], out));
        }
        static PICTURE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^/api/series/([0-9]{1,3})/(?:([0-9]{1,2})\.png|(product-[0-9a-f]{8}\.(png|jpg)))$").unwrap()
        });
        if let Some(m) = PICTURE.captures(path) {
            let n = m[1].parse().unwrap_or(0);
            if let Some(name) = m.get(3) {
                let file = root.join(format!("out/series/{n:03}")).join(name.as_str());
                let kind = if &m[4] == "png" { "image/png" } else { "image/jpeg" };
                return Some(match std::fs::read(file) {
                    Ok(raw) => answer(out, 200, kind, &raw),
                    Err(_) => refuse(out, 404),
                });
            }
            let step = m[2].parse().unwrap_or(0);
            let draw = || self.app.step_picture(n, step);
            return Some(match std::panic::catch_unwind(std::panic::AssertUnwindSafe(draw)) {
                Ok(Ok(raw)) => answer(out, 200, "image/png", &raw),
                _ => refuse(out, 404),
            });
        }
        let (file, kind) = match path {
            "/" => {
                let page = root.join("web/next/index.html");
                if !page.is_file() {
                    let how = "The app is not built. Run: npm --prefix frontend ci && npm --prefix frontend run build\n";
                    return Some(answer(out, 404, "text/plain; charset=utf-8", how.as_bytes()));
                }
                (page, "text/html; charset=utf-8")
            }
            "/guide.md" => (root.join("research/onefinity/guide.md"), "text/plain; charset=utf-8"),
            "/sources.json" => (root.join("research/onefinity/sources.json"), "application/json; charset=utf-8"),
            "/controller-link.md" => (root.join("research/masso/controller-link.md"), "text/plain; charset=utf-8"),
            "/guide" | "/next" => {
                let to = if path == "/guide" { "/#guide" } else { "/next/" };
                let headers = [("Location", to), ("Cache-Control", "no-store"), ("Content-Length", "0")];
                return Some(head(out, 302, &headers));
            }
            "/setup-geometry.json" => {
                return Some(match millroom_model::machine::drawing(root) {
                    Ok(g) => answer(out, 200, "application/json; charset=utf-8", dumps(&g).as_bytes()),
                    Err(_) => refuse(out, 404),
                })
            }
            "/api/live/stream" => return Some(self.stream(out)),
            _ => match path.strip_prefix("/next/") {
                Some(name) => match next_file(&root.join("web"), name) {
                    Some(found) => found,
                    None => return Some(refuse(out, 404)),
                },
                None => match WEB.iter().find(|w| path.strip_prefix('/') == Some(w)) {
                    Some(name) => (root.join("web").join(name), mime(name)),
                    None => (new_module(&root.join("web"), path)?, "text/javascript"),
                },
            },
        };
        Some(match std::fs::read(&file) {
            Ok(raw) => answer(out, 200, kind, &raw),
            Err(_) => refuse(out, 404),
        })
    }

    fn bench(&self, id: &str, kind: &str, out: &mut impl Write) -> io::Result<()> {
        let path = self.app.root.join("out/bench").join(format!("{id}.{kind}.gz"));
        let opened = File::open(path).and_then(|f| f.metadata().map(|m| (f, m)));
        let Some((mut file, meta)) = opened.ok().filter(|(_, m)| m.is_file()) else { return refuse(out, 404) };
        let length = meta.len().to_string();
        let name = match kind {
            "stl" => format!("attachment; filename=\"{id}-simulated.stl\""),
            _ => format!("attachment; filename=\"BLOCKED-{id}.nc\""),
        };
        let mut headers = vec![
            ("Content-Type", "application/octet-stream"),
            ("Content-Encoding", "gzip"),
            ("Content-Length", length.as_str()),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
        ];
        if kind != "mesh" {
            headers.push(("Content-Disposition", &name));
        }
        head(out, 200, &headers)?;
        io::copy(&mut file, out).map(|_| ())
    }

    fn stream(&self, out: &mut impl Write) -> io::Result<()> {
        let headers = [
            ("Content-Type", "text/event-stream"),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
            ("Connection", "keep-alive"),
        ];
        struct Open<'a>(&'a std::sync::atomic::AtomicUsize);
        impl Drop for Open<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        self.app.pages.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let _open = Open(&self.app.pages);
        head(out, 200, &headers)?;
        out.flush()?;
        let mut last = 0;
        let mut next = Some(self.app.live.snapshot()).filter(|s| seq_of(s) > 0);
        loop {
            if let Some(state) = &next {
                last = seq_of(state);
                out.write_all(format!("data: {}\n\n", dumps(state)).as_bytes())?;
                out.flush()?;
            }
            next = self.app.live.wait(last, KEEPALIVE);
            if next.is_none() {
                out.write_all(b": keepalive\n\n")?;
                out.flush()?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_as_sent() {
        assert_eq!(target_path("/next/?a=1#b"), "/next/");
        assert_eq!(target_path("http://h:1/api/x?y"), "/api/x");
        assert_eq!(target_path("//etc/passwd"), "/etc/passwd");
        assert_eq!(target_path("/next/%2e%2e/a"), "/next/%2e%2e/a");
    }

    #[test]
    fn next_files_stay_inside() {
        let base = std::env::temp_dir().join(format!("millroom-http-{}", std::process::id()));
        std::fs::create_dir_all(base.join("next/assets")).unwrap();
        std::fs::write(base.join("next/assets/a.js"), "1").unwrap();
        std::fs::write(base.join("secret"), "2").unwrap();
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(base.join("secret"), base.join("next/link"));
        let next = base.join("next");
        assert!(inside(&next, "assets/a.js").is_some());
        for bad in ["../secret", "assets/../../secret", "/etc/passwd", "link", "assets", "", "assets/./../x", "a\0b"] {
            assert!(inside(&next, bad).is_none(), "{bad}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }
}
