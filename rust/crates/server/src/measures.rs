//! The measuring steps of the app: `/api/measures`, and what a review takes from them (see millroom_model::measures).
use crate::app::App;
use millroom_model::{machine, measures};
use millroom_py::Res;
use serde_json::{json, Value};

impl App {
    /// What has been measured, and stores more. `asks_reach`: the ends of the axes and the height of the nut are not
    /// known. In the workshop's own folder they are, so they are not asked for there.
    pub fn measures(&self, data: Option<&Value>) -> Res<Value> {
        if let Some(data) = data {
            let new = measures::changed(&self.root, data, &self.ends()?, measures::now())?;
            let file = self.root.join(measures::FILE);
            let part = file.with_extension("new");
            crate::util::mkdirs(&self.root.join("out"))?;
            crate::util::write(&part, millroom_py::dumps_as(&new, millroom_py::json::INDENT))?;
            crate::util::rename(&part, &file)?;
        }
        let mut out = measures::read(&self.root);
        out["asks_reach"] = machine::limits(&self.root).is_some().into();
        out["now"] = measures::now().into();
        Ok(out)
    }

    /// How far each axis goes in the machine's own numbers. Only as read from the controller: the working area in the
    /// start guide is the size in the name of the machine, and does not say where the machine counts from.
    fn ends(&self) -> Res<Value> {
        if machine::limits(&self.root).is_some() {
            return Ok(measures::read(&self.root)["machine"]["ends_mm"].take());
        }
        Ok(self.controller_limits()?["travel"].take())
    }

    /// The zero of a measured program for the collision check, where the ends of X, Y and Z are known too.
    pub fn measured_zero(&self, sha: &str) -> Res<Option<Value>> {
        let Some(mut p) = measures::for_program(&self.root, sha, measures::now()) else { return Ok(None) };
        let ends = self.ends()?;
        let known = ["X", "Y", "Z"].iter().all(|a| p["zero_mm"][*a].is_number() && ends[*a].is_array());
        Ok(known.then(|| p["zero_mm"].take()))
    }

    /// {travel, g54} for a program that was measured, as the checks take it.
    fn measured_place(&self, job: &Value, p: &Value) -> Res<Value> {
        let place = json!({"travel": self.ends()?, "g54": p["zero_mm"]});
        Ok(if crate::sunk::is_sunk(job)? { crate::sunk::limits(place) } else { place })
    }

    /// The profile for one program: with its zero, its cutter and its heights, if they were measured for these bytes.
    pub fn profile_for(&self, cfg: &Value, job: &Value, sha: &str) -> Res<Value> {
        let mut cfg = cfg.clone();
        if let Some(p) = measures::for_program(&self.root, sha, measures::now()) {
            measures::fill_program(&mut cfg, &p, &self.measured_place(job, &p)?);
        }
        Ok(cfg)
    }
}
