//! Python's reading of numbers, base64 and UTF-8 from outside text.
use millroom_py::{is_space, value, Res};
use regex::Regex;
use std::sync::LazyLock;

fn class(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|e| unreachable!("{e}"))
}

/// `\w`: `str.isalnum()` or an underscore. The regex crate's own `\w` also takes combining marks.
pub fn is_word(c: char) -> bool {
    static WORD: LazyLock<Regex> = LazyLock::new(|| class(r"^[\p{L}\p{N}]$"));
    if c.is_ascii() {
        return c == '_' || c.is_ascii_alphanumeric();
    }
    WORD.is_match(c.encode_utf8(&mut [0; 4]))
}

/// The value of a `\d`, which may be a digit of any script.
pub fn digit(c: char) -> Option<char> {
    static DIGIT: LazyLock<Regex> = LazyLock::new(|| class(r"^\p{Nd}$"));
    if c.is_ascii() {
        return c.is_ascii_digit().then_some(c);
    }
    let is = |c: char| DIGIT.is_match(c.encode_utf8(&mut [0; 4]));
    if !is(c) {
        return None;
    }
    // Unicode keeps decimal digits in runs from zero to nine.
    let before = (1..).map_while(|n| char::from_u32(c as u32 - n).filter(|p| is(*p))).count();
    char::from_digit(before as u32 % 10, 10)
}

/// The text `float()` and `int()` parse: trimmed, ASCII digits, no underscores between digits.
fn number_text(s: &str) -> Option<String> {
    let plain: String = if s.is_ascii() {
        s.into()
    } else {
        s.chars().map(|c| if is_space(c) { ' ' } else { digit(c).unwrap_or(c) }).collect()
    };
    let plain = plain.trim_matches(|c: char| c == ' ' || ('\t'..='\r').contains(&c));
    let bytes = plain.as_bytes();
    let hex = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_alphanumeric);
    if !plain.is_ascii() || (0..bytes.len()).any(|i| bytes[i] == b'_' && !(i > 0 && hex(i - 1) && hex(i + 1))) {
        return None;
    }
    Some(plain.into())
}

/// `float(s)`, None for a ValueError and for a value that is not finite.
pub fn float(s: &str) -> Option<f64> {
    let text = number_text(s)?;
    let b = text.as_bytes();
    if (0..b.len()).any(|i| b[i] == b'_' && !(b[i - 1].is_ascii_digit() && b[i + 1].is_ascii_digit())) {
        return None;
    }
    text.replace('_', "").parse::<f64>().ok().filter(|v| v.is_finite())
}

/// `int(s, radix)`, None for a ValueError. A value beyond i64 is clamped.
pub fn int(s: &str, radix: u32) -> Option<i64> {
    let text = number_text(s)?;
    let (negative, body) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, &text[..]),
    };
    let body = match body.get(..2) {
        Some("0x" | "0X") if radix == 16 => body[2..].strip_prefix('_').unwrap_or(&body[2..]),
        _ => body,
    };
    if body.is_empty() || body.starts_with('_') {
        return None;
    }
    let mut n: i64 = 0;
    for c in body.chars().filter(|c| *c != '_') {
        n = n.saturating_mul(radix.into()).saturating_add(c.to_digit(radix)?.into());
    }
    Some(if negative { -n } else { n })
}

/// `raw.decode()`.
pub fn utf8(raw: &[u8]) -> Res<&str> {
    let e = match std::str::from_utf8(raw) {
        Ok(s) => return Ok(s),
        Err(e) => e,
    };
    let at = e.valid_up_to();
    let len = e.error_len().unwrap_or(raw.len() - at);
    let why = match e.error_len() {
        None => "unexpected end of data",
        Some(1) if !(0xc2..=0xf4).contains(&raw[at]) => "invalid start byte",
        _ => "invalid continuation byte",
    };
    value(match len {
        1 => format!("'utf-8' codec can't decode byte 0x{:02x} in position {at}: {why}", raw[at]),
        _ => format!("'utf-8' codec can't decode bytes in position {at}-{}: {why}", at + len - 1),
    })
}

/// `base64.b64decode(s)` of Python 3.14: characters outside the alphabet and padding inside the data are skipped.
pub fn b64decode(s: &str) -> Res<Vec<u8>> {
    if !s.is_ascii() {
        return value("string argument should contain only ASCII characters");
    }
    let mut out = Vec::new();
    let (mut have, mut left, mut pads) = (0, 0u8, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pads += u32::from(have >= 2);
                continue;
            }
            _ => continue,
        };
        pads = 0;
        match have {
            0 => {}
            1 => out.push(left << 2 | v >> 4),
            2 => out.push(left << 4 | v >> 2),
            _ => out.push(left << 6 | v),
        }
        left = v;
        have = (have + 1) % 4;
    }
    match have {
        0 => Ok(out),
        2 | 3 if have + pads >= 4 => Ok(out),
        1 => value(format!(
            "Invalid base64-encoded string: number of data characters ({}) cannot be 1 more than a multiple of 4",
            out.len() / 3 * 4 + 1
        )),
        _ => value("Incorrect padding"),
    }
}
