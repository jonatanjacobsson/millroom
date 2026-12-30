//! One UDP link to one controller. It answers a fixed client port, one client at a time.
use crate::packet::{self, Packet, Status, UPLOAD_CHUNK};
use crate::Config;
use millroom_py::time::{local, Local};
use millroom_py::{value, Kind, PyError, Res};
use serde_json::{json, Value};
use std::io::{Error, ErrorKind};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

const TRIES: usize = 4;
const UPLOAD_MAX: usize = 8_000_000;

pub struct Link {
    socket: UdpSocket,
    address: SocketAddrV4,
    timeout: Duration,
    upload_timeout: Duration,
    opened: Local,
}

/// Python's text of an OSError. musl words some network errors differently from glibc.
pub fn os_text(e: &Error) -> String {
    #[cfg(windows)]
    return millroom_py::os_text(e);
    #[cfg(unix)]
    let text = match e.raw_os_error() {
        Some(libc::EADDRINUSE) => "Address already in use",
        Some(libc::EADDRNOTAVAIL) => "Cannot assign requested address",
        Some(libc::ENETUNREACH) => "Network is unreachable",
        Some(libc::EHOSTUNREACH) => "No route to host",
        _ => return millroom_py::os_text(e),
    };
    #[cfg(unix)]
    format!("[Errno {}] {text}", e.raw_os_error().unwrap_or(0))
}

fn os(e: Error) -> PyError {
    PyError::new(Kind::Os, os_text(&e))
}

/// Windows says on the next read that nobody listened to an earlier packet. The other systems say nothing: that is
/// silence, and the controller may still answer.
fn port_closed(e: &Error) -> bool {
    cfg!(windows) && e.kind() == ErrorKind::ConnectionReset
}

/// On Windows a second program with SO_REUSEADDR would take packets from the first.
#[cfg(windows)]
fn bind(port: u16) -> std::io::Result<UdpSocket> {
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))
}

/// std binds UDP without SO_REUSEADDR.
#[cfg(unix)]
fn bind(port: u16) -> std::io::Result<UdpSocket> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    #[cfg(target_os = "linux")]
    const KIND: libc::c_int = libc::SOCK_DGRAM | libc::SOCK_CLOEXEC;
    #[cfg(not(target_os = "linux"))]
    const KIND: libc::c_int = libc::SOCK_DGRAM;
    let check = |code: libc::c_int| if code < 0 { Err(Error::last_os_error()) } else { Ok(code) };
    // SAFETY: the descriptor is owned as soon as it exists; the option and address are valid for the calls.
    unsafe {
        let fd = check(libc::socket(libc::AF_INET, KIND, 0))?;
        let fd = OwnedFd::from_raw_fd(fd);
        let on: libc::c_int = 1;
        check(libc::setsockopt(
            fd.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_REUSEADDR,
            (&raw const on).cast(),
            size_of_val(&on) as libc::socklen_t,
        ))?;
        let mut any: libc::sockaddr_in = std::mem::zeroed();
        any.sin_family = libc::AF_INET as libc::sa_family_t;
        any.sin_port = port.to_be();
        check(libc::bind(fd.as_raw_fd(), (&raw const any).cast(), size_of_val(&any) as libc::socklen_t))?;
        Ok(UdpSocket::from(fd))
    }
}

impl Link {
    pub fn open(host: Ipv4Addr, config: &Config) -> std::io::Result<Link> {
        Ok(Link {
            socket: bind(config.client_port)?,
            address: SocketAddrV4::new(host, config.controller_port),
            timeout: config.timeout,
            upload_timeout: config.upload_timeout,
            opened: local(),
        })
    }

    fn drain(&self) {
        if self.socket.set_nonblocking(true).is_ok() {
            while self.socket.recv_from(&mut [0; 4096]).map_or_else(|e| port_closed(&e), |_| true) {}
        }
    }

    /// Send, then wait for a valid reply of the same type from the controller's address.
    fn exchange(&self, packet: &Packet, wait: Duration) -> Res<Option<Vec<u8>>> {
        self.socket.set_nonblocking(false).map_err(os)?;
        self.socket.send_to(packet.bytes(), self.address).map_err(os)?;
        let deadline = Instant::now() + wait;
        let mut buffer = [0; 4096];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.socket.set_read_timeout(Some(left)).map_err(os)?;
            match self.socket.recv_from(&mut buffer) {
                Ok((n, from)) if from.ip() == *self.address.ip() && packet.answered_by(&buffer[..n]) => {
                    return Ok(Some(buffer[..n].to_vec()));
                }
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(e) if port_closed(&e) => {}
                Err(e) => return Err(os(e)),
            }
        }
    }

    fn ask<T>(&self, packet: &Packet, read: fn(&[u8]) -> Option<T>) -> Res<Option<T>> {
        Ok(self.exchange(packet, self.timeout)?.and_then(|data| read(&data)))
    }

    pub fn version(&self) -> Res<Option<String>> {
        self.ask(&packet::version(&local()), packet::read_version)
    }

    pub fn serial(&self) -> Res<Option<u16>> {
        self.ask(&packet::configure(&self.opened), packet::read_serial)
    }

    pub fn status(&self) -> Res<Option<Status>> {
        self.ask(&packet::keepalive(&self.opened), Status::read)
    }

    pub fn tool(&self, index: u8) -> Res<Option<(u8, String)>> {
        self.ask(&packet::tool(index, &self.opened), packet::read_tool)
    }

    fn retry(&self, packet: &Packet) -> Res<Option<Vec<u8>>> {
        for _ in 0..TRIES {
            if let Some(reply) = self.exchange(packet, self.upload_timeout)? {
                return Ok(Some(reply));
            }
        }
        Ok(None)
    }

    /// Write bytes to the controller USB root. Does not load or run the file.
    pub fn upload(&self, name: &str, data: &[u8]) -> Res<Value> {
        let remote = packet::upload_remote_name(name)?;
        if data.is_empty() {
            return value("Empty upload refused");
        }
        if data.len() > UPLOAD_MAX {
            return value("Upload larger than 8 MB");
        }
        self.drain();
        let ack = self.retry(&packet::upload_start(&remote, data.len() as u32)?)?;
        match ack.as_deref().and_then(|a| a.get(5)) {
            None => return value("No upload-start reply from the controller"),
            Some(0x00) => {}
            Some(0xE9) => return value("No USB flash drive connected to the controller"),
            Some(code) => return value(format!("Controller refused upload start · code {code:#x}")),
        }
        let chunks = data.chunks(UPLOAD_CHUNK);
        let count = chunks.len();
        for (index, chunk) in (0u32..).zip(chunks) {
            let mut reply = self.retry(&packet::upload_chunk(index, chunk, false))?;
            if reply.is_none() && chunk.len() < UPLOAD_CHUNK {
                reply = self.retry(&packet::upload_chunk(index, chunk, true))?;
            }
            let Some(reply) = reply.filter(|r| r.len() >= 8) else {
                return value(format!("No chunk ACK for upload index {index}"));
            };
            match reply[5] {
                0x00 => {}
                0x01 => return value("Unable to write file to USB"),
                0x02 => return value("Upload canceled on the controller"),
                code => return value(format!("Controller refused upload chunk · code {code:#x}")),
            }
            let got = u32::from(u16::from_le_bytes([reply[6], reply[7]]));
            if got != index + 1 {
                return value(format!("Chunk ACK expected {}, got {got}", index + 1));
            }
        }
        Ok(json!({"name": remote, "bytes": data.len(), "chunks": count}))
    }
}
