//! What differs between Linux, macOS and Windows: signals, processes in the background and private folders.
use std::path::Path;
use std::process::Command;

/// Runs `end` and leaves when the process is asked to stop. Call before any other thread starts.
#[cfg(unix)]
pub fn on_stop(end: impl FnOnce() + Send + 'static) {
    wait_for(&[libc::SIGTERM, libc::SIGINT], move || {
        end();
        0
    });
}

/// Runs `end` on Ctrl-C and leaves with its exit code. The signal stays ignored where the caller ignores it (a job
/// in the background). Call before any other thread starts.
#[cfg(unix)]
pub fn on_interrupt(end: impl FnOnce() -> i32 + Send + 'static) {
    // SAFETY: the action is plain data that the call fills.
    let ignored = unsafe {
        let mut old: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGINT, std::ptr::null(), &mut old);
        old.sa_sigaction == libc::SIG_IGN
    };
    if !ignored {
        wait_for(&[libc::SIGINT], end);
    }
}

#[cfg(unix)]
fn wait_for(signals: &[libc::c_int], end: impl FnOnce() -> i32 + Send + 'static) {
    // SAFETY: the set is plain data filled by sigemptyset; the mask is inherited by later threads, so only the
    // waiting thread sees the signals. std resets the mask of child processes.
    let set = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in signals {
            libc::sigaddset(&mut set, *s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    };
    std::thread::spawn(move || {
        let mut signal = 0;
        // SAFETY: waits for one of the blocked signals.
        unsafe { libc::sigwait(&set, &mut signal) };
        std::process::exit(end());
    });
}

#[cfg(windows)]
pub fn on_stop(end: impl FnOnce() + Send + 'static) {
    on_interrupt(move || {
        end();
        0
    });
}

/// Ctrl-C, and closing the window. Windows calls the handler on a thread of its own.
#[cfg(windows)]
pub fn on_interrupt(end: impl FnOnce() -> i32 + Send + 'static) {
    use std::sync::Mutex;
    type End = Box<dyn FnOnce() -> i32 + Send>;
    static END: Mutex<Option<End>> = Mutex::new(None);
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }
    unsafe extern "system" fn handler(_: u32) -> i32 {
        if let Some(end) = END.lock().unwrap_or_else(|e| e.into_inner()).take() {
            std::process::exit(end());
        }
        1
    }
    *END.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(end));
    // SAFETY: the handler is a plain function that lives as long as the process.
    unsafe { SetConsoleCtrlHandler(Some(handler), 1) };
}

/// The command runs in a group of its own with low priority, and outlives its parent.
#[cfg(unix)]
pub fn background(command: &mut Command, nice: i32) {
    use std::os::unix::process::CommandExt;
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        command.pre_exec(move || {
            libc::setsid();
            libc::nice(nice);
            Ok(())
        })
    };
}

#[cfg(windows)]
pub fn background(command: &mut Command, _nice: i32) {
    use std::os::windows::process::CommandExt;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(BELOW_NORMAL_PRIORITY_CLASS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

/// The command ends with the thread that started it. Only Linux can: elsewhere its time limit ends it.
pub fn end_with_parent(command: &mut Command) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: prctl is async-signal-safe.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            })
        };
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

/// The child ends when this process does, however that happens. The handle of the job is never closed, so the system
/// closes it at the end and then ends what is in the job.
#[cfg(windows)]
pub fn end_with_this(child: &std::process::Child) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    const LIMITS: i32 = 9; // JobObjectExtendedLimitInformation
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    /// JOBOBJECT_EXTENDED_LIMIT_INFORMATION for 64-bit Windows. Only the flags are set.
    #[repr(C)]
    #[derive(Default)]
    struct Limits {
        times: [i64; 2],
        flags: u32,
        sizes: [usize; 2],
        processes: u32,
        affinity: usize,
        classes: [u32; 2],
        io: [u64; 6],
        memory: [usize; 4],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(security: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(job: *mut c_void, class: i32, info: *const c_void, size: u32) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
    }
    let limits = Limits { flags: KILL_ON_JOB_CLOSE, ..Default::default() };
    // SAFETY: plain calls with a structure of the stated size and the handle of a child that is not yet waited for.
    let done = unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        !job.is_null()
            && SetInformationJobObject(job, LIMITS, (&raw const limits).cast(), size_of::<Limits>() as u32) != 0
            && AssignProcessToJobObject(job, child.as_raw_handle().cast()) != 0
    };
    if done { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// Stops a process started with `background`, and what it started.
pub fn kill_group(pid: u32) {
    // SAFETY: plain signal to the process group.
    #[cfg(unix)]
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGKILL)
    };
    #[cfg(windows)]
    let _ = quiet("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).output();
}

/// Asks a program to end by itself.
pub fn ask_to_end(child: &mut std::process::Child) {
    // SAFETY: plain signal to a child that is not yet waited for.
    #[cfg(unix)]
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGTERM)
    };
    #[cfg(windows)]
    let _ = child.kill();
}

/// True when the process runs and is this program, started with `word` on its command line.
pub fn runs_with(pid: u32, word: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        let raw = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        raw.split(|b| *b == 0).any(|w| w == word.as_bytes())
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let out = Command::new("ps").args(["-ww", "-o", "command=", "-p", &pid.to_string()]).output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|w| w == word))
    }
    #[cfg(windows)]
    {
        let ask = format!("(Get-CimInstance Win32_Process -Filter 'ProcessId={pid}').CommandLine");
        let out = quiet("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &ask]).output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|w| w.trim_matches('"') == word))
    }
}

/// A helper program that opens no window of its own.
#[cfg(windows)]
fn quiet(name: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new(name);
    command.creation_flags(0x0800_0000);
    command
}

/// A new folder that only this user may read. On Windows the user's own folders are private already.
pub fn private_dir(path: &Path, parents: bool) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(parents);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// A file that can be started as a program.
pub fn is_program(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| {
        #[cfg(unix)]
        let may = std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0;
        #[cfg(windows)]
        let may = true;
        m.is_file() && may
    })
}

/// Lets a file be started as a program.
pub fn make_program(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    let _ = path;
    Ok(())
}

/// A program without a console on Windows writes to the one it was started from, if any. Pipes stay as they are.
pub fn join_console() {
    #[cfg(windows)]
    {
        use std::os::windows::io::IntoRawHandle;
        #[link(name = "kernel32")]
        extern "system" {
            fn AttachConsole(pid: u32) -> i32;
            fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
            fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
        }
        // SAFETY: plain calls; the file handle is given away to the process and never closed.
        unsafe {
            let free: Vec<u32> = [-11i32 as u32, -12i32 as u32].into_iter().filter(|w| GetStdHandle(*w).is_null()).collect();
            if !free.is_empty() && AttachConsole(u32::MAX) != 0 {
                for which in free {
                    if let Ok(file) = std::fs::OpenOptions::new().write(true).open("CONOUT$") {
                        SetStdHandle(which, file.into_raw_handle() as _);
                    }
                }
            }
        }
    }
}

/// Says why the app did not start, where a program without a terminal can say it.
pub fn alert(text: &str) {
    eprintln!("{text}");
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // SAFETY: both texts end with a zero and live through the call.
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Millroom").as_ptr(), 0x10) };
    }
    #[cfg(target_os = "macos")]
    let _ = Command::new("osascript")
        .args(["-e", "on run a", "-e", "display alert \"Millroom\" message (item 1 of a)", "-e", "end run", text])
        .output();
    #[cfg(target_os = "linux")]
    let _ = Command::new("notify-send").args(["Millroom", text]).output();
}

pub fn host_name() -> String {
    #[cfg(target_os = "linux")]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok();
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    #[cfg(not(any(target_os = "linux", windows)))]
    let name = Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    name.unwrap_or_default().trim().to_string()
}

/// Shows an address in the browser that the user normally uses.
pub fn open_browser(url: &str) -> bool {
    #[cfg(windows)]
    let (name, args) = ("rundll32", vec!["url.dll,FileProtocolHandler", url]);
    #[cfg(target_os = "macos")]
    let (name, args) = ("open", vec![url]);
    #[cfg(not(any(windows, target_os = "macos")))]
    let (name, args) = ("xdg-open", vec![url]);
    let null = std::process::Stdio::null;
    let started = Command::new(name).args(args).stdin(null()).stdout(null()).stderr(null()).spawn();
    started.is_ok_and(|mut child| {
        std::thread::spawn(move || child.wait());
        true
    })
}

/// Chrome or Edge where their installers put them on Windows: they are not on the PATH there.
pub fn installed_browser() -> Option<std::path::PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let roots: Vec<_> = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(|name| std::env::var_os(name).filter(|v| !v.is_empty()).map(std::path::PathBuf::from))
        .collect();
    ["Google/Chrome/Application/chrome.exe", "Chromium/Application/chrome.exe", "Microsoft/Edge/Application/msedge.exe"]
        .iter()
        .flat_map(|path| roots.iter().map(move |root| root.join(path)))
        .find(|p| is_program(p))
}

pub fn home_folder() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|v| !v.is_empty()).map(Into::into)
}

/// Where this user's programs keep their data.
pub fn data_folder() -> Option<std::path::PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    #[cfg(windows)]
    return var("LOCALAPPDATA").map(|p| p.join("Millroom"));
    #[cfg(target_os = "macos")]
    return var("HOME").map(|p| p.join("Library/Application Support/Millroom"));
    #[cfg(not(any(windows, target_os = "macos")))]
    return var("XDG_DATA_HOME").or_else(|| var("HOME").map(|p| p.join(".local/share"))).map(|p| p.join("millroom"));
}

/// A line from the terminal that is not shown while it is typed, or from a pipe. A secret is not an argument: those are
/// visible to every user of the computer and stay in the history of the shell.
pub fn hidden_line(ask: &str) -> std::io::Result<String> {
    #[cfg(unix)]
    // SAFETY: plain calls on the standard input, with a structure that tcgetattr fills before it is used.
    let hidden = unsafe {
        let mut old: libc::termios = std::mem::zeroed();
        (libc::tcgetattr(0, &mut old) == 0).then(|| {
            let mut quiet = old;
            quiet.c_lflag &= !libc::ECHO;
            libc::tcsetattr(0, libc::TCSAFLUSH, &quiet);
            old
        })
    };
    #[cfg(windows)]
    use std::os::windows::io::AsRawHandle;
    #[cfg(windows)]
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleMode(handle: *mut std::ffi::c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: *mut std::ffi::c_void, mode: u32) -> i32;
    }
    #[cfg(windows)]
    let input = std::io::stdin().as_raw_handle() as *mut std::ffi::c_void;
    #[cfg(windows)]
    // SAFETY: as above; 4 is ENABLE_ECHO_INPUT. It fails on a pipe, which has nothing to hide.
    let hidden = unsafe {
        let mut old = 0;
        (GetConsoleMode(input, &mut old) != 0).then(|| {
            SetConsoleMode(input, old & !4);
            old
        })
    };
    if hidden.is_some() {
        eprint!("{ask}");
    }
    let mut line = String::new();
    let got = std::io::stdin().read_line(&mut line);
    if let Some(old) = hidden {
        // SAFETY: puts back what was there.
        #[cfg(unix)]
        unsafe {
            libc::tcsetattr(0, libc::TCSAFLUSH, &old)
        };
        #[cfg(windows)]
        // SAFETY: as above.
        unsafe {
            SetConsoleMode(input, old)
        };
        eprintln!();
    }
    got?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}
