//! Replays what Python answered (tests/make_golden.py). INSPECT_GOLDEN names another folder of recordings.
use crate::cameras::{handle_with, inspect_base, Config, Prefix};
use crate::{csv, json, probe, url};
use millroom_py::{dumps, Kind, PyError, Res};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

fn golden(name: &str) -> Vec<Value> {
    let own = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden").to_string();
    let folder = std::env::var("INSPECT_GOLDEN").unwrap_or(own);
    serde_json::from_slice(&std::fs::read(format!("{folder}/{name}.json")).unwrap()).unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn outcome(r: Res<Value>) -> Value {
    match r {
        Ok(v) => json!({"ok": v}),
        Err(e) => json!({"error": format!("{:?}", e.kind), "text": e.text()}),
    }
}

/// Equal in key order and number type; the texts of a TypeError or AttributeError are Python's own affair.
fn same(got: &Value, expect: &Value) -> bool {
    dumps(got) == dumps(expect)
        || (matches!(expect["error"].as_str(), Some("Type" | "Attribute")) && got["error"] == expect["error"])
}

fn replay(name: &str, answer: impl Fn(&Value) -> Value) {
    let rows = golden(name);
    let mut wrong = Vec::new();
    for row in &rows {
        let expect = &row[row.as_array().unwrap().len() - 1];
        let got = answer(row);
        if !same(&got, expect) && expect["ok"] != "not comparable" {
            wrong.push(format!("{}\n  got {}", dumps(row), dumps(&got)).chars().take(900).collect::<String>());
        }
    }
    println!("{name}: {} cases, {} differ", rows.len(), wrong.len());
    assert!(wrong.is_empty(), "{name}: {} differ\n{}", wrong.len(), wrong[..wrong.len().min(10)].join("\n"));
}

#[test]
fn probe_files() {
    replay("probe", |row| outcome(probe::handle(&row[0])));
}

#[test]
fn csv_dialects() {
    replay("sniff", |row| {
        let Some(d) = csv::sniff(text(&row[0])) else {
            return outcome(Err(PyError::new(Kind::Other, "Could not determine delimiter")));
        };
        let rows = outcome(csv::rows(text(&row[0]), d).map(|r| json!(r)));
        json!({"ok": [d.delimiter, d.quote, d.double_quote, d.skip_space, rows]})
    });
}

#[test]
fn camera_addresses() {
    replay("base", |row| {
        outcome(inspect_base(text(&row[0])).and_then(|b| Ok(json!([b, url::Url::split(&b)?.hostname()]))))
    });
}

#[test]
fn redirect_addresses() {
    replay("redirect", |row| outcome(url::redirect(text(&row[0]), text(&row[1])).map(|u| json!(u))));
}

#[test]
fn json_texts() {
    replay("json", |row| outcome(json::loads(text(&row[0]))));
}

/// Like `Fake` in make_golden.py.
struct Fake {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    addresses: Vec<String>,
}

impl Fake {
    fn new(addresses: &[String], routes: impl FnOnce(u16) -> Value) -> Fake {
        let mut listeners: Vec<TcpListener> = Vec::new();
        for address in addresses {
            let port = listeners.first().map_or(0, |l| l.local_addr().unwrap().port());
            listeners.push(TcpListener::bind((address.as_str(), port)).unwrap());
        }
        let port = listeners[0].local_addr().unwrap().port();
        let routes = Arc::new(routes(port));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        for listener in listeners {
            let (routes, seen, stop) = (routes.clone(), seen.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut held = Vec::new();
                for client in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let mut client = client.unwrap();
                    let mut raw: Vec<u8> = Vec::new();
                    let mut part = [0; 4096];
                    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                        match client.read(&mut part) {
                            Ok(n) if n > 0 => raw.extend(&part[..n]),
                            _ => break,
                        }
                    }
                    if raw.is_empty() {
                        continue;
                    }
                    let request: String = raw.iter().map(|b| char::from(*b)).collect();
                    let answer = routes[request.split(' ').nth(1).unwrap()].as_str().map(str::to_string);
                    seen.lock().unwrap().push(request);
                    match answer.as_deref() {
                        Some("hang") => held.push(client),
                        Some(a) => {
                            // The client may leave before the end of a long answer.
                            let _ = client.write_all(&a.chars().map(|c| c as u8).collect::<Vec<_>>());
                            let _ = client.shutdown(Shutdown::Write);
                        }
                        None => {}
                    }
                }
            });
        }
        Fake { port, seen, stop, addresses: addresses.to_vec() }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for address in &self.addresses {
            let _ = std::net::TcpStream::connect((address.as_str(), self.port));
        }
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(|s| text(s).to_string()).collect()
}

fn run_camera(case: &Value, more: &Value) -> (Value, Value) {
    let addresses = case.get("at").map_or_else(|| vec!["127.0.0.1".to_string()], strings);
    let none = 2; // nothing listens there
    let fill = |role: &str, ha: Option<u16>| {
        let mut routes = case.get(role)?.clone();
        if case.get("more").is_some() {
            millroom_py::update(routes.as_object_mut()?, more.as_object()?.clone());
        }
        Some(Fake::new(&addresses, |own| {
            let raw = dumps(&routes).replace("{HA}", &ha.unwrap_or(own).to_string());
            serde_json::from_str(&raw.replace("{NONE}", &none.to_string())).unwrap()
        }))
    };
    let ha = fill("ha", None);
    let ha_port = ha.as_ref().map_or(none, |f| f.port);
    let rtc = fill("rtc", Some(ha_port));
    let rtc_port = rtc.as_ref().map_or(none, |f| f.port);
    let config = Config {
        hosts: strings(&case["hints"]),
        go2rtc_port: rtc_port,
        ha_port,
        prefix: Prefix::Fixed(case.get("prefix").map(|p| text(p).to_string())),
        ..Config::default()
    };
    let route = case.get("route").map_or("/api/cameras", text);
    let got = outcome(handle_with(&config, route, Some(&case["data"])));
    let mut seen = serde_json::Map::new();
    for (role, fake) in [("ha", &ha), ("rtc", &rtc)] {
        if let Some(fake) = fake {
            seen.insert(role.into(), json!(*fake.seen.lock().unwrap()));
        }
    }
    let mut out = dumps(&json!([got, seen]));
    for (role, port) in [("HA", ha_port), ("RTC", rtc_port)] {
        if port != none {
            out = out.replace(&format!(":{port}"), &format!(":{{{role}}}"));
        }
    }
    let mut out: Value = serde_json::from_str(&out).unwrap();
    (out[0].take(), out[1].take())
}

#[test]
fn cameras_on_fake_servers() {
    let mut rows = golden("cameras");
    let more = rows.remove(0);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let wrong = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(row) = rows.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let (got, seen) = run_camera(&row[0], &more[0]);
                    if !same(&got, &row[1]) || dumps(&seen) != dumps(&row[2]) {
                        let short = |v: &Value| dumps(v).chars().take(700).collect::<String>();
                        let (case, expect, asked) = (short(&row[0]), short(&row[1]), short(&row[2]));
                        let line = format!("{case}\n  expect {expect}\n  got    {}\n  asked {asked}\n  seen  {}", short(&got), short(&seen));
                        wrong.lock().unwrap().push(line);
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    println!("cameras: {} cases, {} differ", rows.len(), wrong.len());
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong[..wrong.len().min(12)].join("\n"));
}

#[test]
fn defaults_are_those_of_python() {
    let c = Config::default();
    assert_eq!((c.go2rtc_port, c.ha_port, c.hosts[0].as_str()), (1984, 8123, "homeassistant.local"));
    assert_eq!((c.timeout.as_millis(), c.scan_timeout.as_millis(), c.page_timeout.as_millis()), (350, 200, 2000));
}
