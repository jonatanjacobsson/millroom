//! Reads the axes and the program line from a picture of the MASSO G3 Touch screen, because MASSO's API has neither.
//!
//! The screen draws a character the same way every time, so each is compared with a cut-out of the real one
//! (digits.txt). What does not match, or is covered, is null: nothing here is a guess. The layout is that of software
//! 6.00.04B on an upright screen.
use millroom_py::{value, Res};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

const SIZE: (usize, usize) = (768, 1024);
/// The same character differs by this much at most, of 15.
const SLACK: i32 = 1;

struct Glyph {
    font: &'static str,
    text: char,
    rows: Vec<Vec<u8>>,
}

impl Glyph {
    fn width(&self) -> usize {
        self.rows[0].len()
    }
}

static GLYPHS: LazyLock<Vec<Glyph>> = LazyLock::new(|| {
    let mut all: Vec<Glyph> = Vec::new();
    for line in include_str!("digits.txt").lines().filter(|l| !l.starts_with('#')) {
        if let Some((font, text)) = line.split_once(' ') {
            all.push(Glyph { font, text: text.chars().next().unwrap_or(' '), rows: Vec::new() });
        } else if let Some(g) = all.last_mut() {
            g.rows.push(line.chars().map(|c| c.to_digit(16).unwrap_or(0) as u8).collect());
        }
    }
    all
});

/// The green of each pixel: every colour used here is told apart by it.
struct Picture(Vec<u8>);

impl Picture {
    fn open(png: &[u8]) -> Res<Option<Picture>> {
        let bad = |e: png::DecodingError| millroom_py::PyError::from(format!("The picture could not be read · {e}"));
        let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(bad)?;
        if (reader.info().width as usize, reader.info().height as usize) != SIZE {
            return Ok(None);
        }
        let mut raw = vec![0; reader.output_buffer_size().unwrap_or(0)];
        let info = reader.next_frame(&mut raw).map_err(bad)?;
        let step = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            _ => return value("The picture has no colours"),
        };
        Ok(Some(Picture(raw[..info.buffer_size()].chunks_exact(step).map(|p| p[1]).collect())))
    }

    fn at(&self, x: usize, y: usize) -> u8 {
        self.0[y * SIZE.0 + x]
    }
}

/// A place on the screen with text of one size: its rows, and the green of the ground and of the ink.
struct Field<'a> {
    of: &'a Picture,
    font: &'static str,
    top: usize,
    ground: i32,
    ink: i32,
}

impl Field<'_> {
    fn ink(&self, x: usize, row: usize) -> i32 {
        let v = (i32::from(self.of.at(x, self.top + row)) - self.ground) as f64 / (self.ink - self.ground) as f64;
        ((v * 15.0).round() as i32).clamp(0, 15)
    }

    fn matches(&self, g: &Glyph, x: usize) -> bool {
        g.rows.iter().enumerate().all(|(r, row)| row.iter().enumerate().all(|(c, v)| (self.ink(x + c, r) - i32::from(*v)).abs() <= SLACK))
    }

    fn is(&self, text: char, x: usize) -> bool {
        GLYPHS.iter().any(|g| g.font == self.font && g.text == text && self.matches(g, x))
    }

    fn glyphs(&self) -> impl Iterator<Item = &'static Glyph> + '_ {
        GLYPHS.iter().filter(|g| g.font == self.font)
    }

    fn rows(&self) -> usize {
        self.glyphs().next().map_or(0, |g| g.rows.len())
    }

    fn blank(&self, from: usize, to: usize) -> bool {
        (from..to).all(|x| (0..self.rows()).all(|r| self.ink(x, r) <= SLACK))
    }

    /// Text that ends at `right`. All ink from `left` on must be a character that is known.
    fn before(&self, left: usize, right: usize) -> Option<String> {
        let (mut x, mut out) = (right, Vec::new());
        while !self.blank(left, x) {
            let mut found = self.glyphs().filter(|g| x >= left + g.width() && self.matches(g, x - g.width()));
            let one = found.next()?;
            if found.next().is_some() {
                return None;
            }
            out.push(one.text);
            x -= one.width();
        }
        Some(out.into_iter().rev().collect())
    }

    /// Text whose characters may stand with any space between them. The widest that fits is the right one.
    fn after(&self, mut x: usize, right: usize) -> Option<String> {
        let mut out = String::new();
        while x < right {
            if self.blank(x, x + 1) {
                x += 1;
                continue;
            }
            let one = self.glyphs().filter(|g| x + g.width() <= right && self.matches(g, x)).max_by_key(|g| g.width())?;
            out.push(one.text);
            x += one.width();
        }
        Some(out)
    }
}

/// `-12.345`, with exactly three decimals.
fn number(text: &str) -> Option<f64> {
    let (whole, part) = text.strip_prefix('-').unwrap_or(text).split_once('.')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(whole) && digits(part) && part.len() == 3).then(|| text.parse().ok()).flatten()
}

/// The axes in the active work offset, and the names of those whose digits were not known.
fn work(p: &Picture) -> (Map<String, Value>, Vec<&'static str>) {
    const GROUND: i32 = 15;
    let (mut out, mut unread) = (Map::new(), Vec::new());
    for (name, letter, left, letter_x, unit_x, right, top) in [
        ("x", 'X', 244, 186, 380, 370, 101),
        ("y", 'Y', 244, 186, 380, 370, 143),
        ("z", 'Z', 244, 186, 380, 370, 185),
        ("a", 'A', 478, 425, 556, 548, 103),
    ] {
        // the letter stands 2 rows above the big digits, and 4 above those of A
        let y = if name == "a" { top - 4 } else { top - 2 };
        if !(Field { of: p, font: "label", top: y, ground: 34, ink: 199 }).is(letter, letter_x) {
            continue;
        }
        let unit = Field { of: p, font: "unit", top: y + 3, ground: 39, ink: 204 };
        let mm = unit.is('m', unit_x);
        let degrees = name == "a" && unit.is('d', unit_x);
        // a long number of A is drawn with smaller digits
        let sizes: &[_] = if name == "a" { &[("mid", top, right), ("narrow", top + 2, right - 1)] } else { &[("big", top, right)] };
        let digits = |(font, top, right): &(&'static str, usize, usize)| {
            number(&Field { of: p, font, top: *top, ground: GROUND, ink: 241 }.before(left, *right)?)
        };
        match sizes.iter().find_map(digits).filter(|_| mm || degrees) {
            Some(v) => drop(out.insert(name.into(), v.into())),
            None => unread.push(name),
        }
    }
    (out, unread)
}

/// The small panel: whether it shows machine coordinates or what is left of the move, and its axes.
fn panel(p: &Picture) -> Option<(&'static str, Map<String, Value>)> {
    let lit = |x| (55..70).contains(&p.at(x, 229));
    let which = match (lit(632), lit(750)) {
        (true, false) => "machine",
        (false, true) => "to_go",
        _ => return None,
    };
    let mut out = Map::new();
    for (name, top) in [("x", 245), ("y", 258), ("z", 272), ("a", 285)] {
        let field = Field { of: p, font: "small", top, ground: 20, ink: 241 };
        // some numbers stand one pixel to the left
        if let Some(v) = [726, 725].iter().find_map(|right| number(&field.before(660, *right)?)) {
            out.insert(name.into(), v.into());
        }
    }
    (!out.is_empty()).then_some((which, out))
}

fn offset(p: &Picture) -> Option<String> {
    let g = Field { of: p, font: "offset", top: 13, ground: 20, ink: 241 };
    let digits = Field { of: p, font: "small", top: 13, ground: 20, ink: 241 };
    let number = g.is('G', 216).then(|| digits.before(227, 239)).flatten()?;
    let known = digits.blank(239, 243) && ("54"..="59").contains(&number.as_str());
    known.then(|| format!("G{number}"))
}

/// The feed and its override in percent.
fn feed(p: &Picture) -> Option<(u32, u32)> {
    let text = Field { of: p, font: "feed", top: 147, ground: 15, ink: 241 }.after(488, 640)?;
    let (feed, percent) = text.strip_suffix('%')?.split_once(',')?;
    Some((feed.parse().ok()?, percent.parse().ok()?))
}

const LINE_TOP: usize = 376;
const LINE_STEP: usize = 19;
const LINES: usize = 11;

#[derive(Clone)]
enum Cell {
    Digit(u8),
    /// Ink that is not known, by its pixels.
    Other(Vec<u8>),
}

/// The number of the marked line in the program list. Its rows are numbered one after the other, so the digits that
/// were never seen (0 and 7) are found by what the rows must say, and only when a single answer is left.
fn line(p: &Picture) -> Option<u64> {
    let marked: Vec<usize> = (0..LINES).filter(|k| (0..7).all(|r| p.at(469, LINE_TOP + k * LINE_STEP + r) == 227)).collect();
    let [marked] = marked[..] else { return None };
    let mut rows: Vec<(usize, Vec<Cell>)> = Vec::new();
    for k in (0..LINES).filter(|k| *k != marked) {
        let field = Field { of: p, font: "line", top: LINE_TOP + k * LINE_STEP, ground: 20, ink: 114 };
        if !field.blank(469, 471) || !field.blank(507, 511) {
            return None;
        }
        let mut cells = Vec::new();
        for x in (471..507).step_by(6) {
            if field.blank(x, x + 6) {
                continue;
            }
            cells.push(match field.glyphs().find(|g| field.matches(g, x)) {
                Some(g) => Cell::Digit(g.text.to_digit(10)? as u8),
                None => Cell::Other((0..7).flat_map(|r| (x..x + 6).map(move |x| (x, r))).map(|(x, r)| field.ink(x, r) as u8).collect()),
            });
        }
        if !cells.is_empty() {
            rows.push((k, cells));
        }
    }
    numbered(&rows, marked)
}

fn numbered(rows: &[(usize, Vec<Cell>)], marked: usize) -> Option<u64> {
    let known: BTreeSet<u8> = GLYPHS.iter().filter(|g| g.font == "line").filter_map(|g| g.text.to_digit(10)).map(|d| d as u8).collect();
    let missing: Vec<u8> = (0..10).filter(|d| !known.contains(d)).collect();
    let others = |cells: &Vec<Cell>| cells.iter().filter(|c| matches!(c, Cell::Other(_))).count();
    let (first, cells) = rows.iter().min_by_key(|(_, cells)| others(cells))?;
    let mut found = BTreeSet::new();
    for pick in 0..missing.len().pow(others(cells) as u32) {
        let (mut rest, mut n) = (pick, 0u64);
        for c in cells {
            let d = match c {
                Cell::Digit(d) => *d,
                Cell::Other(_) => {
                    let d = missing[rest % missing.len()];
                    rest /= missing.len();
                    d
                }
            };
            n = n * 10 + u64::from(d);
        }
        let Some(start) = n.checked_sub(*first as u64).filter(|s| *s > 0) else { continue };
        let mut shapes: BTreeMap<&Vec<u8>, u8> = BTreeMap::new();
        let fits = rows.iter().all(|(k, cells)| {
            let want = (start + *k as u64).to_string();
            want.len() == cells.len()
                && want.bytes().zip(cells).all(|(w, c)| match c {
                    Cell::Digit(d) => w - b'0' == *d,
                    Cell::Other(shape) => missing.contains(&(w - b'0')) && *shapes.entry(shape).or_insert(w - b'0') == w - b'0',
                })
        });
        let apart = shapes.values().collect::<BTreeSet<_>>().len() == shapes.len();
        if fits && apart {
            found.insert(start);
        }
    }
    let one = found.len() == 1 && rows.len() >= 3;
    one.then(|| found.first().map(|s| s + marked as u64)).flatten()
}

/// Everything that the picture tells. A value that is not shown, covered or not known is null.
pub fn read(png: &[u8]) -> Res<Value> {
    let Some(p) = Picture::open(png)? else {
        return Ok(json!({"readable": false, "why": "This size of screen is not known. Millroom can read an upright MASSO screen"}));
    };
    let lit: Vec<usize> = [13, 69, 209, 349, 489, 629].iter().enumerate().filter(|(_, x)| (55..70).contains(&p.at(**x, 78))).map(|(i, _)| i + 1).collect();
    let (axes, unread) = work(&p);
    let panel = panel(&p);
    let side = |name: &str| panel.as_ref().filter(|(which, _)| *which == name).map(|(_, v)| v.clone());
    let feed = feed(&p);
    let why = match (axes.is_empty(), unread.is_empty()) {
        (false, true) => None,
        (true, true) => Some("The MASSO screen shows a page without the position. Open F2 there"),
        _ => Some("Some digits on the MASSO screen are not known to Millroom, or something covers them"),
    };
    Ok(json!({
        "readable": !axes.is_empty(),
        "why": why,
        "page": if let [one] = lit[..] { Some(format!("F{one}")) } else { None },
        "offset": offset(&p),
        "work": (!axes.is_empty()).then_some(axes),
        "unread": unread,
        "machine": side("machine"),
        "to_go": side("to_go"),
        "feed": feed.map(|f| f.0),
        "feed_percent": feed.map(|f| f.1),
        "line": line(&p),
    }))
}

#[cfg(test)]
pub mod draw {
    //! Made-up screens for the tests, drawn with the same characters.
    use super::*;

    pub struct Screen(Vec<u8>);

    impl Default for Screen {
        fn default() -> Self {
            Screen(vec![0; SIZE.0 * SIZE.1])
        }
    }

    impl Screen {
        pub fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, green: u8) {
            for row in y..y + h {
                self.0[row * SIZE.0 + x..][..w].fill(green);
            }
        }

        fn glyph(&mut self, font: &str, text: char, x: usize, top: usize, (ground, ink): (i32, i32)) -> usize {
            let g = GLYPHS.iter().find(|g| g.font == font && g.text == text).unwrap_or_else(|| panic!("no {font} {text}"));
            for (r, row) in g.rows.iter().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    self.0[(top + r) * SIZE.0 + x + c] = (ground + (ink - ground) * i32::from(*v) / 15) as u8;
                }
            }
            g.width()
        }

        pub fn text(&mut self, font: &str, text: &str, right: usize, top: usize, colours: (i32, i32)) {
            let width = |c| GLYPHS.iter().find(|g| g.font == font && g.text == c).map_or(0, Glyph::width);
            let mut x = right - text.chars().map(width).sum::<usize>();
            for c in text.chars() {
                x += self.glyph(font, c, x, top, colours);
            }
        }

        /// F2 with these axes, and the program list from `first` with `marked` lit.
        pub fn program(axes: [&str; 4], first: u64, marked: usize) -> Screen {
            let mut s = Screen::default();
            s.fill(60, 70, 100, 12, 62);
            s.fill(216, 10, 27, 14, 20);
            s.glyph("offset", 'G', 216, 13, (20, 241));
            s.text("small", "54", 239, 13, (20, 241));
            for (i, (letter, top)) in [('X', 101), ('Y', 143), ('Z', 185)].into_iter().enumerate() {
                s.fill(186, top - 6, 22, 30, 34);
                s.fill(244, top - 6, 127, 30, 15);
                s.fill(377, top - 6, 29, 30, 39);
                s.glyph("label", letter, 186, top - 2, (34, 199));
                s.glyph("unit", 'm', 380, top + 1, (39, 204));
                s.text("big", axes[i], 370, top, (15, 241));
            }
            s.fill(425, 95, 40, 30, 34);
            s.fill(478, 95, 72, 30, 15);
            s.fill(553, 95, 29, 30, 39);
            s.glyph("label", 'A', 425, 99, (34, 199));
            s.glyph("unit", 'd', 556, 102, (39, 204));
            if axes[3].len() < 7 {
                s.text("mid", axes[3], 548, 103, (15, 241));
            } else {
                s.text("narrow", axes[3], 547, 105, (15, 241));
            }
            s.fill(618, 220, 144, 90, 20);
            s.fill(625, 222, 65, 15, 62);
            for (i, top) in [245, 258, 272, 285].into_iter().enumerate() {
                s.text("small", axes[i], 726 - i % 2, top, (20, 241));
            }
            s.fill(428, 142, 250, 26, 15);
            s.text("feed", "1000", 540, 147, (15, 241));
            s.glyph("feed", ',', 544, 147, (15, 241));
            s.text("feed", "100", 590, 147, (15, 241));
            s.glyph("feed", '%', 596, 147, (15, 241));
            s.fill(467, 365, 294, 216, 20);
            s.fill(468, 371 + marked * LINE_STEP, 292, 19, 62);
            s.fill(468, 371 + marked * LINE_STEP, 3, 19, 227);
            for k in (0..LINES).filter(|k| *k != marked) {
                let n = (first + k as u64).to_string();
                for (i, c) in n.chars().enumerate() {
                    let (x, y) = (501 - 6 * (n.len() - i), LINE_TOP + k * LINE_STEP);
                    match c {
                        // never seen on the real screen: any shapes of their own
                        '0' => s.fill(x + 1, y, 4, 6, 114),
                        '7' => s.fill(x + 1, y, 3, 2, 114),
                        c => drop(s.glyph("line", c, x, y, (20, 114))),
                    }
                }
            }
            s
        }

        pub fn png(&self) -> Vec<u8> {
            let mut out = Vec::new();
            let mut e = png::Encoder::new(&mut out, SIZE.0 as u32, SIZE.1 as u32);
            e.set_color(png::ColorType::Rgb);
            e.write_header().unwrap().write_image_data(&self.0.iter().flat_map(|g| [0, *g, 0]).collect::<Vec<_>>()).unwrap();
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::draw::Screen;
    use super::*;

    const AXES: [&str; 4] = ["-141.529", "70.836", "-6.007", "9.728"];

    #[test]
    fn a_drawn_screen_is_read_back() {
        let got = read(&Screen::program(AXES, 19662, 5).png()).unwrap();
        assert_eq!(got["work"], json!({"x": -141.529, "y": 70.836, "z": -6.007, "a": 9.728}));
        assert_eq!(got["machine"], got["work"]);
        assert_eq!((&got["to_go"], &got["offset"], &got["line"], &got["page"]), (&Value::Null, &json!("G54"), &json!(19667), &json!("F2")));
        assert_eq!((&got["feed"], &got["feed_percent"], &got["why"]), (&json!(1000), &json!(100), &Value::Null));
    }

    #[test]
    fn a_long_a_is_drawn_smaller_and_read_too() {
        let mut s = Screen::program(["0.000", "0.000", "0.000", "308.480"], 200, 3);
        assert_eq!(read(&s.png()).unwrap()["work"]["a"], json!(308.48));
        s.fill(500, 107, 2, 2, 120);
        let got = read(&s.png()).unwrap();
        assert_eq!((&got["work"]["a"], &got["machine"]["a"], &got["unread"]), (&Value::Null, &json!(308.48), &json!(["a"])));
    }

    #[test]
    fn line_numbers_with_unseen_digits_follow_from_their_neighbours() {
        for (first, marked) in [(1, 0), (1, 6), (95, 4), (100, 0), (100, 10), (700, 3), (1700, 5), (6995, 9), (70070, 2), (99980, 3)] {
            let got = read(&Screen::program(AXES, first, marked).png()).unwrap();
            assert_eq!(got["line"], json!(first + marked as u64), "{first} {marked}");
        }
    }

    #[test]
    fn what_is_covered_or_changed_is_not_known() {
        let mut s = Screen::program(AXES, 200, 3);
        s.fill(300, 101, 4, 4, 241); // on a digit of X
        s.fill(186, 140, 60, 30, 90); // over the letter of Y
        s.fill(495, 376, 4, 5, 70); // on a line number
        s.fill(236, 13, 3, 8, 241);
        let got = read(&s.png()).unwrap();
        assert_eq!(got["work"], json!({"z": -6.007, "a": 9.728}));
        assert_eq!((&got["unread"], &got["line"], &got["offset"]), (&json!(["x"]), &Value::Null, &Value::Null));
        assert!(got["why"].is_string());
        let empty = read(&Screen::default().png()).unwrap();
        assert_eq!((&empty["readable"], &empty["work"], &empty["line"], &empty["machine"]), (&json!(false), &Value::Null, &Value::Null, &Value::Null));
        assert!(read(b"no picture").is_err());
    }

    #[test]
    fn the_panel_tells_which_of_its_two_it_shows() {
        let mut s = Screen::program(AXES, 200, 3);
        s.fill(625, 222, 65, 15, 15);
        s.fill(692, 222, 64, 15, 62);
        let got = read(&s.png()).unwrap();
        assert_eq!((&got["machine"], &got["to_go"]["y"]), (&Value::Null, &json!(70.836)));
    }

    /// The made-up screen that tests/fake_link3.py shows. MILLROOM_DRAW=1 writes it anew.
    #[test]
    fn the_picture_of_the_simulator() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/fixtures/masso-screen.png");
        if std::env::var_os("MILLROOM_DRAW").is_some() {
            std::fs::write(path, Screen::program(["41.683", "70.836", "-6.007", "9.728"], 118, 4).png()).unwrap();
        }
        let got = read(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!((&got["work"]["x"], &got["line"]), (&json!(41.683), &json!(122)));
    }

    /// With MILLROOM_SCREENS, a folder of real pictures: prints what each one says.
    #[test]
    fn real_pictures() {
        let Some(folder) = std::env::var_os("MILLROOM_SCREENS") else { return };
        let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
        files.sort();
        for f in files {
            println!("{} {}", f.file_name().unwrap().to_string_lossy(), read(&std::fs::read(&f).unwrap()).unwrap());
        }
    }
}
