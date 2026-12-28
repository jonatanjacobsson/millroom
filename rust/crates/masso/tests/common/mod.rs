//! Loopback only: no test may open the documented host.
#![allow(dead_code)]
use millroom_masso::{Config, Controller};
use millroom_py::Res;
use serde_json::{json, Value};
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Written apart from the crate, to check it.
pub fn crc(data: &[u8]) -> [u8; 2] {
    let mut crc: u32 = 0;
    for bit in data.iter().flat_map(|b| (0..8).rev().map(move |i| u32::from(b >> i & 1))) {
        let top = crc >> 15 & 1;
        crc = (crc << 1) & 0xFFFF;
        if top ^ bit == 1 {
            crc ^= 0x1021;
        }
    }
    (crc as u16).to_le_bytes()
}

pub fn reply(kind: u8, payload: &[u8]) -> Vec<u8> {
    let body = [&[3, 0, kind], payload].concat();
    [&crc(&body)[..], &body].concat()
}

/// Below the ephemeral range, so that no fake is given the same port later.
pub fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed) + std::process::id() * 97;
        let port = 10_000 + (n % 22_000) as u16;
        if UdpSocket::bind(("0.0.0.0", port)).is_ok() {
            return port;
        }
    }
}

pub fn folder() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("millroom-masso-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    path
}

pub fn config(controller_port: u16) -> Config {
    Config {
        host: "127.0.0.1".into(),
        controller_port,
        client_port: free_port(),
        timeout: Duration::from_millis(300),
        upload_timeout: Duration::from_millis(300),
        share: Duration::ZERO,
        ..Config::new(folder())
    }
}

/// Datagrams to send back, with the address each comes from.
pub type Datagrams = Vec<(String, Vec<u8>)>;

pub struct Fake {
    pub port: u16,
    pub packets: Arc<Mutex<Vec<Vec<u8>>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fake {
    pub fn new(mut answer: impl FnMut(usize, &[u8]) -> Datagrams + Send + 'static) -> Fake {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let other = UdpSocket::bind("127.0.0.2:0").unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(30))).unwrap();
        let port = socket.local_addr().unwrap().port();
        let (packets, stop) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (log, ended) = (packets.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            loop {
                let Ok((n, to)) = socket.recv_from(&mut buffer) else {
                    if ended.load(Ordering::Relaxed) {
                        return;
                    }
                    continue;
                };
                assert!(matches!(to, SocketAddr::V4(a) if a.ip().is_loopback()));
                let data = buffer[..n].to_vec();
                let count = {
                    let mut log = log.lock().unwrap();
                    log.push(data.clone());
                    log.len() - 1
                };
                for (from, raw) in answer(count, &data) {
                    let from = if from == "127.0.0.1" { &socket } else { &other };
                    from.send_to(&raw, to).unwrap();
                }
            }
        });
        Fake { port, packets, stop, thread: Some(thread) }
    }

    /// A healthy controller. `active`: 2 while a program runs.
    pub fn healthy(active: u8) -> Fake {
        Fake::new(move |_, data| good(active, data))
    }

    /// Every packet, also those still on their way to the fake.
    pub fn finish(mut self) -> Vec<Vec<u8>> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap();
        std::mem::take(&mut self.packets.lock().unwrap())
    }

    pub fn kinds(&self) -> Vec<u8> {
        self.packets.lock().unwrap().iter().map(|p| p[4]).collect()
    }

    pub fn clear(&self) {
        self.packets.lock().unwrap().clear();
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let Some(thread) = self.thread.take() else { return };
        let ended = thread.join();
        if !std::thread::panicking() {
            ended.unwrap();
        }
    }
}

pub fn good(active: u8, data: &[u8]) -> Datagrams {
    let body = match data[4] {
        1 => [&[0, active, 0xFF, 74, 0, 0, 0, 1, 0][..], &[0; 256]].concat(),
        2 => [&[0; 7][..], b"@5-Axis v5.09\0", &[0; 20]].concat(),
        3 => vec![0x39, 0x30, 0, 0, 0],
        8 => match data[5] {
            1 => b"\x01Planfras\0".to_vec(),
            2 => b"\x023.5mm\0".to_vec(),
            n => vec![n, 0],
        },
        10 => vec![0; 5],
        11 => {
            let next = u32::from_le_bytes(data[5..9].try_into().unwrap()) + 1;
            vec![0, next as u8, (next >> 8) as u8, 0, 0]
        }
        kind => panic!("packet type {kind:#x} must never be sent"),
    };
    vec![("127.0.0.1".into(), reply(data[4], &body))]
}

pub fn api(c: &Controller, route: &str, data: Option<Value>) -> Res<Value> {
    c.handle(route, data.as_ref(), &|_| None)
}

pub fn connect(c: &Controller) -> Res<Value> {
    api(c, "/api/controller/connect", Some(json!({"host": "127.0.0.1"})))
}
