//! The conversation: what holds after every message. The latest correction wins.
use crate::rx::{r, re, scale, Match, Pat};
use crate::turn::{parse_turn, without_addresses, Feature, Said, Stock, Turn, Unsupported, UNSUPPORTED_PATTERNS};
use millroom_draft::sheet::read_float;
use millroom_py::{get, str, strip, truthy, type_error, Kind, Num, PyError, Res};
use serde_json::{Map, Value};
use std::collections::HashMap;

const BOX_KEYS: [&str; 3] = ["length", "width", "height"];

/// L×W×H of a brief and whether it states any. Centimetre values are converted to millimetres.
fn read_box(text: &str) -> ([Option<Num>; 3], bool) {
    let lower = text.to_lowercase().replace('×', "x");
    let lower = re!(r"(\d),(\d)").sub(&lower, |m| format!("{}.{}", m.at(1), m.at(2)));
    let cm = re!(r"(?:\b|\d)cm\b").is(&lower) && !re!(r"(?:\b|\d)mm\b").is(&lower);
    let unit = Some(if cm { "cm" } else { "mm" });
    if let Some(m) = re!("«DIMS»").find(&lower).filter(|m| m.get(5).is_some()) {
        let by = scale([6, 4, 2].into_iter().find_map(|g| m.get(g)).or(unit));
        return ([1, 3, 5].map(|g| Some(r(read_float(m.at(g)) * by))), true);
    }
    let size = |m: Match| r(read_float(m.at(1)) * scale(m.get(2).or(unit)));
    let one = |first: &Pat, second: &Pat| first.find(&lower).or_else(|| second.find(&lower)).map(size);
    macro_rules! named {
        ($words:literal) => {
            one(
                re!(concat!(r"(«N»)\s*(cm|mm)?\s*(?:", $words, r")(?![a-zåäö])")),
                re!(concat!(r"(?:", $words, r")\s*[:=]?\s*(«N»)\s*(cm|mm)?")),
            )
        };
    }
    let sizes = [
        named!(r"lång[at]?|lang|long|length|längd|langd"),
        named!(r"bred[at]?|wide|width|bredd"),
        named!(r"djup[t]?|deep|depth|hög[at]?|high|height|höjd"),
    ];
    (sizes, sizes.iter().flatten().any(|v| v.f() != 0.0))
}

pub fn parse_box_mm(text: &str) -> Value {
    let (sizes, from_brief) = read_box(text);
    let mut out = Map::new();
    for (key, size) in BOX_KEYS.into_iter().zip(sizes) {
        out.insert(key.into(), size.map_or(Value::Null, Num::json));
    }
    out.insert("from_brief".into(), from_brief.into());
    Value::Object(out)
}

/// Only an explicit toolbox request. Plywood, låda or handle alone do not count.
pub fn wants_toolbox(text: &str) -> bool {
    let lower = re!(concat!(
        r"\b(?:for|in|into|inside|to|till|i|för)\s+(?:(?:a|an|my|the|our|en|min)\s+)?",
        r"(?:tool[ -]?box|verktygsl[åa]da\w*|verktygsv[äa]ska\w*)"
    ))
    .sub(&text.to_lowercase(), |_| " ".into());
    re!(r"tool[ -]?box|tool (?:tote|caddy)|verktygsl[åa]d|verktygsv[äa]sk").is(&lower)
}

/// Nested sheet work: the toolbox layout or a counted / nested set of parts.
pub fn wants_sheet(text: &str) -> bool {
    let lower = text.to_lowercase();
    wants_toolbox(text)
        || re!(r"\bnest(?:ed|ing)?\b|\bnesta\w*").is(&lower)
        || re!("«PART»").is(&lower)
            && re!(r"\b(?:\d+|two|three|four|five|six|två|tre|fyra|fem|sex)\b").is(&lower)
}

fn wants_example(text: &str) -> bool {
    let lower = re!(r"\b(?:for example|till exempel|e\.g\.)").sub(&without_addresses(&text.to_lowercase()), |_| " ".into());
    re!(r"\b(?:example|synthetic|demo|exempel|syntetisk\w*)\b").is(&lower)
}

/// `brief or ""`, which has to be text.
pub fn brief_text(brief: Option<&Value>) -> Res<&str> {
    match brief.filter(|b| truthy(b)) {
        None => Ok(""),
        Some(Value::String(s)) => Ok(s),
        Some(_) => Err(PyError::new(Kind::Attribute, "The brief must be text")),
    }
}

/// User turns, oldest first. The current message is not counted twice.
pub fn conversation_turns(brief: Option<&Value>, history: Option<&Value>) -> Res<Vec<String>> {
    let mut turns = Vec::new();
    match history.filter(|h| truthy(h)) {
        Some(Value::Array(items)) => {
            for item in items {
                if item.get("role").and_then(Value::as_str) == Some("user") {
                    if let Some(content) = get(item, "content").filter(|c| truthy(c)) {
                        turns.push(strip(&str(content)).to_string());
                    }
                }
            }
        }
        Some(Value::Bool(_) | Value::Number(_)) => return type_error("The history must be a list"),
        _ => {}
    }
    let brief = strip(brief_text(brief)?);
    if !brief.is_empty() && turns.last().is_none_or(|t| t != brief) {
        turns.push(brief.into());
    }
    Ok(turns.split_off(turns.len().saturating_sub(12)))
}

#[derive(Default)]
pub struct State {
    pub stock: Stock,
    pub features: Vec<Feature>,
    pub cut: HashMap<&'static str, Said>,
    pub stepover: Option<(Num, String, bool)>,
    pub cutter: Option<Said>,
    pub allowance: Option<Said>,
    pub material: Option<String>,
    pub tolerance: Option<Said>,
    pub corner_radius: Option<Said>,
    pub unsupported: Vec<Unsupported>,
    pub example: bool,
    pub toolbox: bool,
    /// Toolbox sizes in the order they were first stated.
    pub sizes: Vec<(&'static str, Said)>,
    pub turns: Vec<String>,
    pub each: bool,
    pub relative: bool,
    pub outside: bool,
}

/// Whether a feature is still waiting for this value.
fn lacks(f: &Feature, key: &str) -> bool {
    match key {
        "depth" | "through" => !f.any(&["depth", "through"]),
        "inset" => {
            (f.has("corners") || matches!(f.kind, "hole" | "round")) && !f.any(&["inset", "coords"])
        }
        "centered" | "coords" => !f.any(&["centered", "coords", "inset"]),
        _ => !f.has(key),
    }
}

pub fn merge(turns: &[String]) -> State {
    let mut state: Option<State> = None;
    for raw in turns {
        state = Some(read(state, raw));
    }
    let mut state = state.unwrap_or_else(|| read(None, ""));
    for feature in &mut state.features {
        feature.named_sizes(false);
    }
    state
}

fn read(state: Option<State>, raw: &str) -> State {
    let asks_toolbox = wants_toolbox(raw);
    let mut turn = parse_turn(raw, asks_toolbox || state.as_ref().is_some_and(|s| s.toolbox));
    let sized = turn.features.iter().any(|f| f.any(&["width", "diameter", "long", "wide"]));
    let restart = turn.reset || turn.stock.get('x').is_some() && sized && !turn.change;
    let (mut state, fresh) = match state {
        Some(state) if !restart => (state, false),
        _ => (State::default(), true),
    };
    state.turns.push(raw.into());
    state.each |= turn.each;
    state.relative |= turn.relative;
    state.outside |= turn.outside;
    state.example |= wants_example(raw);
    state.toolbox |= asks_toolbox;
    if state.toolbox {
        for (key, size) in BOX_KEYS.into_iter().zip(read_box(raw).0) {
            let Some(size) = size.filter(|v| v.f() != 0.0) else { continue };
            match state.sizes.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = (size, raw.into()),
                None => state.sizes.push((key, (size, raw.into()))),
            }
        }
    }
    state.cutter = turn.cutter.take().or(state.cutter);
    state.allowance = turn.allowance.take().or(state.allowance);
    state.material = turn.material.take().or(state.material);
    state.tolerance = turn.tolerance.take().or(state.tolerance);
    state.corner_radius = turn.corner_radius.take().or(state.corner_radius);
    state.stepover = turn.stepover.take().or(state.stepover);
    state.cut.extend(turn.cut.drain());
    if turn.stock.get('x').is_some() {
        let z = state.stock.get('z').cloned();
        state.stock = turn.stock.clone();
        if let (None, Some(z)) = (state.stock.get('z'), z) {
            state.stock.set('z', z);
        }
    } else {
        for (axis, said) in turn.stock.0.drain(..) {
            state.stock.set(axis, said);
        }
    }

    if state.toolbox {
        // In the toolbox template, L×W×H is the box and its handle is part of it.
        const BUILT_IN: [&str; 4] = ["handle outside", "box, lid", "edge fillet", "non-rectangular"];
        turn.unsupported.retain(|(label, _)| !BUILT_IN.iter().any(|b| label.starts_with(b)));
    }
    let retracted = |(label, source): &Unsupported| {
        turn.retract_all
            || turn.retract.iter().any(|l| l == label)
            || UNSUPPORTED_PATTERNS.iter().any(|(l, p)| turn.retract.contains(l) && p.is(source))
    };
    let tolerance = state.tolerance.is_some();
    state.unsupported.retain(|u| !retracted(u) && !(tolerance && u.0.starts_with("tolerance")));
    state.features.retain(|f| !turn.removed.contains(&f.kind));
    let known = state.unsupported.clone();
    state.unsupported.extend(turn.unsupported.iter().filter(|u| !known.contains(u)).cloned());

    if fresh {
        state.features = turn.features;
        for orphan in turn.orphans {
            if !state.toolbox && orphan.keys().iter().any(|k| *k != "corners") {
                state.unsupported.push(("value with no feature".into(), orphan.text));
            }
        }
    } else {
        correct(&mut state, turn);
    }
    state
}

/// Apply the features and loose values of a follow-up message.
fn correct(state: &mut State, turn: Turn) {
    for new in turn.features {
        let at = |test: &dyn Fn(&Feature) -> bool| -> Vec<usize> {
            (0..state.features.len()).filter(|i| test(&state.features[*i])).collect()
        };
        let same = at(&|f| f.kind == new.kind);
        let swap = at(&|f| matches!((f.kind, new.kind), ("pocket", "round") | ("round", "pocket")));
        if turn.append {
            state.features.push(new);
        } else if let [only] = same[..] {
            state.features[only].update(&new);
        } else if !same.is_empty() {
            let size = new.num("diameter").unwrap_or(Num::I(0));
            let fits: Vec<usize> =
                same.into_iter().filter(|i| state.features[*i].num("diameter") == Some(size)).collect();
            if let [only] = fits[..] {
                state.features[only].update(&new);
            } else {
                state.unsupported.push((format!("which {} the change applies to", new.kind), new.text));
            }
        } else if let (Some(first), true) = (swap.first(), turn.change) {
            state.features[*first] = new;
        } else {
            state.features.push(new);
        }
    }
    for orphan in turn.orphans {
        let keys: Vec<&str> = orphan.keys().into_iter().filter(|k| *k != "corners").collect();
        if keys.is_empty() || state.toolbox {
            continue;
        }
        let of = |kinds: &[&str]| -> Vec<usize> {
            (0..state.features.len()).filter(|i| kinds.contains(&state.features[*i].kind)).collect()
        };
        let mut fits = if keys.contains(&"diameter") {
            of(&["hole", "round"])
        } else if orphan.any(&["width", "height", "wide", "long", "tall"]) {
            of(&["pocket", "groove", "part"])
        } else {
            let all = of(&["hole", "round", "pocket", "groove", "part"]);
            let cuts = of(&["hole", "round", "pocket", "groove"]);
            let placing = ["depth", "through", "inset", "coords", "centered"];
            if keys.iter().all(|k| placing.contains(k)) && !cuts.is_empty() { cuts } else { all }
        };
        if fits.len() > 1 && !turn.change {
            // A bare answer goes to the one feature still waiting for it.
            let waiting: Vec<usize> =
                fits.iter().copied().filter(|i| keys.iter().all(|k| lacks(&state.features[*i], k))).collect();
            if waiting.len() == 1 {
                fits = waiting;
            }
        }
        if let [only] = fits[..] {
            state.features[only].update(&orphan);
        } else {
            state.unsupported.push(("which feature this applies to".into(), orphan.text));
        }
    }
}
