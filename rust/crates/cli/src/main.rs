//! JSON on stdin, JSON on stdout. No network, no controller transport.
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn run() -> Result<Value, String> {
    let command = std::env::args().nth(1).unwrap_or_default();
    if command == "version" {
        return Ok(json!({"name": "millroom-core", "version": env!("CARGO_PKG_VERSION")}));
    }
    let handler = match command.as_str() {
        "review" => millroom_review::review,
        "stock" => millroom_stock::simulate,
        "rotary" => millroom_stock::rotary,
        "carve" => millroom_carve::carve,
        "clearance" => millroom_clearance::clearance,
        "validate" => millroom_validate::validate,
        "cutters" => millroom_cutters::answer,
        "cam" => millroom_cam::answer,
        _ => return Err("usage: millroom-core review|stock|rotary|carve|clearance|validate|cutters|cam|version".into()),
    };
    let mut text = String::new();
    io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    let request = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    handler(&request)
}

/// The review response is written straight to stdout, without a Value tree.
fn review_main() -> ExitCode {
    let mut text = String::new();
    let result = io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())
        .and_then(|_| serde_json::from_str(&text).map_err(|e| e.to_string()))
        .and_then(|request: Value| {
            drop(text);
            let mut out = io::BufWriter::with_capacity(1 << 20, io::stdout().lock());
            millroom_review::review_to(&request, &mut out)?;
            out.flush().map_err(|e| e.to_string())
        });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let mut out = io::stdout().lock();
            let _ = serde_json::to_writer(&mut out, &json!({ "error": error }));
            let _ = out.flush();
            ExitCode::FAILURE
        }
    }
}

/// Remaining-stock responses are written straight to stdout, without a Value tree.
fn stock_main(command: &str) -> ExitCode {
    let mut text = String::new();
    let result = io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            let mut out = io::BufWriter::with_capacity(1 << 20, io::stdout().lock());
            millroom_stock::run_to(command, &text, &mut out)?;
            out.flush().map_err(|e| e.to_string())
        });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let mut out = io::stdout().lock();
            let _ = serde_json::to_writer(&mut out, &json!({ "error": error }));
            let _ = out.flush();
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let command = std::env::args().nth(1);
    if command.as_deref() == Some("review") {
        return review_main();
    }
    if let Some(c @ ("stock" | "rotary")) = command.as_deref() {
        return stock_main(c);
    }
    let (value, code) = match run() {
        Ok(value) => (value, ExitCode::SUCCESS),
        Err(error) => (json!({ "error": error }), ExitCode::FAILURE),
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    if serde_json::to_writer(&mut out, &value).is_err() || out.flush().is_err() {
        return ExitCode::FAILURE;
    }
    code
}
