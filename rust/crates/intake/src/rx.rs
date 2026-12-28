//! `re` as the brief reader uses it. Word characters, white space and `\b` are Python's, not the regex crate's:
//! "²" and "½" are word characters, a combining accent is not.
use crate::words::PARTS;
use fancy_regex::{Captures, Regex, RegexBuilder};
use millroom_draft::sheet::{ascii_digits, read_float};
use millroom_py::{Kind, Num, PyError, Res};
use std::cell::RefCell;
use std::sync::{LazyLock, OnceLock};

thread_local! {
    static FAILED: RefCell<Option<PyError>> = const { RefCell::new(None) };
}

/// Where Python raises in the middle of reading. The first failure becomes the result of `guarded`.
pub fn fail(kind: Kind, msg: &str) {
    FAILED.with_borrow_mut(|f| {
        f.get_or_insert_with(|| PyError::new(kind, msg));
    });
}

pub fn guarded<T>(read: impl FnOnce() -> Res<T>) -> Res<T> {
    FAILED.take();
    let out = read();
    FAILED.take().map_or(out, Err)
}

const WORD: &str = r"[\p{L}\p{N}_]";

/// One pattern. `«NAME»` stands for a part from the word list.
pub struct Pat {
    source: String,
    plain: OnceLock<Regex>,
    exact: OnceLock<Regex>,
}

/// Text on which Python's `\b` and the regex crate's differ.
fn unusual(text: &str) -> bool {
    static DIFFERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w~~[\p{L}\p{N}_]]").unwrap());
    let common = |c: char| c.is_ascii() || ('\u{c0}'..='\u{24f}').contains(&c);
    !text.chars().all(common) && DIFFERS.is_match(text).unwrap_or(true)
}

impl Pat {
    pub fn new(pattern: &str) -> Self {
        let mut source = pattern.to_string();
        while source.contains('«') {
            for (name, part) in PARTS {
                source = source.replace(&format!("«{name}»"), part);
            }
        }
        Pat { source, plain: OnceLock::new(), exact: OnceLock::new() }
    }

    fn build(&self, exact: bool) -> Regex {
        let mut source = self.source.replace(r"\w", WORD).replace(r"\s", r"[\s\x1c-\x1f]");
        if exact {
            source = source.replace(r"\b", &format!("(?:(?<={WORD})(?!{WORD})|(?<!{WORD})(?={WORD}))"));
        }
        RegexBuilder::new(&source).backtrack_limit(usize::MAX).build().expect("pattern")
    }

    fn on(&self, text: &str) -> &Regex {
        if unusual(text) {
            self.exact.get_or_init(|| self.build(true))
        } else {
            self.plain.get_or_init(|| self.build(false))
        }
    }

    pub fn is(&self, text: &str) -> bool {
        self.on(text).is_match(text).unwrap_or_else(|_| {
            fail(Kind::Other, "The brief is too long to read");
            false
        })
    }

    pub fn find(&self, text: &str) -> Option<Match> {
        self.all(text).next()
    }

    /// `re.finditer`.
    pub fn all<'t>(&'t self, text: &'t str) -> impl Iterator<Item = Match> + 't {
        self.on(text).captures_iter(text).map_while(|m| match m {
            Ok(m) => Some(Match::new(&m)),
            Err(_) => {
                fail(Kind::Other, "The brief is too long to read");
                None
            }
        })
    }

    pub fn sub(&self, text: &str, mut with: impl FnMut(&Match) -> String) -> String {
        let mut out = String::new();
        let mut at = 0;
        for m in self.all(text) {
            out += &text[at..m.start()];
            out += &with(&m);
            at = m.end();
        }
        out + &text[at..]
    }

    pub fn split<'t>(&self, text: &'t str) -> Vec<&'t str> {
        let mut out = Vec::new();
        let mut at = 0;
        for m in self.all(text) {
            out.push(&text[at..m.start()]);
            at = m.end();
        }
        out.push(&text[at..]);
        out
    }
}

/// A compiled pattern per place of use.
macro_rules! re {
    ($pattern:expr) => {{
        static PAT: std::sync::LazyLock<$crate::rx::Pat> = std::sync::LazyLock::new(|| $crate::rx::Pat::new($pattern));
        &*PAT
    }};
}
pub(crate) use re;

/// A match that outlives the text it was found in. Offsets are bytes.
pub struct Match {
    text: String,
    groups: Vec<Option<(usize, usize)>>,
}

impl Match {
    fn new(m: &Captures<str>) -> Self {
        let groups = (0..m.len()).map(|i| m.get(i).map(|g| (g.start(), g.end()))).collect();
        Match { text: m.get(0).map_or("", |g| g.as_str()).into(), groups }
    }

    pub fn span(&self, group: usize) -> Option<(usize, usize)> {
        self.groups.get(group).copied().flatten()
    }

    pub fn start(&self) -> usize {
        self.span(0).map_or(0, |s| s.0)
    }

    pub fn end(&self) -> usize {
        self.span(0).map_or(0, |s| s.1)
    }

    pub fn get(&self, group: usize) -> Option<&str> {
        let (a, b) = self.span(group)?;
        self.text.get(a - self.start()..b - self.start())
    }

    /// A group that always takes part.
    pub fn at(&self, group: usize) -> &str {
        self.get(group).unwrap_or("")
    }

    /// The matched words, as quoted back to the user.
    pub fn said(&self) -> String {
        millroom_py::strip(&self.text).into()
    }

    /// Group 1 in millimetres, with its unit in group 2.
    pub fn mm(&self) -> Num {
        self.mm_at(1)
    }

    pub fn mm_at(&self, group: usize) -> Num {
        r(read_float(self.at(group)) * scale(self.get(group + 1)))
    }

    pub fn float(&self, group: usize) -> Num {
        r(read_float(self.at(group)))
    }

    pub fn int(&self, group: usize) -> Num {
        let digits = ascii_digits(self.at(group));
        digits.parse().map_or_else(|_| r(read_float(&digits)), Num::I)
    }

    /// Every size of a W x H x T match. An unstated unit is the last one stated.
    pub fn dims(&self) -> [Option<Num>; 3] {
        let last = [6, 4, 2].into_iter().find_map(|g| self.get(g));
        [1, 3, 5].map(|g| self.get(g).map(|n| r(read_float(n) * scale(self.get(g + 1).or(last)))))
    }
}

pub fn scale(unit: Option<&str>) -> f64 {
    if unit.is_some_and(|u| millroom_py::strip(u).starts_with('c')) { 10.0 } else { 1.0 }
}

/// Four decimals; a whole number becomes an int.
pub fn r(v: f64) -> Num {
    let v = millroom_py::round(v, 4);
    if !v.is_finite() {
        fail(Kind::Other, "cannot convert float infinity to integer");
    }
    if v == v.trunc() && v.abs() < 9.2e18 { Num::I(v as i64) } else { Num::F(v) }
}

/// `text[a:b]` replaced by as many spaces.
pub fn blank(text: &str, a: usize, b: usize) -> String {
    format!("{}{}{}", &text[..a], " ".repeat(text[a..b].chars().count()), &text[b..])
}

/// The last `n` characters before a byte offset.
pub fn before(text: &str, at: usize, n: usize) -> &str {
    let head = &text[..at];
    head.char_indices().rev().nth(n - 1).map_or(head, |(i, _)| &head[i..])
}

/// The first `n` characters from a byte offset.
pub fn after(text: &str, at: usize, n: usize) -> &str {
    millroom_py::clip(&text[at..], n)
}

/// Text that loses every phrase once it is understood. What stays is unexplained.
pub struct Text(pub String);

impl Text {
    /// Find the first match, blank it out and return it.
    pub fn take(&mut self, pattern: &Pat) -> Option<Match> {
        let m = pattern.find(&self.0)?;
        self.0 = blank(&self.0, m.start(), m.end());
        Some(m)
    }

    /// The first pattern that matches.
    pub fn take_any(&mut self, patterns: &[&Pat]) -> Option<Match> {
        patterns.iter().find_map(|p| self.take(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_edges_like_python() {
        let cm = Pat::new(r"\bcm\b");
        for (text, found) in [("5 cm", true), ("cm²", false), ("cm\u{301}", true), ("åcm", false), ("cm\u{203f}", true)] {
            assert_eq!(cm.is(text), found, "{text}");
        }
        assert!(Pat::new(r"^a\sb$").is("a\u{1c}b"));
    }

    #[test]
    fn every_pattern_compiles() {
        for (_, p) in PARTS.iter().chain(crate::words::UNSUPPORTED) {
            Pat::new(p).build(true);
            Pat::new(p).build(false);
        }
    }

    #[test]
    fn a_failure_is_returned_once() {
        assert!(guarded(|| Ok(r(f64::INFINITY))).is_err());
        assert!(guarded(|| Ok(1)).is_ok());
    }
}
