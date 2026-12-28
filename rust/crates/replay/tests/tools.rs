//! Shaped cutter tips in the radial replay: `simulate_detailed_tools`.
//!
//! References are independent of the engine: membership of a point in the cutter comes from
//! `Cutter::height` alone, the first entry of a ray is found by golden section and bisection
//! on a convex slack (no closed form), and volumes are numeric integrals of the radial model
//! `(R^2 - E^2) / 2` over X and the ray angle. The radial model is not the true 3D volume
//! (one radius per ray removes the fan behind the cutter walls); `ball_plunge_radial_vs_3d`
//! prints how far apart they are.
mod common;
use common::*;
use millroom_geom::{Cutter, Segment, Tip};
use millroom_replay::{
    simulate_detailed, simulate_detailed_tools, simulate_unpruned_tools, Animation, Info,
};
use std::f64::consts::{PI, TAU};

const R: f64 = 10.0;
const FLUTE: f64 = 20.0;

fn cutter(tip: Tip, diameter: f64) -> Cutter {
    Cutter {
        tip,
        diameter,
        flute: FLUTE,
    }
}

fn ball() -> Cutter {
    cutter(Tip::Ball, 6.0)
}

fn vee() -> Cutter {
    cutter(
        Tip::Vee {
            tip_radius: 0.2,
            angle: 30.0,
        },
        6.0,
    )
}

fn taper() -> Cutter {
    cutter(
        Tip::TaperedBall {
            tip_radius: 0.8,
            angle: 4.5,
        },
        6.0,
    )
}

fn bull() -> Cutter {
    cutter(Tip::Bull(1.0), 6.0)
}

fn golden(mut lo: f64, mut hi: f64, iters: usize, f: &dyn Fn(f64) -> f64) -> f64 {
    const G: f64 = 0.618_033_988_749_894_9;
    let (mut a, mut b) = (hi - G * (hi - lo), lo + G * (hi - lo));
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..iters {
        if fa <= fb {
            hi = b;
            (b, fb) = (a, fa);
            a = hi - G * (hi - lo);
            fa = f(a);
        } else {
            lo = a;
            (a, fa) = (b, fb);
            b = lo + G * (hi - lo);
            fb = f(b);
        }
    }
    if fa <= fb {
        a
    } else {
        b
    }
}

/// Convex slack of the point at `rho` along the ray `(x, phi)` against the cutter with its
/// tip at `p`: at most 0 inside. Convex extension of the height beyond the rim.
fn slack(c: &Cutter, p: [f64; 3], x: f64, phi: f64, rho: f64) -> f64 {
    let (y, z) = (rho * phi.sin(), rho * phi.cos());
    let r = (x - p[0]).hypot(y - p[1]);
    let rad = c.radius();
    let h = c.height(r.min(rad)).unwrap_or(0.0) + 1e4 * (r - rad).max(0.0);
    (h - (z - p[2])).max(r - rad)
}

/// First radius below the stock radius at which the ray is inside the static cutter.
fn entry_pose(c: &Cutter, p: [f64; 3], x: f64, phi: f64) -> f64 {
    if (x - p[0]).abs() > c.radius() {
        return R;
    }
    let g = |rho: f64| slack(c, p, x, phi, rho);
    let star = golden(0.0, R, 50, &g);
    if g(star) > 1e-12 {
        return R;
    }
    let (mut a, mut b) = (0.0, star);
    for _ in 0..50 {
        let m = 0.5 * (a + b);
        if g(m) > 1e-12 {
            a = m;
        } else {
            b = m;
        }
    }
    b.min(R)
}

/// Midpoint integral of the radial model `(R^2 - E^2) / 2`.
fn radial_integral(
    e: &(dyn Fn(f64, f64) -> f64 + Sync),
    x: (f64, f64, usize),
    th: (f64, f64, usize),
) -> f64 {
    let (dx, dth) = ((x.1 - x.0) / x.2 as f64, (th.1 - th.0) / th.2 as f64);
    let rows: Vec<usize> = (0..x.2).collect();
    let part = par_map(&rows, &|&i| {
        let xi = x.0 + (i as f64 + 0.5) * dx;
        (0..th.2)
            .map(|j| {
                let en = e(xi, th.0 + (j as f64 + 0.5) * dth);
                (R * R - en * en) / 2.0
            })
            .sum::<f64>()
    });
    part.iter().sum::<f64>() * dx * dth
}

fn par_map<T: Sync, U: Send>(items: &[T], f: &(dyn Fn(&T) -> U + Sync)) -> Vec<U> {
    let threads = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(12);
    let chunk = items.len().div_ceil(threads).max(1);
    let mut out = Vec::with_capacity(items.len());
    std::thread::scope(|s| {
        let hs: Vec<_> = items
            .chunks(chunk)
            .map(|c| s.spawn(move || c.iter().map(f).collect::<Vec<U>>()))
            .collect();
        for h in hs {
            out.extend(h.join().unwrap());
        }
    });
    out
}

fn tool_run(
    moves: &[Segment],
    cutters: &[Cutter],
    ids: &[u16],
    grid: Option<f64>,
) -> (Animation, Info) {
    let shank: Vec<f64> = cutters.iter().map(|c| c.radius() + 1.0).collect();
    simulate_detailed_tools(&STOCK, moves, cutters, &shank, ids, &options(grid, 6)).unwrap()
}

fn removed(a: &Animation, i: &Info) -> f64 {
    i.initial_volume - a.volume
}

/// Radius of the final surface at a node, from the f32 positions of the viewer.
fn node_radii(a: &Animation, i: &Info) -> Vec<f64> {
    let p = replay(a);
    (0..i.nx * i.na)
        .map(|k| f64::from(p[k * 3 + 1]).hypot(f64::from(p[k * 3 + 2])))
        .collect()
}

/// Largest difference of the final radius at the nodes from a reference `e(x, theta)`, and
/// the number of nodes that differ by more than 1e-4 mm.
fn node_diff(a: &Animation, i: &Info, e: &(dyn Fn(f64, f64) -> f64 + Sync)) -> (f64, usize, usize) {
    let radii = node_radii(a, i);
    let want = par_map(&(0..radii.len()).collect::<Vec<_>>(), &|&k| {
        let (ix, ja) = (k / i.na, k % i.na);
        e(ix as f64 * a.dx, ja as f64 * TAU / i.na as f64)
    });
    let (mut worst, mut off) = (0.0f64, 0);
    let mut cut = 0;
    for (g, w) in radii.iter().zip(&want) {
        let d = (g - w).abs();
        if *w < R - 1e-6 || *g < R - 1e-6 {
            cut += 1;
        }
        if d > 1e-4 {
            off += 1;
        }
        worst = worst.max(d);
    }
    (worst, off, cut)
}

fn plunge_job(cx: f64, z: f64) -> Vec<Segment> {
    let mut j = Job::new(99.0);
    j.g0(Pose(cx, 0.0, 16.0, 0.0))
        .g1(Pose(cx, 0.0, z, 0.0))
        .g0(Pose(cx, 0.0, 16.0, 0.0));
    j.moves
}

fn groove_job(x0: f64, x1: f64, z: f64) -> Vec<Segment> {
    let mut j = Job::new(99.0);
    j.g0(Pose(x0, 0.0, 16.0, 0.0))
        .g1(Pose(x0, 0.0, z, 0.0))
        .g1(Pose(x1, 0.0, z, 0.0))
        .g0(Pose(x1, 0.0, 16.0, 0.0));
    j.moves
}

const GRIDS: [f64; 3] = [0.2, 0.1, 0.05];

/// Runs a constant-A case at three grids against the reference volume and the node radii.
fn check_case(
    name: &str,
    moves: &[Segment],
    c: Cutter,
    e: &(dyn Fn(f64, f64) -> f64 + Sync),
    want: f64,
    tol: [f64; 3],
) -> [f64; 3] {
    let ids = vec![0u16; moves.len()];
    let mut errs = [0.0; 3];
    let mut mesh_errs = [0.0; 3];
    for (k, g) in GRIDS.iter().enumerate() {
        let (a, i) = tool_run(moves, &[c], &ids, Some(*g));
        let err = (removed(&a, &i) - want) / want;
        let mesh = ((i.mesh_initial_volume - i.mesh_volume) - want) / want;
        let (worst, off, cut) = node_diff(&a, &i, e);
        println!(
            "{name} grid {g}: coverage volume {:.3} ref {want:.3} err {:+.4}%, mesh volume err {:+.3}%   nodes: max |dE| {worst:.2e} mm, {off} of {cut} cut nodes off by >1e-4",
            removed(&a, &i),
            100.0 * err,
            100.0 * mesh
        );
        mesh_errs[k] = mesh.abs();
        assert!(err.abs() < tol[k], "{name} grid {g}: {err}");
        assert!(
            off as f64 <= 0.004 * cut as f64 + 3.0,
            "{name} grid {g}: {off} of {cut} nodes differ"
        );
        errs[k] = err.abs();
    }
    println!(
        "{name}: coverage error {:.4}% -> {:.4}% -> {:.4}%; mesh error {:.3}% -> {:.3}% -> {:.3}% (ratio coarse/fine {:.1})",
        100.0 * errs[0],
        100.0 * errs[1],
        100.0 * errs[2],
        100.0 * mesh_errs[0],
        100.0 * mesh_errs[1],
        100.0 * mesh_errs[2],
        mesh_errs[0] / mesh_errs[2].max(1e-12)
    );
    assert!(
        mesh_errs[2] < mesh_errs[0] && mesh_errs[2] < 0.01,
        "{name}: mesh volume does not converge: {mesh_errs:?}"
    );
    errs
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn reference_quadrature_is_accurate() {
    // The reference integral against the closed form of the flat plunge in common.rs.
    let c = cutter(Tip::Flat, 6.0);
    let e = |x: f64, th: f64| entry_pose(&c, [18.0, 0.0, 8.0], x, th);
    let got = 2.0 * radial_integral(&e, (15.0, 21.0, 300), (0.0, 0.8, 1600));
    let want = radial_cut(R, 3.0, 8.0, 0.0, 0.0);
    println!(
        "reference integral: {got:.4} closed form {want:.4}: {:+.4}%",
        100.0 * (got - want) / want
    );
    assert!(((got - want) / want).abs() < 5e-4);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn ball_plunge() {
    // Ball of 6 mm at x 18, tip at z 8.5 (1.5 mm into the stock).
    let c = ball();
    let p = [18.0, 0.0, 8.5];
    let e = move |x: f64, th: f64| entry_pose(&c, p, x, th);
    let want = 2.0 * radial_integral(&e, (15.0, 21.0, 300), (0.0, 0.8, 1600));
    let errs = check_case(
        "ball plunge",
        &plunge_job(18.0, 8.5),
        c,
        &e,
        want,
        [0.01, 0.005, 0.003],
    );
    assert!(errs[2] < errs[0] / 2.0 || errs[2] < 0.001);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn ball_groove() {
    // A 12 mm groove at tip z 8.8 (X slide at constant A): swept pose set is the capsule.
    let c = ball();
    let (xa, xb, z) = (12.0, 24.0, 8.8);
    let e = move |x: f64, th: f64| entry_pose(&c, [x.clamp(xa, xb), 0.0, z], x, th);
    let want = 2.0 * radial_integral(&e, (xa - 3.0, xb + 3.0, 600), (0.0, 0.8, 1200));
    let errs = check_case(
        "ball groove",
        &groove_job(xa, xb, z),
        c,
        &e,
        want,
        [0.01, 0.005, 0.003],
    );
    assert!(errs[2] < errs[0] / 2.0 || errs[2] < 0.001);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn vee_groove() {
    let c = vee();
    let (xa, xb, z) = (12.0, 24.0, 8.0);
    let e = move |x: f64, th: f64| entry_pose(&c, [x.clamp(xa, xb), 0.0, z], x, th);
    let want = 2.0 * radial_integral(&e, (xa - 3.0, xb + 3.0, 600), (0.0, 0.8, 1200));
    let errs = check_case(
        "vee groove",
        &groove_job(xa, xb, z),
        c,
        &e,
        want,
        [0.01, 0.005, 0.003],
    );
    assert!(errs[2] < errs[0] / 2.0 || errs[2] < 0.001);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn tapered_ball_plunge() {
    let c = taper();
    let p = [18.0, 0.0, 7.5];
    let e = move |x: f64, th: f64| entry_pose(&c, p, x, th);
    let want = 2.0 * radial_integral(&e, (15.0, 21.0, 300), (0.0, 0.8, 1600));
    let errs = check_case(
        "tapered ball plunge",
        &plunge_job(18.0, 7.5),
        c,
        &e,
        want,
        [0.02, 0.01, 0.005],
    );
    assert!(errs[2] < errs[0] / 2.0 || errs[2] < 0.001);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn bull_nose_groove() {
    let c = bull();
    let (xa, xb, z) = (12.0, 24.0, 8.6);
    let e = move |x: f64, th: f64| entry_pose(&c, [x.clamp(xa, xb), 0.0, z], x, th);
    let want = 2.0 * radial_integral(&e, (xa - 3.0, xb + 3.0, 600), (0.0, 0.8, 1200));
    let errs = check_case(
        "bull groove",
        &groove_job(xa, xb, z),
        c,
        &e,
        want,
        [0.01, 0.005, 0.003],
    );
    assert!(errs[2] < errs[0] / 2.0 || errs[2] < 0.001);
}

/// A ring: the cutter stays at one XYZ while A makes a full turn.
fn ring_job(cx: f64, z: f64) -> Vec<Segment> {
    let mut j = Job::new(99.0);
    j.g0(Pose(cx, 0.0, 16.0, 0.0))
        .g1(Pose(cx, 0.0, z, 0.0))
        .g1(Pose(cx, 0.0, z, 360.0))
        .g0(Pose(cx, 0.0, 16.0, 360.0));
    j.moves
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn ball_ring_around_the_cylinder() {
    // XYZ constant, A one full turn: every ray sees the cutter from every side, so the
    // radius at X is the lowest point of the tip over that X, E = z + h(|x - cx|), and the
    // removed volume is the revolve of the notch: pi * integral (R^2 - E^2) dx.
    let c = ball();
    let (cx, z) = (18.0, 8.5);
    let e = move |x: f64, _: f64| {
        let u = (x - cx).abs();
        match c.height(u) {
            Some(h) if z + h < R => z + h,
            _ => R,
        }
    };
    let n = 400_000;
    let (lo, hi) = (cx - 3.0, cx + 3.0);
    let want: f64 = (0..n)
        .map(|k| {
            let x = lo + (k as f64 + 0.5) * (hi - lo) / n as f64;
            let en = e(x, 0.0);
            PI * (R * R - en * en)
        })
        .sum::<f64>()
        * (hi - lo)
        / n as f64;
    // Pappus on the notch for comparison: the ring volume is the area times the length of
    // the circle of the centroid, here done by the integral above (0.2 % check below).
    let errs = check_case(
        "ball ring",
        &ring_job(cx, z),
        c,
        &e,
        want,
        [0.01, 0.006, 0.004],
    );
    assert!(errs[2] < errs[0] || errs[2] < 0.002);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn sloped_ball_move_matches_pose_sampling() {
    // A move that falls 1.5 mm over 12 mm at constant A, against the minimum over 160
    // sampled poses (the sampling can only miss: the gap between poses is a 1e-4 mm sag).
    let c = ball();
    let (xa, xb, za, zb) = (12.0, 24.0, 9.4, 7.9);
    let mut j = Job::new(99.0);
    j.g0(Pose(xa, 0.0, 16.0, 0.0))
        .g1(Pose(xa, 0.0, za, 0.0))
        .g1(Pose(xb, 0.0, zb, 0.0))
        .g0(Pose(xb, 0.0, 16.0, 0.0));
    let poses: Vec<[f64; 3]> = (0..=160)
        .map(|k| {
            let t = k as f64 / 160.0;
            [xa + (xb - xa) * t, 0.0, za + (zb - za) * t]
        })
        .collect();
    let e = move |x: f64, th: f64| {
        poses
            .iter()
            .filter(|p| (x - p[0]).abs() <= 3.0)
            .map(|p| entry_pose(&c, *p, x, th))
            .fold(R, f64::min)
    };
    for g in GRIDS {
        let (a, i) = tool_run(&j.moves, &[c], &[0; 4], Some(g));
        // Only a band of nodes: X over the path, rays within 0.7 rad of the cutter.
        let radii = node_radii(&a, &i);
        let nodes: Vec<usize> = (0..radii.len())
            .filter(|k| {
                let (ix, ja) = (k / i.na, k % i.na);
                let th = (ja as f64 * TAU / i.na as f64 + PI).rem_euclid(TAU) - PI;
                th.abs() < 0.7 && ix as f64 * a.dx > xa - 3.2 && (ix as f64 * a.dx) < xb + 3.2
            })
            .collect();
        let step = (nodes.len() / 20_000).max(1);
        let nodes: Vec<usize> = nodes.into_iter().step_by(step).collect();
        let want = par_map(&nodes, &|&k| {
            let (ix, ja) = (k / i.na, k % i.na);
            let th = (ja as f64 * TAU / i.na as f64 + PI).rem_euclid(TAU) - PI;
            e(ix as f64 * a.dx, th)
        });
        let (mut worst, mut low, mut off) = (0.0f64, 0.0f64, 0usize);
        for (&k, w) in nodes.iter().zip(&want) {
            let d = radii[k] - w;
            // The engine sweeps the exact capsule: never above the sampled poses.
            low = low.max(d);
            worst = worst.max(d.abs());
            if d.abs() > 1e-3 {
                off += 1;
            }
        }
        println!(
            "sloped ball grid {g}: {} nodes, max |dE| {worst:.2e} mm, engine above sampling by at most {low:.1e}, {off} off by >1e-3",
            nodes.len()
        );
        assert!(
            low < 2e-5,
            "grid {g}: engine above the sampled poses by {low}"
        );
        assert!(
            worst < 2e-3 && off <= nodes.len() / 500 + 1,
            "grid {g}: {worst} {off}"
        );
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn different_cutters_per_segment() {
    // Three cutters on one program. Rays are independent, so the surface is the per-ray
    // minimum of the three single-cutter programs on the same grid, and Segment::radius
    // (here 99) is ignored.
    let cutters = [ball(), vee(), taper(), cutter(Tip::Flat, 4.0)];
    let jobs: [(u16, f64, f64, f64); 4] = [
        (0, 8.0, 8.6, 9.0),
        (1, 18.0, 8.0, 18.0),
        (2, 26.0, 7.8, 26.0),
        (3, 32.0, 8.5, 32.0),
    ];
    let mut all = Vec::new();
    let mut ids = Vec::new();
    let mut singles = Vec::new();
    for &(id, x0, z, x1) in &jobs {
        let mut j = Job::new(99.0);
        j.g0(Pose(x0, 0.0, 16.0, 40.0 * id as f64))
            .g1(Pose(x0, 0.0, z, 40.0 * id as f64))
            .g1(Pose(x1 + 2.0, 0.0, z, 40.0 * id as f64))
            .g0(Pose(x1 + 2.0, 0.0, 16.0, 40.0 * id as f64));
        for m in &j.moves {
            all.push(*m);
            ids.push(id);
        }
        singles.push((id, j.moves));
    }
    let g = Some(0.12);
    let (a, i) = tool_run(&all, &cutters, &ids, g);
    let merged = node_radii(&a, &i);
    let mut want = vec![R; merged.len()];
    for (id, moves) in &singles {
        let (b, bi) = tool_run(moves, &cutters, &vec![*id; moves.len()], g);
        assert_eq!((bi.nx, bi.na), (i.nx, i.na));
        for (w, r) in want.iter_mut().zip(node_radii(&b, &bi)) {
            *w = w.min(r);
        }
    }
    let worst = merged
        .iter()
        .zip(&want)
        .map(|(m, w)| (m - w).abs())
        .fold(0.0, f64::max);
    println!(
        "per-segment cutters: max |merged - per-ray minimum of the single runs| = {worst:.2e} mm"
    );
    assert!(worst < 1e-5);
    assert!(i
        .limitations
        .iter()
        .any(|l| l.contains("ball") && l.contains("vee") && l.contains("tapered ball")));
    assert!(i
        .limitations
        .iter()
        .any(|l| l.contains("shank") && l.contains("not modelled")));
}

#[test]
fn flat_tips_equal_the_old_engine() {
    // Same bytes, `limitations` included, for flat tips given as cutters.
    for name in ["sector", "indexed", "flutes"] {
        let moves = fixture(name);
        let c = cutter(Tip::Flat, 6.0);
        for g in [None, Some(0.1)] {
            let (a, i) = simulate_detailed(&STOCK, &moves, &options(g, 3)).unwrap();
            let mut tool_moves = moves.clone();
            tool_moves.iter_mut().for_each(|m| m.radius = 77.0);
            let ids = vec![0u16; moves.len()];
            let (b, j) =
                simulate_detailed_tools(&STOCK, &tool_moves, &[c], &[3.0], &ids, &options(g, 3))
                    .unwrap();
            assert_eq!(a.positions, b.positions, "{name}");
            assert_eq!(a.indices, b.indices);
            assert_eq!(a.frames.len(), b.frames.len());
            for (x, y) in a.frames.iter().zip(&b.frames) {
                assert_eq!((x.t, &x.ids, &x.yz), (y.t, &y.ids, &y.yz), "{name}");
            }
            assert_eq!(a.volume.to_bits(), b.volume.to_bits());
            assert_eq!(i.limitations, j.limitations, "{name}");
            assert_eq!(i.pieces, j.pieces);
        }
    }
    // Mixed flat radii per move equal the old engine's per-move radius.
    let mut v = busy_flat();
    let cutters = [
        cutter(Tip::Flat, 3.0),
        cutter(Tip::Flat, 0.8),
        cutter(Tip::Flat, 6.0),
    ];
    let ids: Vec<u16> = v
        .iter()
        .map(|m| {
            if m.radius == 1.5 {
                0
            } else if m.radius == 0.4 {
                1
            } else {
                2
            }
        })
        .collect();
    let (a, _) = simulate_detailed(&STOCK, &v, &options(None, 3)).unwrap();
    v.iter_mut().for_each(|m| m.radius = 0.123);
    let (b, _) =
        simulate_detailed_tools(&STOCK, &v, &cutters, &[], &ids, &options(None, 3)).unwrap();
    assert_eq!(a.positions, b.positions);
    assert_eq!(a.volume.to_bits(), b.volume.to_bits());
    for (x, y) in a.frames.iter().zip(&b.frames) {
        assert_eq!((x.t, &x.ids, &x.yz), (y.t, &y.ids, &y.yz));
    }
}

fn busy_flat() -> Vec<Segment> {
    let mut v = Vec::new();
    for k in 0..1500usize {
        let mut m = fixture("sector")[1];
        m.radius = [1.5, 0.4, 3.0][k % 3];
        m.from[1] = 0.3 * ((k % 9) as f64 - 4.0);
        m.to[1] = m.from[1] + 0.2;
        m.a0 = k as f64 * 1.7;
        m.a1 = m.a0 + 1.5 + (k % 5) as f64;
        m.from[0] = 2.0 + (k % 31) as f64;
        m.to[0] = m.from[0] + 0.3;
        v.push(m);
    }
    v
}

/// All five tips on a wrapped path with deep and shallow passes, y offsets, sloped moves,
/// big rotary steps and rapids, so pruning has something to skip and something to keep.
fn busy_tools(n: usize) -> (Vec<Segment>, Vec<u16>) {
    let mut rng = Lcg(0x5eed_1234_abcd_ef01);
    let (mut a, mut x) = (0.0f64, 4.0f64);
    let mut moves = Vec::new();
    let mut ids = Vec::new();
    for k in 0..n {
        let depth = 7.2 + 0.5 * ((k / 40) % 5) as f64 + rng.next(-0.2, 0.2);
        let y = rng.next(-1.5, 1.5);
        let nx = (x + rng.next(-1.2, 1.2)).clamp(3.0, 33.0);
        let turn = if k % 3 == 0 { 0.0 } else { rng.next(0.5, 9.0) };
        moves.push(Segment {
            line: k as u64 + 1,
            rapid: k % 29 == 28,
            from: [x, y, depth],
            to: [nx, y + rng.next(-0.4, 0.4), depth + rng.next(-0.3, 0.3)],
            a0: a,
            a1: a + turn,
            radius: 5.0,
        });
        ids.push((k / 7 % 6) as u16);
        x = nx;
        a += turn;
    }
    (moves, ids)
}

fn all_tips() -> Vec<Cutter> {
    vec![
        ball(),
        bull(),
        taper(),
        vee(),
        cutter(Tip::Flat, 2.0),
        cutter(Tip::Ball, 1.0),
    ]
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn pruning_drops_no_cut_with_shaped_tips() {
    // Frames, positions and volume with every skip enabled equal brute force that solves
    // each ray under the footprint box.
    let (moves, ids) = busy_tools(1500);
    let cutters = all_tips();
    for threads in [1, 3] {
        let o = options(None, threads);
        let (a, _) = simulate_detailed_tools(&STOCK, &moves, &cutters, &[], &ids, &o).unwrap();
        let (b, _) = simulate_unpruned_tools(&STOCK, &moves, &cutters, &[], &ids, &o).unwrap();
        assert!(!a.frames.is_empty());
        assert_eq!(a.positions, b.positions);
        assert_eq!(a.frames.len(), b.frames.len());
        for (x, y) in a.frames.iter().zip(&b.frames) {
            assert_eq!((x.t, &x.ids, &x.yz), (y.t, &y.ids, &y.yz));
        }
        assert_eq!(a.volume.to_bits(), b.volume.to_bits());
    }
}

#[test]
fn deterministic_for_any_thread_count_with_shaped_tips() {
    let (moves, ids) = busy_tools(800);
    let cutters = all_tips();
    let one = simulate_detailed_tools(&STOCK, &moves, &cutters, &[], &ids, &options(None, 1))
        .unwrap()
        .0;
    for t in [2, 5, 12] {
        let b = simulate_detailed_tools(&STOCK, &moves, &cutters, &[], &ids, &options(None, t))
            .unwrap()
            .0;
        assert_eq!(one.positions, b.positions);
        assert_eq!(one.volume.to_bits(), b.volume.to_bits());
        for (x, y) in one.frames.iter().zip(&b.frames) {
            assert_eq!((x.t, &x.ids, &x.yz), (y.t, &y.ids, &y.yz));
        }
    }
}

#[test]
fn bad_input_is_an_error_not_a_panic() {
    let moves = plunge_job(18.0, 8.5);
    let o = options(None, 2);
    let go = |cutters: &[Cutter], shank: &[f64], ids: &[u16]| {
        simulate_detailed_tools(&STOCK, &moves, cutters, shank, ids, &o)
    };
    assert!(go(&[ball()], &[], &[0, 0]).is_err()); // ids shorter than moves
    assert!(go(&[ball()], &[], &[0, 0, 0, 0]).is_err()); // longer
    assert!(go(&[ball()], &[], &[0, 1, 0]).is_err()); // id out of range
    assert!(go(&[], &[], &[0, 0, 0]).is_err());
    assert!(go(&[ball()], &[1.0, 2.0], &[0, 0, 0]).is_err()); // shank count
    assert!(go(&[ball()], &[-1.0], &[0, 0, 0]).is_err());
    assert!(go(&[ball()], &[f64::NAN], &[0, 0, 0]).is_err());
    let bad = [
        cutter(Tip::Ball, 0.0),
        cutter(Tip::Ball, f64::NAN),
        cutter(Tip::Bull(0.0), 6.0),
        cutter(Tip::Bull(4.0), 6.0),
        cutter(
            Tip::TaperedBall {
                tip_radius: 3.5,
                angle: 5.0,
            },
            6.0,
        ),
        cutter(
            Tip::TaperedBall {
                tip_radius: 1.0,
                angle: 95.0,
            },
            6.0,
        ),
        cutter(
            Tip::Vee {
                tip_radius: -1.0,
                angle: 30.0,
            },
            6.0,
        ),
        cutter(
            Tip::Vee {
                tip_radius: 0.0,
                angle: 0.0,
            },
            6.0,
        ),
    ];
    for c in bad {
        assert!(go(&[c], &[], &[0, 0, 0]).is_err(), "{c:?}");
    }
    // Empty program and cuts at or below the axis keep the old behaviour.
    assert!(simulate_detailed_tools(&STOCK, &[], &[ball()], &[], &[], &o).is_ok());
    let low = plunge_job(18.0, -1.0);
    assert!(simulate_detailed_tools(&STOCK, &low, &[ball()], &[], &[0, 0, 0], &o).is_err());
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn ball_plunge_radial_vs_3d() {
    // How far the one-radius-per-ray model is from the true removed volume (cylinder of
    // radius 10 cut by the ball and the column above it), by plunge depth. While the bowl
    // is still opening upward inside the stock every ray leaves the cutter only at the rim
    // of the stock and the two agree; once the vertical wall of the column is inside the
    // stock (tip below z 7), the fan behind it is removed too.
    let c = ball();
    println!("ball 6 mm plunge, tip z: radial model, true 3D, radial over true");
    for z in [8.5, 7.5, 6.5, 5.5] {
        let e = move |x: f64, th: f64| entry_pose(&c, [18.0, 0.0, z], x, th);
        let radial = 2.0 * radial_integral(&e, (15.0, 21.0, 300), (0.0, 1.2, 2400));
        let (nr, na) = (1500, 3000);
        let mut vol = 0.0;
        for i in 0..nr {
            let r = (i as f64 + 0.5) * 3.0 / nr as f64;
            let h = c.height(r).unwrap();
            for j in 0..na {
                let al = (j as f64 + 0.5) * PI / na as f64;
                let top = (R * R - (r * al.sin()).powi(2)).sqrt();
                vol += (top - z - h).max(0.0) * r;
            }
        }
        let truth = vol * 2.0 * (3.0 / nr as f64) * (PI / na as f64);
        println!(
            "  z {z}: {radial:.3} mm^3, {truth:.3} mm^3, {:+.2}%",
            100.0 * (radial / truth - 1.0)
        );
        assert!(radial >= truth * (1.0 - 1e-3));
        if z == 8.5 {
            assert!((radial / truth - 1.0).abs() < 1e-3);
        }
    }
}

/// 1e5 short ball-end moves around a 36 mm by 20 mm rotary part: for each of 120 lines
/// along X (0.3 mm apart) one turn of A in 833 moves of 0.43 degrees (0.075 mm of arc).
fn finishing(n_lines: usize, per_line: usize, depth: f64) -> Vec<Segment> {
    let mut v = Vec::new();
    let mut line = 1u64;
    for l in 0..n_lines {
        let x = 3.0 + 0.3 * l as f64;
        for k in 0..per_line {
            let (a0, a1) = (
                360.0 * k as f64 / per_line as f64,
                360.0 * (k + 1) as f64 / per_line as f64,
            );
            // The tip follows a wavy surface 0.4 mm into the stock.
            let z =
                |a: f64| R - depth + 0.25 * (a.to_radians() * 3.0).sin() + 0.1 * (x * 0.7).sin();
            v.push(Segment {
                line,
                rapid: false,
                from: [x, 0.0, z(a0)],
                to: [x, 0.0, z(a1)],
                a0,
                a1,
                radius: 1.5,
            });
            line += 1;
        }
    }
    v
}

#[test]
#[ignore = "timing: cargo test --release -- --ignored --nocapture"]
fn timing_one_hundred_thousand_short_moves() {
    let moves = finishing(120, 833, 0.5);
    println!("{} moves", moves.len());
    let ids = vec![0u16; moves.len()];
    let kinds = [
        ("flat (old API)", None),
        ("flat (tool mode)", Some(cutter(Tip::Flat, 3.0))),
        ("ball", Some(cutter(Tip::Ball, 3.0))),
        ("bull-nose r0.5", Some(cutter(Tip::Bull(0.5), 3.0))),
        (
            "tapered ball",
            Some(cutter(
                Tip::TaperedBall {
                    tip_radius: 0.5,
                    angle: 5.0,
                },
                3.0,
            )),
        ),
        (
            "vee",
            Some(cutter(
                Tip::Vee {
                    tip_radius: 0.1,
                    angle: 30.0,
                },
                3.0,
            )),
        ),
    ];
    for threads in [1, 12] {
        for (name, c) in &kinds {
            let t = std::time::Instant::now();
            let (a, i) = match c {
                None => simulate_detailed(&STOCK, &moves, &options(None, threads)).unwrap(),
                Some(c) => simulate_detailed_tools(
                    &STOCK,
                    &moves,
                    &[*c],
                    &[],
                    &ids,
                    &options(None, threads),
                )
                .unwrap(),
            };
            println!(
                "threads {threads:2} {name:16}: {:?}, grid {}x{}, pieces {}, updates {}, removed {:.1} mm^3",
                t.elapsed(),
                i.nx,
                i.na,
                i.pieces,
                i.updates,
                removed(&a, &i)
            );
        }
    }
}
