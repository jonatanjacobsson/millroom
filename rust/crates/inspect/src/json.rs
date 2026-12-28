//! `json.loads` with the messages of Python 3.14, which the camera report shows.
use millroom_py::{value, Kind, PyError, Res};
use serde_json::{Map, Value};

/// Python stops deep nesting with a RecursionError as well, at a depth that depends on its stack.
const MAX_DEPTH: usize = 2000;

struct Parser<'a> {
    s: &'a [char],
    depth: usize,
}

pub fn loads(text: &str) -> Res<Value> {
    let s: Vec<char> = text.chars().collect();
    let mut p = Parser { s: &s, depth: 0 };
    if s.first() == Some(&'\u{feff}') {
        return p.error("Unexpected UTF-8 BOM (decode using utf-8-sig)", 0);
    }
    let start = p.space(0);
    let (v, end) = p.value(start)?;
    match p.space(end) {
        end if end == s.len() => Ok(v),
        end => p.error("Extra data", end),
    }
}

impl Parser<'_> {
    fn error<T>(&self, msg: &str, at: usize) -> Res<T> {
        let before = &self.s[..at.min(self.s.len())];
        let line = before.iter().filter(|c| **c == '\n').count() + 1;
        let column = at - before.iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1) + 1;
        value(format!("{msg}: line {line} column {column} (char {at})"))
    }

    fn is(&self, at: usize, c: char) -> bool {
        self.s.get(at) == Some(&c)
    }

    fn space(&self, mut at: usize) -> usize {
        while matches!(self.s.get(at), Some(' ' | '\t' | '\n' | '\r')) {
            at += 1;
        }
        at
    }

    fn word(&self, at: usize, word: &str) -> bool {
        word.chars().enumerate().all(|(i, c)| self.is(at + i, c))
    }

    fn value(&mut self, at: usize) -> Res<(Value, usize)> {
        // NaN and the infinities are never shown; what counts is that they are true numbers.
        let words = [
            ("null", Value::Null),
            ("true", Value::Bool(true)),
            ("false", Value::Bool(false)),
            ("NaN", Value::from(1)),
            ("Infinity", Value::from(1)),
            ("-Infinity", Value::from(-1)),
        ];
        match self.s.get(at) {
            Some('"') => self.string(at + 1).map(|(s, end)| (Value::String(s), end)),
            Some(open @ ('{' | '[')) => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(PyError::new(Kind::Other, "maximum recursion depth exceeded while decoding JSON"));
                }
                let out = if *open == '{' { self.object(at + 1) } else { self.array(at + 1) };
                self.depth -= 1;
                out
            }
            _ => match words.into_iter().find(|(w, _)| self.word(at, w)) {
                Some((w, v)) => Ok((v, at + w.len())),
                None => self.number(at),
            },
        }
    }

    fn number(&self, start: usize) -> Res<(Value, usize)> {
        let digits = |mut at: usize| {
            while self.s.get(at).is_some_and(char::is_ascii_digit) {
                at += 1;
            }
            at
        };
        let first = start + usize::from(self.is(start, '-'));
        let whole = if self.is(first, '0') { first + 1 } else { digits(first) };
        if whole == first {
            return self.error("Expecting value", start);
        }
        let mut end = whole;
        if self.is(end, '.') && digits(end + 1) > end + 1 {
            end = digits(end + 1);
        }
        if matches!(self.s.get(end), Some('e' | 'E')) {
            let from = end + 1 + usize::from(matches!(self.s.get(end + 1), Some('+' | '-')));
            if digits(from) > from {
                end = digits(from);
            }
        }
        if end == whole && whole - first > 4300 {
            return value(format!(
                "Exceeds the limit (4300 digits) for integer string conversion: value has {} digits; \
                 use sys.set_int_max_str_digits() to increase the limit",
                whole - first
            ));
        }
        let text: String = self.s[start..end].iter().collect();
        let v = match text.parse::<i64>() {
            Ok(n) => Value::from(n),
            Err(_) => Value::from(text.parse::<f64>().unwrap_or(1.0).clamp(f64::MIN, f64::MAX)),
        };
        Ok((v, end))
    }

    fn array(&mut self, at: usize) -> Res<(Value, usize)> {
        let mut out = Vec::new();
        let mut at = self.space(at);
        if self.is(at, ']') {
            return Ok((Value::Array(out), at + 1));
        }
        loop {
            let (v, end) = self.value(at)?;
            out.push(v);
            at = self.space(end);
            if self.is(at, ']') {
                return Ok((Value::Array(out), at + 1));
            }
            at = self.comma(at, ']', "array")?;
        }
    }

    fn object(&mut self, at: usize) -> Res<(Value, usize)> {
        let mut out = Map::new();
        let mut at = self.space(at);
        if self.is(at, '}') {
            return Ok((Value::Object(out), at + 1));
        }
        loop {
            if !self.is(at, '"') {
                return self.error("Expecting property name enclosed in double quotes", at);
            }
            let (key, end) = self.string(at + 1)?;
            at = self.space(end);
            if !self.is(at, ':') {
                return self.error("Expecting ':' delimiter", at);
            }
            let (v, end) = self.value(self.space(at + 1))?;
            out.insert(key, v);
            at = self.space(end);
            if self.is(at, '}') {
                return Ok((Value::Object(out), at + 1));
            }
            at = self.comma(at, '}', "object")?;
        }
    }

    fn comma(&self, at: usize, close: char, what: &str) -> Res<usize> {
        if !self.is(at, ',') {
            return self.error("Expecting ',' delimiter", at);
        }
        let next = self.space(at + 1);
        if self.is(next, close) {
            return self.error(&format!("Illegal trailing comma before end of {what}"), at);
        }
        Ok(next)
    }

    fn hex(&self, at: usize) -> Option<u32> {
        self.s.get(at..at + 4)?.iter().try_fold(0, |n, c| Some(n * 16 + c.to_digit(16)?))
    }

    /// A lone surrogate becomes U+FFFD, since a Rust text cannot hold it.
    fn string(&self, mut at: usize) -> Res<(String, usize)> {
        let begin = at - 1;
        let open = |p: &Self| p.error("Unterminated string starting at", begin);
        let mut out = String::new();
        loop {
            match self.s.get(at) {
                None => return open(self),
                Some('"') => return Ok((out, at + 1)),
                Some(c) if *c <= '\x1f' => return self.error("Invalid control character at", at),
                Some('\\') => {}
                Some(c) => {
                    out.push(*c);
                    at += 1;
                    continue;
                }
            }
            let c = match self.s.get(at + 1) {
                None => return open(self),
                Some(c @ ('"' | '\\' | '/')) => *c,
                Some('b') => '\u{8}',
                Some('f') => '\u{c}',
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some('u') => {
                    let high = match self.hex(at + 2) {
                        Some(n) => n,
                        None => return self.error("Invalid \\uXXXX escape", at + 1),
                    };
                    at += 6;
                    let mut code = high;
                    if (0xd800..0xdc00).contains(&high) && at + 6 <= self.s.len() && self.word(at, "\\u") {
                        match self.hex(at + 2) {
                            None => return self.error("Invalid \\uXXXX escape", at + 1),
                            Some(low @ 0xdc00..=0xdfff) => {
                                code = 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00);
                                at += 6;
                            }
                            Some(_) => {}
                        }
                    }
                    out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                    continue;
                }
                Some(_) => return self.error("Invalid \\escape", at),
            };
            out.push(c);
            at += 2;
        }
    }
}
