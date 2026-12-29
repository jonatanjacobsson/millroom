//! One picture of the MASSO screen for everybody who looks, and what it says. A new one is asked for only while a page
//! or a client asks for the live view, and never faster than the machine can bear. The switch turns all of it off.
use super::base::*;
use super::http::Failure;
use super::{screen, Session};
use millroom_py::{os_error, value, Res};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// From the end of one picture to the next question. MASSO allows 2 s, and 5 s while it cuts.
const IDLE: Duration = Duration::from_secs(3);
const CUTTING: Duration = Duration::from_secs(6);
/// After an error, or a picture that took longer than SLOW.
const REST: Duration = Duration::from_secs(15);
const SLOW: Duration = Duration::from_secs(4);
/// The signal and the hours are asked for at most this often.
const HEALTH: Duration = Duration::from_secs(30);
/// Pictures with digits that Millroom does not know are kept, so that they can be taught. Not more than this many.
const UNREAD_KEPT: u64 = 12;
pub const OFF: &str = "The pictures of the MASSO screen are turned off in Millroom";

pub struct Shot {
    id: u64,
    /// Seconds since 1970, and the same moment on the steady clock.
    at: f64,
    taken: Instant,
    width: Value,
    height: Value,
    png: String,
    reading: Value,
}

#[derive(Default)]
pub struct Watch {
    shot: Option<Arc<Shot>>,
    count: u64,
    unread: u64,
    asking: bool,
    not_before: Option<Instant>,
    error: Option<String>,
    health: Option<(Instant, Value)>,
}

impl Session {
    fn switch(&self) -> std::path::PathBuf {
        self.kept.join("screen-off")
    }

    pub fn screen_on(&self) -> bool {
        !self.switch().exists()
    }

    /// The switch of the live view, for every page and client. It stays as it is over a restart.
    pub fn set_screen(&self, on: bool) -> Res<Value> {
        let path = self.switch();
        let done = if on {
            std::fs::remove_file(&path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        } else {
            std::fs::create_dir_all(&self.kept).and_then(|()| std::fs::write(&path, b"off\n"))
        };
        done.map_err(|e| os_error(&e, &path))?;
        Ok(self.last())
    }

    /// The last picture in words, without asking the machine.
    pub fn last(&self) -> Value {
        let w = crate::lock(&self.watch);
        let shot = w.shot.as_ref();
        json!({
            "on": self.screen_on(),
            "error": w.error,
            "id": shot.map(|s| s.id),
            "at": shot.map(|s| millroom_py::round(s.at, 1)),
            "age_s": shot.map(|s| millroom_py::round(s.taken.elapsed().as_secs_f64(), 1)),
            "reading": shot.map(|s| s.reading.clone()),
        })
    }

    /// The same, and a new picture is asked for when it is due. The answer does not wait for it.
    pub fn live(self: &Arc<Self>) -> Value {
        let linked = self.require().is_ok();
        let due = linked && self.screen_on() && {
            let mut w = crate::lock(&self.watch);
            let due = !w.asking && w.not_before.is_none_or(|at| Instant::now() >= at);
            w.asking |= due;
            due
        };
        if due {
            let own = self.clone();
            let begun = std::thread::Builder::new().name("masso-screen".into()).spawn(move || {
                let _ = own.shoot();
                crate::lock(&own.watch).asking = false;
            });
            if begun.is_err() {
                crate::lock(&self.watch).asking = false;
            }
        }
        self.last()
    }

    /// Asks for one picture and reads it. One at a time, and whoever asks too early gets the last answer again.
    fn shoot(&self) -> Res<Arc<Shot>> {
        let _one = crate::lock(&self.shooting);
        {
            let w = crate::lock(&self.watch);
            if w.not_before.is_some_and(|at| Instant::now() < at) {
                match (&w.error, &w.shot) {
                    (Some(e), _) => return value(e.clone()),
                    (None, Some(shot)) => return Ok(shot.clone()),
                    (None, None) => {}
                }
            }
        }
        let got = self.shoot_now();
        let cutting = self.state().status.as_ref().is_some_and(working);
        let mut w = crate::lock(&self.watch);
        let slow = got.as_ref().map_or(true, |(_, took)| *took > SLOW);
        w.not_before = Some(Instant::now() + if slow { REST } else if cutting { CUTTING } else { IDLE });
        match got {
            Ok((mut shot, _)) => {
                w.count += 1;
                shot.id = w.count;
                w.error = None;
                let shot = Arc::new(shot);
                w.shot = Some(shot.clone());
                Ok(shot)
            }
            Err(e) => {
                w.error = Some(e.text());
                Err(e)
            }
        }
    }

    fn shoot_now(&self) -> Res<(Shot, Duration)> {
        let id = self.require()?;
        let begun = Instant::now();
        let got = self.api.call("GET", &format!("/machines/{id}/screen?format=json"), None, PICTURE)?;
        let png = word(&got, "png");
        // The first bytes of every PNG.
        if !png.starts_with("iVBORw0KGgo") {
            return value("MASSO Link gave no picture");
        }
        let raw = crate::text::b64decode(png).ok_or("The picture could not be read")?;
        // MASSO Link may hold the question until the machine can answer; `ms` is the time of the picture itself.
        let took = got["ms"].as_u64().map_or(begun.elapsed(), Duration::from_millis).min(begun.elapsed());
        let reading = screen::read(&raw).unwrap_or_else(|e| json!({"readable": false, "why": e.text()}));
        self.keep_unread(&reading, &raw);
        let shot = Shot {
            id: 0,
            at: millroom_py::time::now() - took.as_secs_f64(),
            taken: Instant::now().checked_sub(took).unwrap_or(begun),
            width: got["width"].clone(),
            height: got["height"].clone(),
            png: png.into(),
            reading,
        };
        Ok((shot, took))
    }

    /// A failure here only loses the example.
    fn keep_unread(&self, reading: &Value, raw: &[u8]) {
        let some = reading["unread"].as_array().is_some_and(|u| !u.is_empty());
        let mut w = crate::lock(&self.watch);
        if some && w.unread < UNREAD_KEPT {
            w.unread += 1;
            let folder = self.kept.join("unread");
            let _ = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join(format!("{}.png", w.unread)), raw));
        }
    }

    fn shown(shot: &Shot) -> Value {
        json!({"id": shot.id, "width": shot.width, "height": shot.height, "at": millroom_py::round(shot.at, 1), "age_s": millroom_py::round(shot.taken.elapsed().as_secs_f64(), 1), "png": shot.png, "reading": shot.reading})
    }

    /// A new picture, as a PNG in base64, with what it says.
    pub fn screen(&self) -> Res<Value> {
        self.require()?;
        if !self.screen_on() {
            return value(OFF);
        }
        self.shoot().map(|s| Self::shown(&s))
    }

    /// The last picture. The machine is not asked.
    pub fn picture(&self) -> Res<Value> {
        let shot = crate::lock(&self.watch).shot.clone();
        shot.map_or_else(|| value("There is no picture yet"), |s| Ok(Self::shown(&s)))
    }

    /// The Wi-Fi signal and the hours of the spindle and the lubrication.
    pub fn health(&self) -> Res<Value> {
        let id = self.require()?;
        let _one = crate::lock(&self.checking);
        if let Some((_, had)) = crate::lock(&self.watch).health.as_ref().filter(|(at, _)| at.elapsed() < HEALTH) {
            return Ok(had.clone());
        }
        let ask = |what: &str| -> Result<Value, Failure> { self.api.call("GET", &format!("/machines/{id}/{what}"), None, QUESTION) };
        let (wifi, hours) = (ask("wifi"), ask("maintenance"));
        let problem = wifi.as_ref().err().or(hours.as_ref().err()).map(Failure::text);
        let out = json!({
            "at": millroom_py::time::now().round(),
            "wifi": wifi.ok().map(|w| json!({"dbm": w["rssi"], "percent": w["percent"], "quality": w["quality"], "channel": w["channel"]})),
            "spindle_hours": hours.as_ref().ok().map(|h| h["spindleHours"].clone()),
            "lubrication": hours.ok().map(|h| json!({"hours": h["lubricationHours"], "remind_hours": h["lubricationRemindHours"], "due": h["lubricationDue"]})),
            "problem": problem,
        });
        crate::lock(&self.watch).health = Some((Instant::now(), out.clone()));
        Ok(out)
    }
}
