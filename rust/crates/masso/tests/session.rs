//! The cases of tests/test_controller.py, and what one lock and one link must guarantee.
mod common;
use common::{api, config, connect, good, reply, Fake};
use millroom_masso::{packet, Config, Controller, DOWNLOAD_UNAVAILABLE};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const C: &str = "/api/controller";
const MS: fn(u64) -> Duration = Duration::from_millis;

fn error(got: millroom_py::Res<Value>) -> String {
    got.unwrap_err().text()
}

fn auto(port: u16) -> Config {
    Config { auto: true, ..config(port) }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + MS(5000);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(MS(5));
    }
}

fn until_connected(c: &Controller, fake: &Fake) {
    let end = Instant::now() + MS(5000);
    while c.snapshot()["connected"] != true {
        assert!(Instant::now() < end, "{:?} {}", fake.kinds(), c.snapshot()["error"]);
        std::thread::sleep(MS(5));
    }
}

#[test]
fn defaults_are_the_python_values() {
    // Built only to be read. Never connect with it.
    let c = Config::new("out/controller");
    assert_eq!((c.host.as_str(), c.controller_port, c.client_port), ("10.0.0.164", 65535, 11000));
    assert_eq!((c.timeout, c.upload_timeout), (MS(2000), MS(2000)));
    assert_eq!((c.quiet_limit, c.share, c.auto_retry, c.auto), (MS(30_000), MS(800), MS(15_000), false));
}

#[test]
fn root_start_packet_matches_captured_structure() {
    let cltest = packet::upload_start("CLTEST.NC", 87).unwrap();
    assert_eq!(millroom_py::hex(cltest.bytes()), "063903000a570000000000015c00434c544553542e4e4300000000000000");
    let p = packet::upload_start("a.nc", 15).unwrap();
    assert!(packet::valid(p.bytes()));
    assert_eq!((p.bytes().len() - 2) % 4, 0);
}

#[test]
fn connect_monitor_upload_and_blocked_download() {
    let fake = Fake::healthy(2);
    let c = Controller::new(config(fake.port));
    assert_eq!(c.job_count(), None);
    let s = connect(&c).unwrap();
    assert_eq!(s["connected"], true);
    assert_eq!((&s["firmware"], &s["serial"]), (&json!("@5-Axis v5.09"), &json!("G3-12345")));
    assert_eq!((&s["status"]["job_count"], &s["status"]["undecoded_byte7"]), (&json!(74), &json!(255)));
    assert_eq!((&s["capabilities"]["download"], &s["capabilities"]["cycle_start"]), (&json!(false), &json!(false)));
    assert_eq!(c.job_count(), Some(json!(74)));
    assert_eq!(api(&c, "/api/controller/tools", None).unwrap()["tools"][0]["name"], "Planfras");
    let up = json!({"name": "part.nc", "content": "G21 G90\nM30\n"});
    let done = api(&c, "/api/controller/upload", Some(up.clone())).unwrap();
    assert_eq!(done["uploaded"], json!({"name": "part.nc", "bytes": 12, "chunks": 1}));
    assert_eq!((&done["machinable"], &done["review_required"]), (&json!(false), &json!(true)));
    let chunk = fake.packets.lock().unwrap().iter().find(|p| p[4] == 11).unwrap().clone();
    assert_eq!(&chunk[13..25], b"G21 G90\nM30\n");
    assert_eq!(error(api(&c, "/api/controller/download", Some(up.clone()))), DOWNLOAD_UNAVAILABLE);
    api(&c, "/api/controller/disconnect", Some(json!({}))).unwrap();
    assert_eq!(api(&c, C, None).unwrap()["connected"], false);
    assert_eq!(c.job_count(), None);
    assert_eq!(error(api(&c, "/api/controller/upload", Some(up))), "Controller disconnected");
}

#[test]
fn unreachable_controller_stays_disconnected() {
    let c = Controller::new(config(common::free_port()));
    assert!(error(connect(&c)).starts_with("No documented reply from 127.0.0.1."));
    let idle = api(&c, C, None).unwrap();
    assert_eq!(idle["connected"], false);
    assert!(idle["error"].as_str().unwrap().contains("No documented reply"));
}

#[test]
fn one_lost_reply_keeps_the_session_and_a_long_silence_ends_it() {
    let silent = Arc::new(AtomicBool::new(false));
    let off = silent.clone();
    let fake = Fake::new(move |_, d| if off.load(Ordering::Relaxed) { vec![] } else { good(2, d) });
    let c = Controller::new(Config { timeout: MS(100), quiet_limit: MS(1500), ..config(fake.port) });
    connect(&c).unwrap();
    silent.store(true, Ordering::Relaxed);
    std::thread::sleep(MS(300));
    let r = c.refresh();
    assert_eq!(r["connected"], true);
    assert!(r["quiet_s"].as_f64().unwrap() >= 0.4);
    std::thread::sleep(MS(1300));
    let r = c.refresh();
    assert_eq!((&r["connected"], &r["error"]), (&json!(false), &json!("Controller stopped answering keepalive")));
    assert_eq!((&r["status"], &r["quiet_s"]), (&Value::Null, &Value::Null));
}

#[test]
fn many_pages_share_one_keepalive() {
    let fake = Fake::healthy(2);
    let c = Controller::new(Config { share: MS(400), ..config(fake.port) });
    connect(&c).unwrap();
    fake.clear();
    c.refresh();
    assert!(fake.kinds().is_empty());
    std::thread::sleep(MS(450));
    std::thread::scope(|s| (0..12).for_each(|_| drop(s.spawn(|| c.refresh()))));
    assert_eq!(fake.kinds(), [1]);
}

#[test]
fn one_exchange_at_a_time() {
    // The fake waits before each answer. A packet sent meanwhile would be read as an overlap.
    let waiting = Arc::new(std::sync::Mutex::new(Vec::<Instant>::new()));
    let log = waiting.clone();
    let fake = Fake::new(move |_, d| {
        log.lock().unwrap().push(Instant::now());
        std::thread::sleep(MS(4));
        good(2, d)
    });
    let c = Controller::new(Config { timeout: MS(2000), upload_timeout: MS(2000), ..config(fake.port) });
    connect(&c).unwrap();
    fake.clear();
    let up = |n: usize| c.upload(&json!({"name": "a.nc", "content": "x".repeat(n)}), None).unwrap();
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| (0..5).for_each(|_| assert_eq!(c.refresh()["connected"], true)));
        }
        s.spawn(|| up(5000));
        s.spawn(|| up(3000));
        s.spawn(|| assert_eq!(c.tools().unwrap()["tools"].as_array().unwrap().len(), 2));
    });
    let kinds = fake.kinds();
    // Uploads and the tool list are never interrupted.
    let runs: Vec<(u8, usize)> = kinds.chunk_by(|a, b| a == b).map(|r| (r[0], r.len())).collect();
    assert_eq!(runs.iter().filter(|r| r.0 == 8).collect::<Vec<_>>(), [&(8, 118)]);
    let mut chunks: Vec<usize> = runs.iter().filter(|r| r.0 == 11).map(|r| r.1).collect();
    chunks.sort_unstable();
    assert_eq!(chunks, [3, 4]);
    assert_eq!(kinds.iter().filter(|k| **k == 1).count(), 20 + 2);
    let times = waiting.lock().unwrap();
    assert!(times.windows(2).all(|w| w[1] - w[0] >= MS(4)));
}

#[test]
fn snapshot_and_job_count_do_not_wait_for_an_exchange() {
    let fake = Fake::new(|n, d| if n < 3 { good(0, d) } else { vec![] });
    let c = Controller::new(Config { timeout: MS(1500), ..config(fake.port) });
    connect(&c).unwrap();
    std::thread::scope(|s| {
        s.spawn(|| c.refresh());
        until("no keepalive", || fake.kinds().len() == 4);
        let at = Instant::now();
        assert_eq!(c.snapshot()["connected"], true);
        assert_eq!(c.job_count(), Some(json!(74)));
        assert!(at.elapsed() < MS(700));
    });
}

#[test]
fn review_identity_is_checked_before_anything_is_sent() {
    let fake = Fake::healthy(0);
    let c = Controller::new(config(fake.port));
    connect(&c).unwrap();
    fake.clear();
    let up = json!({"name": "a.nc", "content": "M30\n"});
    for wrong in [("G3-1", "5-Axis v5.09"), ("G3-12345", "5-Axis v5.10"), ("G3-12345", "@5-Axis v5.09"), ("", "")] {
        assert_eq!(error(c.upload(&up, Some(wrong))), "Connected controller or firmware differs from review");
        assert!(fake.kinds().is_empty());
        assert_eq!(c.snapshot()["connected"], false);
        assert_eq!(c.refresh()["connected"], true);
        fake.clear();
    }
    let right = Some(("G3-12345", "5-Axis v5.09"));
    assert_eq!(c.upload(&up, right).unwrap()["uploaded"]["chunks"], 1);
}

#[test]
fn idle_machine_is_connected() {
    let fake = Fake::healthy(0);
    let c = Controller::new(auto(fake.port));
    api(&c, C, None).unwrap();
    until_connected(&c, &fake);
    assert_eq!(fake.kinds(), [1, 2, 3, 1]);
    assert_eq!(c.snapshot()["serial"], "G3-12345");
}

#[test]
fn a_running_program_is_watched_without_setting_the_clock() {
    let fake = Fake::healthy(2);
    let c = Controller::new(auto(fake.port));
    api(&c, C, None).unwrap();
    until_connected(&c, &fake);
    until("no second keepalive", || api(&c, C, None).is_ok() && fake.kinds().len() == 2);
    let r = c.snapshot();
    assert_eq!((&r["connected"], &r["firmware"], &r["serial"]), (&json!(true), &Value::Null, &Value::Null));
    assert_eq!(fake.kinds(), [1, 1]);
    // Without a serial the machine is not the reviewed one.
    let up = json!({"name": "a.nc", "content": "M30\n"});
    assert!(error(c.upload(&up, Some(("G3-12345", "")))).contains("differs from review"));
}

#[test]
fn an_open_page_neither_blocks_nor_steals_the_link_while_it_connects() {
    let fake = Fake::new(|_, _| vec![]);
    let c = Controller::new(Config { timeout: MS(1500), ..auto(fake.port) });
    let at = Instant::now();
    for _ in 0..20 {
        assert_eq!(api(&c, C, None).unwrap()["connected"], false);
    }
    assert!(at.elapsed() < MS(1000));
    until("no keepalive", || !fake.kinds().is_empty());
    std::thread::sleep(MS(1700));
    // No answer: the next try waits.
    for _ in 0..5 {
        api(&c, C, None).unwrap();
    }
    std::thread::sleep(MS(100));
    assert_eq!(fake.kinds(), [1]);
}

#[test]
fn disconnect_stays_disconnected_and_a_local_server_never_connects() {
    let fake = Fake::healthy(0);
    let held = Controller::new(auto(fake.port));
    held.disconnect();
    let local = Controller::new(config(fake.port));
    for c in [&held, &local] {
        for _ in 0..3 {
            assert_eq!(api(c, C, None).unwrap()["auto"], false);
            std::thread::sleep(MS(30));
        }
    }
    assert!(fake.kinds().is_empty());
    connect(&held).unwrap();
    assert_eq!(held.snapshot()["auto"], true);
}

#[test]
fn disconnect_while_connecting_by_itself_wins() {
    let fake = Fake::new(|_, d| {
        std::thread::sleep(MS(80));
        good(0, d)
    });
    let c = Controller::new(Config { auto_retry: Duration::ZERO, ..auto(fake.port) });
    api(&c, C, None).unwrap();
    until("no keepalive", || !fake.kinds().is_empty());
    assert_eq!(c.disconnect()["connected"], false);
    std::thread::sleep(MS(500));
    assert_eq!(api(&c, C, None).unwrap()["connected"], false);
    // Held before the machine was known to be idle: its clock is not set.
    assert_eq!(fake.kinds(), [1]);
}

#[test]
fn only_the_controllers_own_valid_answers_count() {
    let fake = Fake::new(|_, d| {
        let mut sent = good(0, d);
        let real = sent.pop().unwrap().1;
        let mut broken = real.clone();
        broken[0] ^= 1;
        let forged = reply(d[4], &[7; 60]);
        let home = |raw| ("127.0.0.1".to_string(), raw);
        vec![home(broken), ("127.0.0.2".into(), forged), home(reply(0x0C, &[0; 30])), home(vec![]), home(real)]
    });
    let c = Controller::new(config(fake.port));
    let s = connect(&c).unwrap();
    assert_eq!((&s["firmware"], &s["serial"]), (&json!("@5-Axis v5.09"), &json!("G3-12345")));
    assert_eq!(s["status"]["progress"], 0);
}

#[test]
fn the_serial_number_comes_from_the_profile() {
    for (stated, said) in [("G3-Touch-7", Some("G3-7")), ("G3-21044", Some("G3-21044")), ("MASSO G3", None), ("masso6", None), ("G3-Touch-", None), ("", None)] {
        assert_eq!(millroom_masso::serial_of(stated).as_deref(), said, "{stated}");
    }
}
