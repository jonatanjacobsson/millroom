//! Runs MASSO Link without its window, with its settings in Millroom's own folder: starts it, waits for its API, starts
//! it again after a crash and stops it with Millroom.
use super::{keep, Trouble, NO_GLIBC};
use crate::util::lock;
use millroom_masso::link3::{answers, shut_down};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// It answers after some 30 ms. The first start on a slow computer with a virus scanner takes longer.
/// On a Mac it keeps a key in the keychain. When that is locked, macOS asks for the password, and it waits for the answer.
const START: Duration = Duration::from_secs(if cfg!(target_os = "macos") { 120 } else { 30 });
const PAUSES: [u64; 5] = [1, 2, 5, 10, 30];
/// Ran this long: the next crash is a new one.
const SETTLED: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_secs(10);
/// So many looks without an answer: it hangs.
const DEAF: u32 = 6;
const LINES: usize = 40;

#[derive(Clone, PartialEq, Debug)]
pub struct Plan {
    pub program: PathBuf,
    /// Of the program. None: named by the settings of the server, whatever version it is.
    pub sha256: Option<String>,
    pub folder: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Off,
    Starting,
    Running,
    /// Several starts in a row went wrong. It is still tried.
    Failed,
}

struct State {
    want: Option<Plan>,
    phase: Phase,
    trouble: Option<Trouble>,
    /// The person asked for a new try now.
    again: bool,
    began: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// The last lines it wrote, to say why it ended. They are kept in memory only.
    lines: Arc<Mutex<VecDeque<String>>>,
}

pub struct Engine(Arc<Shared>);

impl Default for Engine {
    fn default() -> Engine {
        let state = State { want: None, phase: Phase::Off, trouble: None, again: false, began: false };
        Engine(Arc::new(Shared { state: Mutex::new(state), changed: Condvar::new(), lines: Arc::default() }))
    }
}

impl Engine {
    pub fn now(&self) -> (Phase, Option<Trouble>) {
        let s = lock(&self.0.state);
        (s.phase, s.trouble.clone())
    }

    /// Runs this one from now on. Another one is stopped first.
    pub fn run(&self, plan: Plan) {
        let mut s = lock(&self.0.state);
        if s.want.as_ref() == Some(&plan) {
            s.again = s.phase == Phase::Failed;
        } else {
            (s.want, s.phase, s.trouble) = (Some(plan), Phase::Starting, None);
        }
        if !s.began {
            s.began = true;
            let own = self.0.clone();
            // This thread starts every MASSO Link and lasts as long as Millroom.
            if let Err(e) = std::thread::Builder::new().name("masso-link".into()).spawn(move || own.supervise()) {
                (s.began, s.want, s.phase) = (false, None, Phase::Failed);
                s.trouble = Some(Trouble::new("start", e.to_string()));
            }
        }
        self.0.changed.notify_all();
    }

    /// Returns when it has ended.
    pub fn stop(&self) {
        let mut s = lock(&self.0.state);
        s.want = None;
        self.0.changed.notify_all();
        let until = Instant::now() + Duration::from_secs(14);
        while s.phase != Phase::Off && s.began && Instant::now() < until {
            s = self.0.wait(s, Duration::from_millis(200));
        }
        s.trouble = None;
    }

    /// Waits until it answers, as long as it is on its way.
    pub fn ready(&self, longest: Duration) -> bool {
        let until = Instant::now() + longest;
        let mut s = lock(&self.0.state);
        while s.phase == Phase::Starting && Instant::now() < until {
            s = self.0.wait(s, Duration::from_millis(200));
        }
        s.phase == Phase::Running
    }
}

impl Shared {
    fn wait<'a>(&self, s: MutexGuard<'a, State>, longest: Duration) -> MutexGuard<'a, State> {
        self.changed.wait_timeout(s, longest).unwrap_or_else(|e| e.into_inner()).0
    }

    fn supervise(self: Arc<Shared>) {
        let mut failures = 0;
        loop {
            let plan = {
                let mut s = lock(&self.state);
                loop {
                    if let Some(plan) = s.want.clone() {
                        s.again = false;
                        break plan;
                    }
                    (s.phase, failures) = (Phase::Off, 0);
                    self.changed.notify_all();
                    s = self.wait(s, Duration::from_secs(3600));
                }
            };
            let begun = Instant::now();
            let trouble = match self.start(&plan) {
                Ok(child) => {
                    if !self.set(&plan, Phase::Running, None) {
                        self.end(&plan, child);
                        continue;
                    }
                    eprintln!("millroom · MASSO Link runs · {}", plan.program.display());
                    match self.watch(&plan, child) {
                        Some(trouble) => trouble,
                        None => continue,
                    }
                }
                Err(trouble) => trouble,
            };
            failures = if begun.elapsed() > SETTLED { 1 } else { failures + 1 };
            // A missing or changed file does not get better by itself.
            let hopeless = matches!(trouble.code, "missing" | "changed" | "system");
            eprintln!("millroom · MASSO Link stopped · {}", trouble.text);
            self.set(&plan, if failures > 2 || hopeless { Phase::Failed } else { Phase::Starting }, Some(trouble));
            let until = Instant::now() + Duration::from_secs(PAUSES[(failures as usize - 1).min(PAUSES.len() - 1)]);
            let mut s = lock(&self.state);
            while s.want.as_ref() == Some(&plan) && !s.again && Instant::now() < until {
                s = self.wait(s, until.saturating_duration_since(Instant::now()));
            }
        }
    }

    /// False when something else is wanted by now.
    fn set(&self, plan: &Plan, phase: Phase, trouble: Option<Trouble>) -> bool {
        let mut s = lock(&self.state);
        let same = s.want.as_ref() == Some(plan);
        if same {
            (s.phase, s.trouble) = (phase, trouble);
            self.changed.notify_all();
        }
        same
    }

    fn wanted(&self, plan: &Plan) -> bool {
        lock(&self.state).want.as_ref() == Some(plan)
    }

    /// Starts it and waits for its API. Ok(None): one runs already in this folder, left by a Millroom that was killed
    /// or started by a second one. Only one can run for a folder, and this folder is Millroom's own, so it is used.
    fn start(&self, plan: &Plan) -> Result<Option<Child>, Trouble> {
        let api = plan.folder.join("api.json");
        if answers(&api) {
            return Ok(None);
        }
        if !crate::os::is_program(&plan.program) {
            return Err(Trouble::new("missing", format!("{} is not there", plan.program.display())));
        }
        if let Some(sha256) = &plan.sha256 {
            let raw = std::fs::read(&plan.program).map_err(|e| Trouble::new("missing", millroom_py::os_text(&e)))?;
            if millroom_py::sha256(&raw) != *sha256 {
                return Err(Trouble::new("changed", format!("{} is not the MASSO Link that Millroom knows", plan.program.display())));
            }
        }
        if !plan.folder.is_dir() {
            crate::os::private_dir(&plan.folder, true)
                .map_err(|e| Trouble::new("disk", format!("{} · {}", plan.folder.display(), millroom_py::os_text(&e))))?;
        }
        // The one of a program that was killed names a port that nobody answers at, or somebody else.
        let _ = std::fs::remove_file(&api);
        lock(&self.lines).clear();
        let mut child = keep::start(&plan.program, &plan.folder).map_err(|e| Trouble::new("start", millroom_py::os_text(&e)))?;
        self.listen(child.stdout.take());
        self.listen(child.stderr.take());
        let until = Instant::now() + START;
        loop {
            if api.is_file() && answers(&api) {
                return Ok(Some(child));
            }
            if let Ok(Some(_)) = child.try_wait() {
                std::thread::sleep(Duration::from_millis(100)); // its last words
                return Err(self.why("start"));
            }
            if !self.wanted(plan) || Instant::now() > until {
                let late = Trouble::new(if cfg!(target_os = "macos") { "keychain" } else { "start" }, "MASSO Link did not answer after the start");
                self.end(plan, Some(child));
                return Err(late);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn listen(&self, from: Option<impl Read + Send + 'static>) {
        let Some(from) = from else { return };
        let own = self.lines.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(from).lines().map_while(Result::ok) {
                let mut lines = lock(&own);
                if lines.len() == LINES {
                    lines.pop_front();
                }
                lines.push_back(line);
            }
        });
    }

    fn why(&self, code: &'static str) -> Trouble {
        let lines = lock(&self.lines);
        let said = lines.iter().rev().find(|l| !l.trim().is_empty()).cloned().unwrap_or_default();
        if lines.iter().any(|l| l.contains("GLIBC") || l == NO_GLIBC) {
            return Trouble::new("system", said);
        }
        Trouble::new(code, if said.is_empty() { "MASSO Link ended without saying why".into() } else { said })
    }

    /// Until it ends (Some) or something else is wanted (None).
    fn watch(&self, plan: &Plan, mut child: Option<Child>) -> Option<Trouble> {
        let api = plan.folder.join("api.json");
        let (mut looked, mut deaf) = (Instant::now(), 0);
        loop {
            {
                let s = lock(&self.state);
                if s.want.as_ref() != Some(plan) {
                    drop(s);
                    self.end(plan, child);
                    return None;
                }
                drop(self.wait(s, Duration::from_millis(500)));
            }
            if let Some(Ok(Some(_))) = child.as_mut().map(Child::try_wait) {
                return Some(self.why("ended"));
            }
            // Nobody tells when one ends that this process did not start.
            if looked.elapsed() < if child.is_some() { LOOK } else { Duration::from_secs(2) } {
                continue;
            }
            looked = Instant::now();
            deaf = if answers(&api) { 0 } else { deaf + 1 };
            if deaf >= if child.is_some() { DEAF } else { 2 } {
                self.end(plan, child);
                return Some(Trouble::new("ended", "MASSO Link stopped answering"));
            }
        }
    }

    /// Asks it to end, and makes it end when it does not.
    fn end(&self, plan: &Plan, child: Option<Child>) {
        let asked = shut_down(&plan.folder.join("api.json"));
        let Some(mut child) = child else {
            std::thread::sleep(Duration::from_millis(if asked { 1000 } else { 0 }));
            return;
        };
        let gone = |child: &mut Child, longest: u64| {
            let until = Instant::now() + Duration::from_millis(longest);
            while Instant::now() < until {
                if !matches!(child.try_wait(), Ok(None)) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        if asked && gone(&mut child, 4000) {
            return;
        }
        // Closes the pipe that `keep` waits on.
        drop(child.stdin.take());
        if cfg!(unix) && gone(&mut child, 5000) {
            return;
        }
        crate::os::kill_group(child.id());
        let _ = child.kill();
        let _ = child.wait();
    }
}
