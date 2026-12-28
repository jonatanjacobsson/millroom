//! First test job: a measuring plate for the workshop's pine board, one 3.5 mm cutter, seven programs.
//!
//! Every feature answers one question about the machine. Nothing goes through the board. Origin G54 is the
//! front left corner of the board, Z0 its top. Sizes are nominal; the owner measures what came out.
use crate::nc::{dist, n, Nc, P2, SAFE};
use serde_json::{json, Value};
use std::f64::consts::{PI, SQRT_2};

const D: f64 = 3.5;
const R: f64 = 1.75;
const FEED: u32 = 800;
const RAMP: u32 = 300;
const STEP: f64 = 1.5;
/// Steepest entry, about 6 degrees: the cutter is not confirmed as centre cutting.
const SLOPE: f64 = 0.1;
/// Stock left for the finishing pass on every measured wall.
const LEAVE: f64 = 0.3;
const HOLES: [P2; 6] = [(50., 50.), (450., 50.), (450., 200.), (50., 200.), (150., 50.), (50., 150.)];
const PADS: [P2; 5] = [(75., 70.), (425., 70.), (425., 180.), (75., 180.), (250., 125.)];
/// Centre x and depth, all at y 180.
const LADDER: [(f64, u32); 5] = [(265., 1), (285., 2), (305., 3), (325., 5), (345., 8)];
/// x and feed.
const FEEDS: [(f64, u32); 4] = [(265., 500), (280., 800), (295., 1100), (310., 1400)];
const REPEAT: P2 = (400., 165.);

pub type Program = fn() -> String;
pub const PROGRAMS: [(&str, Program); 7] = [
    ("1-luftprov", air),
    ("2-marken-och-nivaer", light),
    ("3-matt-och-djup", shapes),
    ("4-cirklar-spiral-helix", curves),
    ("5-borrcykler", drilling),
    ("6-vagyta", wave),
    ("7-koder-i-luften", codes),
];

pub fn job(source: &str, thickness: f64) -> Value {
    json!({
        "brief": "Testplatta furu", "material": "Pine board 500 x 250", "source": source,
        "stock": [0, 0, -thickness, 500, 250, 0], "fixtures": [],
        "tool": {"name": "CMT 191.635.11 3.5 mm Z2", "sku": "191.635.11", "diameter": D, "flute": 12, "shank": 6,
                 "stickout": 27, "holder": 25, "rpm_limit": 30000, "center_cut": false},
    })
}

fn program(title: &str, notes: [&str; 2]) -> Nc {
    let notes = notes.iter().filter(|x| !x.is_empty()).map(|x| x.to_string()).collect::<Vec<_>>();
    let mut p = Nc::new(title, "MILLROOM TEST PLATE", &notes);
    p.start();
    p
}

/// Deeper levels are left while z is above the floor.
fn above(z: f64, depth: f64) -> bool {
    z > -depth + 1e-9
}

fn code(cw: bool) -> &'static str {
    if cw { "G2" } else { "G3" }
}

impl Nc {
    /// Straight groove one cutter wide. Ramps down along its own length.
    fn slot(&mut self, a: P2, b: P2, depth: f64, f: u32) {
        self.go(a.0, a.1);
        self.touch(RAMP);
        let (mut z, mut ends) = (0.0, [b, a].into_iter().cycle());
        let mut next = || ends.next().unwrap_or(a);
        let drop = (STEP / 2.0).min(SLOPE * dist(a, b));
        while above(z, depth) {
            z = (-depth).max(z - drop);
            let (x, y) = next();
            self.line_z(x, y, z, f.min(RAMP));
        }
        // there and back, level at full depth
        for _ in 0..2 {
            let (x, y) = next();
            self.line(x, y, f);
        }
        self.up();
    }

    /// Groove from the present position, so the approach direction is kept.
    fn slot_here(&mut self, a: P2, b: P2) {
        self.touch(RAMP);
        self.line_z(b.0, b.1, -0.75, RAMP);
        self.line_z(a.0, a.1, -1.5, RAMP);
        self.line(b.0, b.1, FEED);
        self.up();
    }

    fn circle(&mut self, cx: f64, cy: f64, r: f64, cw: bool) {
        self.raw(format!("{} X{} Y{} I{} J0 F{FEED}", code(cw), n(cx + r), n(cy), n(-r)));
    }

    fn ramp_circle(&mut self, cx: f64, cy: f64, r: f64, z0: f64, z1: f64, cw: bool) {
        let laps = ((z1 - z0).abs() / (2.0 * PI * r * SLOPE)).ceil().max(1.0);
        let steps = 24.0 * laps;
        let way = if cw { -1.0 } else { 1.0 };
        for k in 1..=steps as u32 {
            let k = k as f64;
            let a = way * 2.0 * PI * laps * k / steps;
            self.line_z(cx + r * a.cos(), cy + r * a.sin(), z0 + (z1 - z0) * k / steps, RAMP);
        }
    }

    /// Centre outwards per level, then one finishing lap at full depth and a spring lap.
    fn pocket(&mut self, cx: f64, cy: f64, size: f64, depth: f64, square: bool) {
        let wall = size / 2.0 - R;
        let rough = wall - LEAVE;
        let inner = rough.min(1.2);
        self.go(cx + inner, cy);
        self.touch(RAMP);
        let mut z = 0.0;
        while above(z, depth) {
            let low = (-depth).max(z - STEP);
            if square {
                let mid = (-depth).max(z - STEP / 2.0);
                self.square_lap(cx, cy, inner, Some((z, mid)), false);
                self.square_lap(cx, cy, inner, Some((mid, low)), false);
            } else {
                self.ramp_circle(cx, cy, inner, z, low, false);
            }
            z = low;
            let mut r = inner;
            self.lap(cx, cy, r, square, false);
            while r < rough - 1e-9 {
                r = rough.min(r + 1.5);
                self.line(cx + r, cy, FEED);
                self.lap(cx, cy, r, square, false);
            }
            self.line(cx + inner, cy, FEED);
        }
        self.line(cx + wall, cy, FEED);
        self.lap(cx, cy, wall, square, false);
        self.lap(cx, cy, wall, square, false);
        self.line(cx + inner, cy, FEED);
        self.up();
    }

    fn lap(&mut self, cx: f64, cy: f64, r: f64, square: bool, cw: bool) {
        if square {
            self.square_lap(cx, cy, r, None, cw);
        } else {
            self.circle(cx, cy, r, cw);
        }
    }

    /// Square lap from the middle of the right side; h is half the side of the cutter centre path.
    /// With `z` the lap is a ramp from the first height to the second.
    fn square_lap(&mut self, cx: f64, cy: f64, h: f64, z: Option<(f64, f64)>, cw: bool) {
        let mut done = 0.0;
        for (x, y) in [(cx + h, cy + h), (cx - h, cy + h), (cx - h, cy - h), (cx + h, cy - h), (cx + h, cy)] {
            let y = if cw { 2.0 * cy - y } else { y };
            done += dist(self.at, (x, y)) / (8.0 * h);
            match z {
                Some((from, to)) => self.line_z(x, y, from + (to - from) * done, RAMP),
                None => self.line(x, y, FEED),
            }
        }
    }

    /// Ring groove around a boss: rough clear of the wall, then finish the boss itself.
    fn boss(&mut self, cx: f64, cy: f64, size: f64, depth: f64, square: bool) {
        let wall = size / 2.0 + R;
        let (far, near) = (wall + LEAVE + 2.5, wall + LEAVE);
        self.go(cx + far, cy);
        self.touch(RAMP);
        let mut z = 0.0;
        while above(z, depth) {
            let low = (-depth).max(z - STEP);
            if square {
                self.square_lap(cx, cy, far, Some((z, low)), true);
            } else {
                self.ramp_circle(cx, cy, far, z, low, true);
            }
            self.lap(cx, cy, far, square, true);
            self.line(cx + near, cy, FEED);
            self.lap(cx, cy, near, square, true);
            self.line(cx + far, cy, FEED);
            z = low;
        }
        self.line(cx + wall, cy, FEED);
        self.lap(cx, cy, wall, square, true);
        self.lap(cx, cy, wall, square, true);
        self.line(cx + far, cy, FEED);
        self.up();
    }

    /// Groove along a polyline: ramp in along the path, go back, then cut all of it at each level.
    fn groove(&mut self, pts: &[P2], depth: f64, f: u32) {
        let (first, last) = (pts[0], pts[pts.len() - 1]);
        self.go(first.0, first.1);
        self.touch(RAMP);
        let total: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
        let mut z = 0.0;
        while above(z, depth) {
            let low = (-depth).max(z - STEP);
            let need = (z - low) / SLOPE;
            assert!(total > need, "path too short for the entry ramp");
            let (mut run, mut k) = (0.0, 0);
            while run < need - 1e-9 {
                let (u, v) = (pts[k], pts[k + 1]);
                let seg = dist(u, v);
                let t = ((need - run) / seg).min(1.0);
                run += seg * t;
                self.line_z(u.0 + (v.0 - u.0) * t, u.1 + (v.1 - u.1) * t, z + (low - z) * run / need, RAMP);
                k += 1;
            }
            for q in pts[..k].iter().rev().chain(&pts[1..]) {
                self.line(q.0, q.1, f);
            }
            z = low;
            if above(z, depth) && dist(first, last) > 1e-6 {
                self.go(first.0, first.1);
                self.raw(format!("G1 Z{} F{RAMP}", n(z)));
            }
        }
        self.up();
    }
}

pub fn air() -> String {
    let mut p = program(
        "1 AIR TEST - NO CUTTER FITTED",
        ["Z STAYS 15 MM OVER THE BOARD OR HIGHER", "TRY FEED HOLD DURING THE SLOW LAP"],
    );
    let corners = [(450., 50.), (450., 200.), (50., 200.), (50., 50.)];
    p.raw("G0 X50 Y50");
    for (x, y) in corners {
        p.line(x, y, 2000);
    }
    p.note("slow lap - try feed hold here");
    for (x, y) in corners {
        p.line(x, y, 1000);
    }
    p.raw("G0 Z40");
    p.raw(format!("G1 Z{SAFE} F300"));
    p.stop()
}

pub fn light() -> String {
    let mut p = program("2 MARKS AND LEVELS - 3.5 MM CUTTER", ["MAX DEPTH 3 MM", "MEASURE BEFORE PROGRAM 3 AND KEEP X Y Z ZERO"]);
    p.note("directions - long arrow is X, short arrow is Y");
    p.slot((95., 50.), (135., 50.), 0.5, FEED);
    p.slot((135., 50.), (128., 56.), 0.5, FEED);
    p.slot((60., 95.), (60., 120.), 0.5, FEED);
    p.slot((60., 120.), (66., 113.), 0.5, FEED);
    p.note("repeat mark - first half");
    let (x, y) = REPEAT;
    p.slot((x - 12., y), (x + 12., y), 1.0, FEED);
    p.slot((x, y - 12.), (x, y + 12.), 1.0, FEED);
    for (i, (x, y)) in PADS.into_iter().enumerate() {
        p.note(&format!("level pad {} - 12 mm wide 1 mm deep", i + 1));
        p.pocket(x, y, 12., 1., false);
    }
    for (i, (x, y)) in HOLES.into_iter().enumerate() {
        p.note(&format!("distance hole {} - 8 mm wide 3 mm deep", i + 1));
        p.pocket(x, y, 8., 3., false);
    }
    p.stop()
}

pub fn shapes() -> String {
    let mut p = program("3 SIZES AND DEPTHS - 3.5 MM CUTTER", ["MAX DEPTH 8 MM", "SAME X Y Z ZERO AS PROGRAM 2"]);
    p.note("square pocket 40 x 40 x 4");
    p.pocket(130., 165., 40., 4., true);
    p.note("square boss 40 x 40 x 4");
    p.boss(130., 90., 40., 4., true);
    p.note("round pocket 40 x 4");
    p.pocket(200., 165., 40., 4., false);
    p.note("round boss 40 x 4");
    p.boss(200., 90., 40., 4., false);
    for (x, depth) in LADDER {
        p.note(&format!("depth step {depth} mm"));
        p.pocket(x, 180., 16., depth as f64, true);
    }
    for (x, f) in FEEDS {
        p.note(&format!("feed groove F{f}"));
        p.slot((x, 65.), (x, 105.), STEP, f);
    }
    // Start beside the groove, rapid to its end from a known side, then cut without leaving that position.
    let mut approach = |note: &str, both: [(P2, &str, P2, P2); 2]| {
        p.note(note);
        for (from, rapid, a, b) in both {
            p.go(from.0, from.1);
            p.raw(rapid);
            p.slot_here(a, b);
        }
    };
    approach(
        "backlash X - same X reached from left and from right",
        [((335., 70.), "G0 X345", (345., 70.), (345., 87.)), ((355., 93.), "G0 X345", (345., 93.), (345., 110.))],
    );
    approach(
        "backlash Y - same Y reached from front and from back",
        [((365., 80.), "G0 Y90", (365., 90.), (382., 90.)), ((388., 100.), "G0 Y90", (388., 90.), (405., 90.))],
    );
    p.note("repeat mark - second half - deeper in the same cross");
    let (x, y) = REPEAT;
    p.slot((x - 8., y), (x + 8., y), 2.0, FEED);
    p.slot((x, y - 8.), (x, y + 8.), 2.0, FEED);
    p.stop()
}

/// Circle on diamond on square, the classic machine tool test, in three 2 mm steps.
fn stack(p: &mut Nc, cx: f64, cy: f64) {
    const CIRCLE: f64 = 14.;
    const SQUARE: f64 = 25.;
    const OUT: f64 = 37.;
    /// Distance from the centre to the roughing path of a shape, in direction a.
    type Rho = fn(f64) -> f64;
    const OFF: f64 = R + LEAVE;
    let circle: Rho = |_| CIRCLE + OFF;
    let diamond: Rho = |a| {
        let across = |k: u32| (a - PI / 4.0 - k as f64 * PI / 2.0).cos().abs();
        (SQUARE / SQRT_2 + OFF) / (0..4).map(across).fold(0.0, f64::max)
    };
    let square: Rho = |a| (SQUARE + OFF) / a.cos().abs().max(a.sin().abs());

    // One lap, t of the way from the shape (0) to the outer ring (1), level or as a ramp.
    fn ring(p: &mut Nc, (cx, cy): P2, rho: Rho, t: f64, z: Option<(f64, f64)>) {
        for k in 1..=48 {
            let k = k as f64;
            let a = -2.0 * PI * k / 48.0;
            let r = rho(a);
            let r = r + t * (OUT - r).max(0.0);
            let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
            match z {
                Some((from, to)) => p.line_z(x, y, from + (to - from) * k / 48.0, RAMP),
                None => p.line(x, y, FEED),
            }
        }
    }

    // each step starts where the last one ended, already at its floor
    let mut z = 0.0;
    for (name, rho, bottom) in [("circle", circle, -2.0), ("diamond", diamond, -4.0), ("square", square, -6.0)] {
        p.note(&format!("{name} - 2 mm step"));
        if name == "circle" {
            p.go(cx + OUT, cy);
            p.touch(RAMP);
        }
        while above(z, -bottom) {
            let low = f64::max(bottom, z - 1.0);
            ring(p, (cx, cy), rho, 1.0, Some((z, low)));
            let gap = (0..48).map(|k| OUT - rho(2.0 * PI * k as f64 / 48.0)).fold(f64::MIN, f64::max);
            let rings = (gap / 1.5).ceil() as u32;
            for i in 0..=rings {
                let t = 1.0 - i as f64 / rings as f64;
                let r = rho(0.0);
                p.line(cx + r + t * (OUT - r).max(0.0), cy, FEED);
                ring(p, (cx, cy), rho, t, None);
            }
            p.line(cx + OUT, cy, FEED);
            z = low;
        }
        // the finishing lap follows the exact shape
        match name {
            "circle" => {
                p.line(cx + CIRCLE + R, cy, FEED);
                p.circle(cx, cy, CIRCLE + R, true);
            }
            "diamond" => {
                let v = SQUARE + R * SQRT_2;
                p.line(cx + v, cy, FEED);
                for (x, y) in [(0., -v), (-v, 0.), (0., v), (v, 0.)] {
                    p.line(cx + x, cy + y, FEED);
                }
            }
            _ => {
                p.line(cx + SQUARE + R, cy, FEED);
                p.square_lap(cx, cy, SQUARE + R, None, true);
            }
        }
        p.line(cx + OUT, cy, FEED);
    }
    p.up();
}

pub fn curves() -> String {
    let mut p =
        program("4 CIRCLES SPIRAL HELIX - 3.5 MM CUTTER", ["OPERATIONS PLATE - OTHER SIDE OR A NEW BOARD", "MAX DEPTH 6 MM"]);
    stack(&mut p, 120., 160.);
    p.note("spiral - pitch 6 - many short lines");
    let turns = 4;
    let spiral: Vec<P2> = (0..=turns * 90)
        .map(|k| {
            let a = 2.0 * PI * k as f64 / 90.0;
            let r = 4.0 + 6.0 * a / (2.0 * PI);
            (230.0 + r * a.cos(), 170.0 + r * a.sin())
        })
        .collect();
    p.groove(&spiral, 1.5, FEED);

    p.note("helix pocket 24 x 6 - G3 with Z in the same line");
    let (cx, cy, r) = (315., 170., 5.);
    p.go(cx + r, cy);
    p.touch(RAMP);
    for z in [-1.5, -3., -4.5, -6.] {
        p.raw(format!("G3 X{} Y{} Z{} I{} J0 F{RAMP}", n(cx + r), n(cy), n(z), n(-r)));
        p.circle(cx, cy, r, false);
        for q in [3.5, 2., 0.8, 6.5, 8., 9.5, 9.95] {
            p.line(cx + q, cy, FEED);
            p.circle(cx, cy, q, false);
        }
        p.line(cx + r, cy, FEED);
    }
    p.line(cx + 12.0 - R, cy, FEED);
    p.circle(cx, cy, 12.0 - R, false);
    p.line(cx + r, cy, FEED);
    p.up();

    p.note("circle from four R arcs of 90 degrees");
    let (cx, cy, r) = (400., 170., 15.);
    p.go(cx + r, cy);
    p.touch(RAMP);
    p.ramp_circle(cx, cy, r, 0.0, -1.5, false);
    for (x, y) in [(0., r), (-r, 0.), (0., -r), (r, 0.)] {
        p.raw(format!("G3 X{} Y{} R{} F{FEED}", n(cx + x), n(cy + y), n(r)));
    }
    p.up();

    p.note("S curve - G2 and G3 in turn without stops");
    p.go(245., 75.);
    p.touch(RAMP);
    // ramp there and back, G2 first both ways
    for (z, x0, way) in [(-0.75, 245, 1), (-1.5, 365, -1)] {
        for i in 1..=6 {
            let at = z + 0.75 * (1.0 - i as f64 / 6.0);
            p.raw(format!("{} X{} Y75 Z{} I{} J0 F{RAMP}", code(i % 2 == 1), x0 + way * 20 * i, n(at), way * 10));
        }
    }
    for i in 1..=6 {
        p.raw(format!("{} X{} Y75 I10 J0 F{FEED}", code(i % 2 == 1), 245 + 20 * i));
    }
    p.up();

    p.note("star - sharp corners at full feed");
    let star: Vec<P2> = (0..6)
        .map(|k| {
            let a = PI / 2.0 + 4.0 * PI * k as f64 / 5.0;
            (400.0 + 20.0 * a.cos(), 105.0 + 20.0 * a.sin())
        })
        .collect();
    p.groove(&star, 1.5, 1100);
    p.stop()
}

pub fn drilling() -> String {
    let mut p = program(
        "5 DRILL CYCLES G81 G83 G98 G99 - 3.5 MM CUTTER",
        ["GOES STRAIGHT DOWN - ONLY WITH A CENTRE CUTTING CUTTER", ""],
    );
    p.note("G99 G81 - 3 mm deep - low retract");
    p.raws(&["G0 X160 Y60", "G99 G81 X160 Y60 Z-3 R3 F200", "X175", "X190", "X205", "G80"]);
    p.up();
    p.note("G98 G81 - 3 mm deep - high retract");
    p.raws(&["G0 X160 Y75", "G98 G81 X160 Y75 Z-3 R3 F200", "X175", "X190", "X205", "G80"]);
    p.up();
    p.note("G98 G83 - 8 mm deep in 1.5 mm pecks");
    p.raws(&["G0 X160 Y90", "G98 G83 X160 Y90 Z-8 R3 Q1.5 F200", "X175", "X190", "X205", "G80"]);
    p.stop()
}

pub fn wave() -> String {
    let mut p = program("6 WAVE SURFACE - 3.5 MM CUTTER", ["X Y AND Z MOVE TOGETHER IN SHORT LINES", "MAX DEPTH 3 MM"]);
    let (size, x0, y0) = (60, 60., 50.);
    let height = |x: f64, y: f64| -1.5 - 0.7 * ((2.0 * PI * x / 40.0).cos() + (2.0 * PI * y / 40.0).cos());
    // highest surface under the flat cutter, so it never cuts below the design
    let safe = |x: f64, y: f64| {
        let mut top = f64::MIN;
        for q in [0.0, R / 2.0, R] {
            for k in 0..12 {
                let a = k as f64 * PI / 6.0;
                top = top.max(height(x + q * a.cos(), y + q * a.sin()));
            }
        }
        top
    };
    // roughing leaves 1.4 mm in rows 2 mm apart, finishing takes it in rows 1 mm apart
    for (name, lift, over, f) in [("roughing", 1.4, 2, FEED), ("finishing", 0.0, 1, 1100)] {
        p.note(name);
        p.go(x0, y0);
        p.touch(RAMP);
        let there = (0..=size).map(f64::from);
        for x in there.clone() {
            // ramp down along the first row, then back
            p.line_z(x0 + x, y0, (safe(x, 0.0) + lift).max(-0.06 * x).min(0.0), RAMP);
        }
        for x in there.clone().rev() {
            p.line_z(x0 + x, y0, (safe(x, 0.0) + lift).max(-7.2 + 0.06 * x).min(0.0), RAMP);
        }
        for i in 0..=size / over {
            let y = (i * over) as f64;
            let mut cut = |x: f64| p.line_z(x0 + x, y0 + y, (safe(x, y) + lift).min(0.0), f);
            if i % 2 == 0 { there.clone().for_each(&mut cut) } else { there.clone().rev().for_each(&mut cut) }
        }
        p.up();
    }
    p.stop()
}

pub fn codes() -> String {
    let mut p = program(
        "7 CODE TEST IN THE AIR - NO CUTTER FITTED",
        ["Z STAYS 15 MM OVER THE BOARD OR HIGHER", "WRITE DOWN WHAT HAPPENS AT EACH STOP"],
    );
    p.note("G4 P5000 - time the pause with a watch - 5 seconds expected");
    p.raws(&["G0 X100 Y100", "G4 P5000", "G0 X150 Y100"]);
    p.note("G91 - 50 mm square in relative moves - ends where it began");
    p.raws(&["G91", "G1 X50 F1500", "G1 Y50", "G1 X-50", "G1 Y-50", "G90"]);
    p.note("G18 arc - does Z go up or down");
    p.raws(&["G0 Z30", "G18", "G2 X170 Z30 I10 K0 F500", "G17", "M0"]);
    p.note("G19 arc - does Z go up or down");
    p.raws(&["G19", "G2 Y120 Z30 J10 K0 F500", "G17", "M0"]);
    p.stop()
}
