//! Replays requests against this server and compares with what the Python server answered.
//! The recording is from 2026-12-23. tests/test_answers.py replays the same steps and can record them again.
use flate2::read::GzDecoder;
use millroom_server::app::App;
use millroom_server::http::{RemoteMcp, Server};
use millroom_server::mcp::Mcp;
use regex::Regex;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

const HOST: &str = "127.0.0.1:8765";
const TOKEN: &str = "a-token-of-the-tests-0123456789abcdef";

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Project {
        let root = std::env::temp_dir().join(format!("millroom-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("out")).unwrap();
        Project(root.canonicalize().unwrap())
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Serves on a free loopback port, but expects the host name of the recording.
    fn serve(&self) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = Arc::new(App::new(self.0.clone(), false));
        let own = format!("127.0.0.1:{port}");
        let hosted = Mcp::hosted(app.clone(), format!("http://{own}"), "https://mill.example.com".into());
        let mcp = Some(RemoteMcp::new(hosted, TOKEN).unwrap());
        let allowed = vec![HOST.to_string(), "localhost:8765".into(), own];
        std::thread::spawn(move || Arc::new(Server { app, allowed, public: Some("mill.example.com".into()), mcp }).run(listener));
        port
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Answer {
    status: u64,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn ask(port: u16, method: &str, path: &str, headers: &[(String, String)], body: Option<&str>) -> Answer {
    let has = |name: &str| headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));
    let mut head = format!("{method} {path} HTTP/1.1\r\n");
    if !has("Host") {
        head += &format!("Host: {HOST}\r\n");
    }
    if let Some(body) = body.filter(|_| !has("Content-Length")) {
        head += &format!("Content-Length: {}\r\n", body.len());
    }
    for (k, v) in headers {
        head += &format!("{k}: {v}\r\n");
    }
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all((head + "\r\n" + body.unwrap_or("")).as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("a header block");
    let text = String::from_utf8(raw[..end].to_vec()).unwrap();
    let mut lines = text.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let headers = lines.map(|l| l.split_once(": ").unwrap()).map(|(k, v)| (k.to_lowercase(), v.to_string())).collect();
    Answer { status, headers, body: raw[end + 4..].to_vec() }
}

/// The same as `clean` in rust/parity/run.py.
fn clean(v: &mut Value, key: &str) {
    static TEXTS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"\b(out/export/)\d{8}[-T]\d{6}[\w-]*", "$1<stamp>"),
            (r"\d{8}T\d{6}\d*Z?(-\d+)*|\d{8}-\d{6}(-\d+)*", "<stamp>"),
            (r"\bpart-[a-z0-9_]{8}\b", "part-<random>"),
            (r"(malformed request: .* at line 1 column )\d+", "$1<n>"),
            (r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d(:\d\d)?(\.\d+)?(\+\d\d:\d\d|Z)?", "<time>"),
        ]
        .map(|(p, to)| (Regex::new(p).unwrap(), to))
        .into()
    });
    const VOLATILE: [&str; 9] = ["seconds", "ms", "updated", "at", "last_seen", "seen", "since", "now", "created"];
    match v {
        Value::Object(m) => m.iter_mut().for_each(|(k, v)| clean(v, k)),
        Value::Array(a) => a.iter_mut().for_each(|v| clean(v, "")),
        Value::Null => {}
        _ if VOLATILE.contains(&key) => *v = format!("<{key}>").into(),
        Value::String(s) => {
            for (pattern, to) in TEXTS.iter() {
                *s = pattern.replace_all(s, *to).into_owned();
            }
        }
        _ => {}
    }
}

fn differences(a: &Value, b: &Value, at: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if (x - y).abs() > 1e-12 * x.abs().max(1.0) {
                out.push(format!("{at}: {x} became {y}"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                let absent = json!("<absent>");
                differences(x.get(k).unwrap_or(&absent), y.get(k).unwrap_or(&absent), &format!("{at}.{k}"), out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (x, y)) in x.iter().zip(y).enumerate() {
                differences(x, y, &format!("{at}[{i}]"), out);
            }
        }
        _ if a == b => {}
        _ => out.push(format!("{at}: {a:.200} became {b:.200}")),
    }
}

#[test]
fn answers_like_the_python_server() {
    let packed = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/http.json.gz")).unwrap();
    let mut text = String::new();
    GzDecoder::new(&packed[..]).read_to_string(&mut text).unwrap();
    let recording: Value = serde_json::from_str(&text).unwrap();
    let project = Project::new("replay");
    for (name, text) in recording["files"].as_object().unwrap() {
        project.write(name, text.as_str().unwrap());
    }
    // Pages are not in the recording. One is needed for the steps that ask for a page with a wrong host.
    project.write("web/next/index.html", "<!doctype html>");
    let port = project.serve();
    let own = project.0.to_string_lossy().into_owned();
    let mut bad = Vec::new();
    let steps = recording["steps"].as_array().unwrap();
    for step in steps {
        let request = &step["request"];
        let headers: Vec<(String, String)> = request["headers"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
            .collect();
        let got =
            ask(port, request["method"].as_str().unwrap(), request["path"].as_str().unwrap(), &headers, request["body"].as_str());
        let mut shown = serde_json::Map::new();
        for (k, v) in &got.headers {
            if !matches!(k.as_str(), "date" | "server" | "content-length") {
                shown.insert(k.clone(), v.as_str().into());
            }
        }
        let text = String::from_utf8_lossy(&got.body).replace(&own, "/mnt");
        let mut now = json!({"status": got.status, "headers": shown, "body": serde_json::from_str::<Value>(&text).unwrap_or_default()});
        let mut then = step["answer"].clone();
        then["headers"].as_object_mut().unwrap().remove("content-length");
        if got.status == 302 {
            now["body"] = then["body"].clone();
        }
        // The wording of a JSON syntax error is the parser's own.
        if ["not JSON", "not UTF-8", "BOM", "no body"].iter().any(|t| step["name"].as_str().unwrap().ends_with(t)) {
            assert!(now["body"]["error"].is_string());
            then["body"]["error"] = now["body"]["error"].clone();
        }
        // Longer programs fit than in Python.
        if then["body"]["error"] == "Require JSON under 24 MB" {
            then["body"]["error"] = "Require JSON under 64 MB".into();
        }
        clean(&mut now, "");
        let mut found = Vec::new();
        differences(&then, &now, "", &mut found);
        if !found.is_empty() {
            bad.push(format!("{}\n    {}", step["name"], found.join("\n    ")));
        }
    }
    assert!(steps.len() > 200);
    assert!(bad.is_empty(), "{} of {} steps differ\n{}", bad.len(), steps.len(), bad.join("\n"));
}

#[test]
fn serves_the_svelte_app_below_next() {
    let project = Project::new("next");
    project.write("machine.json", "{}");
    project.write("web/index.html", "not served");
    project.write("web/next/index.html", "new");
    project.write("web/next/assets/index-a1b2c3.js", "export {}");
    project.write("web/next/assets/three-a1.wasm", "w");
    project.write("web/next/notes.txt", "x");
    project.write("web/next/.env", "x");
    project.write("web/next/other/x.js", "x");
    project.write("web/later.mjs", "export {}");
    #[cfg(unix)] // a normal user of Windows may not make links
    std::os::unix::fs::symlink(project.0.join("machine.json"), project.0.join("web/next/link.json")).unwrap();
    let port = project.serve();
    let get = |path: &str| ask(port, "GET", path, &[], None);
    let kind = |a: &Answer| a.headers.iter().find(|(k, _)| k == "content-type").unwrap().1.clone();
    assert_eq!((get("/").body, get("/old").status), (b"new".to_vec(), 400));
    std::fs::rename(project.0.join("web/next/index.html"), project.0.join("web/next/index.bak")).unwrap();
    assert_eq!(get("/").status, 404, "without a build the page says how to make one");
    std::fs::rename(project.0.join("web/next/index.bak"), project.0.join("web/next/index.html")).unwrap();
    assert_eq!(get("/guide").headers.iter().find(|(k, _)| k == "location").unwrap().1, "/#guide");
    let page = get("/next/");
    assert_eq!((page.status, page.body.as_slice(), kind(&page).as_str()), (200, &b"new"[..], "text/html; charset=utf-8"));
    let script = get("/next/assets/index-a1b2c3.js");
    assert_eq!((script.status, kind(&script).as_str()), (200, "text/javascript"));
    assert_eq!(kind(&get("/next/assets/three-a1.wasm")), "application/wasm");
    assert_eq!(get("/next").status, 302);
    assert_eq!(get("/later.mjs").body, b"export {}");
    for path in [
        "/next/../machine.json", "/next/../../machine.json", "/next/%2e%2e/index.html", "/next/..%2findex.html",
        "/next//etc/passwd", "/next/assets", "/next/assets/", "/next/none.js", "/next/a%20b.js", "/next/other/x.js", "/next/notes.txt", "/next/.env", "/next/link.json", "/next/./index.html/..",
    ] {
        assert_eq!(get(path).status, 404, "{path}");
    }
    assert_eq!(ask(port, "GET", "/next/", &[("Host".into(), "example.com".into())], None).status, 403);
}

#[test]
fn accepts_the_public_name_with_its_https_origin_only() {
    let project = Project::new("public");
    project.write("machine.json", "{}");
    project.write("web/next/index.html", "page");
    let port = project.serve();
    let status = |host: &str, origin: Option<&str>| {
        let mut headers = vec![("Host".to_string(), host.to_string())];
        headers.extend(origin.map(|o| ("Origin".to_string(), o.to_string())));
        ask(port, "GET", "/", &headers, None).status
    };
    assert_eq!(status("mill.example.com", None), 200);
    assert_eq!(status("mill.example.com", Some("https://mill.example.com")), 200);
    assert_eq!(status("mill.example.com", Some("http://mill.example.com")), 403);
    assert_eq!(status("mill.example.com", Some("https://other.example.com")), 403);
    assert_eq!(status("other.example.com", None), 403);
    assert_eq!(status(HOST, Some("http://127.0.0.1:8765")), 200);
    assert_eq!(status(HOST, Some("https://127.0.0.1:8765")), 403);
}

#[test]
fn remote_mcp_answers_only_with_the_token() {
    let project = Project::new("mcp");
    project.write("machine.json", "{}");
    project.write("web/next/index.html", "page");
    let port = project.serve();
    let send = |method: &str, auth: Option<&str>, body: Option<Value>| {
        let mut headers = vec![("Host".to_string(), "mill.example.com".to_string())];
        headers.push(("Content-Type".into(), "application/json".into()));
        headers.extend(auth.map(|a| ("Authorization".to_string(), a.to_string())));
        ask(port, method, "/mcp", &headers, body.map(|b| b.to_string()).as_deref())
    };
    let list = || Some(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    let good = format!("Bearer {TOKEN}");
    let short = format!("Bearer {}", &TOKEN[1..]);
    for auth in [None, Some(""), Some("Bearer"), Some("Bearer "), Some(TOKEN), Some(short.as_str()), Some("Basic eDp5")] {
        let refused = send("POST", auth, list());
        assert_eq!(refused.status, 401, "{auth:?}");
        assert!(refused.headers.contains(&("www-authenticate".into(), "Bearer".into())));
    }
    assert_eq!(send("GET", None, None).status, 401);
    assert_eq!(send("GET", Some(&good), None).status, 405);
    assert_eq!(send("DELETE", Some(&good), None).status, 405);
    let other = [("Host".to_string(), "other.example.com".to_string()), ("Authorization".into(), good.clone())];
    assert_eq!(ask(port, "GET", "/mcp", &other, None).status, 403);

    let read = |a: Answer| -> Value {
        assert_eq!(a.status, 200);
        serde_json::from_slice(&a.body).unwrap()
    };
    let hello = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {"protocolVersion": "2025-11-25", "clientInfo": {"name": "tester", "version": "1"}}});
    let hello = read(send("POST", Some(&good), Some(hello)));
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert!(hello["result"]["instructions"].as_str().unwrap().contains("https://mill.example.com"));
    let ready = send("POST", Some(&good), Some(json!({"jsonrpc": "2.0", "method": "notifications/initialized"})));
    assert_eq!((ready.status, ready.body.len()), (202, 0));
    assert!(read(send("POST", Some(&good), list()))["result"]["tools"].as_array().unwrap().len() > 20);
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "lua_events", "arguments": {}}});
    assert_eq!(read(send("POST", Some(&good), Some(call)))["result"]["isError"], false);
    let feed: Value = serde_json::from_slice(&ask(port, "GET", "/api/mcp", &[], None).body).unwrap();
    assert_eq!((&feed["sessions"][0]["client"], &feed["activity"][0]["tool"]), (&json!("tester"), &json!("lua_events")));
    // The token opens nothing else, and a weak one is refused.
    assert_eq!(ask(port, "GET", "/mcp/../api/profile", &[("Authorization".into(), good)], None).status, 400);
    let app = Arc::new(App::new(project.0.clone(), false));
    assert!(RemoteMcp::new(Mcp::hosted(app, String::new(), String::new()), "short").is_err());
}
