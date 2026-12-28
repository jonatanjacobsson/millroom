//! Replays what make_golden.py recorded from the Python modules. MILLROOM_GOLDEN names a folder with a larger set.
mod common;
use common::{config, crc, folder, Fake};
use millroom_masso::{packet, upload_remote_name, Config, Controller};
use millroom_py::time::{local, Local};
use millroom_py::{Kind, Res};
use serde_json::{json, Value};
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

fn load(name: &str) -> Value {
    let stored = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let folder = std::env::var_os("MILLROOM_GOLDEN").map_or(stored, PathBuf::from);
    serde_json::from_slice(&std::fs::read(folder.join(name)).unwrap()).unwrap()
}

fn rows<'a>(v: &'a Value, key: &str) -> &'a Vec<Value> {
    let rows = v[key].as_array().unwrap();
    assert!(!rows.is_empty());
    rows
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(p: &packet::Packet) -> String {
    millroom_py::hex(p.bytes())
}

/// Accidental Python texts carry no "error" key: only the kind counts.
fn compare(got: Res<Value>, want: &Value, at: &str) {
    let got = match got {
        Ok(v) => json!({"ok": quiet(v)}),
        Err(e) => {
            let kind = match e.kind {
                Kind::Value => "Value",
                Kind::Os => "Os",
                Kind::Type => "Type",
                Kind::Attribute => "Attribute",
                k => panic!("{at}: {k:?} {e}"),
            };
            match want.get("error") {
                Some(_) => json!({"kind": kind, "error": e.text()}),
                None => json!({"kind": kind}),
            }
        }
    };
    assert_eq!(got.to_string(), want.to_string(), "{at}");
}

/// The age of the last answer differs from run to run.
fn quiet(v: Value) -> Value {
    match v {
        Value::Object(m) => m
            .into_iter()
            .map(|(k, v)| match k.as_str() {
                "quiet_s" => {
                    assert!(v.is_null() || v.is_f64());
                    (k, json!(!v.is_null()))
                }
                _ => (k, quiet(v)),
            })
            .collect(),
        Value::Array(a) => a.into_iter().map(quiet).collect(),
        v => v,
    }
}

#[test]
fn packets() {
    let all = load("packets.json");
    for row in rows(&all, "clocks") {
        let c: Vec<i64> = row[0].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        let t = Local {
            year: c[0] as i32,
            month: c[1] as u8,
            day: c[2] as u8,
            hour: c[3] as u8,
            minute: c[4] as u8,
            second: c[5] as u8,
        };
        let index = row[1].as_u64().unwrap() as u8;
        let made = [packet::version(&t), packet::configure(&t), packet::keepalive(&t), packet::tool(index, &t)];
        for (i, p) in made.iter().enumerate() {
            assert_eq!(hex(p), row[i + 2].as_str().unwrap(), "{c:?} packet {i}");
        }
    }
    for row in rows(&all, "starts") {
        let made = packet::upload_start(row[0].as_str().unwrap(), row[1].as_u64().unwrap() as u32);
        compare(made.map(|p| hex(&p).into()), &row[2], &row[0].to_string());
    }
    for row in rows(&all, "chunks") {
        let n = |i: usize| row[i].as_u64().unwrap() as usize;
        let data: Vec<u8> = (0..n(1)).map(|i| ((i * 7 + n(2)) % 256) as u8).collect();
        let made = packet::upload_chunk(n(0) as u32, &data, row[3].as_bool().unwrap());
        let raw = made.bytes();
        let got = if raw.len() < 80 { hex(&made) } else { format!("{}:{}", raw.len(), millroom_py::sha256(raw)) };
        assert_eq!(got, row[4].as_str().unwrap(), "{:?}", &row.as_array().unwrap()[..4]);
    }
}

#[test]
fn names() {
    for row in rows(&load("packets.json"), "names") {
        compare(upload_remote_name(row[0].as_str().unwrap()).map(Value::from), &row[1], &row[0].to_string());
    }
}

#[test]
fn replies() {
    for row in rows(&load("packets.json"), "replies") {
        let data = unhex(row[1].as_str().unwrap());
        let got = match row[0].as_u64().unwrap() {
            1 => packet::Status::read(&data).map(|s| {
                json!({"progress": s.progress, "active": s.active, "fault": s.fault, "job_count": s.job_count,
                    "prompt": s.prompt, "clock_s": s.clock_s, "file": s.file, "summary": s.describe()})
            }),
            2 => packet::read_version(&data).map(Value::from),
            3 => packet::read_serial(&data).map(Value::from),
            _ => packet::read_tool(&data).map(|(i, name)| json!([i, name])),
        };
        assert_eq!(got.unwrap_or(Value::Null).to_string(), row[2].to_string(), "{row}");
        assert_eq!(packet::valid(&data), row[3].as_bool().unwrap(), "{row}");
        assert_eq!(packet::valid(&unhex(row[4].as_str().unwrap())), row[5].as_bool().unwrap(), "{row}");
    }
}

/// The clock bytes are checked against today and then blanked, with the CRC they change.
fn masked(p: &[u8], days: &[Local; 2]) -> String {
    let mut out = p.to_vec();
    assert_eq!(p[..2], crc(&p[2..]));
    out[..2].fill(0);
    let today = |year: Option<u8>, day: Option<u8>, month: u8| {
        assert!(days.iter().any(|t| {
            month == t.month && day.is_none_or(|d| d == t.day) && year.is_none_or(|y| i32::from(y) + 2000 == t.year)
        }));
    };
    match p[4] {
        1 => {
            today(None, Some(p[8]), p[9]);
            out[5..10].fill(0);
        }
        2 => {
            today(None, None, p[9]);
            out[9] = 0;
        }
        3 => {
            today(Some(p[10]), Some(p[8]), p[9]);
            out[5..11].fill(0);
        }
        8 => {
            today(None, Some(p[8]), p[9]);
            out[6..10].fill(0);
        }
        10 | 11 => {}
        kind => panic!("packet type {kind:#x} must never be sent"),
    }
    millroom_py::hex(&out)
}

/// The same requests, against a fake that answers the nth packet with what Python's nth packet got.
fn converse(case: &Value) {
    let name = case["name"].as_str().unwrap();
    let seconds = |key: &str| Duration::from_secs_f64(case[key].as_f64().unwrap());
    let started = local();
    let answers: Vec<common::Datagrams> = case["replies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sent| {
            let sent = sent.as_array().unwrap().iter();
            sent.map(|d| (d[0].as_str().unwrap().to_string(), unhex(d[1].as_str().unwrap()))).collect()
        })
        .collect();
    let fake = Fake::new(move |n, _| answers.get(n).cloned().unwrap_or_default());
    let setup = Config {
        timeout: seconds("wait"),
        upload_timeout: seconds("wait"),
        quiet_limit: seconds("quiet"),
        share: seconds("share"),
        auto: case["auto"].as_bool().unwrap(),
        auto_retry: seconds("retry"),
        ..config(fake.port)
    };
    let kept = setup.kept.clone();
    let _blocker = case["occupied"].as_bool().unwrap().then(|| UdpSocket::bind(("0.0.0.0", setup.client_port)).unwrap());
    for (file, text) in case["files"].as_object().unwrap() {
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join(file), text.as_str().unwrap()).unwrap();
    }
    let c = Controller::new(setup);
    let find = |source: &str| case["series"].get(source).cloned();
    for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
        match step.as_f64() {
            Some(s) => std::thread::sleep(Duration::from_secs_f64(s)),
            None => {
                let got = c.handle(step[0].as_str().unwrap(), Some(&step[1]), &find);
                if step.get(2).is_none() {
                    compare(got, &case["results"][i], &format!("{name}, step {i} {}", step[0]));
                }
            }
        }
    }
    let got: Vec<String> = {
        let days = [started, local()];
        fake.finish().iter().map(|p| masked(p, &days)).collect()
    };
    let want: Vec<&str> = case["packets"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
    assert_eq!(got, want, "{name}");
    let after = case["after"].as_object().unwrap();
    let files = std::fs::read_dir(&kept).map_or(0, |d| d.count());
    assert_eq!(files, after.len(), "{name}");
    for (file, text) in after {
        assert_eq!(std::fs::read_to_string(kept.join(file)).unwrap(), text.as_str().unwrap(), "{name} {file}");
    }
    let _ = std::fs::remove_dir_all(kept);
}

#[test]
fn conversations() {
    let all = load("conversations.json");
    let cases = all.as_array().unwrap();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    converse(case);
                }
            });
        }
    });
}

/// What was sent to the machine is read back with its job. The stored conversations cover the form of the file.
#[test]
fn a_kept_program_is_read_back() {
    let kept = folder();
    let c = Controller::new(Config { kept: kept.clone(), ..config(1) });
    let (source, job) = ("(å\u{2028}\u{1F600})\r\nM30\n", json!({"b": 1.0, "a": [1, 1e22, "\u{7f}"], "source": "x"}));
    c.keep(&json!({"name": "088-01-a.nc", "content": source, "job": job})).unwrap();
    let ours = c.kept("088-01-a.nc", &|_| None).unwrap();
    assert_eq!((&ours["name"], &ours["source"]), (&json!("088-01-a.nc"), &json!(source)));
    assert_eq!((&ours["job"]["a"], &ours["job"]["b"]), (&job["a"], &job["b"]));
    let _ = std::fs::remove_dir_all(kept);
}
