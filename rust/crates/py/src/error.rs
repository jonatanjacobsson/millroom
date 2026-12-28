//! The exception classes the Python backend tells apart.
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Value,
    Type,
    /// The message is the bare key.
    Key,
    Attribute,
    Os,
    /// Everything `except (ValueError, TypeError, ...)` does not catch.
    Other,
}

#[derive(Clone, Debug)]
pub struct PyError {
    pub kind: Kind,
    pub msg: String,
    /// Extra keys of the HTTP error body (`workshop.Refused`).
    pub detail: Map<String, Value>,
}

pub type Res<T> = Result<T, PyError>;

impl PyError {
    pub fn new(kind: Kind, msg: impl Into<String>) -> Self {
        PyError { kind, msg: msg.into(), detail: Map::new() }
    }

    /// The text of the HTTP error body.
    pub fn message(&self) -> String {
        match self.kind {
            Kind::Key => format!("Missing field {}", self.msg),
            _ => self.msg.clone(),
        }
    }

    /// Python `str(exc)`.
    pub fn text(&self) -> String {
        match self.kind {
            Kind::Key => crate::repr_str(&self.msg),
            _ => self.msg.clone(),
        }
    }
}

impl std::fmt::Display for PyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text())
    }
}

impl std::error::Error for PyError {}

/// Errors of the calculation crates are plain texts, raised as ValueError by the Python bridge.
impl From<String> for PyError {
    fn from(msg: String) -> Self {
        PyError::new(Kind::Value, msg)
    }
}

impl From<&str> for PyError {
    fn from(msg: &str) -> Self {
        PyError::new(Kind::Value, msg)
    }
}

pub fn value<T>(msg: impl Into<String>) -> Res<T> {
    Err(PyError::new(Kind::Value, msg))
}

pub fn type_error<T>(msg: impl Into<String>) -> Res<T> {
    Err(PyError::new(Kind::Type, msg))
}

/// An OSError with Python's text: `[Errno 2] No such file or directory: 'path'`.
pub fn os_error(e: &std::io::Error, path: &std::path::Path) -> PyError {
    let at = crate::repr_str(&path.to_string_lossy());
    PyError::new(Kind::Os, format!("{}: {at}", os_text(e)))
}

/// `str(OSError)` without a file name.
pub fn os_text(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => {
            let text = e.to_string();
            let text = text.strip_suffix(&format!(" (os error {code})")).unwrap_or(&text);
            format!("[Errno {code}] {text}")
        }
        None => e.to_string(),
    }
}
