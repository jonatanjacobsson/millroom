//! How this Millroom reaches the machine: over UDP (software v5) or through MASSO Link 3 (V6), which Millroom fetches from
//! MASSO, starts and stops by itself. The choice is the person's, or the server's settings', and never made here: only
//! one program may be connected to the controller.
mod engine;
mod fetch;
#[cfg(unix)]
pub mod keep;
#[cfg(windows)]
mod keep;
mod release;

use crate::app::App;
use crate::util::{lock, mkdirs, read_json, rename, write};
use engine::{Engine, Phase, Plan};
use millroom_masso::link3::Setup;
use millroom_py::{dumps_as, json::INDENT, value, Res};
use release::Release;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const NO_GLIBC: &str = "This Linux cannot run MASSO Link: it needs glibc 2.34 or newer";
/// How often the pages' questions look for the machine when it is not there. MASSO Link itself is on this computer.
const LOOK_AGAIN: Duration = Duration::from_secs(3);

/// What went wrong: a code that the page has words for, and the exact text.
#[derive(Clone, Debug)]
pub struct Trouble {
    pub code: &'static str,
    pub text: String,
}

impl Trouble {
    fn new(code: &'static str, text: impl Into<String>) -> Trouble {
        Trouble { code, text: text.into() }
    }
}

/// MILLROOM_CONTROLLER, for a server whose owner has decided. Then the page cannot change it.
#[derive(Clone, Debug)]
pub enum Setting {
    /// Not set: the choice made in the app counts, and UDP until one is made.
    Open,
    Udp,
    /// A MASSO Link that somebody else starts, by its api.json.
    Outside(PathBuf),
    /// One that Millroom starts.
    Own,
}

pub fn setting() -> Res<Setting> {
    let api = set("MILLROOM_LINK3_API").map(PathBuf::from);
    if api.as_ref().is_some_and(|p| !p.is_absolute()) {
        return value("MILLROOM_LINK3_API must be the full path of MASSO Link's api.json");
    }
    match (set("MILLROOM_CONTROLLER").as_deref(), api) {
        (None, _) => Ok(Setting::Open),
        (Some("udp"), _) => Ok(Setting::Udp),
        (Some("link3"), Some(api)) => Ok(Setting::Outside(api)),
        (Some("link3"), None) => Ok(Setting::Own),
        (Some(other), _) => value(format!("MILLROOM_CONTROLLER must be udp or link3, not {other}")),
    }
}

fn set(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

#[derive(Default, Clone)]
struct Choice {
    v6: Option<bool>,
    /// An installed copy, used where it is.
    program: Option<PathBuf>,
}

#[derive(Default)]
struct Fetching {
    /// Counts the downloads, so that a stopped one that still waits for the network changes nothing.
    turn: u64,
    busy: bool,
    bytes: u64,
    trouble: Option<Trouble>,
}

pub struct Link {
    folder: PathBuf,
    setting: Setting,
    release: Option<Release>,
    choice: Mutex<Choice>,
    engine: Engine,
    fetching: Mutex<Fetching>,
    /// Disconnected by hand, which also leaves the machine to other programs. Until Connect or the next start.
    paused: Mutex<bool>,
    /// One change of the choice at a time.
    changing: Mutex<()>,
}

/// Millroom's folder for MASSO Link: the program, its settings and the choice.
fn folder(root: &Path) -> PathBuf {
    root.join("out/masso-link")
}

/// The api.json of the MASSO Link that Millroom starts.
pub fn own_api(root: &Path) -> PathBuf {
    folder(root).join("settings/api.json")
}

impl Link {
    pub fn new(root: &Path) -> Link {
        let folder = folder(root);
        let kept = read_json(&folder.join("choice.json")).unwrap_or_default();
        let choice = Choice { v6: kept["software"].as_str().map(|s| s == "v6"), program: kept["program"].as_str().map(PathBuf::from) };
        // `serve` and `start` have already refused a wrong setting; the other commands do not use the controller.
        let release = match set("MILLROOM_LINK3_RELEASE") {
            Some(file) => release::read(Path::new(&file)).map_err(|e| eprintln!("millroom · {}", e.text())).ok(),
            None => release::here(),
        };
        Link {
            folder,
            setting: setting().unwrap_or(Setting::Udp),
            release,
            choice: Mutex::new(choice),
            engine: Engine::default(),
            fetching: Mutex::default(),
            paused: Mutex::default(),
            changing: Mutex::default(),
        }
    }

    fn choice(&self) -> Choice {
        lock(&self.choice).clone()
    }

    /// Millroom starts MASSO Link itself.
    fn own(&self) -> bool {
        match self.setting {
            Setting::Own => true,
            Setting::Open => self.choice().v6 == Some(true),
            _ => false,
        }
    }

    /// For the controller session. None: UDP.
    pub fn setup(&self) -> Option<Setup> {
        let mut setup = match &self.setting {
            Setting::Outside(api) => Setup::new(api),
            _ if self.own() => {
                let mut setup = Setup::new(self.folder.join("settings/api.json"));
                setup.auto = Some(LOOK_AGAIN);
                setup
            }
            _ => return None,
        };
        setup.machine = set("MILLROOM_LINK3_MACHINE");
        Some(setup)
    }

    fn fetched(&self, r: &Release) -> PathBuf {
        self.folder.join("program").join(&r.version).join(&r.program)
    }

    /// The program that is to run, when there is one.
    fn plan(&self) -> Option<Plan> {
        let folder = self.folder.join("settings");
        if let Some(program) = set("MILLROOM_LINK3_PROGRAM") {
            return Some(Plan { program: program.into(), sha256: None, folder });
        }
        let r = self.release.as_ref()?;
        let program = match self.choice().program {
            Some(own) => own,
            None => Some(self.fetched(r)).filter(|p| p.is_file())?,
        };
        Some(Plan { program, sha256: Some(r.program_sha256.clone()), folder })
    }

    /// Starts MASSO Link when it is chosen and there. Only the server calls this, never a command or an MCP server.
    pub fn begin(&self) {
        if let Some(plan) = self.plan().filter(|_| self.own()) {
            *lock(&self.paused) = false;
            self.engine.run(plan);
        }
    }

    pub fn stop(&self) {
        self.engine.stop();
    }

    fn pause(&self) {
        *lock(&self.paused) = true;
        self.engine.stop();
    }

    pub fn state(&self) -> Value {
        let own = self.own();
        let choice = self.choice();
        let (fetching, bytes, failed) = {
            let f = lock(&self.fetching);
            (f.busy, f.bytes, f.trouble.clone())
        };
        let plan = self.plan();
        let (phase, trouble) = if !own {
            ("off", None)
        } else if fetching {
            ("fetching", None)
        } else if plan.is_none() {
            (if self.release.is_some() { "none" } else { "unsupported" }, failed)
        } else if *lock(&self.paused) {
            ("paused", None)
        } else {
            let (phase, trouble) = self.engine.now();
            let word = match phase {
                Phase::Off => "paused",
                Phase::Starting => "starting",
                Phase::Running => "running",
                Phase::Failed => "failed",
            };
            (word, trouble)
        };
        let software = match &self.setting {
            Setting::Udp => Some("v5"),
            Setting::Outside(_) | Setting::Own => Some("v6"),
            Setting::Open => choice.v6.map(|v6| if v6 { "v6" } else { "v5" }),
        };
        let size = self.release.as_ref().map_or(0, |r| r.size);
        json!({
            "software": software,
            // The settings of the server have decided.
            "fixed": !matches!(self.setting, Setting::Open),
            "own": own,
            "phase": phase,
            "trouble": trouble.map(|t| json!({"code": t.code, "text": t.text})),
            "percent": (fetching && size > 0).then(|| bytes * 100 / size),
            "offer": self.release.as_ref().map(release::offer),
            "program": plan.map(|p| p.program),
            "installed": if own && phase == "none" { installed() } else { None },
            "system": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        })
    }

    fn keep(&self, choice: Choice) -> Res<()> {
        mkdirs(&self.folder)?;
        let (new, file) = (self.folder.join("choice.new"), self.folder.join("choice.json"));
        let software = choice.v6.map(|v6| if v6 { "v6" } else { "v5" });
        write(&new, dumps_as(&json!({"software": software, "program": choice.program}), INDENT))?;
        rename(&new, &file)?;
        *lock(&self.choice) = choice;
        Ok(())
    }

    fn open(&self) -> Res<()> {
        match self.setting {
            Setting::Open => Ok(()),
            _ => value("The settings of this server decide how the machine is reached: MILLROOM_CONTROLLER"),
        }
    }

    /// Fetches, checks and unpacks in the background, and then starts it.
    fn fetch(self: &Arc<Self>) -> Res<()> {
        let Some(release) = self.release.clone() else {
            return value(format!("MASSO has no MASSO Link for this system: {} {}", std::env::consts::OS, std::env::consts::ARCH));
        };
        let turn = {
            let mut f = lock(&self.fetching);
            if f.busy {
                return Ok(());
            }
            (f.turn, f.busy, f.bytes, f.trouble) = (f.turn + 1, true, 0, None);
            f.turn
        };
        let own = self.clone();
        let started = std::thread::Builder::new().name("masso-link-fetch".into()).spawn(move || {
            let done = own.fetch_now(&release, turn);
            let current = {
                let mut f = lock(&own.fetching);
                let current = f.turn == turn;
                if current {
                    (f.busy, f.trouble) = (false, done.err());
                }
                current && f.trouble.is_none()
            };
            if current {
                own.begin();
            }
        });
        if let Err(e) = started {
            *lock(&self.fetching) = Fetching { turn, trouble: Some(Trouble::new("start", e.to_string())), ..Default::default() };
        }
        Ok(())
    }

    fn fetch_now(&self, release: &Release, turn: u64) -> Result<(), Trouble> {
        let told = |bytes| {
            let mut f = lock(&self.fetching);
            if f.turn == turn {
                f.bytes = bytes;
            }
            f.turn == turn
        };
        let raw = fetch::download(release, &told)?;
        let place = self.folder.join("program");
        let new = place.join(format!("{}.new{}", release.version, std::process::id()));
        let there = place.join(&release.version);
        let done = fetch::unpack(release, &raw, &new).and_then(|()| {
            // One that is there already was broken, else nobody would have asked for a new one.
            if there.exists() {
                self.engine.stop();
                std::fs::remove_dir_all(&there).map_err(|e| Trouble::new("disk", millroom_py::os_text(&e)))?;
            }
            std::fs::rename(&new, &there).map_err(|e| Trouble::new("disk", millroom_py::os_text(&e)))
        });
        if done.is_err() {
            let _ = std::fs::remove_dir_all(&new);
        }
        done
    }

    fn cancel(&self) {
        let mut f = lock(&self.fetching);
        (f.turn, f.busy, f.bytes) = (f.turn + 1, false, 0);
    }

    /// An installed copy, by its program, its folder or the Mac app. It must be the version that Millroom knows: the page
    /// has no login, so it must not be able to start any program.
    fn installed_at(&self, given: &str) -> Res<PathBuf> {
        let Some(r) = &self.release else { return value("Millroom knows no MASSO Link for this system") };
        let given = PathBuf::from(given.trim().trim_matches('"'));
        if !given.is_absolute() {
            return value("Give the full path of the folder with MASSO Link");
        }
        let folder = if given.is_file() { given.parent().unwrap_or(&given).to_path_buf() } else { given };
        let Some(program) = inside(&folder) else {
            return value(format!("There is no {PROGRAM} in {}", folder.display()));
        };
        if millroom_py::sha256(&crate::util::read(&program)?) != r.program_sha256 {
            return value(format!("{} is another version than MASSO Link {}, which Millroom knows. Let Millroom fetch it instead", program.display(), r.version));
        }
        Ok(program)
    }
}

#[cfg(windows)]
const PROGRAM: &str = "masso-link.exe";
#[cfg(not(windows))]
const PROGRAM: &str = "masso-link";

/// The program without a window, in the folder of an installed copy.
fn inside(folder: &Path) -> Option<PathBuf> {
    ["", "Contents/MacOS", "MASSO Link.app/Contents/MacOS"].iter().map(|sub| folder.join(sub).join(PROGRAM)).find(|p| p.is_file())
}

/// A copy in one of the places where people put it. MASSO has no installer that could tell.
fn installed() -> Option<PathBuf> {
    let home = crate::os::home_folder().unwrap_or_default();
    let mut places: Vec<PathBuf> = ["", "Downloads", "Desktop", "Documents", "Applications"].iter().map(|sub| home.join(sub)).collect();
    places.extend(["/Applications", "/opt", "C:\\", "C:\\Program Files"].map(PathBuf::from));
    let names = ["MASSO Link.app", "MASSO Link", "MASSO-Link-3.00-Windows", "MASSO-Link-3.00-Linux-x64", "masso-link"];
    places.iter().filter(|p| p.is_absolute()).flat_map(|p| names.iter().map(|n| p.join(n))).find_map(|p| inside(&p).map(|_| p))
}

impl App {
    /// `/api/link` and below it.
    pub fn link_route(&self, route: &str, data: Option<&Value>) -> Res<Value> {
        let link = &self.link;
        let word = |key: &str| data.and_then(|d| d[key].as_str()).map(str::trim).filter(|s| !s.is_empty());
        let rest = route.strip_prefix("/api/link").unwrap_or("");
        if data.is_some() {
            // Fetching goes on beside this, and is stopped by it.
            let _one = lock(&link.changing);
            match rest {
                "/choose" => {
                    link.open()?;
                    let v6 = match word("software") {
                        Some("v5") => false,
                        Some("v6") => true,
                        _ => return value("software must be v5 or v6"),
                    };
                    if link.choice().v6 != Some(v6) {
                        if !v6 {
                            link.cancel();
                            link.stop();
                        }
                        link.keep(Choice { v6: Some(v6), ..link.choice() })?;
                        self.controller.use_link3(link.setup());
                    }
                    link.begin();
                }
                _ if !link.own() => return value("Choose software V6 first. Then Millroom runs MASSO Link"),
                "/fetch" => {
                    if link.choice().program.is_some() {
                        link.stop();
                        link.keep(Choice { program: None, ..link.choice() })?;
                    }
                    if data.is_some_and(|d| d["again"] == true) || link.plan().is_none() {
                        link.fetch()?;
                    } else {
                        link.begin();
                    }
                }
                "/cancel" => link.cancel(),
                "/use" => {
                    let program = link.installed_at(word("path").ok_or("Give the folder with MASSO Link")?)?;
                    link.cancel();
                    link.keep(Choice { program: Some(program), ..link.choice() })?;
                    link.begin();
                }
                "/start" => link.begin(),
                "/machine" => return self.link_machine(word("host"), word("name"), data.and_then(|d| d["code"].as_str())),
                _ => return value("Unknown link route"),
            }
        } else if !rest.is_empty() {
            return value("Unknown link route");
        }
        Ok(link.state())
    }

    /// Gives MASSO Link the address and the access code. The code goes there and is kept nowhere here.
    fn link_machine(&self, host: Option<&str>, name: Option<&str>, code: Option<&str>) -> Res<Value> {
        let ip = host.ok_or("Type the address of the machine first")?;
        let ip = ip.parse().map_err(|_| "The address must be four numbers with dots between, such as 192.168.1.50")?;
        let code = code.filter(|c| !c.is_empty()).ok_or("Type the access code first")?;
        self.link.begin();
        if !self.link.engine.ready(Duration::from_secs(15)) {
            return value("MASSO Link is not running yet. Try again in a moment");
        }
        let made = millroom_masso::link3::add_machine(own_api(&self.root), ip, name, code, true)?;
        // The reason, when it has no contact, is in the state of the session.
        let _ = self.controller.connect(None);
        Ok(json!({"machine": made, "session": self.controller.snapshot()}))
    }

    /// Disconnect frees the machine for other programs, so a MASSO Link of Millroom's own ends with it.
    pub fn before_controller(&self, route: &str, data: Option<&Value>) {
        if data.is_none() || !self.link.own() {
            return;
        }
        match route {
            "/api/controller/disconnect" => self.link.pause(),
            "/api/controller/connect" => {
                self.link.begin();
                self.link.engine.ready(Duration::from_secs(15));
            }
            _ => {}
        }
    }
}
