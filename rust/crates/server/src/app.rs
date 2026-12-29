//! What Python keeps in module globals.
use crate::util::{read_json, read_text};
use crate::{live::Live, mcp_feed::Feed, stock::RotaryCache, validate_service::Service};
use millroom_masso::Controller;
use millroom_model::machine;
use millroom_py::{value, Res};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The address of the machine of whoever runs a downloaded copy.
pub const CONTROLLER_AT: &str = "out/controller-at";

pub struct App {
    pub root: PathBuf,
    pub live: Live,
    pub feed: Feed,
    pub validate: Service,
    pub controller: Controller,
    pub rotary: Mutex<RotaryCache>,
    pub replay: Mutex<Option<(String, Arc<Value>)>>,
    pub series_lock: Mutex<()>,
    pub picture_lock: Mutex<()>,
    pub feeds: Mutex<crate::series::FeedCache>,
    /// One plan at a time, and its jobs while they are checked.
    pub plan_lock: Mutex<()>,
    pub planned: Mutex<crate::plan::Planned>,
    pub runs: crate::runs::Runs,
    /// Pages that are open now: each keeps one stream (http.rs).
    pub pages: std::sync::atomic::AtomicUsize,
    /// Started by the user of this computer, not a server for others: it may add itself to their AI programs.
    pub on_this_computer: std::sync::atomic::AtomicBool,
    /// Brings the app's own window to the front, where there is one.
    pub front: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl App {
    /// `auto`: connect to the controller while a page asks for its status. Only for the LAN server.
    pub fn new(root: PathBuf, auto: bool) -> App {
        let store = std::env::var_os("MILLROOM_VALIDATE_DIR")
            .filter(|p| !p.is_empty())
            .map_or_else(|| root.join("out/validate"), PathBuf::from);
        let mut link = millroom_masso::Config::new(root.join("out/controller"));
        link.auto = auto;
        if machine::is_installed(&root) {
            // Another workshop's address must not be asked. Known from the first time the user connected.
            link.host = read_text(&root.join(CONTROLLER_AT)).unwrap_or_default().trim().to_string();
        }
        // `serve` has already refused a wrong setting; the other commands do not use the controller.
        link.link3 = link3_setup().ok().flatten();
        App {
            controller: Controller::new(link),
            root,
            live: Live::default(),
            feed: Feed::default(),
            validate: Service::new(store),
            rotary: Mutex::default(),
            replay: Mutex::default(),
            series_lock: Mutex::default(),
            picture_lock: Mutex::default(),
            feeds: Mutex::default(),
            plan_lock: Mutex::default(),
            planned: Mutex::default(),
            runs: Default::default(),
            pages: Default::default(),
            on_this_computer: Default::default(),
            front: Mutex::default(),
        }
    }

    pub fn profile(&self) -> Res<Value> {
        let mut profile = read_json(&self.profile_path())?;
        profile.as_object_mut().map(|p| p.remove("setup"));
        Ok(profile)
    }

    /// `/api/front`: the program was started again. False: there is no window to show.
    pub fn show_window(&self) -> Value {
        let front = crate::util::lock(&self.front);
        if let Some(show) = front.as_ref() {
            show();
        }
        json!({"shown": front.is_some()})
    }

    /// `/api/machine`: what the start guide knows, and what it stores.
    pub fn machine(&self, data: Option<&Value>) -> Res<Value> {
        if let Some(data) = data {
            let file = self.root.join(machine::OWN);
            if data["forget"] == true {
                if file.is_file() {
                    std::fs::remove_file(&file).map_err(|e| millroom_py::os_error(&e, &file))?;
                }
            } else {
                let own = machine::from_guide(data)?;
                let new = self.root.join("out/my-machine.new");
                crate::util::mkdirs(&self.root.join("out"))?;
                crate::util::write(&new, millroom_py::dumps_as(&own, millroom_py::json::INDENT))?;
                crate::util::rename(&new, &file)?;
            }
        }
        Ok(json!({
            "app": "millroom", "version": env!("CARGO_PKG_VERSION"), "setup": machine::setup(&self.root),
            "installed": machine::is_installed(&self.root), "root": self.root,
        }))
    }

    pub fn json(&self, path: &str) -> Res<Value> {
        read_json(&self.root.join(path))
    }

    pub fn text(&self, path: &str) -> Res<String> {
        read_text(&self.root.join(path))
    }
}

/// MILLROOM_CONTROLLER: `udp`, also when it is not set, or `link3` for MASSO Link 3 on this computer. It is never
/// guessed: only one program may be connected to the controller.
pub fn link3_setup() -> Res<Option<millroom_masso::link3::Setup>> {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    match set("MILLROOM_CONTROLLER").as_deref() {
        None | Some("udp") => Ok(None),
        Some("link3") => {
            let Some(api) = set("MILLROOM_LINK3_API").map(PathBuf::from).filter(|p| p.is_absolute()) else {
                return value("MILLROOM_CONTROLLER=link3 needs MILLROOM_LINK3_API, the full path of MASSO Link's api.json");
            };
            let mut setup = millroom_masso::link3::Setup::new(api);
            setup.machine = set("MILLROOM_LINK3_MACHINE");
            Ok(Some(setup))
        }
        Some(other) => value(format!("MILLROOM_CONTROLLER must be udp or link3, not {other}")),
    }
}

/// The packed files of a program that carries them. Otherwise `--root`, MILLROOM_ROOT, the project the binary was built in, or the current folder.
pub fn find_root(given: Option<PathBuf>) -> Result<PathBuf, String> {
    let is_root = |p: &PathBuf| p.join("machine.json").is_file() && p.join("web").is_dir();
    if let Some(p) = given.or_else(|| std::env::var_os("MILLROOM_ROOT").filter(|p| !p.is_empty()).map(PathBuf::from)) {
        let full = p.canonicalize().map_err(|e| format!("{}: {e}", p.display()))?;
        return if is_root(&full) { Ok(full) } else { Err(format!("{} is not a Millroom folder", full.display())) };
    }
    if crate::bundle::is_bundled() {
        return crate::bundle::home().map_err(|e| e.text());
    }
    let exe = std::env::current_exe().and_then(|p| p.canonicalize()).ok();
    let from_exe = exe.iter().flat_map(|p| p.ancestors()).map(PathBuf::from).find(is_root);
    from_exe
        .or_else(|| std::env::current_dir().ok().filter(is_root))
        .ok_or_else(|| "Millroom folder not found. Use --root or MILLROOM_ROOT".into())
}
