#![allow(dead_code)]
//! Fixtures shared by the replay tests: the render fixtures of scripts/render_loop.py.
use millroom_geom::{Options, RoundStock, Segment};
use millroom_replay::{Animation, Frame};

pub const STOCK: RoundStock = RoundStock {
    x0: 0.0,
    x1: 36.0,
    radius: 10.0,
    section: millroom_geom::Section { flat: None, wall: None, tenon: None },
};

pub fn options(grid_mm: Option<f64>, threads: usize) -> Options {
    Options { grid_mm, threads }
}

/// Machine position and rotary angle.
#[derive(Clone, Copy)]
pub struct Pose(pub f64, pub f64, pub f64, pub f64);

/// Builds a job from G0/G1 style steps with a 6 mm cutter.
pub struct Job {
    pub moves: Vec<Segment>,
    at: Pose,
    radius: f64,
}

impl Job {
    pub fn new(radius: f64) -> Job {
        Job {
            moves: Vec::new(),
            at: Pose(0.0, 0.0, 16.0, 0.0),
            radius,
        }
    }
    pub fn go(&mut self, rapid: bool, to: Pose) -> &mut Job {
        let from = self.at;
        self.moves.push(Segment {
            line: self.moves.len() as u64 + 1,
            rapid,
            from: [from.0, from.1, from.2],
            to: [to.0, to.1, to.2],
            a0: from.3,
            a1: to.3,
            radius: self.radius,
        });
        self.at = to;
        self
    }
    pub fn g0(&mut self, to: Pose) -> &mut Job {
        self.go(true, to)
    }
    pub fn g1(&mut self, to: Pose) -> &mut Job {
        self.go(false, to)
    }
}

pub fn sector() -> Vec<Segment> {
    let mut j = Job::new(3.0);
    j.g0(Pose(18.0, 0.0, 16.0, 0.0))
        .g1(Pose(18.0, 0.0, 8.0, 0.0))
        .g1(Pose(18.0, 0.0, 8.0, 90.0))
        .g0(Pose(18.0, 0.0, 16.0, 90.0));
    j.moves
}

pub fn indexed() -> Vec<Segment> {
    let mut j = Job::new(3.0);
    j.g0(Pose(9.0, 0.0, 16.0, 0.0))
        .g1(Pose(9.0, 0.0, 8.0, 0.0))
        .g0(Pose(9.0, 0.0, 16.0, 0.0))
        .g0(Pose(9.0, 0.0, 16.0, 90.0))
        .g0(Pose(24.0, 0.0, 16.0, 90.0))
        .g1(Pose(24.0, 0.0, 7.0, 90.0))
        .g0(Pose(24.0, 0.0, 16.0, 90.0));
    j.moves
}

pub fn flutes() -> Vec<Segment> {
    let mut j = Job::new(3.0);
    j.g0(Pose(7.0, 0.0, 16.0, 0.0))
        .g0(Pose(7.0, 0.0, 16.0, -90.0))
        .g1(Pose(7.0, 0.0, 8.0, -90.0))
        .g1(Pose(18.0, 0.0, 8.0, -90.0))
        .g0(Pose(18.0, 0.0, 16.0, -90.0))
        .g0(Pose(18.0, 0.0, 16.0, 180.0))
        .g0(Pose(21.0, 0.0, 16.0, 180.0))
        .g1(Pose(21.0, 0.0, 8.0, 180.0))
        .g1(Pose(29.0, 0.0, 8.0, 180.0))
        .g0(Pose(29.0, 0.0, 16.0, 180.0));
    j.moves
}

/// scripts/render_loop.py reference_volume.
pub fn reference(name: &str) -> f64 {
    let mut total = 0.0;
    for i in 0..2000 {
        let y = (i as f64 + 0.5) * 6.0 / 2000.0 - 3.0;
        let top = (100.0 - y * y).sqrt();
        let chord = 2.0 * (9.0 - y * y).sqrt();
        total += match name {
            "sector" => chord * (top - 8.0),
            "indexed" => chord * (2.0 * top - 15.0),
            _ => (19.0 + 2.0 * chord) * (top - 8.0),
        };
    }
    total * 6.0 / 2000.0
        + if name == "sector" {
            54.0 * std::f64::consts::PI
        } else {
            0.0
        }
}

pub fn fixture(name: &str) -> Vec<Segment> {
    match name {
        "sector" => sector(),
        "indexed" => indexed(),
        _ => flutes(),
    }
}

/// Apply every frame to the initial positions: the viewer's final state.
pub fn replay(a: &Animation) -> Vec<f32> {
    let mut p = a.positions.clone();
    for Frame { ids, yz, .. } in &a.frames {
        for (k, &i) in ids.iter().enumerate() {
            p[i as usize * 3 + 1] = yz[2 * k];
            p[i as usize * 3 + 2] = yz[2 * k + 1];
        }
    }
    p
}

/// Exact removed volume of the one-radius-per-ray model for the three fixtures, from
/// the closed form: a plunge to depth `z` removes, at each X, the fan of rays whose point
/// on the bottom plane is inside the footprint, `R^2 atan(w/z) - z w` for half width `w`.
pub fn radial_exact(name: &str) -> f64 {
    const R: f64 = 10.0;
    let fan = |w: f64, z: f64| R * R * (w / z).atan() - z * w;
    let cap = |z: f64| {
        let n = 200_000;
        (0..n)
            .map(|i| {
                let u = (i as f64 + 0.5) * 6.0 / n as f64 - 3.0;
                fan((9.0 - u * u).sqrt(), z)
            })
            .sum::<f64>()
            * 6.0
            / n as f64
    };
    match name {
        "sector" => cap(8.0) + 54.0 * std::f64::consts::PI,
        "indexed" => cap(8.0) + cap(7.0),
        _ => 19.0 * fan(3.0, 8.0) + 2.0 * cap(8.0),
    }
}

/// Area removed per X by a plunge of a cutter with half chord `w` to depth `z` under one
/// radius per ray: the sector of the stock circle over the bottom face, `R^2 atan(w/z)`,
/// less the triangle under it. Needs the corner of the bottom face inside the stock.
pub fn fan(radius: f64, w: f64, z: f64) -> f64 {
    radius * radius * (w / z).atan() - z * w
}

/// Exact removed volume of a plunge at `z` by a cutter of radius `r`, swept `turn` radians
/// about the axis, and slid `slide` mm along X, under one radius per ray.
pub fn radial_cut(radius: f64, r: f64, z: f64, turn: f64, slide: f64) -> f64 {
    let n = 200_000;
    let mut cap = 0.0;
    for i in 0..n {
        let u = (i as f64 + 0.5) * 2.0 * r / n as f64 - r;
        let w = (r * r - u * u).sqrt();
        cap += fan(radius, w, z) + turn.abs() * (radius * radius - z * z) / 2.0;
    }
    cap * 2.0 * r / n as f64 + slide * fan(radius, r, z)
}

/// Small deterministic generator for the random cases.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        lo + (hi - lo) * ((self.0 >> 11) as f64 / (1u64 << 53) as f64)
    }
}
