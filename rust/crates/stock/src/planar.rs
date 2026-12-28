//! Exact-outline remaining stock for level flat-endmill programs.
//!
//! Removed material at height z is the union of the sweep footprints whose floor is at or below z,
//! so the remainder is one 2D region per distinct floor. Footprints are capsules, annuli and annulus
//! sectors. Their arcs are tessellated with the area of every arc preserved exactly (see `arc`), so
//! the only error left is at the points where two different arcs cross. Volume uses a finer
//! tessellation than the displayed mesh.
use crate::input::{Sweep, Tool};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay::{Overlay, ShapeType};
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::i_float::int::point::IntPoint;
use i_triangle::int::unchecked::IntUncheckedTriangulatable;
use millroom_geom::{BoxStock, Mesh};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

type P = IntPoint<i32>;
type Contour = Vec<P>;
type Shape = Vec<Contour>;

/// Chord error of the tessellation used for volume, mm. Raised when the vertex budget is exceeded.
const FINE_TOL: f64 = 1e-5;
/// Chord error of the displayed mesh, mm.
const MESH_TOL: f64 = 0.004;
/// Total tessellated vertices allowed for the volume pass, and the vertices unioned per call.
const FINE_BUDGET: usize = 20_000_000;
const FINE_CHUNK: usize = 150_000;
/// Vertices up to which the default chord error holds. Above it the chord error grows, never
/// beyond FINE_TOL_MAX, to keep a 2 core guest responsive.
const FINE_TARGET: usize = 1_200_000;
const FINE_TOL_MAX: f64 = 1e-4;
/// Strips of the stock for the volume pass. Fixed, so the result does not depend on the core count.
const BANDS: usize = 8;
const MESH_BUDGET: usize = 800_000;

pub struct Planar {
    pub mesh: Mesh,
    pub initial: f64,
    pub remaining: f64,
    pub sweeps: usize,
    pub levels: usize,
    pub fine_tol: f64,
    pub mesh_tol: f64,
}

impl Planar {
    pub fn limitations(&self) -> Vec<String> {
        vec![
            format!(
                "Planar method: exact outlines of level flat-endmill moves, one 2D region per distinct floor ({} floors, {} sweeps after fusing collinear scan steps).",
                self.levels, self.sweeps
            ),
            format!(
                "Volume is integrated from outline arcs tessellated to a {:.1e} mm chord error with the area of every arc preserved. Against analytic volumes the relative error measured at most about 6e-3 times that chord error. The displayed mesh uses {} mm chords, so its own volume (meshVolume) differs slightly.",
                self.fine_tol, self.mesh_tol
            ),
            "Flat endmill only. Tapered, ball and chamfer tools are not modelled.".to_string(),
        ]
    }
}

struct Lattice {
    scale: f64,
}

impl Lattice {
    fn p(&self, v: [f64; 2]) -> P {
        IntPoint::new(
            (v[0] * self.scale).round() as i32,
            (v[1] * self.scale).round() as i32,
        )
    }
}

fn arcs_for(r: f64, span: f64, tol: f64, min_n: usize) -> usize {
    let t = (1.0 - tol / r).clamp(-1.0, 1.0);
    let theta = (2.0 * t.acos()).max(1e-3);
    ((span / theta).ceil() as usize).max(min_n)
}

/// Points of an arc of `n` chords with exact end points whose polygon area (fan from the centre)
/// equals the true sector area. Interior vertices sit slightly outside the circle, so the
/// chord error alternates in sign instead of always cutting inside.
fn arc(c: [f64; 2], r: f64, a0: f64, span: f64, n: usize, out: &mut Vec<[f64; 2]>) {
    let th = span / n as f64;
    let ri = if n < 2 {
        r
    } else {
        let k = n as f64 * th / th.sin();
        let m = (n - 2) as f64;
        if m == 0.0 {
            r * k / 2.0
        } else {
            r * (-1.0 + (1.0 + m * k).sqrt()) / m
        }
    };
    for i in 0..=n {
        let a = a0 + th * i as f64;
        let rad = if i == 0 || i == n { r } else { ri };
        out.push([c[0] + rad * a.cos(), c[1] + rad * a.sin()]);
    }
}

/// Closed circle of `n` chords with the exact area of the disc.
fn circle(c: [f64; 2], r: f64, n: usize, out: &mut Vec<[f64; 2]>) {
    let th = TAU / n as f64;
    let rr = r * (th / th.sin()).sqrt();
    for i in 0..n {
        let a = th * i as f64;
        out.push([c[0] + rr * a.cos(), c[1] + rr * a.sin()]);
    }
}

type Poly = Vec<[f64; 2]>;

fn sweep_polys(s: &Sweep, r: f64, tol: f64) -> Vec<Poly> {
    let c = [s.x, s.y];
    let len = s.dx.hypot(s.dy);
    let mut out = Vec::new();
    if s.ring == 0.0 && s.arc.is_none() {
        if len < 1e-12 {
            let mut p = Vec::new();
            circle(c, r, arcs_for(r, TAU, tol, 8), &mut p);
            out.push(p);
        } else {
            let phi = s.dy.atan2(s.dx);
            let n = arcs_for(r, PI, tol, 4);
            let mut p = Vec::new();
            arc([s.x + s.dx, s.y + s.dy], r, phi - PI / 2.0, PI, n, &mut p);
            arc(c, r, phi + PI / 2.0, PI, n, &mut p);
            out.push(p);
        }
        return out;
    }
    let ro = s.ring + r;
    let ri = s.ring - r;
    match s.arc {
        None => {
            let mut p = Vec::new();
            circle(c, ro, arcs_for(ro, TAU, tol, 8), &mut p);
            out.push(p);
            if ri > 1e-6 {
                let mut q = Vec::new();
                circle(c, ri, arcs_for(ri, TAU, tol, 8), &mut q);
                q.reverse();
                out.push(q);
            }
        }
        Some((first, span)) => {
            let (a0, sp) = (first.to_radians(), span.to_radians());
            let mut p = Vec::new();
            arc(c, ro, a0, sp, arcs_for(ro, sp, tol, 2), &mut p);
            if ri > 1e-6 {
                let mut q = Vec::new();
                arc(c, ri, a0, sp, arcs_for(ri, sp, tol, 2), &mut q);
                q.reverse();
                p.extend(q);
            } else {
                p.push(c);
            }
            out.push(p);
        }
    }
    out
}

fn estimate(sweeps: &[Sweep], r: f64, tol: f64) -> usize {
    sweeps
        .iter()
        .map(|s| {
            let ro = s.ring + r;
            let ri = s.ring - r;
            let n = |rad: f64, span: f64| arcs_for(rad, span, tol, 4);
            match (s.ring == 0.0 && s.arc.is_none(), s.arc) {
                (true, _) => 2 * n(r, PI) + 2,
                (_, None) => n(ro, TAU) + if ri > 1e-6 { n(ri, TAU) } else { 0 },
                (_, Some((_, sp))) => {
                    let sp = sp.to_radians();
                    n(ro, sp) + if ri > 1e-6 { n(ri, sp) } else { 1 } + 2
                }
            }
        })
        .sum()
}

fn boolean(subj: &[Contour], clip: &[Contour], rule: OverlayRule) -> Vec<Shape> {
    let cap = subj.iter().chain(clip).map(Vec::len).sum();
    let mut o = Overlay::<i32>::new(cap);
    for c in subj {
        o.add_contour(c, ShapeType::Subject);
    }
    for c in clip {
        o.add_contour(c, ShapeType::Clip);
    }
    o.overlay(rule, FillRule::NonZero)
}

fn area2(c: &Contour) -> i128 {
    let mut s = 0i128;
    for i in 0..c.len() {
        let (a, b) = (c[i], c[(i + 1) % c.len()]);
        s += a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128;
    }
    s
}

fn contours(shapes: &[Shape]) -> Vec<Contour> {
    shapes.iter().flatten().cloned().collect()
}

struct LevelSet {
    floor: f64,
    sweeps: Vec<Sweep>,
}

fn levels(sweeps: &[Sweep], z0: f64) -> Vec<LevelSet> {
    let mut map: BTreeMap<i64, LevelSet> = BTreeMap::new();
    for s in sweeps {
        let floor = s.floor.max(z0);
        let e = map.entry((floor * 1e9).round() as i64).or_insert(LevelSet {
            floor,
            sweeps: Vec::new(),
        });
        e.sweeps.push(*s);
    }
    map.into_values().collect()
}

fn lattice_rect(lat: &Lattice, st: &BoxStock) -> Contour {
    vec![
        lat.p([st.min[0], st.min[1]]),
        lat.p([st.max[0], st.min[1]]),
        lat.p([st.max[0], st.max[1]]),
        lat.p([st.min[0], st.max[1]]),
    ]
}

fn level_contours(set: &LevelSet, lat: &Lattice, r: f64, tol: f64) -> Vec<Contour> {
    let mut out = Vec::new();
    for s in &set.sweeps {
        for poly in sweep_polys(s, r, tol) {
            out.push(poly.iter().map(|p| lat.p(*p)).collect());
        }
    }
    out
}

/// Y extent of a sweep footprint in mm.
fn y_extent(s: &Sweep, r: f64) -> (f64, f64) {
    let reach = s.ring + r;
    if s.ring == 0.0 && s.arc.is_none() {
        (s.y.min(s.y + s.dy) - r, s.y.max(s.y + s.dy) + r)
    } else {
        (s.y - reach, s.y + reach)
    }
}

/// Removed volume from the union footprint per level. The stock is cut into BANDS strips of equal
/// height whose areas simply add, so strips run on separate threads and the sum is the same for any
/// thread count. Sweeps are unioned in chunks, so memory follows the union boundary and not the
/// sum of all tessellated sweeps.
fn fine_volume(
    levels: &[LevelSet],
    lat: &Lattice,
    st: &BoxStock,
    r: f64,
    tol: f64,
    threads: usize,
) -> f64 {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let band_h = (st.max[1] - st.min[1]) / BANDS as f64;
    let parts: Vec<std::sync::Mutex<f64>> =
        (0..BANDS).map(|_| std::sync::Mutex::new(0.0)).collect();
    std::thread::scope(|sc| {
        for _ in 0..threads.clamp(1, BANDS) {
            sc.spawn(|| loop {
                let band = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if band >= BANDS {
                    break;
                }
                let (y0, y1) = (
                    st.min[1] + band_h * band as f64,
                    st.min[1] + band_h * (band + 1) as f64,
                );
                let (y0, y1) = (
                    if band == 0 { st.min[1] } else { y0 },
                    if band == BANDS - 1 { st.max[1] } else { y1 },
                );
                let v = band_volume(levels, lat, st, [y0, y1], r, tol);
                *parts[band].lock().expect("band lock") = v;
            });
        }
    });
    parts.iter().map(|m| *m.lock().expect("band lock")).sum()
}

fn band_volume(
    levels: &[LevelSet],
    lat: &Lattice,
    st: &BoxStock,
    y: [f64; 2],
    r: f64,
    tol: f64,
) -> f64 {
    let rect = vec![vec![
        lat.p([st.min[0], y[0]]),
        lat.p([st.max[0], y[0]]),
        lat.p([st.max[0], y[1]]),
        lat.p([st.min[0], y[1]]),
    ]];
    let mut acc: Vec<Contour> = Vec::new();
    let mut removed = 0.0;
    for (i, set) in levels.iter().enumerate() {
        let inside: Vec<Sweep> = set
            .sweeps
            .iter()
            .filter(|s| {
                let (lo, hi) = y_extent(s, r);
                hi >= y[0] - 1e-6 && lo <= y[1] + 1e-6
            })
            .copied()
            .collect();
        if !inside.is_empty() {
            let per = (estimate(&inside, r, tol) / inside.len()).max(1);
            let chunk = (FINE_CHUNK / per).max(1);
            for part in inside.chunks(chunk) {
                let mut subj = std::mem::take(&mut acc);
                subj.extend(level_contours(
                    &LevelSet {
                        floor: set.floor,
                        sweeps: part.to_vec(),
                    },
                    lat,
                    r,
                    tol,
                ));
                acc = contours(&boolean(&subj, &rect, OverlayRule::Intersect));
            }
        }
        let top = levels.get(i + 1).map_or(st.max[2], |n| n.floor);
        removed += contour_area(&acc, lat.scale) * (top - set.floor);
    }
    removed
}

fn contour_area(c: &[Contour], scale: f64) -> f64 {
    let t: i128 = c.iter().map(area2).sum();
    t as f64 / 2.0 / (scale * scale)
}

struct Faces {
    /// Material region per layer.
    layers: Vec<Vec<Shape>>,
    /// Up-facing floor between layer i-1 and layer i (index 0 unused).
    floors: Vec<Vec<Shape>>,
}

fn mesh_regions(levels: &[LevelSet], lat: &Lattice, st: &BoxStock, r: f64, tol: f64) -> Faces {
    let mut layers = vec![vec![vec![lattice_rect(lat, st)]]];
    let mut floors = vec![Vec::new()];
    for set in levels {
        let cut = level_contours(set, lat, r, tol);
        let prev = contours(layers.last().unwrap());
        floors.push(boolean(&prev, &cut, OverlayRule::Intersect));
        layers.push(boolean(&prev, &cut, OverlayRule::Difference));
    }
    Faces { layers, floors }
}

struct Grid {
    cell: i64,
    map: HashMap<(i64, i64), Vec<P>>,
}

impl Grid {
    fn new(cell: i64) -> Self {
        Grid {
            cell,
            map: HashMap::new(),
        }
    }
    fn key(&self, p: P) -> (i64, i64) {
        (
            (p.x as i64).div_euclid(self.cell),
            (p.y as i64).div_euclid(self.cell),
        )
    }
    fn insert(&mut self, p: P) {
        let k = self.key(p);
        let e = self.map.entry(k).or_default();
        if !e.contains(&p) {
            e.push(p);
        }
    }
}

/// Known vertices that lie on the open edge a-b (within `tol` lattice units), ordered from a to b.
/// Faces that share a stretch of boundary must share its vertices, so every face edge is split at
/// these points. Slop of a lattice unit (1e-6 mm) is the price of the integer snapping.
fn inner_points(a: P, b: P, grid: &Grid, tol: i128) -> Vec<P> {
    let t = tol as i64;
    let (abx, aby) = (
        (b.x as i64 - a.x as i64) as i128,
        (b.y as i64 - a.y as i64) as i128,
    );
    let len2 = abx * abx + aby * aby;
    if len2 == 0 {
        return Vec::new();
    }
    let (x0, x1) = (a.x.min(b.x) as i64 - t, a.x.max(b.x) as i64 + t);
    let (y0, y1) = (a.y.min(b.y) as i64 - t, a.y.max(b.y) as i64 + t);
    let (cx0, cx1) = (x0.div_euclid(grid.cell), x1.div_euclid(grid.cell));
    let (cy0, cy1) = (y0.div_euclid(grid.cell), y1.div_euclid(grid.cell));
    let mut found: Vec<(i128, P)> = Vec::new();
    let mut test = |p: P| {
        let (px, py) = (p.x as i64, p.y as i64);
        if px < x0 || px > x1 || py < y0 || py > y1 {
            return;
        }
        let (apx, apy) = ((px - a.x as i64) as i128, (py - a.y as i64) as i128);
        let dot = apx * abx + apy * aby;
        if dot <= 0 || dot >= len2 {
            return;
        }
        let cross = abx * apy - aby * apx;
        if cross * cross <= tol * tol * len2 {
            found.push((dot, p));
        }
    };
    if (cx1 - cx0 + 1) * (cy1 - cy0 + 1) <= 64 {
        for cx in cx0..=cx1 {
            for cy in cy0..=cy1 {
                if let Some(list) = grid.map.get(&(cx, cy)) {
                    list.iter().for_each(|p| test(*p));
                }
            }
        }
    } else {
        // Long edge: walk the cells it crosses.
        let len = (len2 as f64).sqrt();
        let samples = (len / (grid.cell as f64 / 2.0)).ceil() as usize + 1;
        let mut seen = std::collections::HashSet::new();
        for s in 0..=samples {
            let f = s as f64 / samples as f64;
            let qx = (a.x as f64 + (b.x as f64 - a.x as f64) * f) as i64;
            let qy = (a.y as f64 + (b.y as f64 - a.y as f64) * f) as i64;
            let (cx, cy) = (qx.div_euclid(grid.cell), qy.div_euclid(grid.cell));
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if seen.insert((cx + dx, cy + dy)) {
                        if let Some(list) = grid.map.get(&(cx + dx, cy + dy)) {
                            list.iter().for_each(|p| test(*p));
                        }
                    }
                }
            }
        }
    }
    found.sort_unstable_by_key(|(d, p)| (*d, p.x, p.y));
    found.dedup_by_key(|(_, p)| *p);
    found.into_iter().map(|(_, p)| p).collect()
}

fn key(p: P) -> (i32, i32) {
    (p.x, p.y)
}

struct Builder<'a> {
    scale: f64,
    zs: Vec<f64>,
    ids: HashMap<(i32, i32, u32), u32>,
    pos: Vec<f64>,
    idx: Vec<u32>,
    grid: &'a Grid,
    tol: i128,
    /// Points on an edge, stored from its smaller end to its larger end.
    memo: HashMap<(P, P), Vec<P>>,
}

impl Builder<'_> {
    fn v(&mut self, p: P, z: usize) -> u32 {
        // Equal heights share one level, so a floor that sits on the stock bottom welds to it.
        let z = self.zs.iter().position(|h| *h == self.zs[z]).unwrap_or(z);
        let (scale, zs, pos) = (self.scale, &self.zs, &mut self.pos);
        *self.ids.entry((p.x, p.y, z as u32)).or_insert_with(|| {
            let id = (pos.len() / 3) as u32;
            pos.extend([p.x as f64 / scale, p.y as f64 / scale, zs[z]]);
            id
        })
    }
    fn tri(&mut self, a: u32, b: u32, c: u32, up: bool) {
        if up {
            self.idx.extend([a, b, c]);
        } else {
            self.idx.extend([a, c, b]);
        }
    }
    /// Vertices strictly between a and b, in walking order from a.
    fn between(&mut self, a: P, b: P) -> Vec<P> {
        let flip = key(a) > key(b);
        let k = if flip { (b, a) } else { (a, b) };
        let (grid, tol) = (self.grid, self.tol);
        let list = self
            .memo
            .entry(k)
            .or_insert_with(|| inner_points(k.0, k.1, grid, tol));
        let mut out = list.clone();
        if flip {
            out.reverse();
        }
        out
    }
    fn walls(&mut self, shapes: &[Shape], zlo: usize, zhi: usize) {
        for ring in shapes.iter().flatten() {
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let mut chain = vec![a];
                chain.extend(self.between(a, b));
                chain.push(b);
                for w in chain.windows(2) {
                    let (al, bl) = (self.v(w[0], zlo), self.v(w[1], zlo));
                    let (ah, bh) = (self.v(w[0], zhi), self.v(w[1], zhi));
                    self.tri(al, bl, bh, true);
                    self.tri(al, bh, ah, true);
                }
            }
        }
    }
    /// Triangulate flat faces. Triangle sides that lie on the outline are split at the shared vertices.
    fn cap(&mut self, shapes: &[Shape], z: usize, up: bool) {
        for shape in shapes {
            let outline: std::collections::HashSet<(P, P)> = shape
                .iter()
                .flat_map(|ring| {
                    (0..ring.len()).map(move |i| {
                        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                        if key(a) < key(b) {
                            (a, b)
                        } else {
                            (b, a)
                        }
                    })
                })
                .collect();
            let raw = shape.uncheck_triangulate();
            let pts: Vec<P> = raw.points().to_vec();
            for t in raw.triangle_indices::<u32>().as_chunks::<3>().0 {
                let tri = [pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]];
                let cross = (tri[1].x as i128 - tri[0].x as i128)
                    * (tri[2].y as i128 - tri[0].y as i128)
                    - (tri[1].y as i128 - tri[0].y as i128) * (tri[2].x as i128 - tri[0].x as i128);
                // Work counter-clockwise, flip once more when the face points down.
                let tri = if cross >= 0 {
                    tri
                } else {
                    [tri[0], tri[2], tri[1]]
                };
                let mut work = vec![tri];
                for e in 0..3 {
                    let (u, v) = (tri[e], tri[(e + 1) % 3]);
                    let ordered = if key(u) < key(v) { (u, v) } else { (v, u) };
                    if !outline.contains(&ordered) {
                        continue;
                    }
                    let inner = self.between(u, v);
                    if inner.is_empty() {
                        continue;
                    }
                    let at = work
                        .iter()
                        .position(|w| (0..3).any(|i| w[i] == u && w[(i + 1) % 3] == v))
                        .expect("an unsplit side stays in exactly one triangle");
                    let w = work.swap_remove(at);
                    let i = (0..3)
                        .find(|i| w[*i] == u && w[(i + 1) % 3] == v)
                        .expect("found above");
                    let apex = w[(i + 2) % 3];
                    let mut chain = vec![u];
                    chain.extend(inner);
                    chain.push(v);
                    work.extend(chain.windows(2).map(|c| [c[0], c[1], apex]));
                }
                for w in work {
                    let (i, j, k) = (self.v(w[0], z), self.v(w[1], z), self.v(w[2], z));
                    self.tri(i, j, k, up);
                }
            }
        }
    }
}

/// Build the mesh. Err when the repaired boundary does not close.
fn build_mesh(faces: Faces, floors: &[f64], st: &BoxStock, lat: &Lattice) -> Result<Mesh, String> {
    let Faces {
        layers,
        floors: ups,
    } = faces;
    let k = layers.len() - 1;
    // Heights: index 0 = stock bottom, 1..=k floors, k+1 = stock top.
    let mut zs = vec![st.min[2]];
    zs.extend(floors.iter().copied());
    zs.push(st.max[2]);
    // Gather all vertices.
    let cell = (lat.scale / 4.0).max(1.0) as i64;
    let mut grid = Grid::new(cell);
    for shapes in layers.iter().chain(ups.iter()) {
        for ring in shapes.iter().flatten() {
            for p in ring {
                grid.insert(*p);
            }
        }
    }
    crate::mark("grid built");
    let mut b = Builder {
        scale: lat.scale,
        zs,
        ids: HashMap::new(),
        pos: Vec::new(),
        idx: Vec::new(),
        grid: &grid,
        tol: 2,
        memo: HashMap::new(),
    };
    // Layer 0 has no thickness when the first floor is the stock bottom.
    let first = if floors.first().is_some_and(|f| *f <= st.min[2]) {
        1
    } else {
        0
    };
    for (m, shapes) in layers.iter().enumerate().skip(first) {
        b.walls(shapes, m, m + 1);
    }
    crate::mark("walls");
    b.cap(&layers[first], 0, false);
    for (m, shapes) in ups.iter().enumerate().skip(first + 1) {
        b.cap(shapes, m, true);
    }
    b.cap(&layers[k], k + 1, true);
    let mesh = Mesh {
        positions: b.pos,
        indices: b.idx,
    };
    if !mesh.is_closed() {
        if std::env::var("MILLROOM_DEBUG").is_ok() {
            let mut e: HashMap<(u32, u32), i64> = HashMap::new();
            for t in mesh.indices.as_chunks::<3>().0 {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    *e.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
                }
            }
            let bad: Vec<_> = e.iter().filter(|(_, n)| **n != 0).collect();
            eprintln!("unmatched {} of {}", bad.len(), e.len());
            for ((a, b), n) in bad.iter().take(12) {
                let pa = &mesh.positions[*a as usize * 3..*a as usize * 3 + 3];
                let pb = &mesh.positions[*b as usize * 3..*b as usize * 3 + 3];
                eprintln!("{n} {:?} -> {:?}", pa, pb);
            }
        }
        return Err("planar mesh did not close after boundary repair".into());
    }
    Ok(mesh)
}

/// Fuse consecutive collinear capsules at one floor (a raster scan line) into one capsule. The union of
/// two capsules that touch end to start on a common line is exactly the capsule over their extreme
/// points, so this changes no area. It turns 0.25 mm steps into one sweep per scan line.
pub fn merge_runs(sweeps: &[Sweep]) -> Vec<Sweep> {
    let mut out: Vec<Sweep> = Vec::with_capacity(sweeps.len());
    // Current capsule, its unit direction and the actual last tool position.
    let mut state: Option<([f64; 2], [f64; 2])> = None;
    for s in sweeps {
        let plain = s.ring == 0.0 && s.arc.is_none();
        let len = s.dx.hypot(s.dy);
        if let (true, true, Some((u, last))) = (plain, len > 1e-9, state) {
            let cur = out.last_mut().expect("state implies a capsule");
            let touching = (s.x - last[0]).hypot(s.y - last[1]) <= 1e-9;
            let (rx, ry) = (s.x + s.dx - cur.x, s.y + s.dy - cur.y);
            let off = u[0] * ry - u[1] * rx;
            if touching && s.floor == cur.floor && off.abs() <= 1e-8 {
                let t_end = rx * u[0] + ry * u[1];
                let t_b = cur.dx * u[0] + cur.dy * u[1];
                let (lo, hi) = (t_b.min(t_end).min(0.0), t_b.max(t_end).max(0.0));
                let (x0, y0) = (cur.x, cur.y);
                cur.x = x0 + u[0] * lo;
                cur.y = y0 + u[1] * lo;
                cur.dx = u[0] * (hi - lo);
                cur.dy = u[1] * (hi - lo);
                state = Some((u, [s.x + s.dx, s.y + s.dy]));
                continue;
            }
        }
        out.push(*s);
        state = if plain && len > 1e-9 {
            Some(([s.dx / len, s.dy / len], [s.x + s.dx, s.y + s.dy]))
        } else {
            None
        };
    }
    out
}

/// None when the program exceeds the planar budget (the caller falls through to the next method).
pub fn simulate(
    st: &BoxStock,
    tool: &Tool,
    sweeps: &[Sweep],
    tol: Option<f64>,
    threads: usize,
) -> Result<Option<Planar>, String> {
    let r = tool.radius;
    let z0 = st.min[2];
    let merged = merge_runs(sweeps);
    let sweeps = &merged[..];
    let mut extent = st.min[0]
        .abs()
        .max(st.max[0].abs())
        .max(st.min[1].abs())
        .max(st.max[1].abs());
    for s in sweeps {
        let reach = s.ring + r;
        extent = extent
            .max((s.x.abs() + reach).min(1e12))
            .max((s.y.abs() + reach).min(1e12))
            .max((s.x + s.dx).abs() + r)
            .max((s.y + s.dy).abs() + r);
    }
    let bits = (29.0 - (extent.max(1.0)).log2().ceil()).floor();
    if bits < 8.0 {
        return Ok(None);
    }
    let lat = Lattice {
        scale: 2f64.powf(bits.min(20.0)),
    };
    let lv = levels(sweeps, z0);
    let mut fine_tol = tol.unwrap_or(FINE_TOL);
    if tol.is_none() {
        while fine_tol < FINE_TOL_MAX && estimate(sweeps, r, fine_tol) > FINE_TARGET {
            fine_tol *= 1.5;
        }
        fine_tol = fine_tol.min(FINE_TOL_MAX);
    }
    while estimate(sweeps, r, fine_tol) > FINE_BUDGET {
        fine_tol *= 2.0;
        if fine_tol > 0.05 {
            return Ok(None);
        }
    }
    if estimate(sweeps, r, MESH_TOL) * 2 > MESH_BUDGET {
        return Ok(None);
    }
    crate::mark("planar start");
    let floors: Vec<f64> = lv.iter().map(|l| l.floor).collect();
    let (removed, mesh) = std::thread::scope(|sc| {
        let fine = sc.spawn(|| {
            let v = fine_volume(&lv, &lat, st, r, fine_tol, threads);
            crate::mark("fine volume");
            v
        });
        let regions = mesh_regions(&lv, &lat, st, r, MESH_TOL);
        crate::mark("mesh regions");
        let mesh = build_mesh(regions, &floors, st, &lat);
        crate::mark("mesh built");
        (
            fine.join()
                .map_err(|_| "planar volume thread failed".to_string()),
            mesh,
        )
    });
    crate::mark("planar done");
    let removed = removed?;
    // A display mesh that cannot be closed (a rare snapping failure) hands the job to the grid
    // method, which is labelled approximate. The planar volume is never shown with a broken mesh.
    let Ok(mesh) = mesh else {
        return Ok(None);
    };
    let initial = (st.max[0] - st.min[0]) * (st.max[1] - st.min[1]) * (st.max[2] - z0);
    Ok(Some(Planar {
        mesh,
        initial,
        remaining: initial - removed,
        sweeps: sweeps.len(),
        levels: lv.len(),
        fine_tol,
        mesh_tol: MESH_TOL,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area_f(p: &Poly) -> f64 {
        (0..p.len())
            .map(|i| {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            / 2.0
    }

    fn sweep(
        x: f64,
        y: f64,
        floor: f64,
        dx: f64,
        dy: f64,
        ring: f64,
        arc: Option<(f64, f64)>,
    ) -> Sweep {
        Sweep {
            x,
            y,
            floor,
            dx,
            dy,
            ring,
            arc,
        }
    }

    fn tool(d: f64) -> Tool {
        Tool {
            diameter: d,
            radius: d / 2.0,
            flute: 30.0,
        }
    }

    fn plate(w: f64, h: f64, t: f64) -> BoxStock {
        BoxStock {
            min: [0.0, 0.0, -t],
            max: [w, h, 0.0],
        }
    }

    #[test]
    fn arc_areas_are_exact_at_any_tolerance() {
        for tol in [1e-2, 1e-3, 1e-5] {
            let r = 3.0;
            let disc = &sweep_polys(&sweep(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, None), r, tol)[0];
            assert!((area_f(disc) - PI * r * r).abs() < 1e-9, "disc {tol}");
            let cap = &sweep_polys(&sweep(0.0, 0.0, 0.0, 7.0, 4.0, 0.0, None), r, tol)[0];
            let want = 2.0 * r * 7.0f64.hypot(4.0) + PI * r * r;
            assert!((area_f(cap) - want).abs() < 1e-9, "capsule {tol}");
            let sector = &sweep_polys(
                &sweep(1.0, 2.0, 0.0, 0.0, 0.0, 10.0, Some((30.0, 100.0))),
                r,
                tol,
            )[0];
            let want = 0.5 * 100f64.to_radians() * (13.0f64.powi(2) - 7.0f64.powi(2));
            assert!((area_f(sector) - want).abs() < 1e-9, "sector {tol}");
            let pie = &sweep_polys(
                &sweep(0.0, 0.0, 0.0, 0.0, 0.0, 2.0, Some((0.0, 90.0))),
                r,
                tol,
            )[0];
            let want = 0.5 * FRAC_PI_2_F * 25.0;
            assert!((area_f(pie) - want).abs() < 1e-9, "pie {tol}");
        }
    }

    const FRAC_PI_2_F: f64 = std::f64::consts::FRAC_PI_2;

    #[test]
    fn collinear_steps_fuse_without_changing_the_footprint() {
        let steps: Vec<Sweep> = (0..40)
            .map(|i| sweep(i as f64 * 0.25, 5.0, -1.0, 0.25, 0.0, 0.0, None))
            .collect();
        let merged = merge_runs(&steps);
        assert_eq!(merged.len(), 1);
        assert!((merged[0].dx - 10.0).abs() < 1e-9 && merged[0].x.abs() < 1e-9);
        // A reversal keeps the extremes of both legs.
        let back = [
            sweep(0.0, 0.0, -1.0, 10.0, 0.0, 0.0, None),
            sweep(10.0, 0.0, -1.0, -4.0, 0.0, 0.0, None),
        ];
        let merged = merge_runs(&back);
        assert_eq!(merged.len(), 1);
        assert!(merged[0].x.abs() < 1e-9 && (merged[0].dx - 10.0).abs() < 1e-9);
        // Other floors, kinks and gaps stay separate.
        let split = [
            sweep(0.0, 0.0, -1.0, 5.0, 0.0, 0.0, None),
            sweep(5.0, 0.0, -2.0, 5.0, 0.0, 0.0, None),
            sweep(10.0, 0.0, -2.0, 0.0, 5.0, 0.0, None),
            sweep(11.0, 5.0, -2.0, 0.0, 5.0, 0.0, None),
        ];
        assert_eq!(merge_runs(&split).len(), 4);
    }

    fn check(p: &Planar, removed: f64, thickness_volume: f64) {
        assert!(p.mesh.is_closed(), "mesh must be closed");
        assert!(p.mesh.volume() > 0.0, "outward winding");
        assert!(
            ((p.initial - p.remaining) - removed).abs() <= 1e-7 * removed,
            "{} vs {}",
            p.initial - p.remaining,
            removed
        );
        assert!((p.mesh.volume() - p.remaining).abs() <= 1e-4 * thickness_volume);
    }

    #[test]
    fn slot_volume_is_exact_and_mesh_closes() {
        let st = plate(40.0, 30.0, 12.0);
        let r = 3.0;
        let s = [sweep(10.0, 15.0, -2.0, 20.0, 0.0, 0.0, None)];
        let p = simulate(&st, &tool(6.0), &s, None, 2).unwrap().unwrap();
        check(&p, (20.0 * 2.0 * r + PI * r * r) * 2.0, 40.0 * 30.0 * 12.0);
    }

    #[test]
    fn island_and_through_cut() {
        // A ring cut through the plate leaves a free island of 4 mm radius.
        let st = plate(60.0, 60.0, 5.0);
        let s = [sweep(30.0, 30.0, -5.0, 0.0, 0.0, 7.0, None)];
        let p = simulate(&st, &tool(6.0), &s, None, 2).unwrap().unwrap();
        check(
            &p,
            PI * (10.0f64.powi(2) - 4.0f64.powi(2)) * 5.0,
            60.0 * 60.0 * 5.0,
        );
        // Floor below the stock bottom behaves like a through cut.
        let s = [sweep(30.0, 30.0, -9.0, 0.0, 0.0, 7.0, None)];
        let q = simulate(&st, &tool(6.0), &s, None, 2).unwrap().unwrap();
        assert!((q.remaining - p.remaining).abs() < 1e-6);
    }

    #[test]
    fn stacked_floors_and_arc_sector() {
        let st = plate(60.0, 60.0, 8.0);
        let s = [
            sweep(10.0, 30.0, -2.0, 40.0, 0.0, 0.0, None),
            sweep(30.0, 30.0, -6.0, 0.0, 0.0, 0.0, None),
            // A quarter ring with end discs, as `arc_sweeps` produces for a 90 degree G2/G3.
            sweep(30.0, 30.0, -3.0, 0.0, 0.0, 15.0, Some((0.0, 90.0))),
            sweep(45.0, 30.0, -3.0, 0.0, 0.0, 0.0, None),
            sweep(30.0, 45.0, -3.0, 0.0, 0.0, 0.0, None),
        ];
        let p = simulate(&st, &tool(6.0), &s, None, 2).unwrap().unwrap();
        assert!(p.mesh.is_closed() && p.mesh.volume() > 0.0);
        assert_eq!(p.levels, 3);
        let fine = simulate(&st, &tool(6.0), &s, Some(1e-6), 2)
            .unwrap()
            .unwrap();
        assert!((p.remaining - fine.remaining).abs() < 1e-6 * p.initial);
    }

    #[test]
    fn deterministic_for_any_thread_count() {
        let st = plate(60.0, 40.0, 6.0);
        let s: Vec<Sweep> = (0..12)
            .map(|i| {
                sweep(
                    5.0 + i as f64 * 0.5,
                    5.0 + i as f64 * 2.5,
                    -1.5 - (i % 3) as f64,
                    30.0,
                    0.7,
                    0.0,
                    None,
                )
            })
            .collect();
        let a = simulate(&st, &tool(6.0), &s, None, 1).unwrap().unwrap();
        let b = simulate(&st, &tool(6.0), &s, None, 8).unwrap().unwrap();
        assert_eq!(a.mesh, b.mesh);
        assert_eq!(a.remaining.to_bits(), b.remaining.to_bits());
    }

    #[test]
    fn huge_or_degenerate_input_falls_through() {
        let st = plate(60.0, 40.0, 6.0);
        let far = [sweep(1e15, 0.0, -1.0, 1.0, 0.0, 0.0, None)];
        assert!(simulate(&st, &tool(6.0), &far, None, 1).unwrap().is_none());
        let none: [Sweep; 0] = [];
        let p = simulate(&st, &tool(6.0), &none, None, 1).unwrap().unwrap();
        assert!(p.mesh.is_closed() && (p.remaining - p.initial).abs() < 1e-9);
    }
}
