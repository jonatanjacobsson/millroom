//! `millroom`: the server, the MCP server, the hooks and the command line tools in one binary.
use millroom_py::{dumps_as, json, loads, repr, str, value, Res};
use millroom_server::app::{find_root, App};
use millroom_server::http::{RemoteMcp, Server};
use millroom_server::util::{mkdirs, read, read_json, write};
use millroom_server::{cad, job_hook, lua, mcp, model_loop};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

const USAGE: &str = "\
millroom [--root FOLDER] COMMAND

  serve [--port 8765] [--bind 127.0.0.1] [--allow-host NAME]...   the page and its API
  mcp [--list | --call NAME [JSON | @FILE]]                       MCP server on stdin and stdout
  review                                                          job JSON on stdin, reviewed job on stdout
  mill draft|review FILE --out FOLDER [--profile FILE]            draft or review one program
  job-hook --nc FILE and/or --job JOB.json [--out FOLDER] [--profile FILE]
  agent-hook                                                      hook JSON of an agent on stdin
  along-y --nc FILE --out NEW_FILE                                a program for a bar along X, turned for the box in the table
  playbook [JOB.json] [--profile FILE] [--out FOLDER]
  cad detect
  lua-check FILE [--api 1.0|2.0] | --events                       1.0 is v5 software, 2.0 is V6
  link3 add --ip ADDRESS [--name NAME]                            give MASSO Link 3 the machine; asks for its access code
  evidence                                                        recorded F7 and F8 values
  render-tests [--case NAME]...
  model-status NAME
  model_plan MODEL.stl|.step [--stock X0 Y0 Z0 X1 Y1 Z1] [--answers FILE] ...   plan a job, --help for all
  model_loop run|resume PLAN.json [--out FOLDER] [--threads 4] [--rounds 8] [--coarse] [--setup ID]
  model_loop coarse PLAN.json COARSE.stl [--setup ID] | stop NAME [--out FOLDER]
  make test_plate|track_fit|beyblade|diplomat_job|diplomat_slit|diplomat_split|diplomat_plan --out FOLDER [option]...
                                                                  the programs of one of the workshop's own jobs
  core review|stock|rotary|carve|clearance|validate               one request on stdin (also without `core`)
  version

Nothing here authorizes machining.";

struct Args {
    rest: Vec<String>,
}

impl Args {
    /// `--name VALUE` or `--name=VALUE`, removed from the list.
    fn option(&mut self, name: &str) -> Res<Option<String>> {
        let with = format!("{name}=");
        if let Some(i) = self.rest.iter().position(|a| a.starts_with(&with)) {
            return Ok(Some(self.rest.remove(i)[with.len()..].to_string()));
        }
        let Some(i) = self.rest.iter().position(|a| a == name) else { return Ok(None) };
        self.rest.remove(i);
        if i < self.rest.len() { Ok(Some(self.rest.remove(i))) } else { value(format!("{name} needs a value")) }
    }

    fn path(&mut self, name: &str) -> Res<Option<PathBuf>> {
        Ok(self.option(name)?.map(PathBuf::from))
    }

    fn next(&mut self) -> Option<String> {
        (!self.rest.is_empty()).then(|| self.rest.remove(0))
    }

    fn end(&self) -> Res<()> {
        match self.rest.first() {
            None => Ok(()),
            Some(a) => value(format!("Unknown argument {a}")),
        }
    }
}

fn stdin() -> Res<Vec<u8>> {
    let mut raw = Vec::new();
    std::io::stdin().read_to_end(&mut raw).map_err(|e| millroom_py::PyError::from(e.to_string()))?;
    Ok(raw)
}

fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}").and_then(|_| out.flush());
}

fn exit(report: &Value) -> ExitCode {
    ExitCode::from(if job_hook::blocked(report) { 2 } else { 0 })
}

/// Runs `end` and leaves when the process is asked to stop. Call before any other thread starts.
fn on_stop(end: impl FnOnce() + Send + 'static) {
    // SAFETY: the set is plain data filled by sigemptyset; the mask is inherited by later threads, so only the
    // waiting thread sees the signals. std resets the mask of child processes.
    let set = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    };
    std::thread::spawn(move || {
        let mut signal = 0;
        // SAFETY: waits for one of the blocked signals.
        unsafe { libc::sigwait(&set, &mut signal) };
        end();
        std::process::exit(0);
    });
}

/// The access code from the terminal without showing it, or from a pipe. It is not an argument: those are visible to
/// every user of the computer and stay in the history of the shell.
fn access_code() -> Res<String> {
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
    if hidden.is_some() {
        eprint!("Access code from F1 > Network on the machine (not shown): ");
    }
    let mut line = String::new();
    let got = std::io::stdin().read_line(&mut line);
    if let Some(old) = hidden {
        // SAFETY: as above; puts back what was there.
        unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &old) };
        eprintln!();
    }
    got.map_err(|e| e.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

/// MASSO Link's own command line cannot add a machine, and a server has no window to do it in.
fn link3(mut args: Args) -> Res<ExitCode> {
    if args.next().as_deref() != Some("add") {
        return value("link3 add --ip ADDRESS [--name NAME]");
    }
    let ip = args.option("--ip")?.ok_or("link3 add needs --ip")?.parse().map_err(|_| "--ip must be an IPv4 address")?;
    let name = args.option("--name")?;
    args.end()?;
    let api = std::env::var("MILLROOM_LINK3_API").ok().filter(|p| !p.is_empty());
    let api = api.ok_or("Set MILLROOM_LINK3_API to the full path of MASSO Link's api.json")?;
    let made = millroom_masso::link3::add_machine(api.into(), ip, name.as_deref(), &access_code()?)?;
    print(&dumps_as(&made, json::INDENT));
    Ok(ExitCode::from(u8::from(made["connection"] != "connected")))
}

fn serve(root: PathBuf, mut args: Args) -> Res<ExitCode> {
    let port: u16 = match args.option("--port")? {
        Some(p) => p.parse().map_err(|_| "--port must be a number from 0 to 65535")?,
        None => 8765,
    };
    let bind = args.option("--bind")?.unwrap_or_else(|| "127.0.0.1".into());
    let mut names = Vec::new();
    while let Some(name) = args.option("--allow-host")? {
        names.push(name);
    }
    args.end()?;
    if std::env::var("MILLROOM_ENGINE").is_ok_and(|e| !e.is_empty() && e != "rust") {
        return value("MILLROOM_ENGINE=python is only in the Python backend. This server calculates with its Rust core");
    }
    if let Some(setup) = millroom_server::app::link3_setup()? {
        eprintln!("millroom · the controller is asked through MASSO Link 3 · {}", setup.api.display());
    }
    mkdirs(&root.join("out"))?;
    let local = matches!(bind.as_str(), "127.0.0.1" | "localhost" | "::1");
    // The open port of a local copy never takes the controller link.
    let app = Arc::new(App::new(root, !local));
    let own = app.clone();
    on_stop(move || own.validate.stop());
    if !local {
        let own = app.clone();
        std::thread::spawn(move || own.keep_watching());
    }
    let listener = std::net::TcpListener::bind((bind.as_str(), port))
        .map_err(|e| format!("{bind}:{port} is not available · {}", millroom_py::os_text(&e)))?;
    let port = listener.local_addr().map_or(port, |a| a.port());
    let mut allowed = vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !local {
        allowed.push(format!("{bind}:{port}"));
    }
    allowed.extend(names.into_iter().map(|n| if n.contains(':') { n } else { format!("{n}:{port}") }));
    eprintln!("millroom · http://{bind}:{port}/ · {}", app.root.display());
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let public = set("MILLROOM_PUBLIC_HOST");
    let mcp = match set("MILLROOM_MCP_TOKEN") {
        Some(token) => {
            let own = format!("http://{bind}:{port}");
            let shown = public.as_ref().map_or_else(|| own.clone(), |h| format!("https://{h}"));
            Some(RemoteMcp::new(mcp::Mcp::hosted(app.clone(), own, shown), &token)?)
        }
        None => None,
    };
    Arc::new(Server { app, allowed, public, mcp }).run(listener);
    Ok(ExitCode::SUCCESS)
}

fn mcp_command(root: PathBuf, mut args: Args) -> Res<ExitCode> {
    match args.next().as_deref() {
        Some("--list" | "list") => {
            let names: Vec<&Value> = mcp::TOOLS.as_array().into_iter().flatten().map(|t| &t["name"]).collect();
            print(&dumps_as(&json!({"tools": names}), json::INDENT));
        }
        Some("--call" | "call") => {
            let name = args.next().ok_or("--call needs a tool name")?;
            let given = mcp::arguments(args.next().as_deref())?;
            let answer = mcp::Mcp::new(Arc::new(App::new(root, false))).call(&name, &given)?;
            print(&dumps_as(&mcp::slim(answer), json::INDENT));
        }
        Some(other) => return value(format!("Unknown argument {other}")),
        None => {
            let own = Arc::new(mcp::Mcp::new(Arc::new(App::new(root, false))));
            let ended = own.clone();
            on_stop(move || ended.stop());
            let done = own.serve(&mut std::io::stdin().lock(), &mut std::io::stdout().lock());
            own.stop();
            done.map_err(|e| e.to_string())?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn mill(app: &App, mut args: Args) -> Res<ExitCode> {
    let profile = args.path("--profile")?.unwrap_or_else(|| app.profile_path());
    let out = args.path("--out")?.ok_or("--out is required")?;
    let (action, file) = (args.next().unwrap_or_default(), args.next().ok_or("mill draft|review FILE --out FOLDER")?);
    args.end()?;
    let file = PathBuf::from(file);
    let raw = read(&file)?;
    let fresh = |out: &Path| {
        if out.exists() { value(format!("[Errno 17] File exists: '{}'", out.display())) } else { mkdirs(out) }
    };
    let report = match action.as_str() {
        "draft" => {
            let job = loads(&raw)?;
            let source = millroom_draft::program_from(&job)?;
            fresh(&out)?;
            let hooked = app.post_create_review(
                source.as_bytes(),
                &out,
                Some(&job),
                Some(&profile),
                job_hook::DRAFT_NAME,
                false,
            )?;
            let mut report = hooked["mill_review"]["report"].clone();
            report["sha256"] = hooked["sha256"].clone();
            report["status"] = hooked["status"].clone();
            write(&out.join("review.json"), dumps_as(&report, json::INDENT_SORTED))?;
            let moves = report["moves"].as_array().map_or(&[][..], Vec::as_slice);
            write(&out.join("preview.svg"), millroom_draft::svg(moves))?;
            report
        }
        "review" => {
            fresh(&out)?;
            app.mill_review_file(&raw, &file, &profile, &out)?
        }
        _ => return value("mill draft or mill review"),
    };
    print(&job_hook::summary_line(&report));
    Ok(exit(&report))
}

fn hook(app: &App, mut args: Args) -> Res<ExitCode> {
    let (nc, job) = (args.path("--nc")?, args.path("--job")?);
    let (profile, out) = (args.path("--profile")?, args.path("--out")?);
    args.end()?;
    if nc.is_none() && job.is_none() {
        return value("Provide --nc FILE and/or --job JOB.json");
    }
    let folder = match out {
        Some(out) => {
            if std::fs::read_dir(&out).is_ok_and(|mut d| d.next().is_some()) {
                return value("Use a fresh --out directory");
            }
            out
        }
        None => app.unique_hook_out("review")?,
    };
    let job = job.map(|p| read_json(&p)).transpose()?.map(|j| job_hook::normalize_job(&j).unwrap_or_default());
    let raw = match (nc, &job) {
        (Some(nc), _) => read(&nc)?,
        (None, job) => millroom_draft::program_from(job.as_ref().unwrap_or(&Value::Null))?.into_bytes(),
    };
    let result =
        app.post_create_review(&raw, &folder, job.as_ref(), profile.as_deref(), job_hook::DRAFT_NAME, false)?;
    print(&format!("{} {} {}", str(&result["status"]), str(&result["sha256"]), repr(&result["missing"])));
    Ok(exit(&result))
}

fn playbook(app: &App, mut args: Args) -> Res<ExitCode> {
    let profile = args.path("--profile")?.unwrap_or_else(|| app.profile_path());
    let out = args.path("--out")?;
    let job = args.next().map_or_else(|| app.root.join("examples/setup.json"), PathBuf::from);
    args.end()?;
    let book = app.playbook_request(Some(&read_json(&job)?), Some(&read_json(&profile)?))?;
    let text = millroom_playbook::render_text(&book);
    if let Some(out) = out {
        if out.exists() {
            return value(format!("[Errno 17] File exists: '{}'", out.display()));
        }
        mkdirs(&out)?;
        write(&out.join("playbook.json"), dumps_as(&book, json::INDENT))?;
        write(&out.join("playbook.txt"), &text)?;
        write(&out.join("source.nc.draft.txt"), str(&book["source"]))?;
    }
    print(text.trim_end_matches('\n'));
    Ok(exit(&book))
}

/// Writes the programs of one of the workshop's own jobs. Nothing is overwritten, and no program is reviewed here.
fn make(mut args: Args) -> Res<ExitCode> {
    let out = args.path("--out")?.ok_or("--out FOLDER is required")?;
    let name = args.next().unwrap_or_default().replace('-', "_");
    let (files, summary) = match name.as_str() {
        "test_plate" | "track_fit" => millroom_job_plates::make_with_summary(&name, &args.rest)?,
        "beyblade" => millroom_job_tops::make_with_summary(&name, &args.rest)?,
        n if n.starts_with("diplomat_") => millroom_job_diplomat::make_with_summary(&name, &args.rest)?,
        _ => return value("make test_plate, track_fit, beyblade, diplomat_job, diplomat_slit, diplomat_split or diplomat_plan"),
    };
    if let Some((there, _)) = files.iter().find(|(file, _)| out.join(file).exists()) {
        return value(format!("{} exists already. Use a fresh --out folder", out.join(there).display()));
    }
    mkdirs(&out)?;
    for (file, bytes) in &files {
        write(&out.join(file), bytes)?;
    }
    summary.iter().for_each(|line| print(line));
    Ok(ExitCode::SUCCESS)
}

/// The commands of `millroom-core`: JSON on stdin, JSON on stdout, `{"error": ...}` and exit code 1 on failure.
fn core(command: &str) -> ExitCode {
    let mut out = std::io::BufWriter::with_capacity(1 << 20, std::io::stdout().lock());
    let done = stdin().map_err(|e| e.text()).and_then(|raw| {
        let text = String::from_utf8(raw).map_err(|e| e.to_string())?;
        if matches!(command, "stock" | "rotary") {
            return millroom_stock::run_to(command, &text, &mut out);
        }
        let request: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        drop(text);
        let answer = match command {
            "review" => return millroom_review::review_to(&request, &mut out),
            "carve" => millroom_carve::carve(&request)?,
            "clearance" => millroom_clearance::clearance(&request)?,
            _ => millroom_validate::validate(&request)?,
        };
        serde_json::to_writer(&mut out, &answer).map_err(|e| e.to_string())
    });
    let code = match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = serde_json::to_writer(&mut out, &json!({"error": e}));
            ExitCode::FAILURE
        }
    };
    if out.flush().is_err() { ExitCode::FAILURE } else { code }
}

fn run() -> Res<ExitCode> {
    let mut args = Args { rest: std::env::args().skip(1).collect() };
    let given = if args.rest.first().is_some_and(|a| a.starts_with("--root")) { args.path("--root")? } else { None };
    let command = args.next().unwrap_or_default();
    match command.as_str() {
        "" | "help" | "--help" | "-h" => {
            print(USAGE);
            return Ok(ExitCode::SUCCESS);
        }
        "version" => {
            print(&millroom_server::version().to_string());
            return Ok(ExitCode::SUCCESS);
        }
        "review" if args.rest.is_empty() => {}
        "core" => match args.next().as_deref() {
            Some(c @ ("review" | "stock" | "rotary" | "carve" | "clearance" | "validate")) => return Ok(core(c)),
            _ => return value("core review|stock|rotary|carve|clearance|validate"),
        },
        "stock" | "rotary" | "carve" | "clearance" | "validate" => return Ok(core(&command)),
        "make" => return make(args),
        "lua-check" => {
            let file = args.next().ok_or("lua-check FILE or --events")?;
            if file == "--events" {
                print(&dumps_as(&lua::events_json(), json::INDENT));
                return Ok(ExitCode::SUCCESS);
            }
            let api = args.option("--api")?;
            args.end()?;
            // Without the project the check still works; it then knows no software version.
            let profile = find_root(given).ok().and_then(|r| read_json(&r.join("machine.json")).ok()).unwrap_or_default();
            let report = lua::check(&millroom_server::util::read_text(Path::new(&file))?, api.as_deref(), &profile)?;
            print(&dumps_as(&report, json::INDENT));
            return Ok(ExitCode::from(if report["syntax"] == true { 0 } else { 2 }));
        }
        "link3" => return link3(args),
        _ => {}
    }
    let root = find_root(given)?;
    match command.as_str() {
        "serve" => return serve(root, args),
        "mcp" => return mcp_command(root, args),
        // `model_status` finds a running loop by the text model_loop in its command line.
        "model_loop" | "model-loop" => return model_loop::main(Arc::new(App::new(root, false)), args.rest),
        "model_plan" | "model-plan" => {
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
            let ctx = millroom_model::plan::Context { root: &root, step: &cad::read_step, threads };
            let (code, text) = millroom_model::plan::main(&args.rest, &ctx)?;
            if !text.is_empty() {
                print(text.trim_end_matches('\n'));
            }
            return Ok(ExitCode::from(code as u8));
        }
        _ => {}
    }
    let app = App::new(root, false);
    match command.as_str() {
        "review" => {
            print(&dumps_as(&app.review_job(&loads(&stdin()?)?)?, json::INDENT));
            Ok(ExitCode::SUCCESS)
        }
        "mill" => mill(&app, args),
        "along-y" => {
            // a program for a bar along X, as the machine runs it with the bar in the box (docs/workshop.md)
            let (Some(from), Some(to)) = (args.path("--nc")?, args.path("--out")?) else {
                return value("along-y --nc FILE --out NEW_FILE");
            };
            if to.exists() {
                return value(format!("{} already exists", to.display()));
            }
            write(&to, &millroom_server::sunk::along_y(&millroom_server::util::read_text(&from)?)?)?;
            Ok(ExitCode::SUCCESS)
        }
        "job-hook" => hook(&app, args),
        "agent-hook" => {
            let input = String::from_utf8_lossy(&stdin()?).into_owned();
            print(&dumps_as(&app.agent_hook(&input)?, json::INDENT));
            Ok(ExitCode::SUCCESS)
        }
        "playbook" => playbook(&app, args),
        "cad" => {
            print(&dumps_as(&app.detect(), json::INDENT));
            Ok(ExitCode::SUCCESS)
        }
        "evidence" => {
            print(&dumps_as(&app.evidence(None)?, json::INDENT));
            Ok(ExitCode::SUCCESS)
        }
        "render-tests" => {
            let mut cases = Vec::new();
            while let Some(case) = args.option("--case")? {
                cases.push(case);
            }
            args.end()?;
            let names = (!cases.is_empty()).then(|| Value::from(cases));
            let summary = app.render_suite(names.as_ref())?;
            print(&dumps_as(&summary, json::INDENT));
            Ok(ExitCode::from(summary["failed"].as_array().is_some_and(|f| !f.is_empty()) as u8))
        }
        "model-status" => {
            let name = args.next().ok_or("model-status NAME")?;
            print(&dumps_as(&app.model_status(&json!({"id": name}))?, json::INDENT));
            Ok(ExitCode::SUCCESS)
        }
        _ => value(format!("Unknown command {command}\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    run().unwrap_or_else(|e| {
        eprintln!("millroom · {}", e.text());
        ExitCode::FAILURE
    })
}
