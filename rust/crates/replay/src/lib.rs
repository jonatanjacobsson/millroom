//! Progressive radial surface for dense rotary programs.
//!
//! The stock is a cylinder about the X axis. The surface keeps one radius per ray, at `nx`
//! X nodes by `na` stock angles, and the viewer plays it by moving rays inward.
//!
//! # Exactness
//!
//! Each feed move is cut into pieces whose rotary angle changes by at most one step (none
//! for a move at fixed A, so one piece). Within a piece the cutter moves in a straight line
//! in the machine frame and the ray is fixed, so the first entry of the ray into the swept
//! cutter is found in closed form (see [`sweep`]). It never misses a ray the cutter touches,
//! whatever its width or speed. The piece is posed at the middle of its rotary interval, so
//! the cutter is wrong, in stock coordinates, by at most `rho * step / 2` at distance `rho`
//! from the axis.
//!
//! The step of a move is `2 eps / reach`, where `reach` is the distance of the farthest
//! point of the cutter's bottom face from the axis. The surface the bottom face makes is
//! then within `eps` of the true one ([`Info::pose_error_mm`]); `eps` is 7.5 % of the finer
//! grid pitch, 0.03 mm on the default grid. The flank of the unlimited cutter column, which
//! cuts rays that pass beside the bottom face, reaches the full stock radius and is only
//! within `R * step / 2` ([`Info::flank_error_mm`]). If the piece budget would be exceeded
//! all steps grow together and `pose_error_mm` with them.
//!
//! Pieces are skipped without solving when a lower bound on the entry radius, from the
//! bottom plane or from the lowest flank edge of the footprint box, is not below the radius
//! the ray already has. This drops no cut: [`simulate_unpruned`] gives the same surface.
//!
//! # Grid and volume of small jobs
//!
//! The default mesh is 0.4 mm by 0.6 mm. A job whose estimated work is small refines it, up
//! to 4 times finer, while it stays under about 50 000 vertices (the payload is some 48
//! bytes a vertex) and 6 million ray solves; a 36 mm by 20 mm part ends near 37 000 vertices.
//! Big programs keep the base grid. The cutter pose error follows the base pitch either way.
//!
//! The mesh volume is a piecewise linear sampling of a surface that is cut by edges at
//! arbitrary places between nodes, and is off by up to half a pitch per edge: 3 % on a
//! 3 mm cutter's plunge. For small jobs `Animation::volume` is therefore integrated on its own
//! grid of cell centres (`Info::volume_grid`), carved by the same pieces and the same closed
//! form, as fine as the work allows (arc pitch down to 0.01 mm). Its rows break at every X
//! where a cutter starts or stops cutting, finer next to the break, so step edges along X
//! cost nothing. `initial_volume` is the uncut stock in the same terms. The mesh volumes
//! stay in `Info::mesh_volume` and `Info::mesh_initial_volume`; they differ from the
//! coverage volumes by the sampling of the cut edges. Against the exact removed volume of
//! the radial model, 90 random plunges, sectors and slots with random X offsets, rotary
//! angles, cutter radii and depths are within 0.2 %. Programs too big for the pass keep the
//! mesh volume.
//! The coverage pass is skipped when no grid fits its work budget (12 million ray solves
//! at most, an upper bound that pruning cuts several times over). Small jobs also cut the
//! exact start and end pose of every turning move, which pieces posed at their middle leave
//! half a step short.
//!
//! # Tip shapes
//!
//! [`simulate_detailed_tools`] takes a cutter per move (flat, ball, bull-nose, tapered ball,
//! vee). The visible radius of a ray is then the first point where it meets the swept tip
//! surface; [`tip`] finds it in closed form (conics) except on the corner torus of a
//! bull-nose end (one-dimensional convex solve). A flat tip uses [`sweep`] unchanged, so its
//! output is byte-identical to [`simulate_detailed`]. A shaped tip lies above its bottom
//! plane at every radius, so the pruning bounds (bottom plane, footprint box) stay valid, only
//! looser. The rotary step still uses the bottom face of the flat cutter, from the lowest
//! point of the tip up to the rim of the tip (`Feed::top`), and the flank at the full radius
//! with the real maximum radius. The column above the tip is unlimited, as for the flat
//! cutter; the shank and holder are not modelled (`shank_radius` is only reported).
//!
//! # Limits
//!
//! One radius per ray: no undercuts, and material behind a cutter wall on the same ray is
//! lost. Cuts narrower than the grid pitch that fall between two rays are not seen. Cuts
//! at or below the axis (Z <= 0) are refused. The cutter is a flat endmill of unlimited
//! length (or the tip shapes above, with the same unlimited column). Rapids do not cut.

pub mod sweep;
pub mod tip;

use millroom_geom::{Cutter, Mesh, Options, RoundStock, Segment, Tip};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use sweep::{first_entry, Ray, Sweep};
use tip::{first_entry_tip, Profile};

#[derive(Clone, Debug)]
pub struct Frame {
    /// Number of input moves, rapids included, applied after this frame.
    pub t: usize,
    pub ids: Vec<u32>,
    pub yz: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct Animation {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    pub frames: Vec<Frame>,
    pub dx: f64,
    pub degrees: f64,
    pub volume: f64,
}

/// What the engine chose and the bounds it guarantees.
#[derive(Clone, Debug)]
pub struct Info {
    pub nx: usize,
    pub na: usize,
    /// Largest cutter pose error from approximating a rotary change inside one piece, mm.
    pub pose_error_mm: f64,
    /// The same for the flank of the unlimited cutter column at the full stock radius, mm.
    pub flank_error_mm: f64,
    /// Rotary step per piece, degrees. Zero when no feed move turns A.
    pub max_step_degrees: f64,
    pub feed_moves: usize,
    pub pieces: usize,
    pub updates: usize,
    /// Volume of the uncut stock on the same footing as [`Animation::volume`], mm^3.
    pub initial_volume: f64,
    /// Volume of the mesh the viewer ends with, and of the uncut mesh, mm^3. They equal
    /// `volume` and `initial_volume` when `volume_grid` is `None`.
    pub mesh_volume: f64,
    pub mesh_initial_volume: f64,
    /// Cells of the volume pass, as `(nx, na, dx, arc)` with the pitches in mm; `None` when
    /// `volume` and `initial_volume` come from the mesh.
    pub volume_grid: Option<(usize, usize, f64, f64)>,
    pub limitations: Vec<String>,
}

const MAX_FRAMES: usize = 80;
const MAX_VERTICES: usize = 1_200_000;
/// Cutter pose error allowed from stepping a rotary move, as a fraction of the finer of the
/// two grid pitches (X spacing, arc length at the stock radius). The grid is 0.4 mm and
/// 0.6 mm by default, so 0.03 mm: the radius changes by under 0.005 mm at the 99th
/// percentile on real programs and the volume by under 0.005 %, while a finer step only
/// multiplies the work.
const POSE_ERROR_FRACTION: f64 = 0.075;
const PIECE_BUDGET: f64 = 6.0e6;
/// Cap on the vertex updates in frames. 12 bytes each.
const MAX_UPDATES: usize = 6_000_000;
/// Bands per thread. Cells are independent, so the band layout never changes the surface.
const BANDS_PER_THREAD: usize = 3;
/// Default mesh pitches: along X, and arc length at the stock radius, mm.
const BASE_DX: f64 = 0.4;
const BASE_DS: f64 = 0.6;
/// Small jobs refine the mesh until one of these is reached: vertices (about 48 bytes each
/// on the wire with the triangles) or estimated ray solves in the carving pass.
const MESH_VERTICES: f64 = 50_000.0;
const MESH_WORK: f64 = 6.0e6;
/// Finest the mesh is refined, as a factor on the default pitches.
const MAX_REFINE: f64 = 4.0;
/// The volume is integrated on its own grid of cell centres, as fine as this many ray
/// solves allow, from `VOLUME_PITCH_MIN` up to the mesh pitch.
const VOLUME_WORK: f64 = 1.2e7;
const VOLUME_PITCH_MIN: f64 = 0.01;
const VOLUME_CELLS: f64 = 4.0e6;
/// X pitch of the volume cells as a multiple of the arc pitch. Step edges along X (where a
/// cutter starts or stops) sit on row boundaries, but edges at a fixed angle (the flanks of
/// a slot) run the whole length of a cut and are quantised to the arc pitch, so that is
/// the one to keep fine.
const VOLUME_X: f64 = 4.0;
/// Rows next to a break start this much finer than `VOLUME_X` pitch and grow by
/// `EDGE_GROWTH` per row.
const EDGE_FINE: f64 = 16.0;
const EDGE_GROWTH: f64 = 1.3;
/// More distinct cutter X extents than this and the rows are not aligned to them.
const MAX_BREAKS: usize = 4000;

struct Grid {
    nx: usize,
    na: usize,
    x: Vec<f64>,
    dx: f64,
    da: f64,
    /// Ray `j` lies at angle `(j + phase) * da`: 0 for mesh nodes, 0.5 for cell centres.
    phase: f64,
    /// Cell widths along X when the cells are not all `dx` wide (the volume pass).
    widths: Vec<f64>,
    radius: f64,
    /// From the axis to the outside of the untouched bar, for every ray.
    start: Vec<f64>,
    sin: Vec<f64>,
    cos: Vec<f64>,
}

fn check_stock(stock: &RoundStock) -> Result<(), String> {
    let ok = |v: f64| v.is_finite();
    if !(ok(stock.x0) && ok(stock.x1) && ok(stock.radius)) || stock.x1 <= stock.x0 {
        return Err("stock needs finite x0 < x1".into());
    }
    if stock.radius <= 0.0 {
        return Err("stock radius must be positive".into());
    }
    Ok(())
}

/// Every ray starts on the outside of the bar.
fn starts(stock: &RoundStock, na: usize, phase: f64) -> Vec<f64> {
    let da = std::f64::consts::TAU / na as f64;
    (0..na).map(|j| stock.section.outside((j as f64 + phase) * da, stock.radius)).collect()
}

/// Cell centres: rows of the given widths by `na` equal angles, one ray through the middle
/// of each cell. `dx` is the widest row.
fn cell_grid(stock: &RoundStock, widths: Vec<f64>, na: usize) -> Grid {
    let mut at = stock.x0;
    let x: Vec<f64> = widths
        .iter()
        .map(|w| {
            at += w;
            at - w / 2.0
        })
        .collect();
    let dx = widths.iter().copied().fold(0.0, f64::max);
    let nx = widths.len();
    let da = std::f64::consts::TAU / na as f64;
    let (sin, cos) = (0..na).map(|j| ((j as f64 + 0.5) * da).sin_cos()).unzip();
    Grid {
        nx,
        na,
        x,
        dx,
        da,
        phase: 0.5,
        widths,
        radius: stock.radius,
        start: starts(stock, na, 0.5),
        sin,
        cos,
    }
}

/// The mesh grid. `refine` divides the default pitches (1 is the base grid); an explicit
/// `grid_mm` ignores it.
fn grid(stock: &RoundStock, options: &Options, refine: f64) -> Result<Grid, String> {
    check_stock(stock)?;
    let length = stock.x1 - stock.x0;
    let (mut nx, mut na) = match options.grid_mm {
        Some(g) if g.is_finite() && g > 0.0 => (
            ((length / g).ceil() + 1.0).clamp(2.0, 4001.0) as usize,
            ((std::f64::consts::TAU * stock.radius / g).ceil()).clamp(16.0, 2880.0) as usize,
        ),
        Some(g) => return Err(format!("grid_mm must be positive and finite, got {g}")),
        // Finer than the 0.5 mm by 0.8 mm grid of scripts/rotary_mesh.py, within 2x payload.
        None => (
            ((length * refine / BASE_DX).ceil() + 1.0).clamp(32.0, 801.0 * refine) as usize,
            ((std::f64::consts::TAU * stock.radius * refine / BASE_DS).ceil())
                .clamp(96.0, 480.0 * refine) as usize,
        ),
    };
    while nx * na > MAX_VERTICES {
        nx = (nx * 9 / 10).max(3);
        na = (na * 9 / 10).max(16);
    }
    // Rays at 0, 90, 180 and 270 degrees, and a node at the middle of the stock.
    na = na.div_ceil(4) * 4;
    nx = (nx - 1).div_ceil(2) * 2 + 1;
    let x = (0..nx)
        .map(|i| {
            if i + 1 == nx {
                stock.x1
            } else {
                stock.x0 + length * i as f64 / (nx - 1) as f64
            }
        })
        .collect();
    let da = std::f64::consts::TAU / na as f64;
    let (sin, cos) = (0..na).map(|j| (j as f64 * da).sin_cos()).unzip();
    Ok(Grid {
        nx,
        na,
        x,
        dx: length / (nx - 1) as f64,
        da,
        phase: 0.0,
        widths: Vec::new(),
        radius: stock.radius,
        start: starts(stock, na, 0.0),
        sin,
        cos,
    })
}

#[derive(Clone, Copy)]
struct Feed {
    index: usize,
    from: [f64; 3],
    to: [f64; 3],
    a0: f64,
    a1: f64,
    radius: f64,
    xmin: f64,
    xmax: f64,
    pieces: usize,
    /// Shaped tip: index into the profiles of the run. None is the flat endmill.
    prof: Option<usize>,
    /// Cutter number in tool mode.
    tool: usize,
    /// Height of the rim of the tip above its lowest point (0 for a flat end).
    top: f64,
}

/// Cutters of a tool-mode run: per move, the cutter of its id and its profile.
struct Tools<'a> {
    cutters: &'a [Cutter],
    ids: &'a [u16],
    /// Radius of the cylinder above the flute, per cutter. Only reported.
    shank: &'a [f64],
    /// Per cutter, index into `profiles` (None for a flat tip).
    slot: Vec<Option<usize>>,
    profiles: Vec<Profile>,
}

fn feeds(moves: &[Segment], tools: Option<&Tools>) -> Result<Vec<Feed>, String> {
    let mut out = Vec::new();
    for (index, m) in moves.iter().enumerate() {
        let (radius, prof, top) = match tools {
            None => (m.radius, None, 0.0),
            Some(t) => {
                let id = usize::from(t.ids[index]);
                let prof = t.slot[id];
                (
                    t.cutters[id].radius(),
                    prof,
                    prof.map_or(0.0, |k| t.profiles[k].top()),
                )
            }
        };
        if m.rapid || radius == 0.0 {
            continue;
        }
        let finite = m.from.iter().chain(&m.to).all(|v| v.is_finite())
            && m.a0.is_finite()
            && m.a1.is_finite()
            && radius.is_finite();
        if !finite || radius < 0.0 {
            return Err(format!(
                "line {}: feed move has a non-finite coordinate or a bad cutter radius",
                m.line
            ));
        }
        if m.from[2] <= 0.0 || m.to[2] <= 0.0 {
            return Err(format!(
                "line {}: feed cut at or below the rotary axis (Z={:.3} <= 0); \
                 one radius per ray cannot show it",
                m.line,
                m.from[2].min(m.to[2])
            ));
        }
        out.push(Feed {
            index,
            from: m.from,
            to: m.to,
            a0: m.a0.to_radians(),
            a1: m.a1.to_radians(),
            radius,
            xmin: m.from[0].min(m.to[0]) - radius,
            xmax: m.from[0].max(m.to[0]) + radius,
            pieces: 1,
            prof,
            tool: tools.map_or(0, |t| usize::from(t.ids[index])),
            top,
        });
    }
    Ok(out)
}

/// Distance of the farthest point of the cutter's bottom face from the axis, capped at the
/// stock radius. A shaped tip counts its whole tip height (`top`) as the bottom face, since
/// the surface it makes lies on the tip, not on one plane.
fn reach(f: &Feed, radius: f64) -> f64 {
    let z = f.from[2].max(f.to[2]) + f.top;
    let y = f.from[1].abs().max(f.to[1].abs()) + f.radius;
    z.hypot(y).min(radius).max(1e-6)
}

/// Pieces a feed needs for pose error `eps`, before the piece budget.
fn raw_pieces(f: &Feed, radius: f64, eps: f64) -> f64 {
    ((f.a1 - f.a0).abs() * reach(f, radius) / (2.0 * eps))
        .ceil()
        .max(1.0)
}

/// Upper bound on the ray solves of a carving pass: per feed, pieces times the nodes under
/// the footprint times the rays that can meet it. Pruning removes most of them.
fn work(list: &[Feed], radius: f64, dx: f64, da: f64, pieces: impl Fn(&Feed) -> f64) -> f64 {
    list.iter()
        .map(|f| {
            let zmin = f.from[2].min(f.to[2]);
            let ylo = f.from[1].min(f.to[1]) - f.radius;
            let yhi = f.from[1].max(f.to[1]) + f.radius;
            let span = (bound(yhi, zmin, radius) + bound(-ylo, zmin, radius)).max(0.0);
            let nodes = (f.xmax - f.xmin) / dx + 1.0;
            let rays = (span / da + 2.0).min(std::f64::consts::TAU / da);
            pieces(f) * nodes * rays
        })
        .sum()
}

/// Rows across one stretch between X breaks: `pitch` wide inside, finer towards both ends
/// where the cut outline meets the break at a right angle (a circle's edge, a square root),
/// which a coarse row integrates with an error that falls only as the pitch to the 1.5.
fn graded_rows(length: f64, pitch: f64, out: &mut Vec<f64>) {
    let mut half = Vec::new();
    let (mut at, mut w) = (0.0, pitch / EDGE_FINE);
    while at + w < length / 2.0 && w < pitch {
        half.push(w);
        at += w;
        w *= EDGE_GROWTH;
    }
    let middle = length - 2.0 * at;
    let n = (middle / pitch).round().max(1.0) as usize;
    out.extend_from_slice(&half);
    out.extend(std::iter::repeat_n(middle / n as f64, n));
    out.extend(half.iter().rev());
}

/// Cells for the volume pass: the finest pitch the work budget allows, never coarser than
/// the mesh (where the mesh volume is as good). Rows break at every X where a cutter starts
/// or stops cutting, so those step edges, which a ray sampling would quantise by up to half
/// a cell for the whole width of the cut, fall on row boundaries and cost nothing.
fn volume_cells(
    stock: &RoundStock,
    g: &Grid,
    list: &[Feed],
    mesh_pitch: f64,
) -> Option<(Vec<f64>, usize)> {
    let mut breaks: Vec<f64> = list
        .iter()
        .flat_map(|f| [f.xmin, f.xmax])
        .filter(|x| *x > stock.x0 && *x < stock.x1)
        .collect();
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    if breaks.len() > MAX_BREAKS {
        breaks.clear();
    }
    breaks.insert(0, stock.x0);
    breaks.push(stock.x1);
    let mut h = VOLUME_PITCH_MIN;
    while 2.0 * h <= mesh_pitch {
        let mut widths = Vec::new();
        for w in breaks.windows(2) {
            graded_rows(w[1] - w[0], h * VOLUME_X, &mut widths);
        }
        let nx = widths.len() as f64;
        let na = (std::f64::consts::TAU * g.radius / h).ceil().max(16.0);
        if nx * na <= VOLUME_CELLS
            && work(
                list,
                g.radius,
                (stock.x1 - stock.x0) / nx,
                std::f64::consts::TAU / na,
                |f| f.pieces as f64,
            ) <= VOLUME_WORK
        {
            return Some((widths, na as usize));
        }
        h *= 1.15;
    }
    None
}

/// Carve all bands on `threads` threads. Cells are independent, so the result does not
/// depend on the thread count or the band layout.
fn carve_bands(sh: &Shared, threads: usize) -> Result<Vec<BandOut>, String> {
    let nx = sh.grid.nx;
    let bands = (threads * BANDS_PER_THREAD).min(nx);
    let edge = |b: usize| b * nx / bands;
    let slots: Vec<Mutex<Option<Result<BandOut, String>>>> =
        (0..bands).map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let threads = threads.min(bands);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let b = next.fetch_add(1, Ordering::Relaxed);
                if b >= bands {
                    break;
                }
                let out = run_band(sh, edge(b), edge(b + 1));
                if let Ok(mut slot) = slots[b].lock() {
                    *slot = Some(out);
                }
            });
        }
    });
    let mut outs = Vec::with_capacity(bands);
    for slot in slots {
        match slot.into_inner().ok().flatten() {
            Some(Ok(out)) => outs.push(out),
            Some(Err(e)) => return Err(e),
            None => return Err("rotary replay worker failed".into()),
        }
    }
    Ok(outs)
}

/// Rotary step plan.
struct Plan {
    /// Cutter pose error for the bottom face, mm.
    pose_error: f64,
    /// Pose error of the flank of an unlimited cutter at the full stock radius, mm.
    flank_error: f64,
    /// Largest step, radians.
    max_step: f64,
}

/// Choose the rotary step of each move. A rotary change of `d` radians, posed at its
/// middle, displaces the cutter by at most `rho * d / 2` at distance `rho` from the axis.
/// The surface the bottom face makes lies within `reach`, the distance of the farthest
/// point of the bottom face from the axis, so a move uses `d = 2 eps / reach`: coarse
/// near the axis, fine at the rim, instead of the worst case `R` for every move.
fn plan_steps(feeds: &mut [Feed], radius: f64, eps: f64) -> Plan {
    let want = |f: &Feed| 2.0 * eps / reach(f, radius);
    let total: f64 = feeds
        .iter()
        .map(|f| (f.a1 - f.a0).abs() / want(f))
        .sum::<f64>();
    let spare = (PIECE_BUDGET - feeds.len() as f64).max(1.0);
    let scale = (total / spare).max(1.0);
    let mut max_step = 0.0f64;
    for f in feeds.iter_mut() {
        let turn = (f.a1 - f.a0).abs();
        if turn == 0.0 {
            continue;
        }
        let step = want(f) * scale;
        f.pieces = ((turn / step).ceil() as usize).max(1);
        max_step = max_step.max(turn / f.pieces as f64);
    }
    Plan {
        pose_error: eps * scale,
        flank_error: radius * max_step / 2.0,
        max_step,
    }
}

struct BandOut {
    frames: Vec<(Vec<u32>, Vec<f32>)>,
    radii: Vec<f64>,
}

struct Shared<'a> {
    prune: bool,
    /// Build frames. Off for the volume pass, which only needs the final radii.
    record: bool,
    /// Also cut the cutter at its exact start and end pose of every turning move, which
    /// the pieces posed at their middle leave half a step short.
    ends: bool,
    grid: &'a Grid,
    feeds: &'a [Feed],
    profiles: &'a [Profile],
    /// Number of feeds whose move index is below the end of each frame chunk.
    cuts: &'a [usize],
    updates: AtomicUsize,
    failed: AtomicBool,
}

fn run_band(sh: &Shared, lo: usize, hi: usize) -> Result<BandOut, String> {
    let g = sh.grid;
    let na = g.na;
    let count = (hi - lo) * na;
    let mut band = Band {
        lo,
        hi,
        surf: (0..count).map(|k| g.start[k % na]).collect(),
        flag: vec![false; count],
        dirty: Vec::new(),
        rays: Vec::new(),
    };
    let first = |j: usize, r: f64| [(g.sin[j] * r) as f32, (g.cos[j] * r) as f32];
    let mut sent: Vec<[f32; 2]> = if sh.record {
        (0..count).map(|k| first(k % na, g.start[k % na])).collect()
    } else {
        Vec::new()
    };
    let mut frames = Vec::with_capacity(sh.cuts.len());
    let (xlo, xhi) = (g.x[lo], g.x[hi - 1]);
    let mut at = 0;
    for &end in sh.cuts {
        while at < end {
            let f = &sh.feeds[at];
            at += 1;
            if f.xmax < xlo || f.xmin > xhi {
                continue;
            }
            let prof = f.prof.map(|k| &sh.profiles[k]);
            let lerp = |t: f64| {
                [
                    f.from[0] + (f.to[0] - f.from[0]) * t,
                    f.from[1] + (f.to[1] - f.from[1]) * t,
                    f.from[2] + (f.to[2] - f.from[2]) * t,
                ]
            };
            let turning = sh.ends && f.a0 != f.a1;
            if turning {
                let sw = Sweep {
                    from: f.from,
                    to: f.from,
                    radius: f.radius,
                };
                carve(g, &sw, f.a0, sh.prune, prof, &mut band);
            }
            for k in 0..f.pieces {
                let (t0, t1) = (k as f64 / f.pieces as f64, (k + 1) as f64 / f.pieces as f64);
                let sw = Sweep {
                    from: lerp(t0),
                    to: lerp(t1),
                    radius: f.radius,
                };
                let angle = f.a0 + (f.a1 - f.a0) * 0.5 * (t0 + t1);
                carve(g, &sw, angle, sh.prune, prof, &mut band);
            }
            if turning {
                let sw = Sweep {
                    from: f.to,
                    to: f.to,
                    radius: f.radius,
                };
                carve(g, &sw, f.a1, sh.prune, prof, &mut band);
            }
        }
        if !sh.record {
            band.dirty.clear();
            continue;
        }
        band.dirty.sort_unstable();
        let mut ids = Vec::new();
        let mut yz = Vec::new();
        for &d in &band.dirty {
            let d = d as usize;
            band.flag[d] = false;
            let now = first(d % na, band.surf[d]);
            if now != sent[d] {
                sent[d] = now;
                ids.push((lo * na + d) as u32);
                yz.extend_from_slice(&now);
            }
        }
        band.dirty.clear();
        let total = sh.updates.fetch_add(ids.len(), Ordering::Relaxed) + ids.len();
        if total > MAX_UPDATES {
            sh.failed.store(true, Ordering::Relaxed);
        }
        if sh.failed.load(Ordering::Relaxed) {
            return Err(format!(
                "frame payload exceeds {} updates; use a coarser grid",
                MAX_UPDATES
            ));
        }
        frames.push((ids, yz));
    }
    Ok(BandOut {
        frames,
        radii: band.surf,
    })
}

/// Mutable state of one band while it carves.
struct Band {
    lo: usize,
    hi: usize,
    surf: Vec<f64>,
    flag: Vec<bool>,
    dirty: Vec<u32>,
    rays: Vec<(usize, Ray)>,
}

/// Slack on the pruning tests, in mm. A ray is only skipped when its lower bound on the
/// entry radius is above the current radius by more than rounding can explain.
const PRUNE_SLACK: f64 = 1e-9;

/// Largest angle from the cutter's Z direction of a ray that can reach `y` (a side of the
/// footprint box): atan2 above the lowest cutter point, or where the rim reaches `y`.
fn bound(y: f64, zmin: f64, radius: f64) -> f64 {
    if y >= 0.0 {
        y.atan2(zmin)
    } else {
        (y / radius).max(-1.0).asin()
    }
}

fn carve(g: &Grid, sw: &Sweep, angle: f64, prune: bool, prof: Option<&Profile>, b: &mut Band) {
    let zmin = sw.from[2].min(sw.to[2]);
    if zmin >= g.radius {
        return;
    }
    // Nodes under the cutter footprint.
    let r = sw.radius;
    let (cx0, cx1) = (sw.from[0].min(sw.to[0]), sw.from[0].max(sw.to[0]));
    let xa = cx0 - r - g.x[0];
    let xb = cx1 + r - g.x[0];
    if xb < 0.0 || xa > g.x[g.nx - 1] - g.x[0] {
        return;
    }
    let (i0, i1) = if g.widths.is_empty() {
        (
            ((xa / g.dx - 1e-9).ceil().max(b.lo as f64)) as usize,
            ((xb / g.dx + 1e-9).floor().min((b.hi - 1) as f64)) as i64,
        )
    } else {
        let tol = 1e-9 * g.dx;
        (
            g.x.partition_point(|&v| v < cx0 - r - tol).max(b.lo),
            (g.x.partition_point(|&v| v <= cx1 + r + tol) as i64 - 1).min(b.hi as i64 - 1),
        )
    };
    if i1 < i0 as i64 {
        return;
    }
    // Ray angles that can meet the footprint box, at the posed rotary angle.
    let (cy0, cy1) = (sw.from[1].min(sw.to[1]), sw.from[1].max(sw.to[1]));
    let (ylo, yhi) = (cy0 - r, cy1 + r);
    let (phi_lo, phi_hi) = (-bound(-ylo, zmin, g.radius), bound(yhi, zmin, g.radius));
    if phi_hi < phi_lo {
        return;
    }
    let ja = ((phi_lo + angle) / g.da - g.phase - 1e-9).ceil() as i64;
    let jb = ((phi_hi + angle) / g.da - g.phase + 1e-9).floor() as i64;
    if jb < ja {
        return;
    }
    let jb = jb.min(ja + g.na as i64 - 1);
    // sin and cos of (theta - angle) from the tables: no trigonometry per ray.
    let (sa, ca) = angle.sin_cos();
    b.rays.clear();
    for j in ja..=jb {
        let jm = j.rem_euclid(g.na as i64) as usize;
        let s = g.sin[jm] * ca - g.cos[jm] * sa;
        let c = g.cos[jm] * ca + g.sin[jm] * sa;
        if let Some(ray) = Ray::from_sin_cos(s, c) {
            b.rays.push((jm, ray));
        }
    }
    let na = g.na;
    for (i, &x) in g.x.iter().enumerate().take(i1 as usize + 1).skip(i0) {
        // Widest half chord of the footprint at this node over the whole piece.
        let gap = (cx0 - x).max(x - cx1).max(0.0);
        // The closed form admits a node up to rounding beyond the rim; so does this.
        if prune && r * r - gap * gap < -2.0 * PRUNE_SLACK * r {
            continue;
        }
        let wmax = (r * r - gap * gap).max(0.0).sqrt();
        let row = (i - b.lo) * na;
        for &(j, ray) in b.rays.iter() {
            let k = row + j;
            let cur = b.surf[k];
            let e = if prune {
                // Lower bounds on the entry radius: the bottom plane, and the flank at
                // the lowest edge of the footprint (y mirrored for rays with sin < 0).
                let (lo, hi) = if ray.flip { (-cy1, -cy0) } else { (cy0, cy1) };
                if ray.tau * zmin > hi + wmax + PRUNE_SLACK
                    || zmin >= cur * ray.c
                    || (ray.s >= sweep::AXIAL && lo - wmax >= (cur + PRUNE_SLACK) * ray.s)
                {
                    continue;
                }
                match prof {
                    None => first_entry(sw, x, &ray, cur),
                    Some(p) => first_entry_tip(sw, p, x, &ray, cur),
                }
            } else {
                match prof {
                    None => first_entry(sw, x, &ray, f64::INFINITY),
                    Some(p) => first_entry_tip(sw, p, x, &ray, f64::INFINITY),
                }
            };
            if e < cur {
                b.surf[k] = e;
                if !b.flag[k] {
                    b.flag[k] = true;
                    b.dirty.push(k as u32);
                }
            }
        }
    }
}

/// Triangles in the order of `triangles()` in scripts/rotary_mesh.py.
fn triangles(nx: usize, na: usize) -> Vec<u32> {
    let id = |i: usize, j: usize| (i * na + j % na) as u32;
    let n = (nx - 1) * na;
    let mut out = Vec::with_capacity((2 * n + 2 * na) * 3);
    for i in 0..nx - 1 {
        for j in 0..na {
            out.extend_from_slice(&[id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
        }
    }
    for i in 0..nx - 1 {
        for j in 0..na {
            out.extend_from_slice(&[id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    let (c0, c1) = ((nx * na) as u32, (nx * na + 1) as u32);
    for j in 0..na {
        out.extend_from_slice(&[c0, id(0, j), id(0, j + 1)]);
    }
    for j in 0..na {
        out.extend_from_slice(&[c1, id(nx - 1, j + 1), id(nx - 1, j)]);
    }
    out
}

/// Every directed edge must be matched by its opposite exactly once.
fn is_closed(indices: &[u32]) -> bool {
    let mut forward = Vec::with_capacity(indices.len());
    let mut backward = Vec::with_capacity(indices.len());
    for t in indices.as_chunks::<3>().0 {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if a == b {
                return false;
            }
            if a < b {
                forward.push((u64::from(a) << 32) | u64::from(b));
            } else {
                backward.push((u64::from(b) << 32) | u64::from(a));
            }
        }
    }
    forward.sort_unstable();
    backward.sort_unstable();
    !forward.is_empty() && forward == backward
}

fn solid_volume(g: &Grid, x0: f64, x1: f64, radii: &[f64], indices: &[u32]) -> Result<f64, String> {
    // Connectivity depends only on the grid, so one check serves every surface on it.
    let mut positions = Vec::with_capacity((g.nx * g.na + 2) * 3);
    for i in 0..g.nx {
        for j in 0..g.na {
            let r = radii[i * g.na + j];
            positions.extend_from_slice(&[g.x[i], g.sin[j] * r, g.cos[j] * r]);
        }
    }
    positions.extend_from_slice(&[x0, 0.0, 0.0, x1, 0.0, 0.0]);
    let mesh = Mesh {
        positions,
        indices: indices.to_vec(),
    };
    let v = mesh.volume();
    if !(v.is_finite() && v > 0.0) {
        return Err(format!("rotary surface has invalid volume {v}"));
    }
    Ok(v)
}

/// Like [`simulate`], with the choices and bounds the engine made.
pub fn simulate_detailed(
    stock: &RoundStock,
    moves: &[Segment],
    options: &Options,
) -> Result<(Animation, Info), String> {
    run(stock, moves, options, true, POSE_ERROR_FRACTION, None)
}

/// Brute force without any pruning, for tests: every ray under the footprint box is solved.
#[doc(hidden)]
pub fn simulate_unpruned(
    stock: &RoundStock,
    moves: &[Segment],
    options: &Options,
) -> Result<(Animation, Info), String> {
    run(stock, moves, options, false, POSE_ERROR_FRACTION, None)
}

/// Pose error as a fraction of the grid pitch other than the default, for experiments.
#[doc(hidden)]
pub fn simulate_tuned(
    stock: &RoundStock,
    moves: &[Segment],
    options: &Options,
    pose_fraction: f64,
) -> Result<(Animation, Info), String> {
    run(stock, moves, options, true, pose_fraction, None)
}

fn run(
    stock: &RoundStock,
    moves: &[Segment],
    options: &Options,
    prune: bool,
    pose_fraction: f64,
    tools: Option<&Tools>,
) -> Result<(Animation, Info), String> {
    check_stock(stock)?;
    let mut list = feeds(moves, tools)?;
    let profiles: &[Profile] = tools.map_or(&[], |t| &t.profiles);
    // Default grid: the base pitch, refined while a small job stays inside the budgets.
    let mut refine = 1.0;
    // The cutter pose error follows the base pitch, not the refined one: refining a small
    // job buys mesh and volume resolution, and a finer step would only cost pieces.
    let base = grid(stock, options, 1.0)?;
    let fraction = pose_fraction.clamp(1e-4, 1.0);
    let eps = fraction * base.dx.min(base.radius * base.da);
    if options.grid_mm.is_none() {
        let mut f = 1.25;
        while f <= MAX_REFINE {
            let (nx, na) = (base.nx as f64 * f, base.na as f64 * f);
            let (dx, ds) = (base.dx / f, base.radius * base.da / f);
            if nx * na > MESH_VERTICES
                || work(&list, base.radius, dx, ds / base.radius, |x| {
                    raw_pieces(x, base.radius, eps)
                }) > MESH_WORK
            {
                break;
            }
            refine = f;
            f *= 1.25;
        }
    }
    let g = grid(stock, options, refine)?;
    let pitch = g.dx.min(g.radius * g.da);
    let plan = plan_steps(&mut list, g.radius, eps);
    let pieces: usize = list.iter().map(|f| f.pieces).sum();

    // Frame chunks as numpy.array_split(rows, min(len, 80)).
    let chunks = moves.len().min(MAX_FRAMES);
    let mut ends = Vec::with_capacity(chunks);
    let mut at = 0;
    for k in 0..chunks {
        at += moves.len() / chunks + usize::from(k < moves.len() % chunks);
        ends.push(at);
    }
    let cuts: Vec<usize> = ends
        .iter()
        .map(|&e| list.partition_point(|f| f.index < e))
        .collect();

    let threads = match options.threads {
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
        n => n,
    }
    .clamp(1, 64);
    // Small jobs also get the exact end poses of turning moves.
    let small = work(&list, g.radius, g.dx, g.da, |f| f.pieces as f64) <= MESH_WORK;
    let shared = Shared {
        prune,
        record: true,
        ends: small,
        grid: &g,
        feeds: &list,
        profiles,
        cuts: &cuts,
        updates: AtomicUsize::new(0),
        failed: AtomicBool::new(false),
    };
    let mut outs = carve_bands(&shared, threads)?;

    let mut frames = Vec::new();
    let mut updates = 0;
    for (k, &t) in ends.iter().enumerate() {
        let mut ids = Vec::new();
        let mut yz = Vec::new();
        for out in &mut outs {
            let (a, b) = std::mem::take(&mut out.frames[k]);
            ids.extend(a);
            yz.extend(b);
        }
        if !ids.is_empty() {
            updates += ids.len();
            frames.push(Frame { t, ids, yz });
        }
    }
    let radii: Vec<f64> = outs.into_iter().flat_map(|o| o.radii).collect();

    let indices = triangles(g.nx, g.na);
    if !is_closed(&indices) {
        return Err("rotary surface mesh is not closed".into());
    }
    let mesh_volume = solid_volume(&g, stock.x0, stock.x1, &radii, &indices)?;
    let uncut: Vec<f64> = (0..g.nx * g.na).map(|k| g.start[k % g.na]).collect();
    let mesh_initial_volume = solid_volume(&g, stock.x0, stock.x1, &uncut, &indices)?;
    let (mut volume, mut initial_volume) = (mesh_volume, mesh_initial_volume);
    // Coverage pass: the volume of the same radial model on a finer grid of cell centres.
    let mut volume_grid = None;
    if !list.is_empty() {
        // A finer mesh than the default does not need finer steps for its volume.
        let mut steps = list.clone();
        let coarse = fraction * BASE_DX.min(BASE_DS);
        if eps < coarse {
            plan_steps(&mut steps, g.radius, coarse);
        }
        if let Some((widths, na)) = volume_cells(stock, &g, &steps, pitch) {
            let vg = cell_grid(stock, widths, na);
            let cells = Shared {
                prune,
                record: false,
                ends: small,
                grid: &vg,
                feeds: &steps,
                profiles,
                cuts: &[steps.len()],
                updates: AtomicUsize::new(0),
                failed: AtomicBool::new(false),
            };
            let outs = carve_bands(&cells, threads)?;
            let rows = outs.iter().flat_map(|o| o.radii.chunks(vg.na));
            let (mut cut, mut full) = (0.0, 0.0);
            for (row, w) in rows.zip(&vg.widths) {
                cut += w * row.iter().map(|r| r * r).sum::<f64>();
                full += w * vg.start.iter().map(|r| r * r).sum::<f64>();
            }
            volume = cut * vg.da / 2.0;
            initial_volume = full * vg.da / 2.0;
            if !(volume.is_finite() && volume > 0.0) {
                return Err(format!("rotary coverage has invalid volume {volume}"));
            }
            volume_grid = Some((vg.nx, vg.na, vg.dx, vg.radius * vg.da));
        }
    }

    let mut positions = Vec::with_capacity((g.nx * g.na + 2) * 3);
    for i in 0..g.nx {
        for j in 0..g.na {
            positions.extend_from_slice(&[
                g.x[i] as f32,
                (g.sin[j] * g.start[j]) as f32,
                (g.cos[j] * g.start[j]) as f32,
            ]);
        }
    }
    positions.extend_from_slice(&[stock.x0 as f32, 0.0, 0.0, stock.x1 as f32, 0.0, 0.0]);

    let info = Info {
        nx: g.nx,
        na: g.na,
        pose_error_mm: plan.pose_error,
        flank_error_mm: plan.flank_error,
        max_step_degrees: plan.max_step.to_degrees(),
        feed_moves: list.len(),
        pieces,
        updates,
        initial_volume,
        mesh_volume,
        mesh_initial_volume,
        volume_grid,
        limitations: vec![
            format!(
                "Radial surface, one radius per ray: {} nodes along X ({:.3} mm), {} rays ({:.3} deg).",
                g.nx, g.dx, g.na, 360.0 / g.na as f64
            ),
            match volume_grid {
                Some((nx, na, dx, arc)) => format!(
                    "Volume integrated on {nx} by {na} cells of the same model (up to {dx:.3} mm by {arc:.3} mm), rows broken at the cutter's X extents; the mesh volume is {mesh_volume:.1} mm^3 against {volume:.1}."
                ),
                None => "Volume of the mesh the viewer shows: cut edges between nodes are sampled to within half a pitch.".into(),
            },
            "Swept coverage in closed form per move at fixed A; no undercuts, and stock behind a cutter wall on the same ray is lost.".into(),
            format!(
                "Rotary moves are cut in steps of at most {:.4} deg; the cutter bottom is posed within {:.4} mm, its flank at the full radius within {:.4} mm.",
                plan.max_step.to_degrees(), plan.pose_error, plan.flank_error
            ),
            match tools.and_then(|t| tip_note(t, &list)) {
                Some(note) => format!("Cuts between rays are not seen. {note} Rapids do not cut."),
                None => "Cuts between rays are not seen. Flat endmill of unlimited length. Rapids do not cut.".into(),
            },
        ],
    };
    Ok((
        Animation {
            positions,
            indices,
            frames,
            dx: g.dx,
            degrees: 360.0 / g.na as f64,
            volume,
        },
        info,
    ))
}

/// The sentence for `Info::limitations` about the tips used, when any feed move has a
/// shaped one.
fn tip_note(t: &Tools, list: &[Feed]) -> Option<String> {
    if !list.iter().any(|f| f.prof.is_some()) {
        return None;
    }
    let mut used: Vec<usize> = list.iter().map(|f| f.tool).collect();
    used.sort_unstable();
    used.dedup();
    let names: Vec<String> = used
        .iter()
        .map(|&k| {
            let c = &t.cutters[k];
            let d = c.diameter;
            match c.tip {
                Tip::Flat => format!("flat {d} mm"),
                Tip::Ball => format!("ball {d} mm"),
                Tip::Profile(_) => format!("profile {d} mm"),
                Tip::Bull(r) => format!("bull-nose {d} mm (corner radius {r} mm)"),
                Tip::TaperedBall { tip_radius, angle } => {
                    format!(
                        "tapered ball {d} mm (tip radius {tip_radius} mm, {angle} deg per side)"
                    )
                }
                Tip::Vee { tip_radius, angle } => {
                    format!("vee {d} mm (tip radius {tip_radius} mm, {angle} deg per side)")
                }
            }
        })
        .collect();
    let shank = if t.shank.is_empty() {
        "no shank radii were given".to_string()
    } else {
        let widest = used.iter().map(|&k| t.shank[k]).fold(0.0, f64::max);
        format!("the shank radii given, up to {widest} mm, are only informational")
    };
    Some(format!(
        "Tip shapes used for the visible radius: {}; above the tip each cutter is taken as a column of unlimited length (the flute length is not limited). \
         The shank and holder are not modelled in this preview ({shank}): stock a shank or holder would hit is not cut here.",
        names.join(", ")
    ))
}

/// Like [`simulate_detailed`], with a cutter per move: `moves[i]` is cut by `cutters[ids[i]]`
/// and `Segment::radius` is ignored. The visible radius follows the tip shape (flat, ball,
/// bull-nose, tapered ball, vee): a ray enters the swept cutter where it first meets the tip
/// surface, in closed form per move (see [`tip`]). A flat tip gives exactly the result of
/// [`simulate_detailed`] with that radius. `shank_radius` (one per cutter, or empty) is only
/// reported in `Info::limitations`: the shank and holder are not modelled and the column
/// above the tip is taken as unlimited, as for the flat cutter.
///
/// `Err` when `ids` and `moves` differ in length, an id is not a cutter, a cutter or shank
/// radius is invalid, or the program cannot be shown (as in [`simulate_detailed`]).
pub fn simulate_detailed_tools(
    stock: &RoundStock,
    moves: &[Segment],
    cutters: &[Cutter],
    shank_radius: &[f64],
    ids: &[u16],
    options: &Options,
) -> Result<(Animation, Info), String> {
    tools_run(stock, moves, cutters, shank_radius, ids, options, true)
}

fn tools_run(
    stock: &RoundStock,
    moves: &[Segment],
    cutters: &[Cutter],
    shank_radius: &[f64],
    ids: &[u16],
    options: &Options,
    prune: bool,
) -> Result<(Animation, Info), String> {
    if ids.len() != moves.len() {
        return Err(format!(
            "{} tool ids for {} moves: one id per move",
            ids.len(),
            moves.len()
        ));
    }
    if !shank_radius.is_empty() && shank_radius.len() != cutters.len() {
        return Err(format!(
            "{} shank radii for {} cutters",
            shank_radius.len(),
            cutters.len()
        ));
    }
    if let Some(r) = shank_radius.iter().find(|r| !(r.is_finite() && **r >= 0.0)) {
        return Err(format!("shank radius {r} must be finite and not negative"));
    }
    if let Some(&bad) = ids.iter().find(|&&k| usize::from(k) >= cutters.len()) {
        return Err(format!(
            "tool id {bad} but only {} cutters were given",
            cutters.len()
        ));
    }
    let mut profiles = Vec::new();
    let mut slot = Vec::with_capacity(cutters.len());
    for (k, c) in cutters.iter().enumerate() {
        if !(c.diameter.is_finite() && c.diameter > 0.0) {
            return Err(format!(
                "cutter {k}: diameter {} is not positive",
                c.diameter
            ));
        }
        match Profile::new(c).map_err(|e| format!("cutter {k}: {e}"))? {
            Some(p) => {
                slot.push(Some(profiles.len()));
                profiles.push(p);
            }
            None => slot.push(None),
        }
    }
    let tools = Tools {
        cutters,
        ids,
        shank: shank_radius,
        slot,
        profiles,
    };
    run(
        stock,
        moves,
        options,
        prune,
        POSE_ERROR_FRACTION,
        Some(&tools),
    )
}

/// [`simulate_detailed_tools`] without any pruning, for tests.
#[doc(hidden)]
pub fn simulate_unpruned_tools(
    stock: &RoundStock,
    moves: &[Segment],
    cutters: &[Cutter],
    shank_radius: &[f64],
    ids: &[u16],
    options: &Options,
) -> Result<(Animation, Info), String> {
    tools_run(stock, moves, cutters, shank_radius, ids, options, false)
}

pub fn simulate(
    stock: &RoundStock,
    moves: &[Segment],
    options: &Options,
) -> Result<Animation, String> {
    simulate_detailed(stock, moves, options).map(|(a, _)| a)
}
