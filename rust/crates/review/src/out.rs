//! Direct JSON text writer. No intermediate Value tree for the moves.
use std::io::Write;

#[derive(Default)]
pub struct Json {
    pub buf: Vec<u8>,
    /// Set when a non-finite number was written. JSON cannot carry it.
    pub nonfinite: bool,
}

impl Json {
    pub fn raw(&mut self, s: &str) {
        self.buf.extend_from_slice(s.as_bytes());
    }

    pub fn byte(&mut self, b: u8) {
        self.buf.push(b);
    }

    pub fn uint(&mut self, v: u64) {
        let mut tmp = [0u8; 20];
        let mut i = tmp.len();
        let mut v = v;
        loop {
            i -= 1;
            tmp[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.buf.extend_from_slice(&tmp[i..]);
    }

    pub fn f64(&mut self, v: f64) {
        if !v.is_finite() {
            self.nonfinite = true;
            self.buf.extend_from_slice(b"null");
            return;
        }
        // Fast path: values that are exact multiples of 1e-6 print as short decimals
        // that parse back to the same double.
        let a = v.abs();
        if a < 1.0e9 {
            let k = (a * 1.0e6).round();
            if k / 1.0e6 == a {
                let mut n = k as u64;
                if v.is_sign_negative() {
                    self.buf.push(b'-');
                }
                let int = n / 1_000_000;
                n %= 1_000_000;
                self.uint(int);
                self.buf.push(b'.');
                if n == 0 {
                    self.buf.push(b'0');
                } else {
                    let mut digits = [b'0'; 6];
                    let mut m = n;
                    for d in digits.iter_mut().rev() {
                        *d = b'0' + (m % 10) as u8;
                        m /= 10;
                    }
                    let mut end = 6;
                    while digits[end - 1] == b'0' {
                        end -= 1;
                    }
                    self.buf.extend_from_slice(&digits[..end]);
                }
                return;
            }
        }
        let _ = write!(self.buf, "{v:?}");
    }

    pub fn opt_f64(&mut self, v: Option<f64>) {
        match v {
            Some(x) => self.f64(x),
            None => self.raw("null"),
        }
    }

    pub fn boolean(&mut self, v: bool) {
        self.raw(if v { "true" } else { "false" });
    }

    pub fn string(&mut self, s: &str) {
        self.buf.push(b'"');
        for c in s.chars() {
            match c {
                '"' => self.raw("\\\""),
                '\\' => self.raw("\\\\"),
                '\n' => self.raw("\\n"),
                '\r' => self.raw("\\r"),
                '\t' => self.raw("\\t"),
                c if (c as u32) < 0x20 => {
                    let _ = write!(self.buf, "\\u{:04x}", c as u32);
                }
                c => {
                    let mut tmp = [0u8; 4];
                    self.buf
                        .extend_from_slice(c.encode_utf8(&mut tmp).as_bytes());
                }
            }
        }
        self.buf.push(b'"');
    }

    pub fn opt_string(&mut self, s: Option<&str>) {
        match s {
            Some(s) => self.string(s),
            None => self.raw("null"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(v: f64) -> String {
        let mut j = Json::default();
        j.f64(v);
        String::from_utf8(j.buf).unwrap()
    }

    #[test]
    fn floats_roundtrip() {
        for v in [
            0.0,
            -0.0,
            1.0,
            25.25,
            -3.5,
            0.1,
            1e-7,
            123456.789012,
            1e22,
            -1e-300,
            0.30000000000000004,
            25.4 * 3.0,
            999999999.999999,
        ] {
            let s = fmt(v);
            assert_eq!(
                s.parse::<f64>().unwrap().to_bits(),
                v.to_bits(),
                "{v} -> {s}"
            );
        }
        assert_eq!(fmt(25.25), "25.25");
        assert_eq!(fmt(3.0), "3.0");
    }

    #[test]
    fn strings_escape() {
        let mut j = Json::default();
        j.string("a\"b\\c\n\u{1}é");
        assert_eq!(
            String::from_utf8(j.buf).unwrap(),
            "\"a\\\"b\\\\c\\n\\u0001é\""
        );
    }
}
