//! One user message. Every number is either used or reported.
use crate::rx::{after, before, blank, fail, r, re, scale, Match, Pat, Text};
use crate::words::{APPEND_WORDS, CHANGE_WORDS, FILLER, LONE_THING, RESET_WORDS, UNSUPPORTED};
use millroom_draft::sheet::read_float;
use millroom_py::{strip, Kind, Num};
use std::collections::HashMap;
use std::sync::LazyLock;

/// A value and the words it was read from.
pub type Said = (Num, String);
pub type Point = (Num, Num);

/// A pocket, hole, groove, round pocket or cut-out part, as far as it has been described.
#[derive(Clone, Default)]
pub struct Feature {
    /// Empty for values that name no feature.
    pub kind: &'static str,
    pub text: String,
    said: HashMap<&'static str, Said>,
    pub coords: Option<(Vec<Point>, String)>,
}

impl Feature {
    pub fn new(kind: &'static str, text: &str) -> Self {
        Feature { kind, text: text.into(), ..Default::default() }
    }

    pub fn get(&self, key: &str) -> Option<&Said> {
        self.said.get(key)
    }

    pub fn num(&self, key: &str) -> Option<Num> {
        self.get(key).map(|s| s.0)
    }

    pub fn has(&self, key: &str) -> bool {
        if key == "coords" { self.coords.is_some() } else { self.said.contains_key(key) }
    }

    pub fn any(&self, keys: &[&str]) -> bool {
        keys.iter().any(|k| self.has(k))
    }

    pub fn set(&mut self, key: &'static str, said: Said) {
        self.said.insert(key, said);
    }

    /// The first statement of a clause stays when a second one differs.
    fn put(&mut self, key: &'static str, value: Num, m: &Match) {
        if self.num(key).is_none_or(|v| v == value) {
            self.set(key, (value, m.said()));
        }
    }

    /// What is stated, apart from the name.
    pub fn keys(&self) -> Vec<&'static str> {
        self.said.keys().copied().chain(self.coords.is_some().then_some("coords")).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.said.is_empty() && self.coords.is_none()
    }

    fn drop(&mut self, keys: &[&str]) {
        for key in keys {
            self.said.retain(|k, _| k != key);
            if *key == "coords" {
                self.coords = None;
            }
        }
    }

    /// A later statement wins over an earlier one for the same property.
    pub fn update(&mut self, new: &Feature) {
        if new.has("depth") {
            self.drop(&["through"]);
        }
        if new.has("through") {
            self.drop(&["depth"]);
        }
        if new.has("coords") {
            self.drop(&["centered", "inset"]);
        }
        if new.has("inset") {
            self.drop(&["coords", "centered"]);
        }
        if new.has("centered") && !new.has("coords") {
            self.drop(&["coords", "inset"]);
        }
        if new.any(&["wide", "long", "tall"]) && !new.has("width") {
            for key in ["wide", "long", "tall"] {
                if let Some(said) = new.get(key) {
                    self.set(key, said.clone());
                }
            }
            self.named_sizes(true);
        }
        self.said.extend(new.said.iter().map(|(k, v)| (*k, v.clone())));
        if new.coords.is_some() {
            self.coords.clone_from(&new.coords);
        }
    }

    /// long = X when stated, otherwise wide = X and high = Y.
    pub fn named_sizes(&mut self, replace: bool) {
        let [long, wide, tall] = ["long", "wide", "tall"].map(|k| self.get(k).cloned());
        let (x, y) = if long.is_some() { (long, wide.or(tall)) } else { (wide, tall) };
        for (key, said) in [("width", x), ("height", y)] {
            if let Some(said) = said {
                if replace || !self.has(key) {
                    self.set(key, said);
                }
            }
        }
    }
}

/// Stock sizes by axis, in the order they were stated.
#[derive(Clone, Default)]
pub struct Stock(pub Vec<(char, Said)>);

impl Stock {
    pub fn get(&self, axis: char) -> Option<&Said> {
        self.0.iter().find(|(a, _)| *a == axis).map(|(_, s)| s)
    }

    pub fn set(&mut self, axis: char, said: Said) {
        match self.0.iter_mut().find(|(a, _)| *a == axis) {
            Some(slot) => slot.1 = said,
            None => self.0.push((axis, said)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Label and the words it was read from.
pub type Unsupported = (String, String);

#[derive(Default)]
pub struct Turn {
    pub stock: Stock,
    pub features: Vec<Feature>,
    pub orphans: Vec<Feature>,
    pub cut: HashMap<&'static str, Said>,
    /// Value, source and whether it is a percentage of the cutter.
    pub stepover: Option<(Num, String, bool)>,
    pub cutter: Option<Said>,
    pub allowance: Option<Said>,
    pub material: Option<String>,
    pub tolerance: Option<Said>,
    pub corner_radius: Option<Said>,
    pub unsupported: Vec<Unsupported>,
    pub removed: Vec<&'static str>,
    pub retract: Vec<&'static str>,
    /// "forget the rest".
    pub retract_all: bool,
    pub change: bool,
    pub append: bool,
    pub reset: bool,
    pub each: bool,
    pub relative: bool,
    pub outside: bool,
    stock_from_source: bool,
}

pub static UNSUPPORTED_PATTERNS: LazyLock<Vec<(&str, Pat)>> =
    LazyLock::new(|| UNSUPPORTED.iter().map(|(label, p)| (*label, Pat::new(p))).collect());

fn normalize(text: &str) -> String {
    static NUMBERS: LazyLock<Vec<(Pat, &str)>> = LazyLock::new(|| {
        [
            ("one", "1"), ("two", "2"), ("three", "3"), ("four", "4"), ("five", "5"), ("six", "6"), ("seven", "7"),
            ("eight", "8"), ("nine", "9"), ("ten", "10"), ("twelve", "12"), ("a pair of", "2"), ("två", "2"),
            ("tre", "3"), ("fyra", "4"), ("fem", "5"), ("sex", "6"), ("sju", "7"), ("åtta", "8"), ("tio", "10"),
            ("tolv", "12"),
        ]
        .map(|(word, n)| (Pat::new(&format!("(?<![a-zåäö-]){word}(?![a-zåäö-])")), n))
        .into()
    });
    let mut lower =
        text.to_lowercase().replace('×', "x").replace(['⌀', 'ø'], " diameter ");
    lower = re!(r"\bg5[4-9](?:\.\d)?\b").sub(&lower, |_| "gframe".into());
    lower = re!(r"\b(aluminium|alu|plywood|mdf|björk|ek|furu|bok|stål|mässing|akryl)(?=(?:platta|skiva|block|ämne|klots))")
        .sub(&lower, |m| format!("{} ", m.at(1)));
    for (word, n) in NUMBERS.iter() {
        lower = word.sub(&lower, |_| (*n).into());
    }
    lower
}

/// Coordinates found in one message, with their source words.
type Coords = Vec<(Num, Num, String)>;

fn mark_coords(text: &str) -> (String, Coords) {
    let mut coords = Coords::new();
    let mut keep = |x: Num, y: Num, m: &Match| {
        coords.push((x, y, m.said()));
        let letter = char::from_u32('a' as u32 + coords.len() as u32 - 1).unwrap_or('?');
        format!(" @{letter} ")
    };
    let named = re!(concat!(
        r"(?<![a-zåäö0-9])x\s*[=:]?\s*(-?«N»)(«UNIT»)?\s*[,/]?\s*(?:and\s+|och\s+)?",
        r"y\s*[=:]?\s*(-?«N»)(«UNIT»)?"
    ));
    let text = named.sub(text, |m| {
        let value = |g: usize| r(signed(m.at(g)) * scale(m.get(g + 1)));
        keep(value(1), value(3), m)
    });
    let text = re!(r"\(\s*(«N»)\s*[,;]\s*(«N»)\s*\)").sub(&text, |m| keep(m.float(1), m.float(2), m));
    (text, coords)
}

fn signed(text: &str) -> f64 {
    text.strip_prefix('-').map_or_else(|| read_float(text), |t| -read_float(t))
}

fn read_cut(t: &mut Text, out: &mut Turn) {
    static CUT: LazyLock<[(&str, Vec<Pat>); 5]> = LazyLock::new(|| {
        let all = |patterns: &[&str]| patterns.iter().map(|p| Pat::new(p)).collect();
        [
            ("plunge", all(&[
                r"\b(?:plunge(?:\s*(?:rate|feed))?|nedmatning(?:en)?)\s*(?:of|=|:|at|på)?\s*(«N»)(?:\s*mm\s*/\s*min)?",
            ])),
            ("feed", all(&[
                r"\b(?:feed(?:\s*rate)?|matning(?:en)?)\s*(?:of|=|:|at|på)?\s*(«N»)(?:\s*mm\s*/\s*min)?",
                r"(«N»)\s*mm\s*/\s*min(?:\s*feed)?",
                r"\bf(\d{2,5})\b",
            ])),
            // The highest speed of a cutter is not the speed to run it at.
            ("rpm", all(&[
                r"(?<!\d)(?<!max )(?<!max\. )(?<!max: )(?<!maximum )(?<!up to )(?<!högst )(?<!limit )(?<!limit of )(\d{3,6})\s*(?:rpm|varv(?:\s*/\s*min)?)(?!\s*(?:max|limit))",
                r"\b(?<!max )(?<!max\. )(?<!maximum )(?:rpm|spindle(?:\s+speed)?|varvtal)\s*(?:of|=|:|at|på)?\s*(\d{3,6})",
                r"\bs(\d{3,5})\b",
            ])),
            ("stepdown", all(&[
                r"(?:step[\s-]?down|depth of cut|skärdjup)\s*(?:of|=|:|på)?\s*«L»",
                r"«L»\s*(?:step[\s-]?down|passes|per pass)",
            ])),
            ("clearance", all(&[
                r"(?:clearance(?:\s+z)?|safe(?:ty)?\s*(?:z|height)|säkerhetshöjd)\s*(?:of|=|:|at|på)?\s*«L»",
            ])),
        ]
    });
    for (key, patterns) in CUT.iter() {
        if let Some(m) = patterns.iter().find_map(|p| t.take(p)) {
            let value = if matches!(*key, "stepdown" | "clearance") { m.mm() } else { m.float(1) };
            out.cut.insert(key, (value, m.said()));
        }
    }
    let stepover = t.take_any(&[
        re!(r"step[\s-]?over\s*(?:of|=|:|på)?\s*(«N»)\s*(%|mm)?"),
        re!(r"(«N»)\s*(%|mm)\s*step[\s-]?over"),
    ]);
    if let Some(m) = stepover {
        out.stepover = Some((m.float(1), m.said(), m.get(2) == Some("%")));
    }
}

/// Breakthrough allowance is only what the user states.
fn read_allowance(t: &mut Text) -> Option<Match> {
    t.take_any(&[
        re!(r"«L»\s*(?:deep(?:er)?\s+|ner\s+|ned\s+)?(?:(?:in)?to|i)\s+(?:(?:the|a|my)\s+)?«SPOIL»"),
        re!(r"«SPOIL»\s+(?:by|med)\s+«L»"),
        re!(r"«L»\s*(?:past|below|under|beyond|förbi)\s+(?:(?:the|stock)\s+)*(?:bottom|underside|stock|botten|undersidan)\b"),
        re!(r"«L»\s*(?:of\s+)?(?:break[\s-]?through|genombrott|genomslag)(?:\s+allowance)?"),
        re!(r"(?:break[\s-]?through|genombrott|genomslag)(?:[\s_]+allowance(?:[\s_]+mm)?)?\s*(?:of|=|:|på|is|är)?\s*«L»"),
    ])
}

/// The words in an e-mail address say nothing of the part: me@example.com asks for no example.
pub fn without_addresses(lower: &str) -> String {
    re!(r"[\w.+-]+@[a-z][\w-]*(?:\.[\w-]+)*\.[a-z]{2,}").sub(lower, |_| " ".into())
}

/// Read one user message.
pub fn parse_turn(raw: &str, toolbox: bool) -> Turn {
    let mut out = Turn::default();
    let mut lower = normalize(raw);
    // An address is no measure, and @ with a letter marks a coordinate further down.
    lower = without_addresses(&lower);
    lower = re!(r"@(?=[a-z])").sub(&lower, |_| " ".into());
    // "Ask about tolerance ..." asks a question. It does not request a feature.
    lower = re!(r"\b(?:ask (?:me )?(?:about|for)|fråga(?: mig)? (?:om|efter))\b[^.!?]*").sub(&lower, |_| " ".into());
    out.each = re!(concat!(
        r"\b(?:each|every)\b(?!\s+(?:corner|edge|side))|\bvarje\b(?!\s+(?:hörn|kant|sida))|\bvardera\b",
        r"|\bper (?:part|bracket|piece|detalj|del)\b"
    ))
    .is(&lower);
    out.outside = re!(r"\boutside (?:of )?(?:the )?(?:part|bracket|piece)s?\b|\butanför\b").is(&lower);
    // "from the bracket's corners" measures on the part. Keep the edge, drop the owner.
    let mut on_part = false;
    lower = re!(concat!(
        r"\b(?:(?:the|each|every)\s+)?«OWNER»(?:'s|s')?\s+",
        r"(?=(?:(?:lower|bottom)[- ]left\s+)?(?:corners?|edges?|sides?)\b)"
    ))
    .sub(&lower, |_| {
        on_part = true;
        "the ".into()
    });
    lower = re!(concat!(
        r"\b(?:relative to|measured from|räknat från|(?:from|on|in|into|of|per|på|i|från|av))\s+",
        r"(?:(?:the|each|every|that|its|own|varje|vardera|alla)\s+)+«OWNER»(?:'s|s)?\b",
        r"(?:\s*(?:(?:lower|bottom)[- ]left\s+|nedre vänstra\s+)?(?:corner|hörn(?:et)?))?"
    ))
    .sub(&lower, |_| {
        on_part = true;
        " ".into()
    });
    out.relative = on_part;
    out.change = re!(CHANGE_WORDS).is(&lower);
    out.append = re!(APPEND_WORDS).is(&lower);
    out.reset = re!(RESET_WORDS).is(&lower);

    let (mut text, coords) = mark_coords(&lower);
    text = re!(r"(@[a-z])\s*(?:,|and|och|&)\s*(?=@[a-z])").sub(&text, |m| format!("{} ", m.at(1)));
    text = re!(r"(\d),(\d+)(?=\s*(?:mm|cm|x\s*\d))").sub(&text, |m| format!("{}.{}", m.at(1), m.at(2)));
    text = re!(concat!(
        r"\b(?:instead of|rather than|not|istället för|inte)\s+«L»(?:«TIMES»«L»)*",
        r"(?:\s*(?:deep|wide|long|thick|djup))?"
    ))
    .sub(&text, |_| " ".into());
    let mut t = Text(text);

    let mm = |m: Match| (m.mm(), m.said());
    out.allowance = read_allowance(&mut t).map(mm);
    read_cut(&mut t, &mut out);
    out.tolerance = t
        .take_any(&[
            re!(r"(?:\btoleran\w*\s*(?:of|=|:|på)?\s*)?(?:±|\+/-|\+-)\s*«L»(?:\s*toleran\w*)?"),
            re!(r"\btoleran\w*\s*(?:of|=|:|på)?\s*«L»"),
        ])
        .map(mm);
    t.take(re!(r"(\d)\s*-?\s*(?:flutes?|flute|skär(?![a-zåäö]))"));
    out.cutter = t
        .take_any(&[
            re!(concat!(
                r"«L»\s*",
                r"(?:(?:diameter|flat|straight|square|end|spiral|upcut|up-cut|downcut|compression|carbide|rak[at]?|plan)[\s-]+)*",
                r"(?:end[\s-]?mill|endmill|cutter|router bit|bit(?!\s+(?:of|av))|pinnfräs\w*|planfräs\w*|fräs(?:en|stål)?)\b"
            )),
            re!(concat!(
                r"\b(?:cutter|end[\s-]?mill|endmill|pinnfräs|fräs(?:en)?|tool)\s*(?:diameter|size|of|is|:|=|på)?\s*",
                r"(?:diameter\s*)?(«N»)(«UNIT»)"
            )),
        ])
        .map(mm);
    out.corner_radius = t
        .take_any(&[
            re!(r"«L»\s*(?:corner\s+radi(?:us|i)|radius\s+(?:in(?:side)?\s+)?corners?|hörnradie)"),
            re!(r"(?:corner\s+radi(?:us|i)|hörnradie(?:n)?)\s*(?:of|=|:|på)?\s*«L»"),
        ])
        .map(mm);
    t.take(re!(r"\b(?:6061|6063|6082|5052|5083|7075|2024)(?:-t\d+)?\b"));
    out.material = re!("«MATERIAL»").all(&t.0).last().map(|m| m.at(1).to_string());
    read_unsupported(&t.0, &lower, &mut out);

    if toolbox {
        // L×W×H is the box size here, not the sheet.
        let found: Vec<Match> = re!("«DIMS»").all(&t.0).collect();
        for m in found.iter().rev() {
            let on_sheet = re!(r"\b(?:on|onto|sheet|stock|skiva|på)\s*(?:(?:a|en)\s+)?$");
            if m.get(5).is_some() && !on_sheet.is(before(&t.0, m.start(), 16)) {
                t.0 = blank(&t.0, m.start(), m.end());
            }
        }
    }
    read_stock(&mut t, &mut out);
    read_features(&t.0, &coords, &mut out);
    out.retract_all =
        re!(r"\b(?:ignore|never ?mind|forget|skip|strunta i|skippa)\b\s+(?:that|the rest|it|det)\b").is(&lower);
    out
}

/// Unsupported requests, ignoring ones the user negates.
fn read_unsupported(text: &str, lower: &str, out: &mut Turn) {
    let groove = re!(r"centerline|centreline|groove").is(lower);
    for (label, pattern) in UNSUPPORTED_PATTERNS.iter() {
        if label.starts_with("slot") && groove || label.starts_with("tolerance") && out.tolerance.is_some() {
            continue;
        }
        for m in pattern.all(text) {
            let negated = re!(r"«NOT»(?:\s+[a-zåäö-]+){0,2}\s*$").is(before(text, m.start(), 24));
            if negated && !label.starts_with("cut-out without") {
                out.retract.push(label);
                continue;
            }
            out.unsupported.push((label.to_string(), m.said()));
            break;
        }
    }
}

/// Take the three sizes of a match as the stock.
fn use_stock(m: &Match, t: &mut Text, out: &mut Turn) {
    for (axis, size) in ['x', 'y', 'z'].into_iter().zip(m.dims()) {
        if let Some(size) = size {
            out.stock.set(axis, (size, m.said()));
        }
    }
    let a = m.span(1).map_or(m.start(), |s| s.0);
    let b = (1..=6).filter_map(|g| m.span(g)).map(|s| s.1).max().unwrap_or(a);
    t.0 = blank(&t.0, a, b);
}

fn read_stock(t: &mut Text, out: &mut Turn) {
    let source = re!(concat!(
        r"\b(?:on|onto|out of|from|på|ur|utav|av|in|i)\s+(?:(?:a|an|1|the|en|ett|single|of)\s+)*",
        r"(?:(?:«N»\s*mm\s+)?«WORDS»)«DIMS»"
    ))
    .find(&t.0)
    .filter(|m| {
        let first = m.at(0).split(millroom_py::is_space).next();
        !(matches!(first, Some("in" | "i")) && m.get(5).is_none())
            && !re!(r"^\s*(?:«FEATURE»)").is(&t.0[m.end()..])
    });
    if let Some(m) = source {
        use_stock(&m, t, out);
        out.stock_from_source = true;
    } else if let Some(m) = plain_stock(&t.0) {
        use_stock(&m, t, out);
    }

    let thick = t.take_any(&[
        re!(r"«L»\s*(?:thick(?:ness)?|tjock[at]?|tjocklek)(?![a-zåäö])"),
        re!(r"(?:thickness|thick|tjocklek(?:en)?)\s*(?:of|=|:|på|is|är)?\s*«L»"),
        re!(r"(«N»)(«UNIT»)(?=\s+(?:«MATERIALS»)\b)"),
        re!(r"(«N»)(«UNIT»)(?=\s+(?:plate|sheet|board|stock|platta|skiva)\b)"),
    ]);
    if let Some(m) = thick {
        let z = m.mm();
        if out.stock.get('z').is_some_and(|s| s.0 != z) {
            out.unsupported.push(("two different stock thicknesses".into(), m.said()));
        }
        out.stock.set('z', (z, m.said()));
    }
}

/// Stock sizes that no "from" or "on" introduces.
fn plain_stock(text: &str) -> Option<Match> {
    let cut_out = re!(r"\b(?:cut(?:\s+out)?|skär(?:a)?(?:\s+ut)?|såga(?:\s+ut)?|fräs(?:a)?\s+ut|mill\s+out)\b").find(text);
    let named = [
        re!(r"«DIMS»\s*(?:«WORDS»)«STOCK»"),
        re!(concat!(
            r"\b«STOCK»(?:\s+(?:is|of|measuring|size|sized|på|mått|är|that|which)\b|\s*[:=])*\s*",
            r"«WORDS»«DIMS»"
        )),
    ];
    for pattern in named {
        if let Some(m) = pattern.find(text) {
            let sizes_at = m.span(1).map_or(0, |s| s.0);
            let is_part = m.get(5).is_none() && cut_out.as_ref().is_some_and(|c| c.start() < sizes_at);
            if !is_part {
                return Some(m);
            }
        }
    }
    let found = re!("«DIMS»").all(text).find(|m| {
        m.get(5).is_some()
            && !re!(r"(?:«FEATURE»)\s*(?:of|is|:)?\s*$").is(before(text, m.start(), 28))
            && !re!(r"^\s*(?:[a-zåäö-]+\s+){0,2}?(?:«FEATURE»)").is(after(text, m.end(), 28))
    });
    found
}

fn clause_kind(clause: &str, from_source: bool) -> &'static str {
    let plates = re!("«PLATES»").is(clause);
    let part = if (from_source || plates)
        && re!(r"\b(?:plates?|blocks?|blanks?|boards?|slabs?|platt(?:a|or)\w*|skiv(?:a|or)\w*)\b").is(clause)
    {
        plates || re!("«DIMS»").is(clause)
    } else {
        !from_source
            && re!(r"\b(?:cut(?:\s+out)?|skär(?:\s+ut)?|såga(?:\s+ut)?|fräs\s+ut)\b.*\b(?:plate|platta)\b").is(clause)
            && re!("«DIMS»").is(clause)
    };
    if re!("«HOLE»").is(clause) {
        "hole"
    } else if re!("«ROUND»").is(clause) {
        "round"
    } else if re!("«POCKET»").is(clause) {
        "pocket"
    } else if re!("«GROOVE»").is(clause) {
        "groove"
    } else if part || re!("«PART»").is(clause) {
        "part"
    } else {
        ""
    }
}

fn read_features(text: &str, coords: &Coords, out: &mut Turn) {
    let clauses = re!(r"[;!?\n()·]|,|\.(?!\d)|:(?!\d)|\b(?:and|with|plus|och|med|samt|then)\b").split(text);
    let mut current: Option<usize> = None;
    for clause in clauses {
        let bare = strip(clause);
        if bare.is_empty() {
            continue;
        }
        let clause = format!(" {bare} ");
        let kind = clause_kind(&clause, out.stock_from_source);
        if re!(r"«NOT»\s+(?:(?:the|any|a|an|my)\s+)?[a-zåäö-]*\s*(?:«FEATURE»)").is(&clause) {
            if !kind.is_empty() {
                out.removed.push(kind);
            }
            continue;
        }

        let mut t = Text(clause.clone());
        let mut feature = attributes(&mut t, kind, coords);
        let filler = |w: &str| FILLER.contains(&w);
        if kind.is_empty() && feature.is_empty() {
            if let Some(lone) = re!(LONE_THING).find(&t.0) {
                if !re!("«KNOWN»").is(&clause)
                    && !UNSUPPORTED_PATTERNS.iter().any(|(_, p)| p.is(&clause))
                    && !lone.at(1).split(millroom_py::is_space).filter(|w| !w.is_empty()).all(filler)
                {
                    out.unsupported.push(("not understood".into(), bare.into()));
                }
            }
        }
        let leftover: Vec<String> = re!(r"(?<![@\w.])«N»(?:\s*(?:mm|cm|%))?|[a-zåäö]+\d+[\w.]*")
            .all(&t.0)
            .map(|m| m.at(0).to_string())
            .filter(|v| v != "gframe")
            .collect();
        if kind.is_empty() && feature.any(&["width", "height", "diameter"]) {
            let unknown = re!("[a-zåäö']+").all(&t.0).any(|m| !filler(m.at(0)) && m.at(0) != "stockdims");
            if unknown {
                out.unsupported.push(("unrecognized feature".into(), bare.into()));
                continue;
            }
        }
        if !leftover.is_empty() {
            out.unsupported.push((format!("unrecognized value {}", leftover.join(", ")), bare.into()));
        }
        if !kind.is_empty() {
            feature.kind = kind;
            feature.text = bare.into();
            let differs = |f: &Feature, key: &str| matches!((f.num(key), feature.num(key)), (Some(a), Some(b)) if a != b);
            let twin = out.features.iter().position(|f| {
                f.kind == kind && !["width", "height", "diameter", "depth", "count"].iter().any(|k| differs(f, k))
            });
            match twin {
                Some(i) if !re!(APPEND_WORDS).is(&clause) => {
                    out.features[i].update(&feature);
                    current = Some(i);
                }
                _ => {
                    out.features.push(feature);
                    current = Some(out.features.len() - 1);
                }
            }
        } else if !feature.is_empty() {
            feature.text = bare.into();
            match current {
                Some(i) => out.features[i].update(&feature),
                None => out.orphans.push(feature),
            }
        }
    }
    // "Make it 6 mm deep, pocket 50x35": leading words belong to this turn's feature.
    if let Some(target) = out.features.first_mut() {
        for mut orphan in out.orphans.drain(..) {
            let stated: Vec<&str> = orphan.keys().into_iter().filter(|k| target.has(k)).collect();
            orphan.drop(&stated);
            target.update(&orphan);
        }
    }
}

/// Pull typed values out of one clause. What stays in the text is unexplained.
fn attributes(t: &mut Text, kind: &str, coords: &Coords) -> Feature {
    let mut feature = Feature::default();
    let hole_like = matches!(kind, "hole" | "round");
    let yes = Num::I(1);

    while let Some(m) = t.take(re!(r"@([a-z])")) {
        let Some((x, y, source)) = coords.get((m.at(1).as_bytes()[0] - b'a') as usize) else {
            fail(Kind::Other, "list index out of range");
            break;
        };
        feature.coords.get_or_insert_with(|| (Vec::new(), source.clone())).0.push((*x, *y));
    }

    let depth = t.take_any(&[
        re!(r"«L»\s*(?:deep|depth|in depth|djup[ta]?)(?![a-zåäö])"),
        re!(r"(?<![a-zåäö])(?:depth|deep|djup(?:et)?)\s*(?:of|=|:|på|is|till|to)?\s*«L»"),
    ]);
    if let Some(m) = depth {
        feature.put("depth", m.mm(), &m);
    }
    // "not through" and "half way through" ask for a blind depth, not a through cut.
    t.take(re!(concat!(
        r"(?<![a-zåäö])(?:(?:not|don'?t|do not|never|inte)\s+(?:[a-z']+\s+){0,3}?|half[\s-]?way\s+|halvvägs\s+|part(?:ly|way|\s+way)\s+)",
        r"(?:(?:all the way\s+)?(?:through|thru)|genomgående|rakt igenom|igenom|hela vägen|all the way)(?![a-zåäö])"
    )));
    let through = re!(r"(?<![a-zåäö])(?:through|thru|genomgående|rakt igenom|genom|all the way)(?![a-zåäö])");
    if let Some(m) = t.take(through) {
        feature.put("through", yes, &m);
    }

    let inset = t.take_any(&[
        re!(concat!(
            r"«L»\s*(?:inset\s+|in\s+|inåt\s+)?(?:from|från)\s+(?:(?:the|each|all|every|varje|alla)\s+)*(?:outer\s+)?",
            r"(?:edges?|corners?|sides?|kant(?:en|er|erna)?|hörn(?:en|et)?|sido(?:rna|r))\b"
        )),
        re!(r"(?:inset|insets|indrag(?:na)?|inryckta?)\s*(?:of|by|=|:|på)?\s*«L»"),
        re!(r"«L»\s*(?:inset|in from|indrag)(?![a-zåäö])"),
    ]);
    if let Some(m) = inset {
        feature.put("inset", m.mm(), &m);
    }
    if re!(r"\b(?:corners?|hörn\w*)").is(&t.0) {
        feature.set("corners", (yes, "corners".into()));
    }
    let centered = re!(r"(?<![a-zåäö])(?:cent(?:er|re)(?:ed|d)?|middle|mitten|mitt|centrerad?|centrerat)(?![a-zåäö])");
    if let Some(m) = t.take(centered) {
        feature.put("centered", yes, &m);
    }

    macro_rules! named {
        ($names:literal) => {
            [
                re!(concat!(r"«L»\s*(?:", $names, r")(?![a-zåäö])")),
                re!(concat!(r"(?<![a-zåäö])(?:", $names, r")\s*(?:of|=|:|på|is)?\s*«L»")),
            ]
        };
    }
    for (key, patterns) in [
        ("long", named!(r"long|length|lång[at]?|längd")),
        ("wide", named!(r"wide|width|bred[ad]?|bredd")),
        ("tall", named!(r"high|tall|hög[at]?|height|höjd")),
    ] {
        if let Some(m) = t.take_any(&patterns) {
            feature.put(key, m.mm(), &m);
        }
    }

    // "Ø6 × 10.5" is diameter by depth, as in the job titles. Read it before "4 x" counts.
    if hole_like {
        if let Some(m) = t.take(re!(r"(?<![a-zåäö])diameter\s*«L»\s*x\s*«L»(?![a-zåäö])")) {
            feature.put("diameter", m.mm(), &m);
            feature.put("depth", m.mm_at(3), &m);
        }
    }

    let counted = matches!(kind, "hole" | "part" | "round");
    let mut count: Option<Said> = None;
    let mut counts = |m: Option<Match>| {
        if let Some(m) = m {
            count = Some((m.int(1), m.said()));
        }
    };
    if counted {
        counts(t.take(re!(r"(?:qty|quantity|antal)\s*[:=]?\s*(\d+)")));
    }
    if kind == "hole" {
        counts(t.take(re!(r"(?<![\d.])(\d+)\s*x\s*(?=(?:diameter\s*)?«N»)")));
    }

    if hole_like || kind.is_empty() {
        let diameter = t.take_any(&[
            re!(r"(?<![a-zåäö])diameter\s*(?:of|=|:|på)?\s*«L»"),
            re!(r"«L»\s*(?:in\s+|i\s+)?diameter(?![a-zåäö])"),
        ]);
        if let Some(m) = diameter {
            feature.put("diameter", m.mm(), &m);
        }
    }
    if hole_like {
        let radius = t.take_any(&[
            re!(r"(?<![a-zåäö])radi(?:us|e)\s*(?:of|=|:|på)?\s*«L»"),
            re!(r"«L»\s*radi(?:us|e)(?![a-zåäö])"),
        ]);
        if let Some(m) = radius {
            feature.put("diameter", r(m.mm().f() * 2.0), &m);
        }
    }

    if let Some(m) = t.take(re!("«DIMS»")) {
        let [width, height, third] = m.dims();
        for (key, size) in [("width", width), ("height", height)] {
            if let Some(size) = size {
                feature.set(key, (size, m.said()));
            }
        }
        if let Some(third) = third {
            feature.put(if kind == "part" { "thickness" } else { "depth" }, third, &m);
        }
    }
    if let Some(m) = t.take(re!(r"«L»\s*(?:square|kvadratisk\w*|i fyrkant)(?![a-zåäö])")) {
        feature.put("width", m.mm(), &m);
        feature.put("height", m.mm(), &m);
    }

    if hole_like && !feature.has("diameter") {
        let size = t.take_any(&[
            re!(r"(«N»)(«UNIT»)"),
            re!(r"(?:holes?|bores?|hål)\s+(?:of\s+|på\s+)?(«N»)()(?!\s*(?:x|st\b))"),
        ]);
        if let Some(m) = size {
            feature.put("diameter", m.mm(), &m);
        }
    }
    if counted && count.is_none() {
        let noun = re!("«HOLE»|«PART»|«ROUND»|«STOCK»|«PLATES»").find(&t.0);
        let whole = t.0.clone();
        let number =
            re!(r"(?<![\d.@])(\d+)(?![\d.])(?!\s*(?:mm|cm|%))\s*(?:x(?![a-zåäö0-9])|st\b|pcs\b|stycken\b)?");
        if let Some(m) = t.take(number) {
            let leads = noun.is_some_and(|n| m.start() < n.start());
            if leads || re!(r"(?:x|st|pcs|stycken)\s*$").is(&m.said()) {
                count = Some((m.int(1), m.said()));
            } else {
                t.0 = whole;
            }
        }
    }
    if let Some(count) = count {
        feature.set("count", count);
    }
    feature
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn an_address_in_the_text_changes_nothing() {
        let words = "Pocket 40 x 20 mm, 5 mm deep at x10 y20 in pine.";
        let of = |text: &str| crate::intake(Some(&json!(text)), None, None, false).unwrap();
        let plain = of(words);
        for more in ["me@example.com", "demo@oak.se", "kalle.p+cnc@firma-ab.se", "@kalle"] {
            let got = of(&format!("{words} {more}"));
            for key in ["missing", "questions"] {
                assert_eq!(got[key], plain[key], "{more}");
            }
        }
        // no space before the coordinates
        assert_eq!(of("Pocket 40 x 20 mm, 5 mm deep @x10.5 y20 in pine.")["missing"], plain["missing"]);
    }
}
