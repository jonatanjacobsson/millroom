mod common;
use common::*;
use millroom_geom::{Mesh, Segment};
use millroom_replay::{simulate, simulate_detailed, simulate_unpruned, Animation, Info};

fn run(moves: &[Segment], grid: Option<f64>) -> (Animation, Info) {
    simulate_detailed(&STOCK, moves, &options(grid, 4)).unwrap()
}

fn removed(a: &Animation, i: &Info) -> f64 {
    i.initial_volume - a.volume
}

fn mesh_of(a: &Animation) -> Mesh {
    // The mesh the viewer ends up with, in f64.
    let p = replay(a);
    Mesh {
        positions: p.iter().map(|v| f64::from(*v)).collect(),
        indices: a.indices.clone(),
    }
}

fn radius_at(p: &[f32], i: &Info, node: usize, ray: usize) -> f64 {
    let k = (node * i.na + ray) * 3;
    f64::from(p[k + 1]).hypot(f64::from(p[k + 2]))
}

#[test]
fn analytic_volumes_of_the_radial_model() {
    // Against the exact removed volume of one radius per ray. `volume` is integrated on
    // its own grid of cell centres, with rows broken where a cutter starts or stops, so it
    // does not depend on where the cut edges fall against the mesh nodes: under 0.1 % on
    // every grid. The mesh volume (`Info::mesh_volume`) is what `converges_with_the_grid`
    // checks. scripts/rotary_mesh.py, with the mesh volume, is off by up to 3 % on these.
    for name in ["sector", "indexed", "flutes"] {
        let want = radial_exact(name);
        let mut worst = 0.0f64;
        for (grid, tol) in [
            (None, 0.002),
            (Some(0.1), 0.002),
            (Some(0.07), 0.002),
            (Some(0.05), 0.002),
        ] {
            let (a, i) = run(&fixture(name), grid);
            let err = (removed(&a, &i) - want) / want;
            println!(
                "{name} {grid:?}: removed {:.2} exact {want:.2} err {:+.3}%",
                removed(&a, &i),
                100.0 * err
            );
            assert!(err.abs() < tol, "{name} {grid:?}: {err}");
            worst = worst.max(err.abs());
        }
        assert!(worst < 0.002);
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn fine_grids_approach_the_radial_model() {
    for (name, grid, tol) in [
        ("sector", 0.07, 0.015),
        ("sector", 0.05, 0.01),
        ("flutes", 0.05, 0.005),
    ] {
        let want = radial_exact(name);
        let (a, i) = run(&fixture(name), Some(grid));
        let err = (removed(&a, &i) - want) / want;
        println!("{name} {grid}: err {:+.3}%", 100.0 * err);
        assert!(err.abs() < tol, "{name} {grid}: {err}");
    }
}

#[test]
fn flat_cuts_against_reference_volume() {
    // reference_volume in scripts/render_loop.py is the solid removed by a vertical column.
    // One radius per ray also removes the fan behind each cutter wall, so it can only remove
    // more: the star-shaped core lies inside the true remaining solid. The sector is the
    // case the existing regression test checks, within 4 percent.
    let (a, i) = run(&sector(), None);
    let r = reference("sector");
    assert!(
        (removed(&a, &i) - r).abs() < 0.04 * r,
        "{} vs {r}",
        removed(&a, &i)
    );
    assert!((190.0..250.0).contains(&removed(&a, &i)));
    for name in ["indexed", "flutes"] {
        let (a, i) = run(&fixture(name), Some(0.1));
        let (got, want) = (removed(&a, &i), reference(name));
        assert!(got > want, "{name}: {got} <= {want}");
        // The fan beyond the wall: 100 atan(w/z) - z w against the column w * (...) .
        let bias = radial_exact(name) / want - 1.0;
        assert!(
            (got / want - 1.0 - bias).abs() < 0.01,
            "{name}: {got} {want} {bias}"
        );
    }
}

#[test]
fn rapid_does_not_cut() {
    let mut j = Job::new(3.0);
    j.g0(Pose(18.0, 0.0, 8.0, 0.0))
        .g0(Pose(18.0, 0.0, 8.0, 90.0))
        .g0(Pose(25.0, 3.0, 5.0, 90.0));
    // Below the axis is fine for a rapid.
    j.g0(Pose(25.0, 3.0, -5.0, 90.0));
    let (a, i) = run(&j.moves, None);
    assert!(a.frames.is_empty());
    assert_eq!(a.volume, i.initial_volume);
    assert_eq!(i.pieces, 0);
    // Rapids still count as moves for `t`.
    let mut j = Job::new(3.0);
    j.g0(Pose(18.0, 0.0, 16.0, 0.0))
        .g1(Pose(18.0, 0.0, 8.0, 0.0))
        .g0(Pose(18.0, 0.0, 8.0, 90.0))
        .g0(Pose(18.0, 0.0, 16.0, 90.0));
    let (a, _) = run(&j.moves, None);
    assert_eq!(a.frames.last().unwrap().t, 2);
}

#[test]
fn frames_reconstruct_the_final_surface() {
    for name in ["sector", "indexed", "flutes"] {
        let moves = fixture(name);
        let (a, i) = run(&moves, None);
        let nv = i.nx * i.na;
        assert_eq!(a.positions.len(), (nv + 2) * 3);
        assert_eq!(a.indices.len(), 3 * (2 * (i.nx - 1) * i.na + 2 * i.na));
        // Layout: rings first, then the two end centres, as scripts/rotary_mesh.py.
        assert_eq!(&a.indices[..3], &[0, i.na as u32, i.na as u32 + 1]);
        assert_eq!(&a.positions[nv * 3..], &[0.0, 0.0, 0.0, 36.0, 0.0, 0.0]);
        // t counts input moves; frames are in order, ids ascending, nothing empty.
        let mut last = 0;
        let mut radius = vec![10.0f64; nv];
        let mut p = a.positions.clone();
        for f in &a.frames {
            assert!(f.t > last && f.t <= moves.len());
            last = f.t;
            assert_eq!(f.yz.len(), f.ids.len() * 2);
            assert!(!f.ids.is_empty() && f.ids.windows(2).all(|w| w[0] < w[1]));
            for (k, &id) in f.ids.iter().enumerate() {
                let id = id as usize;
                assert!(id < nv, "centres never move");
                p[id * 3 + 1] = f.yz[2 * k];
                p[id * 3 + 2] = f.yz[2 * k + 1];
                let r = f64::from(f.yz[2 * k]).hypot(f64::from(f.yz[2 * k + 1]));
                assert!(r < radius[id] + 1e-6, "radius only decreases");
                radius[id] = r;
            }
        }
        assert_eq!(p, replay(&a));
        // Only the retract after the last cut comes after the final frame.
        assert!(last < moves.len(), "{name}");
        // The mesh in the viewer encloses the reported volume.
        let mesh = mesh_of(&a);
        assert!(mesh.is_closed());
        assert!(
            (mesh.volume() - i.mesh_volume).abs() < 2e-6 * i.mesh_volume,
            "{name}"
        );
        // `volume` is the coverage volume of the same model; the mesh is its piecewise
        // linear sampling, which differs by the sampling of the cut edges, not by more.
        assert!(i.volume_grid.is_some(), "{name}");
        let (cut, cut_mesh) = (removed(&a, &i), i.mesh_initial_volume - i.mesh_volume);
        assert!(
            (cut_mesh - cut).abs() < 0.08 * cut,
            "{name}: {cut_mesh} {cut}"
        );
        // Each vertex sits at its own angle.
        for id in (0..nv).step_by(7) {
            let (j, r) = (id % i.na, radius[id]);
            let th = j as f64 * a.degrees.to_radians();
            let k = id * 3;
            assert!((f64::from(p[k + 1]) - r * th.sin()).abs() < 2e-5 * r + 1e-6);
            assert!((f64::from(p[k + 2]) - r * th.cos()).abs() < 2e-5 * r + 1e-6);
        }
    }
}

#[test]
fn sector_surface_matches_the_viewer_test() {
    // tests/test_rotary_mesh.py: top 8 at x = 18, y = 0 and bottom -10.
    let (a, i) = run(&sector(), None);
    let p = replay(&a);
    let node = (0..i.nx).find(|&n| (36.0 * n as f64 / (i.nx - 1) as f64 - 18.0).abs() < 1e-9);
    let node = node.unwrap();
    let top = (0..i.na)
        .filter(|&j| f64::from(p[(node * i.na + j) * 3 + 1]).abs() < 0.01)
        .map(|j| p[(node * i.na + j) * 3 + 2])
        .collect::<Vec<_>>();
    assert!(top.iter().any(|z| (z - 8.0).abs() < 1e-2), "{top:?}");
    assert!(top.iter().any(|z| (z + 10.0).abs() < 1e-2));
    // Over the whole quarter turn the surface is at radius 8 along the ray at the cutter.
    let step = a.degrees;
    for j in 0..i.na {
        let theta = j as f64 * step;
        let r = radius_at(&p, &i, node, j);
        if (0.0..=90.0).contains(&theta) {
            assert!((r - 8.0).abs() < 1e-3, "theta {theta}: {r}");
        } else if !(-20.0..=110.0).contains(&theta) && theta < 340.0 {
            assert!((r - 10.0).abs() < 1e-4, "theta {theta}: {r}");
        }
    }
}

#[test]
fn narrow_cutter_between_pose_samples() {
    // A 0.3 mm cutter moves 4 mm along X above the ray at A = 0. Posing every 0.45 mm or
    // less (scripts/rotary_mesh.py) leaves some nodes more than a radius from every pose.
    let (_, i0) = run(&[], Some(0.4));
    let nodes: Vec<f64> = (0..i0.nx)
        .map(|n| 36.0 * n as f64 / (i0.nx - 1) as f64)
        .collect();
    let (xa, xb, r) = (10.0, 14.0, 0.15);
    let mut j = Job::new(r);
    j.g0(Pose(xa, 0.0, 16.0, 0.0))
        .g1(Pose(xa, 0.0, 9.0, 0.0))
        .g1(Pose(xb, 0.0, 9.0, 0.0));
    let steps = ((xb - xa) / 0.45f64).ceil();
    let sampled =
        |x: f64| (0..=steps as usize).any(|k| (xa + (xb - xa) * k as f64 / steps - x).abs() <= r);
    let inside: Vec<usize> = (0..i0.nx)
        .filter(|&n| nodes[n] >= xa - r && nodes[n] <= xb + r)
        .collect();
    let missed = inside.iter().filter(|&&n| !sampled(nodes[n])).count();
    assert!(missed >= 2, "the premise: sampling misses {missed} nodes");
    let (a, i) = run(&j.moves, Some(0.4));
    let updated: Vec<u32> = a.frames.iter().flat_map(|f| f.ids.clone()).collect();
    let want: Vec<u32> = inside.iter().map(|&n| (n * i.na) as u32).collect();
    assert_eq!(
        updated, want,
        "ray 0 at every node under the sweep, nothing else"
    );
    let p = replay(&a);
    assert!(inside
        .iter()
        .all(|&n| (radius_at(&p, &i, n, 0) - 9.0).abs() < 1e-6));
    // Between two nodes nothing is seen: stated limit.
    let mut j = Job::new(0.15);
    j.g0(Pose(10.2, 0.0, 16.0, 0.0))
        .g1(Pose(10.2, 0.0, 9.0, 0.0));
    let (a, _) = run(&j.moves, Some(0.4));
    assert!(a.frames.is_empty());
}

#[test]
fn narrow_cutter_while_the_axis_turns() {
    // Stationary 0.3 mm cutter at z = 9 while A turns a quarter turn: every ray between
    // the start and the end must be cut at 9 within the stated pose error.
    let x = 18.0;
    let mut j = Job::new(0.15);
    j.g0(Pose(x, 0.0, 16.0, 0.0))
        .g1(Pose(x, 0.0, 9.0, 0.0))
        .g1(Pose(x, 0.0, 9.0, 90.0));
    let (a, i) = run(&j.moves, Some(0.3));
    let p = replay(&a);
    let node = i.nx / 2;
    assert_eq!(36.0 * node as f64 / (i.nx - 1) as f64, x);
    let mut cut = 0;
    for ray in 0..i.na {
        let theta = ray as f64 * a.degrees;
        let r = radius_at(&p, &i, node, ray);
        if theta <= 90.0 {
            cut += 1;
            assert!(
                r >= 9.0 - 1e-5 && r <= 9.0 + i.pose_error_mm,
                "theta {theta}: {r}"
            );
        } else {
            assert!(r > 9.99, "theta {theta}: {r}");
        }
    }
    assert!(cut > 50, "{cut}");
    assert!(i.pose_error_mm <= 0.0301, "{}", i.pose_error_mm);
}

#[test]
fn deterministic_for_any_thread_count() {
    let moves = spiral(6000);
    let base = simulate(&STOCK, &moves, &options(None, 1)).unwrap();
    assert!(!base.frames.is_empty());
    for threads in [0, 2, 3, 7, 64, 1000] {
        let a = simulate(&STOCK, &moves, &options(None, threads)).unwrap();
        assert_eq!(a.positions, base.positions, "threads {threads}");
        assert_eq!(a.indices, base.indices);
        assert_eq!(a.volume.to_bits(), base.volume.to_bits());
        assert_eq!(a.frames.len(), base.frames.len());
        for (x, y) in a.frames.iter().zip(&base.frames) {
            assert_eq!((x.t, &x.ids, &x.yz), (y.t, &y.ids, &y.yz));
        }
    }
}

/// Cutters of mixed size on a wrapped path with deep and shallow passes, big rotary steps
/// and rapids, so pruning has something to skip and something to keep.
fn busy(n: usize) -> Vec<Segment> {
    let mut v = spiral(n);
    for (k, m) in v.iter_mut().enumerate() {
        if !m.rapid {
            m.radius = [1.5, 0.4, 3.0][k / 7 % 3];
            let depth = 7.0 + 2.5 * ((k / 40) % 5) as f64 * 0.5;
            m.from = [m.from[0], 0.3 * ((k % 9) as f64 - 4.0), depth];
            m.to = [m.to[0], m.from[1] + 0.2, depth + 0.1 * (k % 3) as f64];
            m.a1 = m.a0 + 1.5 + (k % 5) as f64;
        }
    }
    // Chain the rotary angle so each move starts where the last ended.
    let mut a = 0.0;
    for m in v.iter_mut() {
        let turn = m.a1 - m.a0;
        m.a0 = a;
        m.a1 = a + turn;
        a = m.a1;
    }
    v
}

#[test]
fn pruning_drops_no_cut() {
    // The surface with every skip enabled equals brute force, which solves each ray under
    // the footprint box with no skip and no early exit: frames, positions and volume.
    let jobs = [
        ("busy", busy(3000)),
        ("sector", sector()),
        ("flutes", flutes()),
    ];
    for (name, moves) in &jobs {
        for threads in [1, 3] {
            let o = options(None, threads);
            let (a, _) = simulate_detailed(&STOCK, moves, &o).unwrap();
            let (b, _) = simulate_unpruned(&STOCK, moves, &o).unwrap();
            assert!(!a.frames.is_empty(), "{name}");
            assert_eq!(a.positions, b.positions, "{name}");
            assert_eq!(a.frames.len(), b.frames.len(), "{name}");
            for (x, y) in a.frames.iter().zip(&b.frames) {
                assert_eq!((x.t, &x.ids, &x.yz), (y.t, &y.ids, &y.yz), "{name}");
            }
            assert_eq!(a.volume.to_bits(), b.volume.to_bits(), "{name}");
        }
    }
}

#[test]
fn converges_with_the_grid() {
    // The volume of the mesh the viewer shows approaches the exact radial value as the
    // pitch shrinks (checked on the plunge fixture, whose cut edges are sharp).
    let want = radial_exact("indexed");
    let err = |g| {
        let (_, i) = run(&indexed(), Some(g));
        ((i.mesh_initial_volume - i.mesh_volume) - want).abs() / want
    };
    let (coarse, fine) = ((err(0.8) + err(0.7)) / 2.0, (err(0.1) + err(0.09)) / 2.0);
    println!("coarse {coarse} fine {fine}");
    assert!(fine < coarse / 3.0 && fine < 0.005);
}

#[test]
fn odd_input_is_an_error_not_a_panic() {
    let mut j = Job::new(3.0);
    j.g0(Pose(18.0, 0.0, 16.0, 0.0))
        .g1(Pose(18.0, 0.0, 0.0, 0.0));
    let e = simulate(&STOCK, &j.moves, &options(None, 2)).unwrap_err();
    assert!(e.contains("rotary axis") && e.contains("line 2"), "{e}");
    let mut j = Job::new(3.0);
    j.g1(Pose(18.0, 0.0, -1.0, 0.0));
    assert!(simulate(&STOCK, &j.moves, &options(None, 2)).is_err());
    let mut j = Job::new(3.0);
    j.g1(Pose(f64::NAN, 0.0, 5.0, 0.0));
    assert!(simulate(&STOCK, &j.moves, &options(None, 2)).is_err());
    let mut j = Job::new(-1.0);
    j.g1(Pose(1.0, 0.0, 5.0, 0.0));
    assert!(simulate(&STOCK, &j.moves, &options(None, 2)).is_err());
    // A rapid with NaN or at the axis cuts nothing and is accepted.
    let mut j = Job::new(3.0);
    j.g0(Pose(f64::NAN, f64::INFINITY, -3.0, f64::NAN));
    assert!(simulate(&STOCK, &j.moves, &options(None, 2)).is_ok());
    for (x0, x1, radius) in [
        (0.0, 0.0, 5.0),
        (0.0, 10.0, 0.0),
        (0.0, 10.0, f64::NAN),
        (5.0, 1.0, 3.0),
    ] {
        let bad = millroom_geom::RoundStock { x0, x1, radius, section: Default::default() };
        assert!(simulate(&bad, &[], &options(None, 1)).is_err());
    }
    for grid in [Some(0.0), Some(-1.0), Some(f64::NAN), Some(f64::INFINITY)] {
        assert!(simulate(&STOCK, &[], &options(grid, 1)).is_err());
    }
    // No moves: an untouched cylinder.
    let (a, i) = run(&[], None);
    assert!(a.frames.is_empty() && a.volume == i.initial_volume);
    // Zero radius feeds and far-away cuts do nothing; huge rotary travel stays inside the
    // piece budget and the bound grows instead.
    let mut j = Job::new(3.0);
    j.g1(Pose(500.0, 0.0, 5.0, 0.0))
        .g1(Pose(500.0, 0.0, 5.0, 1.0e7));
    let (a, i) = run(&j.moves, None);
    assert!(a.frames.is_empty());
    assert!(i.pieces <= 6_100_000, "{}", i.pieces);
    assert!(
        i.pose_error_mm > 0.03 && i.pose_error_mm < 1.0,
        "{}",
        i.pose_error_mm
    );
    let mut j = Job::new(2.0);
    j.g1(Pose(18.0, 0.0, 9.5, 0.0))
        .g1(Pose(18.0, 0.0, 9.5, 3600.0));
    let (a, i) = run(&j.moves, None);
    assert!(!a.frames.is_empty() && i.pose_error_mm <= 0.0301);
}

/// Wrap a helix of 0.2 degrees per move with a 3 mm cutter at z about 8.6.
fn spiral(n: usize) -> Vec<Segment> {
    let mut v = Vec::new();
    let (mut x, mut a, mut dir) = (1.0f64, 0.0f64, 1.0f64);
    for k in 0..n {
        let rapid = k % 1000 == 999;
        let mut nx = x + dir * 0.02;
        if !(1.0..=35.0).contains(&nx) {
            dir = -dir;
            nx = x + dir * 0.02;
        }
        let na = a + 0.2;
        let z = 8.6 + 0.4 * (k as f64 * 0.001).sin() + if rapid { 3.0 } else { 0.0 };
        v.push(Segment {
            line: k as u64 + 1,
            rapid,
            from: [x, 0.0, z],
            to: [nx, 0.0, z],
            a0: a,
            a1: na,
            radius: 1.5,
        });
        x = nx;
        a = na;
    }
    v
}

fn peak_memory_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find(|l| l.starts_with("VmHWM"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
        .unwrap_or(0.0)
        / 1024.0
}

#[test]
#[ignore = "timing: cargo test --release -- --ignored --nocapture"]
fn timing_on_130000_moves() {
    let moves = spiral(130_000);
    for threads in [1, 4, 12] {
        let t = std::time::Instant::now();
        let (a, i) = simulate_detailed(&STOCK, &moves, &options(None, threads)).unwrap();
        let took = t.elapsed();
        let payload = a.positions.len() * 4
            + a.indices.len() * 4
            + a.frames.iter().map(|f| f.ids.len() * 12).sum::<usize>();
        println!(
            "threads {threads}: {took:?}, grid {}x{}, pieces {}, updates {}, payload {:.1} MB raw, pose error {:.4} mm, peak {:.0} MB",
            i.nx, i.na, i.pieces, i.updates, payload as f64 / 1e6, i.pose_error_mm, peak_memory_mb()
        );
        assert!(peak_memory_mb() < 300.0);
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow unoptimised: cargo test --release")]
fn random_cuts_match_the_radial_model() {
    // Plunges, sectors and slots at random X offsets, rotary angles and cutter radii, on
    // the default grid, against the exact removed volume of one radius per ray. Edges fall
    // anywhere against the mesh pitch, which is what the volume pass has to be robust to.
    let mut rng = Lcg(0x9e37_79b9_7f4a_7c15);
    let mut worst = 0.0f64;
    for case in 0..90 {
        let r = rng.next(0.8, 4.5);
        let z = rng.next(5.5, 8.5);
        let a0 = rng.next(-400.0, 400.0);
        let kind = case % 3;
        let turn = if kind == 1 {
            rng.next(-170.0, 170.0)
        } else {
            0.0
        };
        let slide = if kind == 2 { rng.next(2.0, 12.0) } else { 0.0 };
        let cx = rng.next(r + 0.5, 36.0 - r - 0.5 - slide);
        let mut j = Job::new(r);
        j.g0(Pose(cx, 0.0, 16.0, a0))
            .g1(Pose(cx, 0.0, z, a0))
            .g1(Pose(cx + slide, 0.0, z, a0 + turn))
            .g0(Pose(cx + slide, 0.0, 16.0, a0 + turn));
        let want = radial_cut(10.0, r, z, turn.to_radians(), slide);
        let started = std::time::Instant::now();
        let (a, i) = run(&j.moves, None);
        let took = started.elapsed().as_secs_f64();
        let err = (removed(&a, &i) - want) / want;
        println!(
            "case {case} r {r:.2} z {z:.2} a0 {a0:.1} turn {turn:.1} slide {slide:.1}: \
             {}x{} pieces {} cells {:?} err {:+.3}% {took:.3}s",
            i.nx,
            i.na,
            i.pieces,
            i.volume_grid.map(|v| (v.2 * 1000.0).round() / 1000.0),
            100.0 * err
        );
        assert!(err.abs() < 0.003, "case {case}: {err}");
        worst = worst.max(err.abs());
    }
    println!("worst {:.3}%", 100.0 * worst);
}
