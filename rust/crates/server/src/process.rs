//! Helper programs: Lua, Node and the like. Bounded in time.
use millroom_py::{os_error, value, Kind, PyError, Res};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Runs a program to its end. A missing program is an OSError as in Python.
pub fn run(command: &mut Command, input: Option<&str>, timeout: Duration) -> Res<Output> {
    let name = command.get_program().to_owned();
    let mut child = command
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| os_error(&e, Path::new(&name)))?;
    fn collect(from: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut raw = Vec::new();
            if let Some(mut from) = from {
                let _ = from.read_to_end(&mut raw);
            }
            raw
        })
    }
    let (out, err) = (collect(child.stdout.take()), collect(child.stderr.take()));
    if let (Some(mut stdin), Some(text)) = (child.stdin.take(), input) {
        let text = text.to_string();
        std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    }
    let end = Instant::now() + timeout;
    let mut pause = Duration::from_millis(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => {
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return value(format!("{} timed out after {} seconds", name.to_string_lossy(), timeout.as_secs()));
            }
        }
    };
    let text = |h: std::thread::JoinHandle<Vec<u8>>| String::from_utf8_lossy(&h.join().unwrap_or_default()).into_owned();
    Ok(Output { code: status.code(), stdout: text(out), stderr: text(err) })
}

/// The same, and any exit code but 0 is an error.
pub fn checked(command: &mut Command, input: Option<&str>, timeout: Duration) -> Res<Output> {
    let name = command.get_program().to_string_lossy().into_owned();
    let out = run(command, input, timeout)?;
    if out.code == Some(0) {
        return Ok(out);
    }
    let how = out.code.map_or_else(|| "was stopped by a signal".into(), |c| format!("ended with exit status {c}"));
    let detail = out.stderr.trim();
    let detail = if detail.is_empty() { String::new() } else { format!(" · {detail}") };
    Err(PyError::new(Kind::Other, format!("{name} {how}{detail}")))
}
