//! `plan_job`: one description becomes the jobs of a whole piece of work. Every job is drafted, reviewed and checked
//! for collisions like any other, with what the steps before it cut taken away.
use crate::app::App;
use crate::mcp::Mcp;
use crate::util::{list, read, resolve, text, without, write};
use millroom_py::{get, item, strip, value, Res};
use serde_json::{json, Value};

/// What a relief needs beside the plan's kind.
const RELIEF: [(&str, &str); 7] = [
    ("picture", "plan.picture: a .png or .jpg in the project folder"), ("name", "plan.name: letters and digits"), ("stock", "stock"),
    ("width", "plan.width: how wide the picture gets, mm"), ("depth", "plan.depth: from the highest to the lowest place, mm"),
    ("tolerance_mm", "plan.tolerance_mm: how far the result may be from the solid"),
    ("tools", "plan.tools: number, sku and stickout_mm of every cutter, the roughing one first"),
];

/// Jobs that are being planned and are not saved, by series and step. Read as if they were saved.
pub type Planned = std::collections::HashMap<(u64, u64), Value>;

/// Takes the jobs away again, also after an error.
struct Loan<'a>(&'a App);

impl Drop for Loan<'_> {
    fn drop(&mut self) {
        self.0.planned.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

impl App {
    /// Rectangles of boards that were left over: GET lists them, POST {job} adds one and {used: id} takes one away.
    pub fn offcuts(&self, data: Option<&Value>) -> Res<Value> {
        let rows = self.saved("offcuts")?;
        let rows = rows.as_array().map_or(&[][..], Vec::as_slice);
        let gone: Vec<&Value> = rows.iter().filter_map(|r| get(&r["data"], "used")).collect();
        let kept = || rows.iter().filter(|r| get(&r["data"], "used").is_none() && !gone.contains(&&r["id"]));
        let Some(data) = data else { return Ok(json!({"offcuts": kept().collect::<Vec<_>>()})) };
        if let Some(id) = get(data, "used") {
            return match kept().any(|r| r["id"] == *id) {
                true => self.save("offcuts", json!({"used": id})),
                false => value("There is no such offcut"),
            };
        }
        let mut row = json!({});
        for key in ["width", "height", "thickness"] {
            match data.get(key).and_then(Value::as_f64).filter(|v| *v > 0.0 && *v < 10000.0) {
                Some(v) => row[key] = v.into(),
                None => return value(format!("{key} required: mm")),
            }
        }
        for key in ["material", "from"] {
            match data.get(key).and_then(Value::as_str).map(strip).filter(|t| !t.is_empty() && t.chars().count() <= 200) {
                Some(t) => row[key] = t.into(),
                None if key == "from" => {}
                None => return value("material required"),
            }
        }
        self.save("offcuts", row)
    }
}

impl Mcp {
    /// Boards from the shelf before the stated ones, when the plan asks for them.
    fn with_offcuts(&self, job: &mut Value) -> Res<Vec<Value>> {
        if job["plan"]["offcuts"] != true {
            return Ok(vec![]);
        }
        let material = job["material"].as_str().map(|m| strip(m).to_lowercase()).unwrap_or_default();
        let mut boards = match &job["plan"]["boards"] {
            Value::Array(b) if !b.is_empty() => b.clone(),
            _ => vec![json!({"stock": item(job, "stock")?, "count": job["plan"].get("count").cloned().unwrap_or(json!(1))})],
        };
        let Some(s) = millroom_cam::box_of(Some(&boards[0]["stock"])) else { return value("stock must be six numbers") };
        let thick = s[5] - s[2];
        let shelf = self.page("/api/offcuts", None, 8.0)?;
        let mut used: Vec<Value> = list(&shelf, "offcuts")
            .iter()
            .filter(|o| {
                let d = &o["data"];
                d["material"].as_str().is_some_and(|m| m.to_lowercase() == material) && d["thickness"].as_f64().is_some_and(|t| (t - thick).abs() < 0.05)
            })
            .cloned()
            .collect();
        let size = |o: &Value| ["width", "height"].map(|k| o["data"][k].as_f64().unwrap_or(0.0));
        used.sort_by(|a, b| size(a).iter().product::<f64>().total_cmp(&size(b).iter().product()));
        used.truncate(20);
        for (i, o) in used.iter().enumerate() {
            let [w, h] = size(o);
            boards.insert(i, json!({"name": format!("offcut {}", o["id"]), "stock": [0, 0, s[2], w, h, s[5]]}));
        }
        job["plan"]["boards"] = boards.into();
        Ok(used)
    }

    pub(crate) fn plan_job(&self, args: &Value) -> Res<Value> {
        let Some(mut job) = args.get("job").filter(|j| j.is_object()).cloned() else { return value("job required") };
        if job["plan"]["kind"] == "relief" {
            return self.relief(&job);
        }
        let shelf = self.with_offcuts(&mut job)?;
        let plan_kind = job["plan"]["kind"].as_str().map(String::from);
        let plan = millroom_layout::plan(&job).or_else(value)?;
        let save = args.get("save") == Some(&json!(true));
        let label = |k: &str| args.get(k).and_then(Value::as_str).map(strip).filter(|t| !t.is_empty());
        if save && (label("project").is_none() || label("name").is_none()) {
            return value("project (the thing being made) and name (of the programs) are required to save");
        }
        let boards = plan.steps.iter().map(|s| s.board).max().map_or(0, |b| b + 1) as u64;
        // a number that nobody has used yet, only for this check
        let first = self.page("/api/series", None, 8.0)?["next"].as_u64().unwrap_or(1).min(999 - boards.min(900));
        let _one = self.app.plan_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _loan = Loan(&self.app);
        let (mut rows, mut jobs, mut open, mut last) = (vec![], vec![], 0, (usize::MAX, 0u64));
        for step in &plan.steps {
            last = if last.0 == step.board { (step.board, last.1 + 1) } else { (step.board, 1) };
            let number = first + step.board as u64;
            let mut job = step.job.clone();
            // The planner winds its programs around a bar along X. In the box the bar lies along Y.
            if plan_kind.as_deref().is_some_and(|k| k == "around" || k == "sides") && crate::sunk::is_sunk(&job)? {
                job["source"] = crate::sunk::along_y(text(&job, "source")?)?.into();
            }
            let name = [label("name").unwrap_or(""), &step.name].join(" ").trim().to_string();
            job["series"] = json!({"number": number, "step": last.1, "name": name});
            if let Some(axis) = step.turned {
                job["series"]["turned"] = axis.to_string().into();
            }
            let drafted = match job.get("source") {
                Some(source) => self.review_nc(&json!({"source": source, "job": job}))?,
                None => {
                    let draft = |job: &Value| self.draft_nc(&json!({"job": job}));
                    let mut drafted = draft(&job)?;
                    if drafted["drafted"] == true {
                        let (kept, found) = self.app.iterate(drafted, draft)?;
                        drafted = kept;
                        drafted["validation_loop"] = found;
                    }
                    drafted
                }
            };
            if drafted["status"] == "NEEDS INPUT" {
                return Ok(drafted);
            }
            let done = drafted["job"].clone();
            let found = &drafted["validation_loop"];
            open += list(found, "findings").len();
            let source = drafted["source"].as_str().unwrap_or("");
            rows.push(json!({
                "board": step.board + 1, "step": last.1, "name": name, "do": step.doing, "turned": step.turned.map(String::from),
                "cutter": done["tool"]["name"], "stock": done["stock"], "lines": source.lines().count(), "out": drafted["out"],
                "result": found["result"], "findings": found["findings"], "not_checked": found["not_checked"],
                "series_problems": drafted["report"]["series"]["problems"],
            }));
            // only what is worth reading: the numbers are in the answer of run_job for the step
            let says: Vec<&Value> = list(&drafted["advice"], "cuts").iter().flat_map(|c| list(c, "says")).collect();
            if !says.is_empty() {
                rows.last_mut().unwrap()["advice"] = json!(says);
            }
            let mut done = done;
            done["source"] = source.into();
            self.app.planned.lock().unwrap_or_else(|e| e.into_inner()).insert((number, last.1), done.clone());
            jobs.push((step.board, done));
        }
        let mut out = json!({
            "planned": true, "facts": plan.facts, "steps": rows, "findings": open, "saved": false, "status": "BLOCKED",
            "note": "Each step is an ordinary job. job.json and source.nc are in its out folder. Do the steps in this order. No machining authorized.",
        });
        if !save {
            return Ok(out);
        }
        if open > 0 {
            out["not_saved"] = "There are findings. Correct the plan and call plan_job again.".into();
            return Ok(out);
        }
        let mut numbers: Vec<u64> = vec![];
        for (k, (board, mut job)) in jobs.into_iter().enumerate() {
            let series = &mut job["series"];
            let mut data = json!({"project": label("project"), "board": label("board").unwrap_or(label("name").unwrap_or(""))});
            if boards > 1 {
                data["board"] = format!("{} {}", data["board"].as_str().unwrap_or(""), board + 1).into();
            }
            match numbers.get(board) {
                Some(n) => series["number"] = (*n).into(),
                None => {
                    series.as_object_mut().map(|s| s.shift_remove("number"));
                    if let (0, Some(p)) = (board, label("picture")) {
                        data["picture"] = self.picture_text(p)?.into();
                    }
                }
            }
            data["job"] = if job.get("operations").is_some() { without(&job, &["source"]) } else { job };
            let saved = self.page("/api/series", Some(&data), 60.0)?;
            if numbers.len() == board {
                numbers.push(item(item(&saved, "series")?, "number")?.as_u64().unwrap_or(0));
            }
            out["steps"][k]["file"] = item(&saved, "file")?.clone();
        }
        out["saved"] = true.into();
        // the shelf: what was used is gone, what was left over is there
        if job["plan"]["offcuts"] == true {
            let names: Vec<String> = list(&plan.facts, "boards").iter().filter_map(|b| b["board"].as_str().map(String::from)).collect();
            for o in shelf.iter().filter(|o| names.contains(&format!("offcut {}", o["id"]))) {
                self.page("/api/offcuts", Some(&json!({"used": o["id"]})), 8.0)?;
            }
            let mut kept = vec![];
            for (i, b) in list(&plan.facts, "boards").iter().enumerate().filter(|(_, b)| b["offcut"].is_object()) {
                let mut row = b["offcut"].clone();
                row["material"] = job["material"].clone();
                row["from"] = format!("{:03}", numbers.get(i).copied().unwrap_or(0)).into();
                kept.push(self.page("/api/offcuts", Some(&row), 8.0)?["id"].clone());
            }
            out["offcuts_saved"] = kept.into();
        }
        Ok(out)
    }

    /// A picture to a solid, and the solid to the programs and the comparison of run_model.
    fn relief(&self, job: &Value) -> Res<Value> {
        let plan = &job["plan"];
        let mut missing: Vec<&str> = vec![];
        for (key, why) in RELIEF {
            let given = if key == "stock" { job.get(key) } else { get(plan, key) };
            if given.is_none_or(Value::is_null) {
                missing.push(why);
            }
        }
        if !missing.is_empty() {
            return Ok(json!({"planned": false, "status": "NEEDS INPUT", "missing": missing, "note": "Keep missing setup explicit."}));
        }
        let Some(stock) = millroom_cam::box_of(job.get("stock")) else { return value("stock must be six numbers") };
        let root = resolve(&self.app.root);
        let path = resolve(&root.join(plan["picture"].as_str().unwrap_or("")));
        if !path.starts_with(&root) || !path.is_file() {
            return value("plan.picture must name a .png or .jpg file inside the project folder");
        }
        let picture = millroom_layout::relief::decode(&read(&path)?).or_else(value)?;
        let (stl, facts) = millroom_layout::relief::relief(&picture, &stock, plan).or_else(value)?;
        let file = self.out("relief")?.join("model.stl");
        write(&file, stl)?;
        let model = self.relative(&file);
        let mut own = json!({
            "part": {"name": plan["name"], "model": model}, "mode": "planar", "stock": job["stock"], "tolerance_mm": plan["tolerance_mm"],
            "tools": plan["tools"], "setups": [{"name": "top", "fixtures": job.get("fixtures").cloned().unwrap_or(json!([]))}],
        });
        for key in ["settings", "per_tool"] {
            if let Some(v) = get(plan, key) {
                own[key] = v.clone();
            }
        }
        let rounds = get(plan, "rounds").cloned().unwrap_or(json!(4));
        let mut out = self.app.run_model(&json!({"plan": own, "rounds": rounds}))?;
        out["relief"] = facts;
        out["model"] = model.into();
        Ok(out)
    }
}
