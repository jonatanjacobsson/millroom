//! The F8 playbook of a reviewed job. Never a release to machine.
use crate::app::App;
use crate::util::{write, TempDir};
use millroom_playbook::generate;
use millroom_py::{dumps, get, get_true, item, sha256, strip, value, Kind, Res};
use serde_json::{json, Value};

impl App {
    fn hooked_review(&self, job: &Value, profile: Option<&Value>) -> Res<Value> {
        let Some(profile) = profile else { return self.review_job(job) };
        let result = self.analyze(job, profile, None)?;
        let folder = TempDir(crate::util::mkdtemp(&std::env::temp_dir(), "millroom-profile-")?);
        let path = folder.0.join("machine.json");
        write(&path, dumps(profile))?;
        self.review_analysis(result, Some(&path))
    }

    /// The same reviewed result as POST /api/review. A job that cannot be checked keeps the program review, BLOCKED.
    fn playbook_review(&self, job: &Value, profile: Option<&Value>) -> Res<Value> {
        let e = match self.hooked_review(job, profile) {
            Err(e) if matches!(e.kind, Kind::Value | Kind::Type | Kind::Key) => e,
            other => return other,
        };
        let Some(source) = job.get("source").and_then(Value::as_str).filter(|s| !strip(s).is_empty()) else {
            return Err(e);
        };
        let mut report = self.review(source, &profile.cloned().map_or_else(|| self.profile(), Ok)?, None)?;
        report["sha256"] = sha256(source.as_bytes()).into();
        crate::util::list_mut(&mut report, "errors").push(e.text().into());
        report["status"] = "BLOCKED".into();
        for k in ["missing", "limitations"] {
            crate::util::list_mut(&mut report, k);
        }
        Ok(json!({"job": job, "source": source, "report": report}))
    }

    pub fn playbook_request(&self, data: Option<&Value>, profile: Option<&Value>) -> Res<Value> {
        let own = profile.cloned().map_or_else(|| self.profile(), Ok)?;
        let guide = self.text("research/onefinity/guide.md")?;
        let sources = self.json("research/onefinity/sources.json")?;
        let book = |reviewed: &Value, from: &str| -> Res<Value> {
            // An archived program is shown as it was, with nothing measured since.
            let known = match reviewed["report"]["sha256"].as_str().filter(|_| from != "archive") {
                Some(sha) => self.profile_for(&own, &reviewed["job"], sha)?,
                None => own.clone(),
            };
            let mut book = generate(reviewed, &known, &guide, &sources)?;
            book["job_source"] = from.into();
            Ok(book)
        };
        let Some(data) = data else {
            let reviewed = self.playbook_review(&self.json("examples/setup.json")?, profile)?;
            let mut book = book(&reviewed, "examples/setup.json")?;
            book["example"] = true.into();
            return Ok(book);
        };
        if !data.is_object() {
            return value("Expected JSON object");
        }
        if let Some(archive) = get(data, "archive") {
            return book(&*self.archive_load(crate::archive::index(archive)?)?, "archive");
        }
        let mut job = data.get("job").filter(|j| j.is_object()).unwrap_or(data).clone();
        if let Some(source) = get_true(data, "source").filter(|_| job.get("source").is_none()) {
            job["source"] = source.clone();
        }
        let reviewed = self.playbook_review(&job, profile)?;
        if let Some(digest) = get_true(data, "report").and_then(|r| get_true(r, "sha256")) {
            if item(&reviewed, "report")?.get("sha256") != Some(digest) {
                return value("Submitted digest does not match the reviewed program");
            }
        }
        book(&reviewed, "reviewed job")
    }
}
