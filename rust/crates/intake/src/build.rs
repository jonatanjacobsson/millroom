//! Merged features become operation entries with exact positions.
use crate::rx::re;
use crate::spec::{fmt, form_geometry, nullable, r, tool_diameter, Cut, Spec, Stock, TAB};
use crate::talk::State;
use crate::turn::Feature;
use millroom_py::{number, type_error, Num, Res};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

type Entry = Map<String, Value>;

struct Op {
    entry: Entry,
    through: bool,
    name: String,
}

impl Op {
    fn num(&self, key: &str) -> Option<Num> {
        self.entry.get(key).and_then(number)
    }
}

/// The stock or one part, in which a feature is placed.
struct Frame {
    w: Option<Num>,
    h: Option<Num>,
    on_part: bool,
    thickness: Option<Num>,
    copies: usize,
}

struct Builder<'a> {
    state: &'a State,
    job: &'a Value,
    example: bool,
    /// Cutter diameter.
    d: Num,
    spec: &'a mut Spec,
    counts: HashMap<&'static str, usize>,
}

fn entry(pairs: &[(&str, Value)]) -> Entry {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

/// A part named as something to make, not just referred to.
pub fn part_request(feature: &Feature) -> bool {
    feature.any(&["width", "height", "count", "wide", "long", "diameter"])
        || re!(r"\b(?:a|an|1|en|ett)\s+(?:[a-zåäö-]+\s+){0,2}?(?:«PART»)").is(&feature.text)
}

/// The entries of the job, and whether any of them goes through the stock.
pub fn build(
    state: &State,
    job: &Value,
    example: bool,
    stock: Option<&Stock>,
    tool: &Entry,
    cut: &Cut,
    spec: &mut Spec,
) -> Res<(Vec<Entry>, bool)> {
    let d = tool_diameter(tool);
    let (size_x, size_y, thickness) = (stock.map(|s| s[3]), stock.map(|s| s[4]), stock.map(|s| -s[2]));
    let (mut parts, others): (Vec<&Feature>, Vec<&Feature>) = state.features.iter().partition(|f| f.kind == "part");
    if !others.is_empty() {
        parts.retain(|f| part_request(f));
    }
    let mut host = false;
    if !others.is_empty() && !parts.is_empty() {
        if state.outside {
            spec.need("features", "holes or pockets outside the cut-out parts in the same job are not supported");
        }
        if parts.len() > 1 {
            spec.need(
                "features",
                "features on parts of different sizes are not supported; draft one part size with its holes or pockets at a time",
            );
        } else {
            host = true;
        }
    }
    let mut b = Builder { state, job, example, d, spec, counts: HashMap::new() };
    let mut ops = Vec::new();
    if !host {
        let frame = Frame { w: size_x, h: size_y, on_part: false, thickness, copies: 1 };
        for feature in &others {
            ops.extend(b.feature_ops(feature, &frame));
        }
    }
    let first_part = ops.len();
    for feature in &parts {
        ops.extend(b.part_ops(feature, thickness));
    }
    let mut inner = Vec::new();
    if let (true, Some(part)) = (host, ops.get(first_part)) {
        let frame =
            Frame { w: part.num("width"), h: part.num("height"), on_part: true, thickness, copies: ops.len() };
        for feature in &others {
            inner.extend(b.feature_ops(feature, &frame));
        }
    }
    let through = ops.iter().chain(&inner).any(|op| op.through);
    let field = "breakthrough_allowance_mm";
    match &state.allowance {
        Some((value, source)) => spec.supplied(field, *value, source),
        None if through => spec.need(
            field,
            "how far to cut past the stock bottom into the spoilboard (e.g. 0.5 mm into the spoilboard); \
             through cuts stay blocked without it",
        ),
        None => {}
    }
    let turned = nest(&mut ops, size_x, size_y, d, spec);

    if !inner.is_empty() && ops.iter().all(|op| op.entry.contains_key("x")) {
        let copies = ops.len();
        let mut repeated = Vec::new();
        for part in &ops {
            for op in &inner {
                repeated.push(Op {
                    entry: on_part(&op.entry, part, turned)?,
                    through: op.through,
                    name: format!("{} {}", part.name, op.name),
                });
            }
        }
        spec.add(
            "features_on_parts",
            format!("repeated on each of {copies} part(s), before any profile"),
            if state.each || copies == 1 { "supplied" } else { "assumed" },
            "positions measured from each part's lower-left corner",
        );
        // Everything inside a part is cut while the sheet still holds it.
        repeated.append(&mut ops);
        ops = repeated;
    } else {
        ops.append(&mut inner);
    }

    let mut entries = Vec::new();
    for op in ops {
        let mut entry = op.entry;
        entry.insert("name".into(), op.name.replace('_', " ").into());
        for key in ["stepdown", "clearance", "rpm", "feed", "plunge"] {
            let value = cut.values.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
            entry.insert(key.into(), nullable(value));
        }
        if matches!(kind(&entry), Some("pocket" | "circle")) {
            entry.insert("stepover".into(), cut.stepover.json());
        }
        entries.push(entry);
    }
    entries.sort_by_key(|e| kind(e) == Some("profile"));
    Ok((entries, through))
}

pub fn kind(entry: &Entry) -> Option<&str> {
    entry.get("kind").and_then(Value::as_str)
}

/// Move one part-relative feature onto a placed part, turning it with the part.
fn on_part(feature: &Entry, part: &Op, turned: bool) -> Res<Entry> {
    let mut out = feature.clone();
    let of = |key: &str| feature.get(key).and_then(number);
    let (Some(mut x), Some(mut y)) = (of("x"), of("y")) else { return Ok(out) };
    let (Some(px), Some(py)) = (part.num("x"), part.num("y")) else {
        return type_error("The part has no position");
    };
    if turned {
        // The part was turned 90°, so its original height is now its width.
        let Some(tall) = part.num("width") else { return type_error("The part has no width") };
        if kind(feature) == Some("circle") {
            (x, y) = (tall - y, x);
        } else {
            let Some(h) = of("height") else {
                return type_error("A pocket without a height cannot be turned with its part");
            };
            (x, y) = (tall - y - h, x);
            out.insert("width".into(), h.json());
            out.insert("height".into(), nullable(of("width")));
        }
    }
    out.insert("x".into(), r((px + x).f()).json());
    out.insert("y".into(), r((py + y).f()).json());
    Ok(out)
}

/// On stock a cut may reach the edge. On a part it has to leave material.
fn fits([x0, y0, x1, y1]: [f64; 4], w: Num, h: Num, on_part: bool) -> bool {
    if on_part {
        x0 > 1e-9 && y0 > 1e-9 && x1 < w.f() - 1e-9 && y1 < h.f() - 1e-9
    } else {
        x0 >= -1e-9 && y0 >= -1e-9 && x1 <= w.f() + 1e-9 && y1 <= h.f() + 1e-9
    }
}

fn points_json(points: &[(Option<Num>, Option<Num>)]) -> Value {
    points.iter().map(|(x, y)| json!([nullable(*x), nullable(*y)])).collect()
}

impl Builder<'_> {
    fn name(&mut self, kind: &'static str) -> String {
        let n = self.counts.entry(kind).or_insert(0);
        *n += 1;
        let label = if kind == "round" { "round_pocket" } else { kind };
        if *n > 1 { format!("{label}{n}") } else { label.into() }
    }

    /// A stated value, else a labeled example value in example mode, else missing.
    fn take(&mut self, feature: &Feature, key: &str, name: &str, example: Option<Num>, ask: &str) -> Option<Num> {
        let field = format!("{name}.{key}");
        if let Some((value, source)) = feature.get(key) {
            self.spec.supplied(field, *value, source);
            return Some(*value);
        }
        match example {
            Some(value) => self.spec.add(field, value.json(), "assumed", "labeled example value"),
            None => self.spec.need(field, ask),
        }
        example
    }

    fn allowance(&self) -> Option<Num> {
        self.state.allowance.as_ref().map(|a| a.0)
    }

    fn depth(&mut self, f: &Feature, name: &str, thickness: Option<Num>, example: Option<Num>) -> (Option<Num>, bool) {
        let field = format!("{name}.depth");
        let (depth, thickness) = if let Some((_, source)) = f.get("through") {
            self.spec.add(format!("{name}.through"), true, "supplied", source);
            let Some(thickness) = thickness else { return (None, true) };
            if let Some(d) = f.num("depth").filter(|d| *d != thickness && thickness.f() != 0.0) {
                self.spec.need(&field, format!("either through or {} mm deep, not both", d.g()));
            }
            (thickness, thickness)
        } else {
            let ask = format!("{name} depth in mm, or say through");
            match (self.take(f, "depth", name, example, &ask), thickness) {
                (Some(depth), Some(thickness)) => (depth, thickness),
                (depth, _) => return (depth, false),
            }
        };
        if depth.f() <= 0.0 {
            self.spec.need(&field, format!("{name} depth above zero"));
        }
        if depth.f() > thickness.f() + 1e-9 {
            self.spec.need(
                &field,
                format!(
                    "{name} depth {} mm is deeper than the {} mm stock; use through plus a breakthrough allowance",
                    depth.g(),
                    thickness.g()
                ),
            );
        }
        let through = depth.f() >= thickness.f() - 1e-9;
        match self.allowance() {
            Some(allowance) if through => (Some(r((thickness + allowance).f())), true),
            _ => (Some(depth), through),
        }
    }

    fn unplaced(&mut self, name: &str, on_part: bool, ask: &str) {
        let on_part_ask = format!(
            "{name} position on the part: say centered, give X and Y from the part's lower-left corner, or a corner inset"
        );
        self.spec.need(format!("{name}.position"), if on_part { &on_part_ask } else { ask });
    }

    /// Entries for one pocket, groove or hole inside a frame: the stock or one part.
    fn feature_ops(&mut self, f: &Feature, frame: &Frame) -> Vec<Op> {
        let name = self.name(f.kind);
        let demo: &[(&str, Num)] = match f.kind {
            "groove" => &[("x", Num::I(10)), ("y", Num::I(10)), ("width", Num::I(40)), ("height", Num::I(25)), ("depth", Num::I(2))],
            "pocket" => &[("x", Num::I(12)), ("y", Num::I(12)), ("width", Num::I(30)), ("height", Num::I(20)), ("depth", Num::I(2))],
            _ => &[("x", Num::I(40)), ("y", Num::F(27.5)), ("diameter", Num::I(16)), ("depth", Num::I(2))],
        };
        let form = form_geometry(self.job, f.kind);
        let shown = self.example && !frame.on_part;
        let fill = |key: &str| {
            let (_, value) = demo.iter().find(|(k, _)| shown && *k == key)?;
            Some(form.and_then(|s| s.get(key)).and_then(number).unwrap_or(*value))
        };
        if matches!(f.kind, "pocket" | "groove") {
            self.area_ops(f, frame, name, fill)
        } else {
            self.round_ops(f, frame, name, fill)
        }
    }

    fn area_ops(&mut self, f: &Feature, frame: &Frame, name: String, fill: impl Fn(&str) -> Option<Num>) -> Vec<Op> {
        let on_part = frame.on_part;
        let position = format!("{name}.position");
        let pocket = f.kind == "pocket";
        let what = if pocket { "finished" } else { "centerline" };
        let sizes = format!("{what} {name} width and height (e.g. 40x20)");
        let w = self.take(f, "width", &name, fill("width"), &sizes);
        let h = self.take(f, "height", &name, fill("height"), &sizes);
        let (depth, through) = self.depth(f, &name, frame.thickness, fill("depth"));
        let half = |v: Num| v / Num::I(2);
        let (mut x, mut y) = (None, None);
        if let Some((points, source)) = &f.coords {
            if points.len() != 1 {
                self.spec.need(&position, format!("one position per {name}"));
            }
            if on_part && !(self.state.relative || self.state.each) {
                self.unplaced(&name, true, "");
            }
            let (mut px, mut py) = points[0];
            let mut source = source.clone();
            if let (true, Some(w), Some(h)) = (f.has("centered"), w, h) {
                if w.f() != 0.0 && h.f() != 0.0 {
                    (px, py) = (r((px - half(w)).f()), r((py - half(h)).f()));
                    source = format!("center at {source}");
                }
            }
            if on_part {
                source += " from the part's lower-left corner";
            }
            self.spec.supplied(format!("{name}.x"), px, &source);
            self.spec.supplied(format!("{name}.y"), py, &source);
            (x, y) = (Some(px), Some(py));
        } else if f.has("centered") || self.example && !self.state.stock.is_empty() && !on_part {
            if let (Some(w), Some(h), Some(sx), Some(sy)) = (w, h, frame.w, frame.h) {
                let (px, py) = (r(half(sx - w).f()), r(half(sy - h).f()));
                let (status, source) = match f.get("centered") {
                    Some((_, source)) => ("supplied", source.as_str()),
                    None => ("assumed", "example placement: centered"),
                };
                self.spec.add(format!("{name}.x"), px.json(), status, source);
                self.spec.add(format!("{name}.y"), py.json(), status, source);
                (x, y) = (Some(px), Some(py));
            }
        } else if self.example && !on_part {
            x = self.take(&Feature::default(), "x", &name, fill("x"), "");
            y = self.take(&Feature::default(), "y", &name, fill("y"), "");
        } else {
            self.unplaced(&name, on_part, &format!("{name} position: say centered, or give lower-left X and Y"));
        }
        if f.num("count").is_some_and(|n| n != Num::I(1)) {
            self.spec.need(&position, format!("X and Y for each {name}"));
        }
        if !pocket && through {
            self.spec.need(
                format!("{name}.depth"),
                "a through groove frees the inside piece without tabs; give a blind depth",
            );
        }
        if pocket {
            for (label, size) in [("width", w), ("height", h)] {
                if let Some(size) = size.filter(|s| *s <= self.d) {
                    let ask = format!("{name} {label} {} mm must be larger than the {} mm cutter", size.g(), self.d.g());
                    self.spec.need(format!("{name}.{label}"), ask);
                }
            }
        }
        let out = if pocket { 0.0 } else { self.d.f() / 2.0 };
        if let (Some(x), Some(y), Some(w), Some(h), Some(sx), Some(sy)) = (x, y, w, h, frame.w, frame.h) {
            let reach = [x.f() - out, y.f() - out, (x + w).f() + out, (y + h).f() + out];
            if !fits(reach, sx, sy, on_part) {
                let ask = format!(
                    "{name} {}x{} at X{} Y{} does not fit the {}x{} {}",
                    w.g(), h.g(), x.g(), y.g(), sx.g(), sy.g(),
                    if on_part { "part" } else { "stock" }
                );
                self.spec.need(&position, ask);
            }
        }
        let mut made = if pocket { entry(&[("kind", "pocket".into())]) } else { Entry::new() };
        for (key, value) in [("x", x), ("y", y), ("width", w), ("height", h), ("depth", depth)] {
            made.insert(key.into(), nullable(value));
        }
        vec![Op { entry: made, through, name }]
    }

    fn round_ops(&mut self, f: &Feature, frame: &Frame, name: String, fill: impl Fn(&str) -> Option<Num>) -> Vec<Op> {
        let on_part = frame.on_part;
        let place = if on_part { "part" } else { "stock" };
        let position = format!("{name}.position");
        let positions = format!("{name}.positions");
        let dia = self.take(f, "diameter", &name, fill("diameter"), &format!("{name} diameter in mm"));
        let (depth, through) = self.depth(f, &name, frame.thickness, fill("depth"));
        let count = f.num("count");
        let several = count.filter(|n| n.f() != 0.0);
        let is = |n: i64| count == Some(Num::I(n));
        let cornered = f.any(&["inset", "corners"]);
        if on_part
            && frame.copies > 1
            && several.is_some_and(|n| n.f() > 1.0)
            && !(self.state.each || cornered || f.has("coords"))
        {
            let n = several.unwrap_or(Num::I(1));
            self.spec.need(format!("{name}.count"), format!("say whether the {n} {name}s are on each part, and where"));
        }
        let mut points: Vec<(Option<Num>, Option<Num>)> = Vec::new();
        if let Some((given, source)) = &f.coords {
            points = given.iter().map(|(x, y)| (Some(*x), Some(*y))).collect();
            if let Some(n) = several.filter(|n| n.f() != points.len() as f64) {
                self.spec.need(&position, format!("{n} positions for {n} {name}s; {} given", points.len()));
            }
            if on_part && !(self.state.relative || self.state.each) {
                self.unplaced(&name, true, "");
            }
            let from = if on_part { " from the part's lower-left corner" } else { "" };
            self.spec.add(positions, points_json(&points), "supplied", &format!("{source}{from}"));
        } else if let Some((inset, source)) = f.get("inset") {
            self.spec.supplied(format!("{name}.inset"), *inset, source);
            if let Some(n) = count.filter(|_| !is(4)) {
                self.spec.need(&position, format!("inset places 4 corner holes; give X and Y for {n} {name}(s)"));
            } else if count.is_none() && !f.has("corners") {
                self.spec.need(&position, format!("{name} positions: say four corner holes, or give X and Y"));
            } else if let (Some(sx), Some(sy)) = (frame.w, frame.h) {
                let (near, right, top) = (Some(*inset), Some(r((sx - *inset).f())), Some(r((sy - *inset).f())));
                points = vec![(near, near), (right, near), (right, top), (near, top)];
                let source = format!("4 corners, inset measured from {place} edge to hole center");
                self.spec.add(positions, points_json(&points), "assumed", &source);
            }
        } else if f.has("corners") {
            self.spec.need(
                format!("{name}.inset"),
                format!("corner {name} inset from the edges to the hole center"),
            );
        } else if f.has("centered") || self.example && !self.state.stock.is_empty() && !on_part {
            if let Some(n) = count.filter(|_| !is(1)) {
                self.spec.need(&position, format!("X and Y for each of the {n} {name}s"));
            } else if let (Some(sx), Some(sy)) = (frame.w, frame.h) {
                points = vec![(Some(r(sx.f() / 2.0)), Some(r(sy.f() / 2.0)))];
                let (status, source) = match f.get("centered") {
                    Some((_, source)) => ("supplied", source.as_str()),
                    None => ("assumed", "example placement: centered"),
                };
                self.spec.add(positions, points_json(&points), status, source);
            }
        } else if self.example && !on_part {
            let x = self.take(&Feature::default(), "x", &name, fill("x"), "");
            let y = self.take(&Feature::default(), "y", &name, fill("y"), "");
            points = vec![(x, y)];
        } else {
            self.unplaced(
                &name,
                on_part,
                &format!("{name} position: say centered, give center X and Y, or corner inset"),
            );
        }
        if let (Some(n), Some((_, source))) = (several, f.get("count")) {
            self.spec.supplied(format!("{name}.count"), n, source);
        }
        if let Some(dia) = dia.filter(|v| v.f() < self.d.f() - 1e-9) {
            let ask = format!(
                "{} mm {} cannot be made with a {} mm cutter; name a smaller cutter",
                dia.g(),
                name.replace('_', " "),
                self.d.g()
            );
            self.spec.need(format!("{name}.diameter"), ask);
        }
        let mut ops = Vec::new();
        for (i, (x, y)) in points.iter().enumerate() {
            if let (Some(dia), Some(sx), Some(sy), Some(x), Some(y)) = (dia, frame.w, frame.h, x, y) {
                let half = dia.f() / 2.0;
                if !fits([x.f() - half, y.f() - half, x.f() + half, y.f() + half], sx, sy, on_part) {
                    let ask = format!(
                        "{name} Ø{} at X{} Y{} does not fit the {}x{} {place}",
                        dia.g(), x.g(), y.g(), sx.g(), sy.g()
                    );
                    self.spec.need(&position, ask);
                }
            }
            let made = entry(&[
                ("kind", "circle".into()),
                ("x", nullable(*x)),
                ("y", nullable(*y)),
                ("diameter", nullable(dia)),
                ("depth", nullable(depth)),
            ]);
            let name = if points.len() > 1 { format!("{name} {}", i + 1) } else { name.clone() };
            ops.push(Op { entry: made, through, name });
        }
        if points.is_empty() {
            let made =
                entry(&[("kind", "circle".into()), ("diameter", nullable(dia)), ("depth", nullable(depth))]);
            ops.push(Op { entry: made, through, name });
        }
        ops
    }

    /// One profile per copy. Positions come later from the nesting step.
    fn part_ops(&mut self, f: &Feature, thickness: Option<Num>) -> Vec<Op> {
        let name = self.name("part");
        let d = self.d;
        let position = format!("{name}.position");
        let sizes = format!("finished {name} width and height (e.g. 120x80)");
        let w = self.take(f, "width", &name, None, &sizes);
        let h = self.take(f, "height", &name, None, &sizes);
        let (count, source) = f.get("count").cloned().unwrap_or((Num::I(1), String::new()));
        let status = if f.has("count") { "supplied" } else { "assumed" };
        self.spec.add(format!("{name}.count"), count.json(), status, &source);
        self.spec.add(format!("{name}.outline"), "rectangle", "assumed", "rectangular outline with holding tabs");
        if let Some((z, source)) = f.get("thickness") {
            self.spec.supplied(format!("{name}.thickness"), *z, source);
            if let Some(stock) = thickness.filter(|t| t != z) {
                let ask = format!("part thickness {} mm differs from {} mm stock", z.g(), stock.g());
                self.spec.need(format!("{name}.thickness"), ask);
            }
        }
        if let (Some(depth), Some(stock)) = (f.num("depth"), thickness) {
            if depth != stock {
                let ask = format!("a cut-out part goes through the {} mm stock", stock.g());
                self.spec.need(format!("{name}.depth"), ask);
            }
        }
        if f.any(&["inset", "diameter"]) {
            self.spec.need(
                &position,
                "placing a part by inset or diameter is not supported; give lower-left X and Y",
            );
        }
        if f.any(&["coords", "centered"]) && count.f() > 1.0 {
            self.spec.need(&position, "custom positions for nested parts are not supported; omit them");
        }
        if !(1.0..=50.0).contains(&count.f()) {
            self.spec.need(format!("{name}.count"), "between 1 and 50 parts");
            return Vec::new();
        }
        let copies = count.f() as usize;
        let [(_, tab_width), (_, tab_height)] = TAB;
        if thickness.is_some_and(|t| t <= Num::I(tab_height)) {
            self.spec.need("stock.z", "stock thicker than the 3 mm example holding tabs");
        }
        let tab_width = Num::I(tab_width).max(r((d + Num::I(4)).f()));
        if let (Some(w), Some(h)) = (w, h) {
            if w.min(h) <= d {
                let ask = format!("{name} {}x{} mm must be larger than the {} mm cutter", w.g(), h.g(), d.g());
                self.spec.need(format!("{name}.width"), ask);
            } else if w.max(h) < tab_width + d {
                let ask = format!(
                    "{name} {}x{} mm cannot keep a holding tab; a side must be at least {} mm",
                    w.g(), h.g(), (tab_width + d).g()
                );
                self.spec.need(format!("{name}.width"), ask);
            }
        }
        let depth = thickness.map(|t| self.allowance().map_or(t, |a| r((t + a).f())));
        let mut made: Vec<Op> = (0..copies)
            .map(|i| Op {
                entry: entry(&[
                    ("kind", "profile".into()),
                    ("width", nullable(w)),
                    ("height", nullable(h)),
                    ("depth", nullable(depth)),
                    ("tab_width", tab_width.json()),
                    ("tab_height", tab_height.into()),
                ]),
                through: true,
                name: if copies > 1 { format!("{name} {}", i + 1) } else { name.clone() },
            })
            .collect();
        if copies == 1 {
            let half = |v: Num| v / Num::I(2);
            let sizes = w.zip(h).filter(|(w, h)| w.f() != 0.0 && h.f() != 0.0);
            let place = match (&f.coords, sizes) {
                (Some((points, _)), Some((w, h))) if f.has("centered") => {
                    let (x, y) = points[0];
                    Some((r((x - half(w)).f()), r((y - half(h)).f())))
                }
                (Some((points, _)), _) => Some(points[0]),
                (None, Some((w, h))) if f.has("centered") => {
                    let stock = self.state.stock.get('x').zip(self.state.stock.get('y'));
                    stock.map(|(x, y)| (r(half(x.0 - w).f()), r(half(y.0 - h).f())))
                }
                _ => None,
            };
            if let Some((x, y)) = place {
                made[0].entry.insert("x".into(), x.json());
                made[0].entry.insert("y".into(), y.json());
            }
        }
        made
    }
}

/// Shelf layout; returns whether the parts were turned 90°.
///
/// The cutter runs outside each part, so margin and gap scale with it.
fn nest(ops: &mut [Op], size_x: Option<Num>, size_y: Option<Num>, d: Num, spec: &mut Spec) -> bool {
    let free: Vec<usize> = (0..ops.len())
        .filter(|i| kind(&ops[*i].entry) == Some("profile") && !ops[*i].entry.contains_key("x"))
        .collect();
    let sizes: Option<Vec<(Num, Num)>> =
        free.iter().map(|i| ops[*i].num("width").zip(ops[*i].num("height"))).collect();
    let (Some(sizes), Some(size_x), Some(size_y)) = (sizes, size_x, size_y) else { return false };
    let Some((first_w, first_h)) = sizes.first().copied() else { return false };
    let wide = Num::I(2) * d;
    for (space, gap) in [(wide, wide), (d, wide), (d, d)] {
        for turned in [false, true] {
            let Some(spots) = shelves(&sizes, size_x, size_y, space, gap, turned) else { continue };
            for (i, spot) in free.iter().zip(&spots) {
                for (key, value) in ["x", "y", "width", "height"].into_iter().zip(spot) {
                    ops[*i].entry.insert(key.into(), value.json());
                }
            }
            let layout: Value = spots.iter().map(|s| Value::from_iter(s.map(Num::json))).collect();
            let note = format!(
                "layout with {} mm edge margin, {} mm gap{}",
                space.g(),
                gap.g(),
                if turned { ", parts turned 90°" } else { "" }
            );
            spec.add("nesting", layout, "assumed", &note);
            return turned;
        }
    }
    spec.need(
        "stock",
        format!(
            "{} parts of {}x{} with a {} mm cutter do not fit on {}x{}",
            free.len(), first_w.g(), first_h.g(), d.g(), fmt(Some(size_x)), fmt(Some(size_y))
        ),
    );
    false
}

fn shelves(sizes: &[(Num, Num)], size_x: Num, size_y: Num, space: Num, gap: Num, turned: bool) -> Option<Vec<[Num; 4]>> {
    let over = |edge: Num, size: Num| edge.f() > size.f() + 1e-9;
    let (mut x, mut y, mut row) = (space, space, Num::I(0));
    let mut spots = Vec::new();
    for (w, h) in sizes {
        let (w, h) = if turned { (*h, *w) } else { (*w, *h) };
        if over(x + w + space, size_x) && x > space {
            (x, y, row) = (space, y + row + gap, Num::I(0));
        }
        if over(x + w + space, size_x) || over(y + h + space, size_y) {
            return None;
        }
        spots.push([r(x.f()), r(y.f()), w, h]);
        (x, row) = (x + w + gap, row.max(h));
    }
    Some(spots)
}
