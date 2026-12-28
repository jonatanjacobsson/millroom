//! Line splitting and block parsing. Each line is parsed once and shared.
use crate::pyfmt::py_isspace;

pub const F_EMPTY: u8 = 1;
pub const F_PERCENT: u8 = 2;
pub const F_MSG: u8 = 4;
pub const F_HAS_N: u8 = 8;
pub const F_SEMI: u8 = 16;
pub const F_NESTED: u8 = 32;

/// One address word. The raw text is kept only for G and M words.
#[derive(Clone, Copy)]
pub struct Word {
    pub value: f64,
    pub off: u32,
    pub len: u16,
    pub letter: u8,
}

#[derive(Clone, Copy)]
pub struct Block {
    pub first: u32,
    pub count: u32,
    pub left_off: u32,
    pub left_len: u32,
    pub flags: u8,
}

impl Block {
    pub fn empty(&self) -> bool {
        self.flags & F_EMPTY != 0
    }
    pub fn percent(&self) -> bool {
        self.flags & F_PERCENT != 0
    }
    pub fn msg(&self) -> bool {
        self.flags & F_MSG != 0
    }
    pub fn has_n(&self) -> bool {
        self.flags & F_HAS_N != 0
    }
    pub fn semicolon(&self) -> bool {
        self.flags & F_SEMI != 0
    }
    /// A `(` opened inside another parenthesis comment (not allowed by MASSO).
    pub fn nested(&self) -> bool {
        self.flags & F_NESTED != 0
    }
    pub fn has_leftover(&self) -> bool {
        self.left_len > 0
    }
    /// True for blocks that carry nothing the tracer or the scan looks at.
    pub fn blank(&self) -> bool {
        self.percent() || self.msg() || (self.empty() && !self.has_leftover())
    }
}

#[derive(Default)]
pub struct Program {
    pub blocks: Vec<Block>,
    pub words: Vec<Word>,
    arena: String,
}

impl Program {
    pub fn block_words(&self, b: &Block) -> &[Word] {
        &self.words[b.first as usize..(b.first + b.count) as usize]
    }
    pub fn raw(&self, w: &Word) -> &str {
        &self.arena[w.off as usize..w.off as usize + w.len as usize]
    }
    pub fn leftover(&self, b: &Block) -> &str {
        &self.arena[b.left_off as usize..(b.left_off + b.left_len) as usize]
    }
}

/// Python `str.splitlines()` boundaries as byte ranges.
pub fn split_lines(src: &str) -> Vec<&str> {
    let b = src.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < b.len() {
        let c = b[i];
        let brk = match c {
            b'\n' | 0x0b | 0x0c | 0x1c | 0x1d | 0x1e => Some(1),
            b'\r' => Some(if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 }),
            0xc2 if b.get(i + 1) == Some(&0x85) => Some(2),
            0xe2 if b.get(i + 1) == Some(&0x80)
                && matches!(b.get(i + 2), Some(0xa8) | Some(0xa9)) =>
            {
                Some(3)
            }
            _ => None,
        };
        match brk {
            Some(n) => {
                lines.push(&src[start..i]);
                i += n;
                start = i;
            }
            None => i += 1,
        }
    }
    if start < b.len() {
        lines.push(&src[start..]);
    }
    lines
}

/// Byte offset of the `;` that starts a comment. A `;` inside parentheses belongs to the
/// parenthesis comment (D-015); the reference cuts at the first `;` (compat).
fn comment_start(line: &str, compat: bool) -> Option<usize> {
    if compat {
        return line.find(';');
    }
    let mut depth = 0u32;
    for (i, b) in line.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b';' if depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

fn has_nested_parens(text: &str) -> bool {
    let mut depth = 0u32;
    for b in text.bytes() {
        match b {
            b'(' => {
                if depth > 0 {
                    return true;
                }
                depth += 1;
            }
            b')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

fn strip_parens(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('(') {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut cur: Vec<u8> = text.as_bytes().to_vec();
    loop {
        let mut out: Vec<u8> = Vec::with_capacity(cur.len());
        let mut changed = false;
        let mut i = 0;
        while i < cur.len() {
            if cur[i] == b'(' {
                let mut j = i + 1;
                while j < cur.len() && cur[j] != b'(' && cur[j] != b')' {
                    j += 1;
                }
                if j < cur.len() && cur[j] == b')' {
                    out.push(b' ');
                    i = j + 1;
                    changed = true;
                    continue;
                }
            }
            out.push(cur[i]);
            i += 1;
        }
        cur = out;
        if !changed {
            break;
        }
    }
    std::borrow::Cow::Owned(String::from_utf8(cur).unwrap_or_default())
}

fn number_end(b: &[u8], start: usize) -> Option<usize> {
    let n = b.len();
    let mut j = start;
    if j < n && (b[j] == b'+' || b[j] == b'-') {
        j += 1;
    }
    let ds = j;
    while j < n && b[j].is_ascii_digit() {
        j += 1;
    }
    if j > ds {
        if j < n && b[j] == b'.' {
            j += 1;
            while j < n && b[j].is_ascii_digit() {
                j += 1;
            }
        }
        return Some(j);
    }
    if j < n && b[j] == b'.' {
        let mut k = j + 1;
        let ks = k;
        while k < n && b[k].is_ascii_digit() {
            k += 1;
        }
        if k > ks {
            return Some(k);
        }
    }
    None
}

pub fn parse_program(src: &str, compat: bool) -> Result<Program, String> {
    let lines = split_lines(src);
    let mut prog = Program {
        blocks: Vec::with_capacity(lines.len()),
        words: Vec::with_capacity(lines.len() * 4),
        arena: String::new(),
    };
    let mut upper = String::new();
    let mut left: Vec<u8> = Vec::new();
    for line in lines {
        let mut flags = 0u8;
        let mut text = line;
        if let Some(p) = comment_start(line, compat) {
            flags |= F_SEMI;
            text = &line[..p];
        }
        if !compat && text.contains('(') && has_nested_parens(text) {
            flags |= F_NESTED;
        }
        let stripped = strip_parens(text);
        upper.clear();
        if compat && !stripped.is_ascii() {
            upper.push_str(&stripped.to_uppercase());
        } else {
            // Only ASCII letters are words. Unicode case mapping would turn U+017F or
            // U+0131 into S or I (D-016).
            upper.push_str(&stripped);
            upper.make_ascii_uppercase();
        }
        let s = upper.trim_matches(py_isspace);
        let first = prog.words.len() as u32;
        let mut block = Block {
            first,
            count: 0,
            left_off: 0,
            left_len: 0,
            flags,
        };
        if s.is_empty() || s == "%" {
            block.flags |= F_EMPTY;
            if s == "%" {
                block.flags |= F_PERCENT;
            }
            prog.blocks.push(block);
            continue;
        }
        if s.starts_with("MSG") {
            block.flags |= F_MSG;
            prog.blocks.push(block);
            continue;
        }
        let b = s.as_bytes();
        left.clear();
        let mut i = 0;
        let mut has_n = false;
        while i < b.len() {
            if b[i].is_ascii_uppercase() {
                if let Some(end) = number_end(b, i + 1) {
                    let raw = &s[i + 1..end];
                    let letter = b[i];
                    if letter == b'N' {
                        has_n = true;
                    } else {
                        let value: f64 = raw
                            .parse()
                            .map_err(|_| "internal: number token did not parse".to_string())?;
                        let len = raw.len();
                        let mut off = 0u32;
                        if letter == b'G' || letter == b'M' {
                            if len > u16::MAX as usize {
                                return Err("number token longer than 65535 characters".into());
                            }
                            off = prog.arena.len() as u32;
                            prog.arena.push_str(raw);
                        }
                        prog.words.push(Word {
                            value,
                            off,
                            len: len.min(u16::MAX as usize) as u16,
                            letter,
                        });
                    }
                    i = end;
                    continue;
                }
            }
            if b[i] != b' ' && b[i] != b'\t' {
                left.push(b[i]);
            }
            i += 1;
        }
        block.count = prog.words.len() as u32 - first;
        if has_n {
            block.flags |= F_HAS_N;
        }
        if !left.is_empty() {
            block.left_off = prog.arena.len() as u32;
            block.left_len = left.len() as u32;
            prog.arena
                .push_str(std::str::from_utf8(&left).map_err(|e| e.to_string())?);
        }
        if block.count == 0 && block.left_len == 0 {
            block.flags |= F_EMPTY;
        }
        prog.blocks.push(block);
    }
    if prog.arena.len() >= u32::MAX as usize || prog.words.len() >= u32::MAX as usize {
        return Err("program too large".into());
    }
    Ok(prog)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_python() {
        assert_eq!(
            split_lines("a\r\nb\rc\n\nd\n"),
            vec!["a", "b", "c", "", "d"]
        );
        assert_eq!(
            split_lines("a\u{85}b\u{2028}c\u{2029}d\x0be\x0cf\x1cg\x1dh\x1ei\x1fj"),
            vec!["a", "b", "c", "d", "e", "f", "g", "h", "i\x1fj"]
        );
        assert!(split_lines("").is_empty());
        assert_eq!(split_lines("\n"), vec![""]);
        assert_eq!(split_lines("a\r\r\nb"), vec!["a", "", "b"]);
    }

    #[test]
    fn parses_words_and_leftover() {
        let p = parse_program("G1 X-.5 y5. Z+3 (c) foo ; x\n", true).unwrap();
        let b = p.blocks[0];
        assert!(b.semicolon());
        let ws = p.block_words(&b);
        let letters: Vec<u8> = ws.iter().map(|w| w.letter).collect();
        assert_eq!(&letters, b"GXYZ");
        assert_eq!(ws[1].value, -0.5);
        assert_eq!(ws[2].value, 5.0);
        assert_eq!(p.leftover(&b), "FOO");
    }

    #[test]
    fn nested_parentheses_and_unbalanced() {
        let p = parse_program("G1 (a(b)c) X1\n(a\nX1)\n", true).unwrap();
        assert_eq!(p.leftover(&p.blocks[0]), "");
        assert_eq!(p.block_words(&p.blocks[0]).len(), 2);
        assert_eq!(p.leftover(&p.blocks[1]), "(A");
        assert_eq!(p.leftover(&p.blocks[2]), ")");
    }

    #[test]
    fn msg_percent_and_n() {
        let p = parse_program("%\n msg hi\nN10\nN10 G0\n\u{3000}\n", true).unwrap();
        assert!(p.blocks[0].percent() && p.blocks[0].empty());
        assert!(p.blocks[1].msg());
        assert!(p.blocks[2].empty() && p.blocks[2].has_n());
        assert!(p.blocks[3].has_n() && !p.blocks[3].empty());
        assert!(p.blocks[4].empty());
    }

    #[test]
    fn unicode_upper_creates_words() {
        // U+0131 dotless i upper-cases to I; U+017F long s to S.
        let p = parse_program("\u{17f}5\n", true).unwrap();
        assert_eq!(p.block_words(&p.blocks[0])[0].letter, b'S');
    }
}
