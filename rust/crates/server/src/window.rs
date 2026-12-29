//! The app's own window (rust/window). On macOS it belongs to this process. On Windows and Linux it is a small program
//! beside the app's files: there the web view is a library that may be missing, and the server must start without it.
//! Then the user's browser shows the app instead.
use crate::app::App;
use crate::util::lock;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Shows the app until the user closes it.
pub fn show(app: &Arc<App>, url: &str) {
    if let Err(why) = own(app, url) {
        println!("No window of its own ({why}). Your browser shows Millroom instead: {url}");
        crate::os::open_browser(url);
        until_unused(app);
    }
}

/// Nobody can close a browser tab for the program, so it ends some time after the last page is gone.
fn until_unused(app: &App) {
    const LEFT: Duration = Duration::from_secs(300);
    let mut seen = Instant::now();
    while seen.elapsed() < LEFT {
        std::thread::sleep(Duration::from_secs(5));
        if app.pages.load(Ordering::SeqCst) > 0 {
            seen = Instant::now();
        }
    }
}

#[cfg(all(target_os = "macos", feature = "bundle"))]
fn own(app: &Arc<App>, url: &str) -> Result<(), String> {
    let browse = |url: &str| {
        crate::os::open_browser(url);
    };
    let (shown, ended) = (app.clone(), app.clone());
    let ready = move |window: millroom_window::Handle| *lock(&shown.front) = Some(Box::new(move || window.front()));
    let options = millroom_window::Options { url: url.into(), data: app.root.join("window"), browse };
    millroom_window::run(options, ready, move || ended.validate.stop())
}

#[cfg(not(all(target_os = "macos", feature = "bundle")))]
fn own(app: &Arc<App>, url: &str) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let program = app.root.join("bin").join(format!("millroom-window{}", std::env::consts::EXE_SUFFIX));
    if !program.is_file() {
        return Err("this copy has no window program".into());
    }
    let mut command = Command::new(&program);
    command.arg(url).arg(app.root.join("window")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let (mut to, from) = (child.stdin.take().ok_or("no pipe")?, child.stdout.take().ok_or("no pipe")?);
    let mut errors = child.stderr.take().ok_or("no pipe")?;
    // The last words are read on the side, so that a talkative web view never blocks.
    let words = std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = std::io::Read::read_to_end(&mut errors, &mut all);
        String::from_utf8_lossy(&all).trim().lines().next().unwrap_or("it did not start").to_string()
    });
    let (mut shown, mut to) = (false, Some(move || writeln!(to).and_then(|()| to.flush())));
    for line in BufReader::new(from).lines().map_while(Result::ok) {
        if line == "ready" {
            shown = true;
            if let Some(mut tell) = to.take() {
                let tell = std::sync::Mutex::new(move || {
                    let _ = tell();
                });
                *lock(&app.front) = Some(Box::new(move || lock(&tell)()));
            }
        } else if let Some(url) = line.strip_prefix("open ") {
            if url.starts_with("https://") || url.starts_with("http://") {
                crate::os::open_browser(url);
            }
        }
    }
    let _ = child.wait();
    *lock(&app.front) = None;
    if shown { Ok(()) } else { Err(words.join().unwrap_or_default()) }
}
