//! Export one reviewed NC program as bytes. No controller access and no USB storage.
use crate::app::App;
use crate::util::{list, mkdirs, mkdtemp};
use crate::workshop::check_size;
use millroom_draft::group_findings;
use millroom_py::{clip, get_true, sha256, str, strip, time::stamp, value, Res};
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

const NO_SETUP: &str = "job setup not provided · stock, fixtures and tool are unchecked; export {job} instead";

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.nfkd().filter(char::is_ascii) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = clip(out.trim_matches('-'), 32).trim_matches('-');
    if out.is_empty() { "program".into() } else { out.into() }
}

impl App {
    /// `{filename, nc, status, sha256, review}` for `{job}` or `{nc}`.
    pub fn export(&self, data: &Value) -> Res<Value> {
        let (job, report, nc) = match (data.get("job"), data.get("nc")) {
            (Some(job), None) => {
                if !job.is_object() {
                    return value("job must be an object");
                }
                let mut result = self.analyze(job, &self.profile()?, None)?;
                let nc = str(&result["source"]);
                (Some(result["job"].take()), Some(result["report"].take()), nc)
            }
            (None, Some(nc)) => {
                let Some(nc) = nc.as_str().filter(|s| !strip(s).is_empty()) else {
                    return value("nc must be a non-empty program");
                };
                check_size(nc)?;
                (None, None, nc.to_string())
            }
            _ => return value("Send exactly one of job or nc"),
        };
        let base = self.root.join("out/export");
        mkdirs(&base)?;
        let folder = mkdtemp(&base, &format!("{}-", stamp()))?;
        let hooked =
            self.post_create_review(nc.as_bytes(), &folder, job.as_ref(), None, "export.nc.draft.txt", false)?;
        let reviewed = &hooked["mill_review"];
        let mut status = str(&hooked["status"]);
        let mut errors = list(reviewed, "errors").to_vec();
        let mut missing = list(reviewed, "missing").to_vec();
        if job.is_none() {
            status = "BLOCKED".into();
            errors.push(NO_SETUP.into());
            missing.push("job setup".into());
        }
        let digest = sha256(nc.as_bytes());
        let prefix = if status == "MANUAL REVIEW" { "REVIEW" } else { "BLOCKED" };
        let in_series = job.as_ref().map(crate::series::filename).transpose()?.flatten();
        let filename = match in_series {
            Some(name) => format!("{}-{prefix}-{}.nc", name.trim_end_matches(".nc"), &digest[..8]),
            None => {
                let brief = job.as_ref().and_then(|j| get_true(j, "brief")).map_or_else(|| "program".into(), str);
                format!("{prefix}-{}-{}.nc", slug(&brief), &digest[..8])
            }
        };
        let limits = report.as_ref().unwrap_or(&reviewed["report"]);
        Ok(json!({
            "filename": filename,
            "nc": nc,
            "status": status,
            "sha256": digest,
            "review": {
                "status": status,
                "findings": group_findings(&errors),
                "errors": errors,
                "missing": missing,
                "limitations": get_true(limits, "limitations").cloned().unwrap_or_else(|| json!([])),
                "revision": report.as_ref().map(|r| r["revision"].clone()),
                "out": crate::util::relative(&folder, &self.root),
                "authorized": false,
            },
        }))
    }
}
