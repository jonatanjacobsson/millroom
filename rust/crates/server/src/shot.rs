//! A screenshot of the Millroom page after the preview has loaded, through a local headless browser.
use crate::client::{connect, parse, request};
use crate::util::{mkdtemp, write, TempDir};
use base64::{engine::general_purpose::STANDARD, Engine};
use millroom_py::{get_true, loads, os_error, os_text, str, value, Kind, PyError, Res};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The new start page says in its footer when everything is drawn, and which job it shows.
const READ_PAGE: &str = "(({title, ready} = {}) => ({title, ready: ready === 'true'}))(document.querySelector('footer')?.dataset)";

/// Without a graphics card one picture of the detailed machine takes eight seconds, and more on a busy computer.
const DRAW_S: u64 = 60;

fn io(e: std::io::Error) -> PyError {
    PyError::new(Kind::Os, os_text(&e))
}

/// The first start of a browser on a slow or busy computer takes this long. One that has ended gets START_S only.
const SLOW_START_S: u64 = 45;
const START_S: u64 = 8;

/// The browser, and the folder with its profile where it has one of its own.
struct Browser(Child, Option<TempDir>);

impl Drop for Browser {
    fn drop(&mut self) {
        #[cfg(windows)]
        crate::os::kill_group(self.0.id()); // also its helpers, which hold files in the profile
        crate::os::ask_to_end(&mut self.0);
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if !matches!(self.0.try_wait(), Ok(None)) && self.1.as_ref().is_none_or(|p| std::fs::remove_dir_all(&p.0).is_ok() || !p.0.exists()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The DevTools websocket of one page. Text frames only.
struct Page {
    stream: TcpStream,
    /// Bytes received and not used yet: a timeout in the middle of a frame loses nothing.
    held: Vec<u8>,
    id: u64,
}

impl Page {
    fn open(url: &str) -> Res<Page> {
        let url = parse(url, "ws").ok_or("Screenshot DevTools URL must be local ws")?;
        let mut stream = connect(&url, Duration::from_secs(8)).map_err(io)?;
        // The key only has to be 16 bytes: this is a local page, not a secret.
        let key = STANDARD.encode(millroom_py::time::now().to_bits().to_le_bytes().repeat(2));
        let ask = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n",
            url.path, url.authority
        );
        stream.write_all(ask.as_bytes()).map_err(io)?;
        let mut held = Vec::new();
        let end = loop {
            if let Some(at) = held.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
            let mut chunk = [0; 4096];
            match stream.read(&mut chunk).map_err(io)? {
                0 => return value("DevTools websocket handshake failed"),
                n => held.extend_from_slice(&chunk[..n]),
            }
        };
        held.drain(..end);
        Ok(Page { stream, held, id: 0 })
    }

    fn send(&mut self, text: &str) -> Res<()> {
        let n = text.len();
        let mut frame = vec![0x81];
        match n {
            0..=125 => frame.push(0x80 | n as u8),
            126..=65535 => {
                frame.push(0x80 | 126);
                frame.extend((n as u16).to_be_bytes());
            }
            _ => {
                frame.push(0x80 | 127);
                frame.extend((n as u64).to_be_bytes());
            }
        }
        // A zero mask leaves the text as it is.
        frame.extend([0; 4]);
        frame.extend(text.as_bytes());
        self.stream.write_all(&frame).map_err(io)
    }

    /// One whole frame from the held bytes: opcode and payload.
    fn frame(&mut self) -> Option<(u8, Vec<u8>)> {
        let h = &self.held;
        let (start, n): (usize, usize) = match h.get(1)? & 0x7f {
            126 => (4, u16::from_be_bytes(h.get(2..4)?.try_into().ok()?) as usize),
            127 => (10, u64::from_be_bytes(h.get(2..10)?.try_into().ok()?) as usize),
            n => (2, n as usize),
        };
        let opcode = h[0] & 0x0f;
        let payload = h.get(start..start.checked_add(n)?)?.to_vec();
        self.held.drain(..start + n);
        Some((opcode, payload))
    }

    fn call(&mut self, method: &str, params: Value, timeout: u64) -> Res<Value> {
        self.id += 1;
        self.send(&json!({"id": self.id, "method": method, "params": params}).to_string())?;
        let end = Instant::now() + Duration::from_secs(timeout);
        while Instant::now() < end {
            while let Some((opcode, payload)) = self.frame() {
                if opcode == 8 {
                    return value("DevTools websocket closed");
                }
                let data = if opcode == 1 { loads(&payload)? } else { Value::Null };
                if data.get("id").and_then(Value::as_u64) == Some(self.id) {
                    if let Some(e) = get_true(&data, "error") {
                        return value(get_true(e, "message").map_or_else(|| "CDP error".into(), str));
                    }
                    return Ok(data["result"].clone());
                }
            }
            let left = end.saturating_duration_since(Instant::now()).max(Duration::from_millis(200));
            self.stream.set_read_timeout(Some(left)).map_err(io)?;
            let mut chunk = [0; 65536];
            match self.stream.read(&mut chunk) {
                Ok(0) => return value("DevTools websocket closed"),
                Ok(n) => self.held.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => return Err(io(e)),
            }
        }
        value("Timed out waiting for Millroom preview. The browser did not answer: ask the user to look at the open page.")
    }
}

pub fn capture(url: &str, dest: &Path, browser: &Path, wait: f64, expect_title: Option<&str>) -> Res<()> {
    let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(io)?.port();
    // On Windows a browser that is open already would take over the page, without the port, and Chrome opens no port on
    // the user's own profile.
    let profile = if cfg!(windows) { Some(TempDir(mkdtemp(&std::env::temp_dir(), "millroom-browser-")?)) } else { None };
    let child = Command::new(browser)
        .args(profile.iter().map(|p| format!("--user-data-dir={}", p.0.display())))
        .args(["--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run"])
        .arg(format!("--remote-debugging-port={port}"))
        .args(["--window-size=1440,960", "--enable-webgl", "--ignore-gpu-blocklist"])
        .args(["--use-gl=angle", "--use-angle=swiftshader", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| os_error(&e, browser))?;
    let mut browser = Browser(child, profile);
    let list = parse(&format!("http://127.0.0.1:{port}/json/list"), "http").ok_or("DevTools address")?;
    let started = Instant::now();
    let socket = loop {
        let pages = request(&list, None, Duration::from_secs(2), "1.1").ok().and_then(|(_, raw)| loads(&raw).ok());
        let page = pages.as_ref().and_then(Value::as_array).and_then(|p| p.iter().find(|p| p["type"] == "page"));
        if let Some(url) = page.and_then(|p| get_true(p, "webSocketDebuggerUrl")) {
            break str(url);
        }
        let longest = if matches!(browser.0.try_wait(), Ok(None)) { SLOW_START_S } else { START_S };
        if started.elapsed().as_secs() >= longest {
            return value("Headless Millroom page did not start");
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    let mut page = Page::open(&socket)?;
    page.call("Page.enable", json!({}), 12)?;
    page.call("Runtime.enable", json!({}), 12)?;
    let begun = Instant::now();
    let mut ready = false;
    while !ready && begun.elapsed().as_secs_f64() < wait {
        let shown = page.call("Runtime.evaluate", json!({"expression": READ_PAGE, "returnByValue": true}), DRAW_S)?;
        let shown = &shown["result"]["value"];
        let title = shown["title"].as_str().unwrap_or("");
        ready = shown["ready"] == true && !title.is_empty() && expect_title.is_none_or(|t| t == title);
        if !ready {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    if !ready {
        return value("Millroom preview did not finish loading. Try again with a longer wait, in seconds, or ask the user to look at the open page.");
    }
    std::thread::sleep(Duration::from_millis(800)); // the last frame of the 3D view
    let shot = page.call("Page.captureScreenshot", json!({"format": "png"}), DRAW_S)?;
    let raw = STANDARD.decode(shot["data"].as_str().unwrap_or("")).map_err(|e| PyError::from(e.to_string()))?;
    write(dest, raw)
}
