//! `csv.Sniffer().sniff(sample, delimiters=",;\t")` and `csv.reader` of Python 3.12 to 3.14.
use crate::text::is_word;
use millroom_py::{Kind, PyError, Res};
use std::collections::HashMap;

const DELIMITERS: [char; 3] = [',', '\t', ';'];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dialect {
    pub delimiter: char,
    pub quote: char,
    pub double_quote: bool,
    pub skip_space: bool,
}

/// The end of a quoted field that opens at `at`: after the first quote that is not doubled.
fn field_end(s: &[char], at: usize) -> Option<usize> {
    let quote = s[at];
    let mut i = at + 1;
    while i < s.len() {
        if s[i] != quote {
            i += 1;
        } else if s.get(i + 1) == Some(&quote) {
            i += 2;
        } else {
            return Some(i + 1);
        }
    }
    None
}

struct Quoted {
    quote: char,
    delimiter: Option<char>,
    space: bool,
    end: usize,
}

fn quoted(s: &[char], at: usize) -> Option<(char, usize)> {
    let quote = *s.get(at).filter(|c| matches!(c, '"' | '\''))?;
    Some((quote, field_end(s, at)?))
}

fn delimiter(s: &[char], at: usize) -> Option<char> {
    s.get(at).copied().filter(|c| !is_word(*c) && !matches!(c, '\n' | '"' | '\''))
}

/// Matches one of the sniffer's four patterns at `at`: `,"x",` · `"x",` · `,"x"` · `"x"`.
fn quoted_at(s: &[char], at: usize, pattern: usize) -> Option<Quoted> {
    let space = |i: usize| s.get(i) == Some(&' ');
    let line_end = |i: usize| i == s.len() || s[i] == '\n';
    if pattern == 0 || pattern == 2 {
        let delim = delimiter(s, at)?;
        let gap = space(at + 1);
        let (quote, end) = quoted(s, at + 1 + usize::from(gap))?;
        let fits = if pattern == 0 { s.get(end) == Some(&delim) } else { line_end(end) };
        let end = end + usize::from(pattern == 0);
        return fits.then_some(Quoted { quote, delimiter: Some(delim), space: gap, end });
    }
    let start = if at == 0 || s[at - 1] == '\n' { quoted(s, at) } else { None };
    let (quote, end) = start.or_else(|| if s[at] == '\n' { quoted(s, at + 1) } else { None })?;
    if pattern == 3 {
        return line_end(end).then_some(Quoted { quote, delimiter: None, space: false, end });
    }
    let delim = delimiter(s, end)?;
    let gap = space(end + 1);
    Some(Quoted { quote, delimiter: Some(delim), space: gap, end: end + 1 + usize::from(gap) })
}

/// The most frequent key, the first seen among equals.
fn most(counts: &[(char, usize)]) -> Option<(char, usize)> {
    counts.iter().copied().reduce(|a, b| if b.1 > a.1 { b } else { a })
}

fn count(counts: &mut Vec<(char, usize)>, key: char) {
    match counts.iter_mut().find(|(k, _)| *k == key) {
        Some((_, n)) => *n += 1,
        None => counts.push((key, 1)),
    }
}

fn has_doubled_quote(s: &[char], quote: char, delim: char) -> bool {
    let mut at = 0;
    while at < s.len() {
        let mut next = at + 1;
        if at == 0 || s[at - 1] == '\n' || s[at - 1] == delim {
            let open = at + s[at..].iter().take_while(|c| **c == ' ').count();
            if s.get(open) == Some(&quote) {
                if let Some(end) = field_end(s, open) {
                    if end == s.len() || s[end] == '\n' || s[end] == delim {
                        if s[open + 1..end - 1].contains(&quote) {
                            return true;
                        }
                        next = end + usize::from(s.get(end) == Some(&delim));
                    }
                }
            }
        }
        at = next;
    }
    false
}

fn by_quotes(s: &[char]) -> (Option<char>, bool, Option<char>, bool) {
    for pattern in 0..4 {
        let (mut quotes, mut delims, mut spaces) = (Vec::new(), Vec::new(), 0);
        let mut at = 0;
        while at < s.len() {
            let Some(m) = quoted_at(s, at, pattern) else {
                at += 1;
                continue;
            };
            at = m.end;
            count(&mut quotes, m.quote);
            if let Some(d) = m.delimiter.filter(|d| DELIMITERS.contains(d)) {
                count(&mut delims, d);
            }
            spaces += usize::from(m.space);
        }
        if let Some((quote, _)) = most(&quotes) {
            return match most(&delims) {
                Some((d, n)) => (Some(quote), has_doubled_quote(s, quote, d), Some(d), n == spaces),
                None => (Some(quote), false, None, false),
            };
        }
    }
    (None, false, None, false)
}

/// The delimiter that occurs equally often on most lines. Python takes the lines in blocks of ten;
/// `sample` never has more than eight.
fn by_frequency(sample: &str) -> Option<(char, bool)> {
    let lines: Vec<&str> = sample.split('\n').filter(|l| !l.is_empty()).collect();
    let mut modes = Vec::new();
    for d in DELIMITERS {
        let mut seen: Vec<(usize, i64)> = Vec::new();
        for line in &lines {
            let n = line.matches(d).count();
            match seen.iter_mut().find(|(k, _)| *k == n) {
                Some((_, times)) => *times += 1,
                None => seen.push((n, 1)),
            }
        }
        if let Some((n, times)) = seen.iter().copied().reduce(|a, b| if b.1 > a.1 { b } else { a }) {
            modes.push((d, n, 2 * times - lines.len() as i64));
        }
    }
    let mut consistency = 1.0;
    while consistency >= 0.9 {
        let fits =
            |m: &&(char, usize, i64)| m.1 > 0 && m.2 > 0 && m.2 as f64 / lines.len() as f64 >= consistency;
        // DELIMITERS is in the sniffer's order of preference.
        if let Some((d, ..)) = modes.iter().find(fits) {
            let spaced = lines[0].matches(&format!("{d} ")).count();
            return Some((*d, lines[0].matches(*d).count() == spaced));
        }
        consistency -= 0.01;
    }
    None
}

/// None when the delimiter cannot be determined.
pub fn sniff(sample: &str) -> Option<Dialect> {
    let sample = sample.replace("\r\n", "\n").replace('\r', "\n");
    let (quote, double_quote, delim, skip) = by_quotes(&sample.chars().collect::<Vec<_>>());
    let (delimiter, skip_space) = match delim {
        Some(d) => (d, skip),
        None => by_frequency(&sample)?,
    };
    Some(Dialect { delimiter, quote: quote.unwrap_or('"'), double_quote, skip_space })
}

#[derive(PartialEq)]
enum State {
    StartRecord,
    StartField,
    InField,
    InQuotes,
    QuoteInQuotes,
    AfterReturn,
}

const FIELD_LIMIT: usize = 131072;

/// `list(csv.reader(io.StringIO(text), dialect))`; only `\n` ends a line of a StringIO.
pub fn rows(text: &str, d: Dialect) -> Res<Vec<Vec<String>>> {
    use State::*;
    let error = |msg: String| Err(PyError::new(Kind::Other, msg));
    let (mut rows, mut row, mut field, mut size) = (Vec::new(), Vec::new(), String::new(), 0);
    let mut state = StartRecord;
    for line in text.split_inclusive('\n') {
        // None is the end of the line.
        for c in line.chars().map(Some).chain([None]) {
            let end = matches!(c, None | Some('\n' | '\r'));
            let after_end = if c.is_none() { StartRecord } else { AfterReturn };
            let mut add = None;
            match state {
                StartRecord if c.is_none() => {}
                StartRecord if end => state = AfterReturn,
                StartRecord | StartField => {
                    if end {
                        row.push(std::mem::take(&mut field));
                        state = after_end;
                    } else if c == Some(d.quote) {
                        state = InQuotes;
                    } else if c == Some(' ') && d.skip_space {
                        state = StartField;
                    } else if c == Some(d.delimiter) {
                        row.push(String::new());
                        state = StartField;
                    } else {
                        add = c;
                        state = InField;
                    }
                }
                InField if end => {
                    row.push(std::mem::take(&mut field));
                    state = after_end;
                }
                InField if c == Some(d.delimiter) => {
                    row.push(std::mem::take(&mut field));
                    state = StartField;
                }
                InField => add = c,
                InQuotes if c == Some(d.quote) => state = if d.double_quote { QuoteInQuotes } else { InField },
                InQuotes => add = c,
                QuoteInQuotes => {
                    if c == Some(d.quote) {
                        add = c;
                        state = InQuotes;
                    } else if c == Some(d.delimiter) {
                        row.push(std::mem::take(&mut field));
                        state = StartField;
                    } else if end {
                        row.push(std::mem::take(&mut field));
                        state = after_end;
                    } else {
                        add = c;
                        state = InField;
                    }
                }
                AfterReturn if c.is_none() => state = StartRecord,
                AfterReturn if end => {}
                AfterReturn => {
                    return error(
                        "new-line character seen in unquoted field - do you need to open the file with newline=''?"
                            .into(),
                    )
                }
            }
            if field.is_empty() {
                size = 0;
            }
            if let Some(c) = add {
                if size >= FIELD_LIMIT {
                    return error(format!("field larger than field limit ({FIELD_LIMIT})"));
                }
                field.push(c);
                size += 1;
            }
        }
        if state == StartRecord {
            rows.push(std::mem::take(&mut row));
        }
    }
    if state == InQuotes {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

/// `{name: index}` of the first column with each name.
pub fn header(row: &[String]) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for (i, cell) in row.iter().enumerate() {
        out.entry(millroom_py::strip(cell).to_lowercase()).or_insert(i);
    }
    out
}
