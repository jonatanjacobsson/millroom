//! Types shared by the remaining-stock engines. Units are mm and degrees.

mod cutter;
mod section;
pub use cutter::{outline, Cutter, Tip};
pub use section::Section;

pub type V3 = [f64; 3];

/// One straight machine move. XYZ and A are linear in the same parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub line: u64,
    pub rapid: bool,
    pub from: V3,
    pub to: V3,
    pub a0: f64,
    pub a1: f64,
    /// Flat endmill radius.
    pub radius: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxStock {
    pub min: V3,
    pub max: V3,
}

/// Bar about the X axis, the rotary A axis. `radius` reaches its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundStock {
    pub x0: f64,
    pub x1: f64,
    pub radius: f64,
    pub section: Section,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Requested grid. None lets the engine choose one inside its budget.
    pub grid_mm: Option<f64>,
    pub threads: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<f64>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Solid {
    pub mesh: Mesh,
    pub remaining_volume: f64,
    pub resolution: Option<f64>,
    pub cuts: usize,
    pub limitations: Vec<String>,
}

/// Machine point to stock coordinates at rotary angle A.
pub fn material(p: V3, degrees: f64) -> V3 {
    let (s, c) = degrees.to_radians().sin_cos();
    [p[0], p[1] * c + p[2] * s, p[2] * c - p[1] * s]
}

impl Mesh {
    fn point(&self, i: u32) -> V3 {
        let i = i as usize * 3;
        [
            self.positions[i],
            self.positions[i + 1],
            self.positions[i + 2],
        ]
    }

    /// Signed volume. Positive for a closed mesh with outward winding.
    pub fn volume(&self) -> f64 {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let (a, b, c) = (self.point(t[0]), self.point(t[1]), self.point(t[2]));
                a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0])
            })
            .sum::<f64>()
            / 6.0
    }

    /// True when each directed edge is matched by its opposite.
    pub fn is_closed(&self) -> bool {
        let mut edges = std::collections::HashMap::new();
        for t in self.indices.as_chunks::<3>().0 {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0i64) += if a < b { 1 } else { -1 };
            }
        }
        !self.indices.is_empty() && edges.values().all(|n| *n == 0)
    }
}
