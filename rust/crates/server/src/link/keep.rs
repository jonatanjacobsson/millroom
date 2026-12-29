//! Starts MASSO Link so that it never outlives Millroom, also when Millroom is killed or crashes.
//!
//! Windows ends it by itself: a job object goes with the last handle to it. Linux and macOS have nothing that works on
//! both, so there a small process stands between: `millroom link3 keep`. Its input is a pipe from Millroom, which the
//! system closes however Millroom ends, and then it asks MASSO Link to end.
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// The secrets of the server, such as the token of /mcp, are not for other programs.
fn without_own_settings(command: &mut Command) {
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("MILLROOM_") {
            command.env_remove(name);
        }
    }
}

pub fn start(program: &Path, folder: &Path) -> std::io::Result<Child> {
    #[cfg(unix)]
    let mut command = {
        // The file of this program may have been replaced by an update; this name still finds what runs.
        let own = if cfg!(target_os = "linux") { "/proc/self/exe".into() } else { std::env::current_exe()? };
        let mut command = Command::new(own);
        command.args(["link3", "keep"]).arg(folder).arg(program);
        crate::os::background(&mut command, 0);
        command
    };
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new(program);
        command.arg("--headless").arg("--dir").arg(folder);
        crate::os::background(&mut command, 0);
        command
    };
    without_own_settings(&mut command);
    let child = command.current_dir(folder).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    #[cfg(windows)]
    let child = {
        let mut child = child;
        if let Err(e) = crate::os::end_with_this(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        child
    };
    Ok(child)
}

/// `millroom link3 keep FOLDER PROGRAM`: runs MASSO Link until it ends, or until the input is closed.
#[cfg(unix)]
pub fn keep(folder: &Path, program: &Path) -> std::process::ExitCode {
    use std::io::Read;
    use std::sync::atomic::{AtomicI32, Ordering};
    static LINK: AtomicI32 = AtomicI32::new(0);
    fn end() {
        let pid = LINK.load(Ordering::SeqCst);
        if pid == 0 {
            return;
        }
        // SAFETY: plain signals to the one process started here. The process ends with it, so the number is not reused.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        std::thread::sleep(std::time::Duration::from_secs(4));
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    crate::os::on_stop(end);
    let mut command = Command::new(program);
    command.arg("--headless").arg("--dir").arg(folder).stdin(Stdio::null());
    crate::os::end_with_parent(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            // The file is there (engine.rs looks), so what is not found is the loader of glibc.
            let why = if e.kind() == std::io::ErrorKind::NotFound { super::NO_GLIBC.into() } else { millroom_py::os_text(&e) };
            eprintln!("{why}");
            return 127.into();
        }
    };
    LINK.store(child.id() as i32, Ordering::SeqCst);
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        end();
    });
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
    u8::try_from(code).unwrap_or(1).into()
}
