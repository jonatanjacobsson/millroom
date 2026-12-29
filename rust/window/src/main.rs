//! `millroom-window URL DATA_FOLDER`: the window as a program of its own, started by the server on Windows and Linux.
//! It says `ready` once it is shown. A line on stdin brings it to the front, and the end of stdin closes it. Addresses
//! for the user's browser come out as `open URL`.
#![cfg_attr(windows, windows_subsystem = "windows")]
use std::io::{BufRead, Write};

fn say(text: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{text}").and_then(|()| out.flush());
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(url), Some(data)) = (args.next(), args.next()) else {
        eprintln!("millroom-window URL DATA_FOLDER");
        std::process::exit(2);
    };
    let ready = |window: millroom_window::Handle| {
        say("ready");
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                if line.is_err() {
                    break;
                }
                window.front();
            }
            window.quit();
        });
    };
    let browse = |url: &str| say(&format!("open {url}"));
    if let Err(why) = millroom_window::run(millroom_window::Options { url, data: data.into(), browse }, ready, || {}) {
        eprintln!("{why}");
        std::process::exit(3);
    }
}
