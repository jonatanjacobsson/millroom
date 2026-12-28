//! Which surface the tools can reach: surface samples against a height field, one direction at a time.
use super::tools::{Cutter, Ring};
use crate::mesh::Mesh;
use crate::np::{self, P3};

/// Millimetres of penetration the height field tolerates.
const TOL_PEN: f64 = 0.12;
/// No line of sight.
pub const HIDDEN: u8 = 9;

/// Area-proportional samples of a surface.
pub struct Samples {
    pub pos: Vec<P3>,
    pub nrm: Vec<P3>,
    /// The area each sample stands for.
    pub weight: f64,
    pub area: f64,
}

pub fn samples(m: &Mesh, spacing: f64) -> Samples {
    let (n, long) = super::read::normals(m);
    let a: Vec<f64> = long.iter().map(|v| v / 2.0).collect();
    let total = np::sum(&a);
    let count = (total / (spacing * spacing)).clamp(20000.0, 900000.0) as usize;
    let mut rng = np::Rng::new(0);
    let pick = rng.choice(&a.iter().map(|v| v / total).collect::<Vec<_>>(), count);
    let (r1, r2) = (rng.randoms(count), rng.randoms(count));
    let place = |i: usize| {
        let s = r1[i].sqrt();
        let (u, v) = (1.0 - s, s * (1.0 - r2[i]));
        let [a, b, c] = m.corners(m.faces[pick[i]]);
        std::array::from_fn(|k| a[k] * u + b[k] * v + c[k] * (1.0 - u - v))
    };
    Samples {
        pos: (0..count).map(place).collect(),
        nrm: pick.iter().map(|f| n[*f]).collect(),
        weight: total / count as f64,
        area: total,
    }
}

/// `points @ v` as OpenBLAS adds it for rows in C order. The cell of a sample on a flat face depends on the last bit.
#[inline(always)]
fn dot(p: P3, v: P3) -> f64 {
    p[2].mul_add(v[2], p[0].mul_add(v[0], p[1] * v[1]))
}

pub struct Field {
    rows: i64,
    cols: i64,
    top: Vec<f64>,
    a0: f64,
    b0: f64,
    cell: f64,
}

impl Field {
    #[inline(always)]
    fn at(&self, a: f64, b: f64) -> f64 {
        let i = (((a - self.a0) / self.cell) as i64).clamp(0, self.rows - 1);
        let j = (((b - self.b0) / self.cell) as i64).clamp(0, self.cols - 1);
        self.top[(i * self.cols + j) as usize]
    }
}

pub struct Reach<'a> {
    pos: &'a [P3],
    cell: f64,
    /// The samples that are tested.
    pub sub: Vec<(P3, P3)>,
    pub w_sub: f64,
    /// The samples were turned into another frame: numpy keeps those in Fortran order, where `@` rounds every step.
    turned: bool,
}

pub fn basis(u: P3) -> (P3, P3) {
    let a = if u[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let e1 = np::cross(u, a);
    let long = np::norm(e1);
    let e1 = e1.map(|v| v / long);
    (e1, np::cross(u, e1))
}

pub struct Tool {
    pub cutter: Cutter,
    pub rings: Vec<Ring>,
}

impl<'a> Reach<'a> {
    pub fn new(pos: &'a [P3], nrm: &[P3], weight: f64, cell: f64, test: usize, turned: bool) -> Self {
        let k = test.min(pos.len());
        let mut sub = np::Rng::new(1).sample(pos.len(), k);
        sub.sort_unstable();
        let w_sub = np::sum(&vec![weight; pos.len()]) / k as f64;
        Reach { pos, cell, sub: sub.into_iter().map(|i| (pos[i], nrm[i])).collect(), w_sub, turned }
    }

    fn field(&self, u: P3, e1: P3, e2: P3) -> Field {
        let along = |p: P3, v: P3| if self.turned { np::dot(p, v) } else { dot(p, v) };
        let at: Vec<[f64; 2]> = self.pos.iter().map(|p| [along(*p, e1), along(*p, e2)]).collect();
        let (a0, b0) = (np::min(at.iter().map(|p| p[0])) - 20.0, np::min(at.iter().map(|p| p[1])) - 20.0);
        let place = |p: &[f64; 2]| (((p[0] - a0) / self.cell) as i64, ((p[1] - b0) / self.cell) as i64);
        let (mut rows, mut cols) = (0, 0);
        for (i, j) in at.iter().map(place) {
            rows = rows.max(i);
            cols = cols.max(j);
        }
        let more = 42 + (40.0 / self.cell) as i64;
        let (rows, cols) = (rows + more, cols + more);
        let mut top = vec![-1e9; (rows * cols) as usize];
        for (p, at) in self.pos.iter().zip(&at) {
            let (i, j) = place(at);
            let t = &mut top[(i * cols + j) as usize];
            *t = along(*p, u).max(*t);
        }
        Field { rows, cols, top, a0, b0, cell: self.cell }
    }

    /// Per tested sample and tool: 0 reached, 1 flute collides, 2 shank collides, 3 holder collides, 9 not seen.
    pub fn run(&self, u: P3, tools: &[Tool], threads: usize) -> Vec<Vec<u8>> {
        let (e1, e2) = basis(u);
        let field = self.field(u, e1, e2);
        let frame = [e1, e2, u];
        let parts = np::parallel(self.sub.len(), threads, |r| codes(&self.sub[r], tools, &field, frame));
        (0..tools.len()).map(|t| parts.iter().flat_map(|p| p.iter().skip(t).step_by(tools.len())).copied().collect()).collect()
    }
}

/// The codes of all tools for one sample after another.
fn codes(sub: &[(P3, P3)], tools: &[Tool], field: &Field, frame: [P3; 3]) -> Vec<u8> {
    #[cfg(target_arch = "x86_64")]
    {
        #[target_feature(enable = "fma")]
        fn with_fma(sub: &[(P3, P3)], tools: &[Tool], field: &Field, frame: [P3; 3]) -> Vec<u8> {
            each(sub, tools, field, frame)
        }
        if is_x86_feature_detected!("fma") {
            // SAFETY: the processor has the instructions.
            return unsafe { with_fma(sub, tools, field, frame) };
        }
    }
    each(sub, tools, field, frame)
}

#[inline(always)]
fn each(sub: &[(P3, P3)], tools: &[Tool], field: &Field, [e1, e2, u]: [P3; 3]) -> Vec<u8> {
    let cell = field.cell;
    let mut out = Vec::with_capacity(sub.len() * tools.len());
    for (p, n) in sub {
        let nu = dot(*n, u);
        // Look from just outside the surface, so that a wall is not hidden by its own top edge.
        let q = np::add(*p, np::scale(*n, cell * 1.5));
        let seen = nu > -0.02 && dot(q, u) >= field.at(dot(q, e1), dot(q, e2)) - (0.15 + cell * 0.5);
        if !seen {
            out.extend(std::iter::repeat_n(HIDDEN, tools.len()));
            continue;
        }
        let (a, b, d) = (dot(*p, e1), dot(*p, e2), dot(*p, u));
        let (na, nb) = (dot(*n, e1), dot(*n, e2));
        let long = (na * na + nb * nb).sqrt().max(1e-9);
        for t in tools {
            let hit = |a: f64, b: f64, tip: f64| {
                let hits = |r: &&Ring| field.at(a + r.da, b + r.db) > tip + r.h + TOL_PEN + cell * 0.5;
                t.rings.iter().find(hits).map_or(0, |r| r.zone + 1)
            };
            out.push(match t.cutter.ball {
                Some((r, _)) => hit(a + r * na, b + r * nb, d + r * nu - r),
                None => {
                    let r = t.cutter.diameter / 2.0;
                    match hit(a, b, d) {
                        0 => 0,
                        floor => floor.min(hit(a + r * (na / long), b + r * (nb / long), d)),
                    }
                }
            });
        }
    }
    out
}

/// The best code of each sample over tools or directions.
pub fn best<'c>(all: impl IntoIterator<Item = &'c Vec<u8>>) -> Vec<u8> {
    all.into_iter().fold(vec![], |mut out, codes| {
        if out.is_empty() {
            return codes.clone();
        }
        out.iter_mut().zip(codes).for_each(|(a, b)| *a = (*a).min(*b));
        out
    })
}

pub fn missed(codes: &[u8]) -> usize {
    codes.iter().filter(|c| **c != 0).count()
}
