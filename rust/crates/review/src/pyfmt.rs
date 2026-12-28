//! Python-compatible text formatting used by the review messages.
use crate::unitables::{NONPRINTABLE, PY_SPACE};

/// Python `str.isspace()` for one character. Rust's White_Space plus the C0 separators.
pub fn py_isspace(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// Python `str.isprintable()` for one character.
pub fn py_isprintable(c: char) -> bool {
    let cp = c as u32;
    if (0x20..0x7f).contains(&cp) {
        return true;
    }
    NONPRINTABLE
        .binary_search_by(|&(lo, hi)| {
            if cp < lo {
                std::cmp::Ordering::Greater
            } else if cp > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_err()
}

#[allow(dead_code)]
pub fn py_space_table() -> &'static [u32] {
    PY_SPACE
}

/// Python `repr()` of a str.
pub fn py_repr_str(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        let cp = c as u32;
        if c == quote || c == '\\' {
            out.push('\\');
            out.push(c);
        } else if c == '\t' {
            out.push_str("\\t");
        } else if c == '\n' {
            out.push_str("\\n");
        } else if c == '\r' {
            out.push_str("\\r");
        } else if cp < 0x20 || cp == 0x7f {
            out.push_str(&format!("\\x{cp:02x}"));
        } else if cp < 0x7f || py_isprintable(c) {
            out.push(c);
        } else if cp <= 0xff {
            out.push_str(&format!("\\x{cp:02x}"));
        } else if cp <= 0xffff {
            out.push_str(&format!("\\u{cp:04x}"));
        } else {
            out.push_str(&format!("\\U{cp:08x}"));
        }
    }
    out.push(quote);
    out
}

/// Python `repr()` / `str()` of a float.
pub fn py_float_repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let sign = if v.is_sign_negative() { "-" } else { "" };
    let s = format!("{:e}", v.abs());
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let decpt = exp + 1;
    let n = digits.len() as i32;
    let body = if -4 < decpt && decpt <= 16 {
        if decpt <= 0 {
            format!("0.{}{}", "0".repeat((-decpt) as usize), digits)
        } else if decpt >= n {
            format!("{}{}.0", digits, "0".repeat((decpt - n) as usize))
        } else {
            format!(
                "{}.{}",
                &digits[..decpt as usize],
                &digits[decpt as usize..]
            )
        }
    } else {
        let e = decpt - 1;
        let m = if n > 1 {
            format!("{}.{}", &digits[..1], &digits[1..])
        } else {
            digits.clone()
        };
        format!("{}e{}{:02}", m, if e < 0 { '-' } else { '+' }, e.abs())
    };
    format!("{sign}{body}")
}

fn trim_zeros(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

/// Python `format(v, "g")`.
pub fn format_g(v: f64) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let sign = if v.is_sign_negative() { "-" } else { "" };
    if v == 0.0 {
        return format!("{sign}0");
    }
    let s = format!("{:.5e}", v.abs());
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..6).contains(&exp) {
        format!(
            "{sign}{}e{}{:02}",
            trim_zeros(mant),
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    } else {
        let decimals = (5 - exp).max(0) as usize;
        let fixed = format!("{:.*}", decimals, v.abs());
        format!("{sign}{}", trim_zeros(&fixed))
    }
}

/// Decimal digits of the integer part of a finite float, as Python `int(v)` prints it.
pub fn trunc_int_digits(v: f64) -> String {
    let t = v.trunc();
    if t.abs() < 9.0e18 {
        return format!("{}", t as i64);
    }
    let bits = t.abs().to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32 - 1075;
    let mant = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    // value = mant * 2^exp with exp > 0 here.
    let mut limbs: Vec<u32> = vec![(mant % 1_000_000_000) as u32, (mant / 1_000_000_000) as u32];
    for _ in 0..exp.max(0) {
        let mut carry = 0u64;
        for limb in limbs.iter_mut() {
            let x = (*limb as u64) * 2 + carry;
            *limb = (x % 1_000_000_000) as u32;
            carry = x / 1_000_000_000;
        }
        if carry > 0 {
            limbs.push(carry as u32);
        }
    }
    while limbs.len() > 1 && limbs.last() == Some(&0) {
        limbs.pop();
    }
    let mut out = String::new();
    if t < 0.0 {
        out.push('-');
    }
    out.push_str(&format!("{}", limbs[limbs.len() - 1]));
    for limb in limbs.iter().rev().skip(1) {
        out.push_str(&format!("{limb:09}"));
    }
    out
}

/// Python `f"{int(v):02d}"`.
pub fn int_02d(v: f64) -> String {
    let digits = trunc_int_digits(v);
    if let Some(rest) = digits.strip_prefix('-') {
        if rest == "0" {
            return "00".into();
        }
        digits
    } else if digits.len() < 2 {
        format!("0{digits}")
    } else {
        digits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr_quotes_and_escapes() {
        assert_eq!(py_repr_str("abc"), "'abc'");
        assert_eq!(py_repr_str("it's"), "\"it's\"");
        assert_eq!(py_repr_str("a'\"b"), "'a\\'\"b'");
        assert_eq!(py_repr_str("a\\b"), "'a\\\\b'");
        assert_eq!(
            py_repr_str("\u{1}\x7f\u{a0}\u{ad}é"),
            "'\\x01\\x7f\\xa0\\xadé'"
        );
        assert_eq!(
            py_repr_str("\u{2028}\u{e000}\u{10ffff}"),
            "'\\u2028\\ue000\\U0010ffff'"
        );
        assert_eq!(py_repr_str("\t\n\r"), "'\\t\\n\\r'");
    }

    #[test]
    fn float_repr_matches_python() {
        assert_eq!(py_float_repr(3.5), "3.5");
        assert_eq!(py_float_repr(1e-5), "1e-05");
        assert_eq!(py_float_repr(0.0001), "0.0001");
        assert_eq!(py_float_repr(1e16), "1e+16");
        assert_eq!(py_float_repr(1234567890123456.0), "1234567890123456.0");
        assert_eq!(py_float_repr(1.5e-7), "1.5e-07");
        assert_eq!(py_float_repr(-2.0), "-2.0");
        assert_eq!(py_float_repr(38.2), "38.2");
    }

    #[test]
    fn format_g_matches_python() {
        assert_eq!(format_g(12.0), "12");
        assert_eq!(format_g(0.5), "0.5");
        assert_eq!(format_g(1234567.0), "1.23457e+06");
        assert_eq!(format_g(123456.0), "123456");
        assert_eq!(format_g(0.0001), "0.0001");
        assert_eq!(format_g(0.00001), "1e-05");
        assert_eq!(format_g(-0.0), "-0");
        assert_eq!(format_g(999999.5), "1e+06");
        assert_eq!(format_g(1.0), "1");
        assert_eq!(format_g(-12.25), "-12.25");
    }

    #[test]
    fn int_formatting() {
        assert_eq!(int_02d(5.0), "05");
        assert_eq!(int_02d(-5.0), "-5");
        assert_eq!(int_02d(-0.0), "00");
        assert_eq!(int_02d(123.0), "123");
        assert_eq!(trunc_int_digits(1e22), "10000000000000000000000");
        assert_eq!(trunc_int_digits(1e23), "99999999999999991611392");
        assert_eq!(trunc_int_digits(-1e19), "-10000000000000000000");
    }

    #[test]
    fn whitespace_table_agrees() {
        for cp in 0..0x110000u32 {
            if let Some(c) = char::from_u32(cp) {
                assert_eq!(py_isspace(c), PY_SPACE.contains(&cp), "U+{cp:04X}");
            }
        }
    }
}
