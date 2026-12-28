//! The program text shared by the test plate and the track pieces.

/// Rapids between features go at SAFE, the last bit down to the wood starts at LOW.
pub const SAFE: i32 = 15;
const LOW: i32 = 2;

pub type P2 = (f64, f64);

pub fn dist(a: P2, b: P2) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// A coordinate: three decimals at most, no trailing zeros, never `-0`.
pub fn n(v: f64) -> String {
    let text = format!("{:.3}", millroom_py::round(v, 3) + 0.0);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub struct Nc {
    lines: Vec<String>,
    pub at: P2,
}

impl Nc {
    pub fn new(title: &str, warning: &str, notes: &[String]) -> Self {
        let mut lines = vec![format!("({title})"), format!("({warning} - NOT APPROVED TO RUN - CHECK SETUP FIRST)")];
        lines.extend(notes.iter().map(|x| format!("({x})")));
        lines.push("G21 G90 G17 G40 G54".into());
        Nc { lines, at: (0.0, 0.0) }
    }

    pub fn raw(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    pub fn raws(&mut self, lines: &[&str]) {
        self.lines.extend(lines.iter().map(|x| x.to_string()));
    }

    pub fn note(&mut self, text: &str) {
        self.raw(format!("({})", text.to_uppercase()));
    }

    /// The vacuum (M8) goes on before the router.
    pub fn start(&mut self) {
        self.up();
        self.raws(&["M8", "S19500 M3"]);
    }

    pub fn stop(mut self) -> String {
        self.up();
        self.raws(&["M9", "M5", "M30", ""]);
        self.lines.join("\n")
    }

    pub fn go(&mut self, x: f64, y: f64) {
        self.up();
        self.raw(format!("G0 X{} Y{}", n(x), n(y)));
        self.raw(format!("G0 Z{LOW}"));
        self.at = (x, y);
    }

    /// Down to the surface of the board, where every ramp starts.
    pub fn touch(&mut self, ramp: u32) {
        self.raw(format!("G1 Z0 F{ramp}"));
    }

    pub fn line(&mut self, x: f64, y: f64, f: u32) {
        self.raw(format!("G1 X{} Y{} F{f}", n(x), n(y)));
        self.at = (x, y);
    }

    pub fn line_z(&mut self, x: f64, y: f64, z: f64, f: u32) {
        self.raw(format!("G1 X{} Y{} Z{} F{f}", n(x), n(y), n(z)));
        self.at = (x, y);
    }

    pub fn up(&mut self) {
        self.raw(format!("G0 Z{SAFE}"));
    }
}
