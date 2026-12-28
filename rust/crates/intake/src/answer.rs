//! From the conversation to the labeled spec, what is missing, and the job when it is exact.
use crate::build::{build, kind};
use crate::rx::{guarded, re};
use crate::spec::{
    cut_values, example_tool, fixtures, form_stock, r, real_form_stock, stock_box, tool_diameter, Spec, Stock,
    DEMO_CUT,
};
use crate::talk::{brief_text, conversation_turns, merge, State};
use crate::toolbox::toolbox;
use crate::turn::Feature;
use crate::{show, unique};
use millroom_py::{get, get_true, number, str, strip, truthy, type_error, Num, Res};
use serde_json::{json, Map, Value};

/// Return the labeled spec, what blocks drafting and the job when it is exact.
pub fn intake(brief: Option<&Value>, job: Option<&Value>, history: Option<&Value>, synthetic: bool) -> Res<Value> {
    guarded(|| answer(brief, job, history, synthetic))
}

fn answer(brief: Option<&Value>, job: Option<&Value>, history: Option<&Value>, synthetic: bool) -> Res<Value> {
    let mut job = job.filter(|j| j.is_object()).cloned().unwrap_or_else(|| json!({}));
    let old_example = job.get("shape").is_some_and(|s| {
        s.get("kind").and_then(Value::as_str) == Some("sheet") && s.get("synthetic").is_some_and(truthy)
    });
    if let (true, Some(fields)) = (old_example, job.as_object_mut()) {
        for key in ["stock", "material", "shape", "fixtures", "breakthrough_allowance_mm"] {
            fields.shift_remove(key);
        }
    }
    let mut state = merge(&conversation_turns(brief, history)?);
    let brief = brief_text(brief)?;
    let text = state.turns.join("\n");
    let lower = text.to_lowercase();
    let current = brief.to_lowercase();
    let example = synthetic || state.example;
    let wants_lua = re!(r"\blua\b").is(&current);
    let wants_app = ["action button", "lua app", "event script"].iter().any(|w| current.contains(w));
    let mut spec = Spec::default();
    if state.allowance.is_none() && same_setup(&state, &job) {
        let typed = job.get("breakthrough_allowance_mm").and_then(number).filter(|v| v.f() >= 0.0);
        state.allowance = typed.map(|v| (v, "current setup form".into()));
    }
    for (label, source) in &state.unsupported {
        spec.need(
            format!("unsupported: {label}"),
            format!("cannot honor {label} (“{source}”); change or drop it"),
        );
    }

    let (tool, tool_assumed) = example_tool(&job, state.cutter.as_ref().map(|c| c.0));
    let diameter = tool_diameter(&tool);
    let tool_name = tool.get("name").cloned().unwrap_or(Value::Null);
    if let Some((size, source)) = &state.cutter {
        spec.supplied("tool.diameter", *size, source);
        if size.f() <= 0.0 {
            spec.need("tool.diameter", "a cutter diameter above zero");
        }
    } else {
        let source = if tool_assumed {
            "labeled example cutter".to_string()
        } else {
            format!("current tool selection: {}", str(&tool_name))
        };
        spec.add("tool.diameter", diameter.json(), "assumed", &source);
    }
    if tool_assumed {
        spec.add("tool", tool_name, "assumed", "example flute, stickout and holder; not a measured assembly");
    }

    let form_material = get_true(&job, "material").filter(|m| {
        let text = str(m);
        state.stock.is_empty() && !matches!(strip(&text), "" | "Synthetic stock")
    });
    let material: Option<Value> = if let Some(said) = &state.material {
        spec.add("material", said.as_str(), "supplied", said);
        Some(said.as_str().into())
    } else if let Some(material) = form_material {
        spec.add("material", material.clone(), "assumed", "current setup form");
        Some(material.clone())
    } else {
        spec.add("material", Value::Null, "missing", "");
        None
    };
    match &state.tolerance {
        Some((value, source)) => spec.supplied("tolerance", *value, source),
        None => spec.add("tolerance", Value::Null, "missing", ""),
    }

    let has = |kinds: &[&str]| state.features.iter().any(|f| kinds.contains(&f.kind));
    let shape_kind = if has(&["pocket"]) {
        Some("pocket")
    } else if has(&["round", "hole"]) {
        Some("circle")
    } else {
        None
    };

    let mut built = None;
    let mut nested = None;
    if state.toolbox {
        if let Some(made) = toolbox(&state, &job, &tool, &mut spec)? {
            let plain = json!("Synthetic plywood example");
            let mut out = Map::new();
            out.insert("brief".into(), "Synthetic example · nested toolbox sheet".into());
            out.insert("material".into(), material.clone().filter(|m| m != "plywood").unwrap_or(plain));
            out.insert("stock".into(), stock_json(&made.stock));
            out.insert("fixtures".into(), json!([]));
            out.insert("tool".into(), Value::Object(tool));
            out.insert("shape".into(), made.shape);
            out.insert("synthetic".into(), json!(true));
            if let Some((value, _)) = &state.allowance {
                out.insert("breakthrough_allowance_mm".into(), value.json());
            }
            built = Some(out);
            nested = Some(made.nested);
        }
    } else if !wants_app || !state.features.is_empty() {
        if state.features.is_empty() {
            state.features.extend(implied_feature(&job, &lower, example));
        }
        if state.features.is_empty() {
            spec.need("features", "what to cut: pocket, hole, groove or cut-out part, with sizes");
        }
        let mut stock = stock_box(&state, &job, example, &mut spec);
        if state.stock.get('z').is_none() && stock.is_none() {
            let thick = state.features.iter().find_map(|f| f.get("thickness")).cloned();
            if let (Some(z), Some(_), Some(_)) = (thick, state.stock.get('x'), state.stock.get('y')) {
                state.stock.set('z', z);
                spec.remove("stock.z");
                stock = stock_box(&state, &job, example, &mut spec);
            }
        }
        let fixtures = fixtures(&state, &job, example, &mut spec);
        let cut = cut_values(&state, &job, diameter, &mut spec);
        let (entries, through) = build(&state, &job, example, stock.as_ref(), &tool, &cut, &mut spec)?;
        if let Some((radius, source)) = &state.corner_radius {
            spec.supplied("corner_radius", *radius, source);
            let made = diameter.f() / 2.0;
            if (radius.f() - made).abs() > 1e-9 {
                let ask = format!(
                    "corner radius {} mm cannot be made; inside corners take the cutter radius {} mm",
                    radius.g(),
                    Num::F(made).g()
                );
                spec.need("corner_radius", ask);
            }
        }
        if let (true, Some(stock), false) = (spec.blocking.is_empty(), stock, entries.is_empty()) {
            let assumed = DEMO_CUT.iter().any(|(k, _)| spec.status(k) == Some("assumed"));
            let mut out = Map::new();
            out.insert("brief".into(), title(&entries, &stock, material.as_ref(), example)?.into());
            out.insert("request".into(), text.as_str().into());
            out.insert(
                "material".into(),
                material.clone().unwrap_or_else(|| "Unspecified material (example)".into()),
            );
            out.insert("stock".into(), stock_json(&stock));
            out.insert("fixtures".into(), fixtures);
            out.insert("tool".into(), Value::Object(tool));
            out.insert("synthetic".into(), (example || assumed || tool_assumed).into());
            match &state.allowance {
                Some((value, _)) => {
                    out.insert("breakthrough_allowance_mm".into(), value.json());
                }
                None if through => return type_error("A through cut has no breakthrough allowance"),
                None => {}
            }
            place_geometry(&mut out, entries, wants_lua);
            built = Some(out);
        }
    }
    Ok(Answer { brief, state, spec, built, material, nested, wants_lua, wants_app, example, shape_kind, job }.json())
}

/// The form's allowance only counts for the stock it was typed for.
fn same_setup(state: &State, job: &Value) -> bool {
    state.stock.is_empty()
        || form_stock(job).is_some_and(|form| {
            [('x', form[3]), ('y', form[4]), ('z', -form[2])]
                .iter()
                .all(|(axis, size)| state.stock.get(*axis).is_some_and(|s| s.0 == *size))
        })
}

fn stock_json(stock: &Stock) -> Value {
    stock.iter().map(|v| v.json()).collect()
}

/// A feature nobody described: the one in the form when the brief points at it, or an example.
fn implied_feature(job: &Value, lower: &str, example: bool) -> Option<Feature> {
    let like = |form: Option<&Value>| match form.and_then(|f| f.get("kind")).and_then(Value::as_str) {
        Some("pocket") => "pocket",
        Some("circle") => "round",
        _ => "groove",
    };
    if example {
        let kind = if re!(r"\b(?:groove|centerline|rectang\w*|rektang\w*)\b").is(lower) {
            "groove"
        } else if re!("«POCKET»").is(lower) {
            "pocket"
        } else if re!("«ROUND»|«HOLE»").is(lower) {
            "round"
        } else {
            like(job.get("shape"))
        };
        return Some(Feature::new(kind, "example request"));
    }
    if !re!(r"\b(?:current|this|the)\s+(?:form|setup|job)\b|\bnuvarande\b|\bformuläret\b").is(lower) {
        return None;
    }
    let source = "current setup form";
    let form = get_true(job, "shape").or_else(|| job.get("rectangle")).filter(|f| f.is_object())?;
    let known = match get(form, "kind") {
        None => true,
        Some(k) => matches!(k.as_str(), Some("rectangle" | "pocket" | "circle")),
    };
    if !known || real_form_stock(job).is_none() {
        return None;
    }
    let of = |key: &str| form.get(key).and_then(number);
    let mut feature = Feature::new(like(Some(form)), source);
    for key in ["width", "height", "diameter", "depth"] {
        if let Some(value) = of(key) {
            feature.set(key, (value, source.into()));
        }
    }
    feature.coords = of("x").zip(of("y")).map(|at| (vec![at], source.into()));
    Some(feature)
}

fn title(entries: &[Map<String, Value>], stock: &Stock, material: Option<&Value>, example: bool) -> Res<String> {
    let mut first = format!("Stock {} × {} × {} mm", stock[3].g(), stock[4].g(), (-stock[2]).g());
    match material {
        Some(Value::String(m)) => first += &format!(" {m}"),
        Some(_) => return type_error("The material must be text"),
        None => {}
    }
    let mut groups: Vec<(String, usize)> = Vec::new();
    for entry in entries {
        let size = |key: &str| crate::spec::fmt(entry.get(key).and_then(number));
        let text = match kind(entry) {
            Some("circle") => {
                let round = entry.get("name").and_then(Value::as_str).is_some_and(|n| n.starts_with("round"));
                let what = if round { "round pocket" } else { "hole" };
                format!("{what} Ø{} × {}", size("diameter"), size("depth"))
            }
            Some("profile") => format!("part {} × {}", size("width"), size("height")),
            other => {
                let what = other.unwrap_or("groove");
                format!("{what} {} × {} × {}", size("width"), size("height"), size("depth"))
            }
        };
        match groups.iter_mut().find(|(t, _)| *t == text) {
            Some(group) => group.1 += 1,
            None => groups.push((text, 1)),
        }
    }
    let mut bits = vec![first];
    bits.extend(groups.into_iter().map(|(text, n)| if n > 1 { format!("{n} × {text}") } else { text }));
    Ok(format!("{}{}", if example { "Synthetic example · " } else { "" }, bits.join(" · ")))
}

fn place_geometry(out: &mut Map<String, Value>, mut entries: Vec<Map<String, Value>>, wants_lua: bool) {
    if entries.len() > 1 || kind(&entries[0]) == Some("profile") {
        out.insert("operations".into(), entries.into_iter().map(Value::Object).collect());
        return;
    }
    let mut entry = entries.remove(0);
    entry.shift_remove("name");
    if kind(&entry).is_some() {
        out.insert("shape".into(), Value::Object(entry));
    } else {
        out.insert("rectangle".into(), Value::Object(entry));
        if wants_lua {
            out.insert("generator".into(), "lua".into());
        }
    }
}

struct Answer<'a> {
    brief: &'a str,
    state: State,
    spec: Spec,
    built: Option<Map<String, Value>>,
    material: Option<Value>,
    nested: Option<Value>,
    wants_lua: bool,
    wants_app: bool,
    example: bool,
    shape_kind: Option<&'static str>,
    job: Value,
}

impl Answer<'_> {
    /// What the user stated, in the form of a job.
    fn supplied(&self) -> (Value, Vec<&'static str>) {
        let mut supplied = Map::new();
        let mut derived = Vec::new();
        let said = |key: &str| {
            let stated = self.spec.status(key) == Some("supplied");
            self.spec.fields.get(key).filter(|_| stated).and_then(|f| number(&f["value"]))
        };
        if let (Some(x), Some(y), Some(z)) = (said("stock.x"), said("stock.y"), said("stock.z")) {
            supplied.insert("stock".into(), json!([0, 0, r(-z.f()).json(), x.json(), y.json(), 0]));
            derived.push("G54 at the lower-left stock corner, top Z0");
        }
        if let (Some(material), Some(_)) = (&self.material, &self.state.material) {
            supplied.insert("material".into(), material.clone());
        }
        if let Some(f) = self.state.features.first() {
            let size = |key: &str| f.num(key).map(Num::f);
            if let (Some(w), Some(h), "pocket" | "groove") = (size("width"), size("height"), f.kind) {
                let key = if f.kind == "pocket" { "finished" } else { "centerline" };
                supplied.insert(key.into(), json!({"width": w, "height": h}));
            }
            if let Some(d) = size("diameter") {
                supplied.insert("finished_diameter".into(), d.into());
            }
            if let Some((points, _)) = &f.coords {
                supplied.insert("start".into(), json!({"x": points[0].0.f(), "y": points[0].1.f()}));
            }
            if let Some(d) = size("depth") {
                supplied.insert("depth".into(), d.into());
            }
        }
        if self.state.toolbox && !self.state.sizes.is_empty() {
            let sizes: Map<String, Value> =
                self.state.sizes.iter().map(|(k, (v, _))| (k.to_string(), v.json())).collect();
            supplied.insert("box".into(), Value::Object(sizes));
            derived.push("Brief sizes converted to millimetres when a unit was stated");
        }
        (Value::Object(supplied), derived)
    }

    /// Setup data a draft can do without, but a real job cannot.
    fn open_setup(&self) -> Vec<String> {
        let mut setup = Vec::new();
        let mut open = |test: bool, text: &str| {
            if test {
                setup.push(text.to_string());
            }
        };
        let status = |key: &str| self.spec.status(key);
        open(status("material") == Some("missing"), "material and grade");
        if !self.wants_app {
            open(status("tolerance") == Some("missing"), "tolerance and inspection");
            open(status("fixtures") != Some("supplied"), "fixture and clamp positions");
            let cut = DEMO_CUT.iter().any(|(k, _)| status(k) != Some("supplied"));
            open(cut, "tool, feed, plunge and spindle data");
            open(status("stepover") == Some("assumed") && self.shape_kind.is_some(), "stepover");
        }
        if let Some((value, _)) = &self.state.tolerance {
            setup.push(format!(
                "inspection of the stated ±{} mm tolerance (the draft does not verify it)",
                value.g()
            ));
        }
        setup
    }

    fn json(mut self) -> Value {
        let (supplied, derived) = self.supplied();
        let setup = self.open_setup();
        let state = &self.state;
        let has_part = !state.features.is_empty() || state.toolbox;
        let needs_part = !self.wants_app || has_part;
        let ready = self.spec.blocking.is_empty() && (!needs_part || self.built.is_some());
        if !ready {
            // No draft, so no demo cutter or cutting values were applied to anything.
            let example_cutter = self.spec.fields.contains_key("tool");
            let keys = ["tool", "tool.diameter", "stepover", "toolbox.breakthrough"];
            for key in keys.into_iter().chain(DEMO_CUT.map(|(k, _)| k)) {
                if self.spec.status(key) == Some("assumed") && (key != "tool.diameter" || example_cutter) {
                    self.spec.fields.shift_remove(key);
                }
            }
        }
        let mut unsupported: Vec<String> =
            state.unsupported.iter().map(|(label, source)| format!("{label} (“{source}”)")).collect();
        let mut asks = Vec::new();
        for (key, ask) in self.spec.blocking.iter().zip(&self.spec.asks) {
            if key.starts_with("unsupported: ") {
                continue;
            }
            let refused =
                re!(r"cannot|not supported|does not fit|do not fit|deeper than|must be|frees the").is(ask);
            if refused { unsupported.push(ask.clone()) } else { asks.push(ask.clone()) }
        }
        let mut asks = unique(asks);
        if let Some(inches) = unsupported.iter().find(|u| u.starts_with("inch dimensions")) {
            // Numbers read from inch text are meaningless as millimetres, so report only that.
            unsupported = vec![inches.clone()];
            asks = vec!["all sizes again in millimetres".into()];
        }
        let unsupported = unique(unsupported);
        let mut missing = asks.clone();
        missing.extend(setup);
        if supplied.get("stock").is_none()
            && form_stock(&self.job).is_none()
            && !missing.iter().any(|m| m.contains("stock"))
        {
            missing.push("stock dimensions".into());
        }

        let mut understood = Vec::new();
        let mut assumed = Vec::new();
        for (key, field) in &self.spec.fields {
            let text = format!("{key} = {}", show(&field["value"]));
            match field["status"].as_str() {
                Some("supplied") => understood.push(text),
                Some("assumed") if key != "nesting" => assumed.push(match field["source_text"].as_str() {
                    Some(source) if !source.is_empty() => format!("{text} ({source})"),
                    _ => text,
                }),
                _ => {}
            }
        }
        let questions = unique(self.spec.asks.iter().chain(&missing).cloned().collect());
        let nested = self.nested.map(|n| {
            let names: Vec<&Value> = n["parts"].as_array().into_iter().flatten().map(|p| &p["name"]).collect();
            json!({"parts": names, "sheet": n["sheet"], "length": n["length"], "width": n["width"], "height": n["height"]})
        });
        json!({
            "brief": self.brief,
            "status": if ready { "READY" } else { "NEEDS INPUT" },
            "spec": self.spec.fields,
            "unsupported": unsupported,
            "missing": missing,
            "blocking": self.spec.blocking,
            "job": self.built.filter(|_| ready),
            "understood": understood,
            "assumed": assumed,
            "questions": questions,
            "asks": asks,
            "supplied": supplied,
            "derived": derived,
            "wants_lua": self.wants_lua,
            "wants_app": self.wants_app,
            "example": self.example,
            "sheet": state.toolbox || state.features.iter().any(|f| f.kind == "part"),
            "toolbox": state.toolbox,
            "shape_kind": self.shape_kind,
            "has_part": has_part,
            "form_has_setup": get_true(&self.job, "stock").is_some() && get_true(&self.job, "tool").is_some(),
            "preview_now": ready && !self.wants_app,
            "nested": nested,
        })
    }
}
