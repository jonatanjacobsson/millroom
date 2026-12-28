//! The shape of the top: outlines in polar coordinates (degrees, mm for a top of 100 mm) and the height maps of the parts.
use super::{K, PX, R, SKIN, T};
use crate::grid::{Grid, Mask};
use crate::num::{add, cos, dot, hypot, scale, sin, P2};
use millroom_model::np::{arange, max};

/// (angle, radius)
fn on_circle(a: f64, r: f64) -> P2 {
    let a = (-a).to_radians();
    [r * cos(a), r * sin(a)]
}

/// Curves of the second degree through every other point, the ones between are the handles.
fn quads(p: &[P2]) -> Vec<P2> {
    const STEPS: usize = 24;
    let mut out = vec![];
    for p in p.windows(3).step_by(2) {
        for i in 0..STEPS {
            let t = i as f64 * (1.0 / STEPS as f64);
            let at = |k: usize| (1.0 - t) * (1.0 - t) * p[0][k] + 2.0 * t * (1.0 - t) * p[1][k] + t * t * p[2][k];
            out.push([at(0), at(1)]);
        }
    }
    out
}

/// `quads` with the last point as well: an open line.
fn bend(p: &[P2]) -> Vec<P2> {
    let mut out = quads(p);
    out.extend(p.last());
    out
}

fn polar(p: &[P2], off: f64) -> Vec<P2> {
    let p: Vec<P2> = p.iter().map(|p| on_circle(p[0] + off, p[1])).collect();
    quads(&p).into_iter().map(|p| scale(K, p)).collect()
}

/// An open line in polar coordinates.
fn polar_line(p: &[P2]) -> Vec<P2> {
    let p: Vec<P2> = p.iter().map(|p| on_circle(p[0], p[1])).collect();
    bend(&p).into_iter().map(|p| scale(K, p)).collect()
}

fn flames(n: usize, a: f64, b: f64, w: f64) -> Vec<P2> {
    let st = 360.0 / n as f64;
    let mut p = vec![];
    for k in 0..n {
        let o = k as f64 * st;
        let t = [
            [o, a],
            [o + st * 0.35, a + (b - a) * 0.9],
            [o + st * w, b],
            [o + st * 0.72, a + (b - a) * 0.4],
            [o + st, a],
        ];
        p.extend_from_slice(&t[usize::from(k > 0)..]);
    }
    polar(&p, 0.0)
}

fn lobes(r: f64) -> Vec<P2> {
    let mut p = vec![];
    for k in 0..6 {
        let a = (k * 60) as f64;
        let (near, far) = if k % 2 == 1 { (0.8, 0.84) } else { (1.0, 1.0) };
        p.extend([[a, r * near], [a + 30.0, r * far]]);
    }
    p.push([360.0, r]);
    polar(&p, 0.0)
}

const WING: [P2; 11] = [
    [50., 22.], [44., 44.], [8., 50.], [-4., 43.], [-20., 48.5], [-26., 37.], [-42., 43.], [-48., 30.], [-62., 35.],
    [-66., 24.], [-70., 20.],
];
const CELLS: [[P2; 7]; 4] = [
    [[38., 28.], [30., 40.], [9., 45.5], [10., 34.], [18., 26.], [28., 26.], [38., 28.]],
    [[4., 44.], [-5., 38.], [-15., 43.], [-6., 34.], [9., 26.], [8., 34.], [4., 44.]],
    [[-21., 42.], [-27., 33.], [-37., 38.], [-22., 31.], [3., 23.5], [-8., 32.], [-21., 42.]],
    [[-43., 36.], [-48., 27.], [-57., 30.], [-40., 24.], [-12., 22.8], [-26., 29.], [-43., 36.]],
];
const NECK: [P2; 9] =
    [[-34., 19.], [-8., 36.], [27., 41.], [38., 37.], [34., 28.], [14., 26.], [6., 19.], [-14., 17.], [-34., 19.]];

struct Face {
    half_head: [P2; 7],
    half_plate: [P2; 7],
    horns: &'static [[P2; 7]],
}
const FACES: [Face; 3] = [
    Face {
        half_head: [[52., 0.], [51., 11.], [34., 12.], [18., 25.], [0., 22.], [-20., 19.], [-26., 0.]],
        half_plate: [[46., 0.], [44., 6.], [30., 7.], [14., 15.], [0., 12.], [-10., 10.], [-14., 0.]],
        horns: &[[[-12., 8.], [-30., 34.], [-56., 27.], [-38., 20.], [-22., 2.], [-16., 4.], [-12., 8.]]],
    },
    Face {
        half_head: [[46., 0.], [48., 17.], [34., 18.], [22., 32.], [4., 27.], [-20., 26.], [-24., 0.]],
        half_plate: [[38., 0.], [38., 9.], [26., 9.], [12., 20.], [0., 15.], [-10., 13.], [-14., 0.]],
        horns: &[
            [[8., 22.], [6., 38.], [-12., 43.], [-8., 34.], [-8., 22.], [0., 22.], [8., 22.]],
            [[-10., 18.], [-22., 32.], [-40., 30.], [-28., 22.], [-22., 8.], [-16., 12.], [-10., 18.]],
            [[-18., 6.], [-32., 10.], [-46., 0.], [-32., -10.], [-18., -6.], [-16., 0.], [-18., 6.]],
        ],
    },
    Face {
        half_head: [[62., 0.], [54., 5.], [38., 8.], [20., 14.], [6., 20.], [-18., 20.], [-26., 0.]],
        half_plate: [[54., 0.], [44., 3.], [30., 4.], [14., 9.], [4., 12.], [-8., 11.], [-14., 0.]],
        horns: &[[[0., 15.], [-20., 26.], [-58., 14.], [-34., 14.], [-20., 2.], [-10., 6.], [0., 15.]]],
    },
];

/// Flat top under the fire core; its flames reach further out and hang free.
pub const SEAT: f64 = 17.0;
/// Raised, from the brow back over the neck.
const HORNS: [[P2; 7]; 3] = [
    [[-4., 13.], [-34., 21.], [-62., 10.], [-40., 9.], [-8., 5.], [-4., 8.], [-4., 13.]],
    [[-2., 15.], [-28., 26.], [-50., 13.], [-34., 11.], [-8., 5.], [-2., 9.], [-2., 15.]],
    [[-2., 11.], [-36., 18.], [-66., 9.], [-42., 8.], [-6., 4.5], [-2., 7.], [-2., 11.]],
];
/// Scale of each head: chosen so that the centre of mass is on the bolt.
const SIZE: [f64; 3] = [1.1532, 0.94, 1.2905];

const EYES: [[P2; 3]; 3] =
    [[[29., 4.2], [10., 12.], [9., 6.5]], [[27., 5.], [10., 15.], [9., 8.]], [[30., 3.8], [11., 10.], [9., 5.5]]];
const NOSE: [[P2; 2]; 3] = [[[43., 4.], [38., 5.]], [[36., 5.], [31., 7.]], [[47., 2.4], [41., 2.8]]];
/// Depth of a line and of an eye below the surface.
const LINE: f64 = 1.6;
const EYE: f64 = 2.9;

/// Straight lines given in the coordinates of head k.
fn headline(p: &[P2], k: usize) -> Vec<P2> {
    let turn = (k * 120) as f64;
    let a = (-(turn + 98.0)).to_radians();
    let (sin, cos) = (sin(a), cos(a));
    let centre = scale(K, on_circle(turn + 48.0, 34.0));
    p.iter()
        .map(|p| {
            let p = p.map(|v| v * 0.29 * K * SIZE[k]);
            add([dot(p, [cos, -sin]), dot(p, [sin, cos])], centre)
        })
        .collect()
}

fn mirror(p: &[P2]) -> Vec<P2> {
    p.iter().map(|p| [p[0], -p[1]]).collect()
}

/// A curved outline in the coordinates of head k.
fn headwise(p: &[P2], k: usize) -> Vec<P2> {
    quads(&headline(p, k))
}

/// Both halves of a symmetric outline.
fn whole(half: &[P2]) -> Vec<P2> {
    let mut out = half.to_vec();
    out.extend(mirror(half).iter().rev().skip(1));
    out
}

pub struct Map {
    pub half: f64,
    /// Height of the wood that is left in gaps of the outline too narrow for the big cutter.
    pub gap: Option<f64>,
    pub x: Vec<f64>,
    /// NaN is outside the part.
    pub z: Grid<f64>,
}

impl Map {
    fn new(half: f64) -> Self {
        let x = arange(-half, half + PX / 2.0, PX);
        let z = Grid::new(x.len(), f64::NAN);
        Map { half, gap: None, x, z }
    }

    pub fn part(&self) -> Mask {
        self.z.map(|z| !z.is_nan())
    }

    /// The levels below the top of the board, highest first.
    pub fn levels(&self) -> Vec<f64> {
        let mut out: Vec<f64> = vec![];
        for z in &self.z.v {
            if *z < 0.0 && !out.contains(z) {
                out.push(*z);
            }
        }
        out.sort_by(|a, b| b.total_cmp(a));
        out
    }

    fn inside(&self, p: &[P2]) -> Mask {
        let mut m = Grid::new(self.x.len(), false);
        for (y, row) in self.x.iter().zip(m.v.chunks_exact_mut(self.x.len())) {
            let mut xs: Vec<f64> = (0..p.len())
                .map(|i| (p[i], p[(i + 1) % p.len()]))
                .filter(|(a, b)| (a[1] > *y) != (b[1] > *y))
                .map(|(a, b)| a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]))
                .collect();
            xs.sort_by(f64::total_cmp);
            for (x, m) in self.x.iter().zip(row) {
                *m = xs.partition_point(|v| v < x) % 2 == 1;
            }
        }
        m
    }

    /// Later calls win; used from the lowest surface to the highest.
    pub fn put(&mut self, m: &Mask, z: f64) {
        self.z.put(m, z);
    }

    /// `f` of the distance from the centre.
    fn round<U>(&self, f: impl Fn(f64) -> U + Copy) -> Grid<U> {
        let v = self.x.iter().flat_map(|y| self.x.iter().map(move |x| f(hypot(*x, *y)))).collect();
        Grid { n: self.x.len(), v }
    }

    pub fn disc(&self, r: f64) -> Mask {
        self.round(|d| d < r)
    }
}

fn wings() -> Map {
    let mut m = Map::new(84.0);
    m.put(&m.disc(23.0 * K), 0.0);
    for k in 0..3 {
        m.put(&m.inside(&polar(&WING, (k * 120) as f64)), 0.0);
    }
    for k in 0..3 {
        for c in &CELLS {
            m.put(&m.inside(&polar(c, (k * 120) as f64)), -3.0);
        }
    }
    m
}

fn heads() -> Map {
    let mut m = Map::new(88.0);
    let both = |m: &Map, p: &[P2], k| m.inside(&headwise(p, k)).or(&m.inside(&headwise(&mirror(p), k)));
    for (k, face) in FACES.iter().enumerate() {
        for h in face.horns {
            m.put(&both(&m, h, k), -3.0);
        }
    }
    for (k, face) in FACES.iter().enumerate() {
        let neck = m.inside(&polar(&NECK, (k * 120) as f64));
        m.put(&neck.or(&m.inside(&headwise(&whole(&face.half_head), k))), -3.0);
    }
    for (k, face) in FACES.iter().enumerate() {
        m.put(&m.inside(&headwise(&whole(&face.half_plate), k)), 0.0);
    }
    for (k, h) in HORNS.iter().enumerate() {
        m.put(&both(&m, h, k).and(&m.part()), 0.0);
    }
    m.put(&m.disc(22.0 * K).and(&m.part().not()), -3.0);
    m.put(&m.part().fill_holes().and(&m.part().not()), -3.0);
    m.put(&m.disc(SEAT * K), 0.0);
    m.gap = Some(-3.0);
    m
}

fn core() -> Map {
    let mut m = Map::new(45.0);
    m.put(&m.inside(&flames(9, 17.0, 23.5, 0.95)), -6.0);
    m.put(&m.inside(&flames(6, 9.0, 18.0, 1.0)), -3.0);
    m.gap = Some(-9.0);
    m
}

fn ring(r: f64) -> Map {
    let mut m = Map::new(44.0);
    m.put(&m.inside(&lobes(r)), 0.0);
    m
}

fn nut_plate() -> Map {
    let mut m = Map::new(32.0);
    m.put(&m.disc(22.0), 0.0);
    m
}

/// A round cap in steps of 0.75 mm.
fn dome() -> Map {
    let (mut m, r) = (Map::new(24.0), 14.0);
    let s = (r * r + T * T) / (2.0 * T);
    m.z = m.round(|d| {
        let depth = s - (s * s - d * d).max(0.0).sqrt();
        let z = -(depth / 0.75 - 1e-6).ceil() * 0.75;
        if d < r { z.max(-T + 0.75) } else { f64::NAN }
    });
    m
}

/// All layers are lined up on an 8 mm rod while the glue dries.
pub const MID: f64 = 8.0;

pub struct Part {
    pub name: &'static str,
    pub map: Map,
    /// Where the centre lies on the board.
    pub at: P2,
    pub tabs: usize,
}

pub fn parts() -> Vec<Part> {
    let part = |name, mut map: Map, at, hole: f64, tabs| {
        if let Some(gap) = map.gap {
            map.put(&closed_gaps(&map), gap);
        }
        if hole > 0.0 {
            map.put(&map.disc(hole / 2.0), -T + SKIN);
        }
        Part { name, map, at, tabs }
    };
    vec![
        part("wings", wings(), [100.0, 100.0], MID, 5),
        part("dragon heads", heads(), [268.0, 100.0], MID, 5),
        part("fire core", core(), [62.0, 220.0], MID, 3),
        part("ring upper", ring(22.0), [150.0, 220.0], MID, 3),
        part("ring lower", ring(18.5), [230.0, 220.0], MID, 3),
        part("nut plate", nut_plate(), [300.0, 220.0], 14.0, 4),
        part("round tip", dome(), [360.0, 220.0], 0.0, 3),
    ]
}

/// The cells closer than r mm to a true one.
pub fn spread(mask: &Mask, r: f64) -> Mask {
    mask.not().distance(|d| d * PX < r)
}

/// Gaps in the outline that are too narrow for the big cutter: wood that a smaller one lowers instead.
fn closed_gaps(m: &Map) -> Mask {
    let part = m.part();
    let shut = spread(&part, R).distance(|d| d * PX > R);
    let gaps = shut.and(&part.not());
    if m.gap == Some(-3.0) { gaps.or(&part).fill_holes().and(&part.not()) } else { gaps.open(4) }
}

/// Engraved lines (points around the part's centre, depth below the surface there).
pub fn lines(name: &str) -> Vec<(Vec<P2>, f64)> {
    let mut out = vec![];
    if name != "dragon heads" {
        return out;
    }
    for k in 0..FACES.len() {
        let o = (k * 120) as f64;
        // Scales: rows of arcs across the neck.
        for a in (-30..17).step_by(9) {
            let mid = 28.5 + (a + 22) as f64 * 0.115;
            let odd = i32::div_euclid(a, 9).rem_euclid(2) == 1;
            let a = o + a as f64;
            for q in [-1.0, 0.0, 1.0] {
                let r = mid + q * 4.8 + if odd { 0.0 } else { 2.4 };
                out.push((polar_line(&[[a, r - 2.0], [a + 9.0, r], [a, r + 2.0]]), 1.4));
            }
        }
        let e = EYES[k];
        let middle = [(e[1][0] + e[2][0]) / 2.0, (e[1][1] + e[2][1]) / 2.0];
        for sign in [1.0, -1.0] {
            let turn = |p: &[P2]| headline(&p.iter().map(|p| [p[0], sign * p[1]]).collect::<Vec<_>>(), k);
            out.push((turn(&[e[0], e[1], e[2], e[0]]), EYE));
            out.push((turn(&[e[0], middle]), EYE));
            out.push((turn(&NOSE[k]), 2.2));
        }
        out.push((headline(&[[-6.0, 0.0], [6.0, 0.0]], k), LINE));
    }
    out
}

/// The highest value of a part of a grid, given by its middle cell (x, y) and how far it goes to each side.
pub fn highest(d: &Grid<f64>, x: usize, y: usize, far: usize) -> f64 {
    let span = |v: usize| v.saturating_sub(far)..(v + far + 1).min(d.n);
    max(span(y).flat_map(|y| d.row(y)[span(x)].iter().copied()))
}
