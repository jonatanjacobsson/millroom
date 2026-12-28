//! Text as outlines. The fonts are Liberation (SIL Open Font License, see fonts/LICENSE).
use crate::flat::{above, bounds, opt, Ring, P2};
use serde_json::Value;
use ttf_parser::{Face, OutlineBuilder};

pub const FONTS: [(&str, &[u8]); 3] = [
    ("sans", include_bytes!("../fonts/LiberationSans-Regular.ttf")),
    ("sans-bold", include_bytes!("../fonts/LiberationSans-Bold.ttf")),
    ("serif-bold", include_bytes!("../fonts/LiberationSerif-Bold.ttf")),
];
const STEPS: usize = 12;

/// Collects curves as short lines, scaled and moved.
pub struct Pen {
    pub rings: Vec<Ring>,
    at: P2,
    pub scale: f64,
    pub dx: f64,
    pub dy: f64,
}

impl Pen {
    pub fn new(scale: f64, dx: f64, dy: f64) -> Pen {
        Pen { rings: vec![], at: [0.0, 0.0], scale, dx, dy }
    }
    pub fn start(&mut self, p: P2) {
        self.rings.push(vec![]);
        self.push(p);
    }
    pub fn push(&mut self, p: P2) {
        self.at = p;
        if self.rings.is_empty() {
            self.rings.push(vec![]);
        }
        let q = [p[0] * self.scale + self.dx, p[1] * self.scale + self.dy];
        if let Some(r) = self.rings.last_mut() {
            r.push(q);
        }
    }
    pub fn cubic(&mut self, a: P2, b: P2, c: P2) {
        let p = self.at;
        for i in 1..=STEPS {
            let t = i as f64 / STEPS as f64;
            let u = 1.0 - t;
            let f = |k: usize| u * u * u * p[k] + 3.0 * u * u * t * a[k] + 3.0 * u * t * t * b[k] + t * t * t * c[k];
            self.push([f(0), f(1)]);
        }
    }
    pub fn quad(&mut self, a: P2, c: P2) {
        let p = self.at;
        let mid = |x: P2| [x[0] + 2.0 / 3.0 * (a[0] - x[0]), x[1] + 2.0 / 3.0 * (a[1] - x[1])];
        self.cubic(mid(p), mid(c), c);
    }
    pub fn done(mut self) -> Vec<Ring> {
        for r in &mut self.rings {
            r.dedup_by(|a, b| crate::flat::dist(*a, *b) < 1e-6);
            while r.len() > 1 && crate::flat::dist(r[0], r[r.len() - 1]) < 1e-6 {
                r.pop();
            }
        }
        self.rings.retain(|r| r.len() > 2);
        self.rings
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start([x as f64, y as f64]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push([x as f64, y as f64]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.quad([x1 as f64, y1 as f64], [x as f64, y as f64]);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.cubic([x1 as f64, y1 as f64], [x2 as f64, y2 as f64], [x as f64, y as f64]);
    }
    fn close(&mut self) {}
}

/// `text` with capitals `height` mm high; `x`, `y` is the left end of the first baseline, or its middle
/// or right end with `align`. Lines are separated by a line break.
pub fn text(v: &Value, at: &str) -> Result<Vec<Ring>, String> {
    let words = v["text"].as_str().map(str::trim_end).filter(|t| !t.trim().is_empty()).ok_or(format!("{at}.text must be text"))?;
    if words.chars().count() > 500 {
        return Err(format!("{at}.text must be at most 500 characters"));
    }
    let name = v.get("font").and_then(Value::as_str).unwrap_or("sans-bold");
    let names = FONTS.map(|f| f.0).join(", ");
    let (_, raw) = FONTS.iter().find(|f| f.0 == name).ok_or(format!("{at}.font must be one of {names}"))?;
    let face = Face::parse(raw, 0).map_err(|e| e.to_string())?;
    let cap = face.capital_height().filter(|c| *c > 0).unwrap_or(1409) as f64;
    let scale = above(v, "height", at)? / cap;
    let (x, y) = (opt(v, "x", at)?.unwrap_or(0.0), opt(v, "y", at)?.unwrap_or(0.0));
    let spacing = opt(v, "spacing", at)?.unwrap_or(0.0);
    let align = v.get("align").and_then(Value::as_str).unwrap_or("left");
    let share = match align {
        "left" => 0.0,
        "center" => 0.5,
        "right" => 1.0,
        _ => return Err(format!("{at}.align must be left, center or right")),
    };
    let mut out = vec![];
    for (n, line) in words.lines().enumerate() {
        let mut pen = Pen::new(scale, 0.0, y - n as f64 * 1.5 * cap * scale);
        for c in line.chars() {
            let id = face.glyph_index(c).ok_or(format!("{at}.text has a character the font lacks · {c}"))?;
            face.outline_glyph(id, &mut pen);
            pen.dx += face.glyph_hor_advance(id).unwrap_or(0) as f64 * scale + spacing;
        }
        let mut rings = pen.done();
        if rings.is_empty() {
            continue;
        }
        let b = bounds(&[rings.clone()]);
        let shift = x - b[0] - share * (b[2] - b[0]);
        rings.iter_mut().flatten().for_each(|p| p[0] += shift);
        out.extend(rings);
    }
    Ok(out)
}
