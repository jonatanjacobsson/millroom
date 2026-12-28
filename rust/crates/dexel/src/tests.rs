use super::*;
use std::f64::consts::PI;

const R: f64 = 10.0;
const STOCK: RoundStock = RoundStock {
    x0: 0.0,
    x1: 36.0,
    radius: R,
    section: millroom_geom::Section { flat: None, wall: None, tenon: None },
};
const FLUTE: f64 = 12.0;

fn opts(h: f64) -> Options {
    Options {
        grid_mm: Some(h),
        threads: 2,
    }
}

fn cut(from: [f64; 3], to: [f64; 3], a0: f64, a1: f64) -> Segment {
    Segment {
        line: 1,
        rapid: false,
        from,
        to,
        a0,
        a1,
        radius: 3.0,
    }
}

fn blank() -> f64 {
    PI * R * R * 36.0
}

fn removed(moves: &[Segment], h: f64) -> f64 {
    let s = simulate(&STOCK, moves, FLUTE, &opts(h)).unwrap();
    blank() - s.remaining_volume
}

/// The integrals of scripts/render_loop.py::reference_volume.
fn reference(name: &str) -> f64 {
    let mut total = 0.0;
    for i in 0..20000 {
        let y = (i as f64 + 0.5) * 6.0 / 20000.0 - 3.0;
        let top = (100.0 - y * y).sqrt();
        let chord = 2.0 * (9.0 - y * y).sqrt();
        total += match name {
            "sector" => chord * (top - 8.0),
            "indexed" => chord * (2.0 * top - 15.0),
            _ => (19.0 + 2.0 * chord) * (top - 8.0),
        };
    }
    total * 6.0 / 20000.0 + if name == "sector" { 54.0 * PI } else { 0.0 }
}

fn indexed() -> Vec<Segment> {
    vec![
        cut([9.0, 0.0, 16.0], [9.0, 0.0, 8.0], 0.0, 0.0),
        cut([24.0, 0.0, 16.0], [24.0, 0.0, 7.0], 90.0, 90.0),
    ]
}

fn flutes() -> Vec<Segment> {
    vec![
        cut([7.0, 0.0, 16.0], [7.0, 0.0, 8.0], -90.0, -90.0),
        cut([7.0, 0.0, 8.0], [18.0, 0.0, 8.0], -90.0, -90.0),
        cut([21.0, 0.0, 16.0], [21.0, 0.0, 8.0], 180.0, 180.0),
        cut([21.0, 0.0, 8.0], [29.0, 0.0, 8.0], 180.0, 180.0),
    ]
}

fn sector() -> Vec<Segment> {
    vec![
        cut([18.0, 0.0, 16.0], [18.0, 0.0, 8.0], 0.0, 0.0),
        cut([18.0, 0.0, 8.0], [18.0, 0.0, 8.0], 0.0, 90.0),
    ]
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

#[test]
fn blank_volume_converges_and_is_closed() {
    let exact = blank();
    let mut last = f64::INFINITY;
    for h in [1.7, 0.85, 0.425, 0.2] {
        let s = simulate(&STOCK, &[], FLUTE, &opts(h)).unwrap();
        let e = rel(s.remaining_volume, exact);
        assert!(e < 1e-9, "weighted blank is exact: {e} at {h}");
        assert!(s.mesh.is_closed());
        assert!(s.mesh.volume() > 0.0);
        // The clamped stair-step mesh approaches the cylinder as the grid is refined.
        let em = rel(s.mesh.volume(), exact);
        assert!(em < last, "mesh volume error {em} not below {last} at {h}");
        last = em;
    }
    assert!(last < 0.01, "mesh volume error {last}");
}

#[test]
fn reference_cases_are_tight() {
    for (name, moves) in [
        ("indexed", indexed()),
        ("flutes", flutes()),
        ("sector", sector()),
    ] {
        let expect = reference(name);
        let got = removed(&moves, 0.08);
        let e = rel(got, expect);
        println!(
            "{name}: removed {got:.3} expected {expect:.3} error {:.3}%",
            e * 100.0
        );
        assert!(e < 0.01, "{name}: {e}");
    }
}

#[test]
fn error_shrinks_with_the_grid() {
    for (name, moves) in [
        ("indexed", indexed()),
        ("flutes", flutes()),
        ("sector", sector()),
    ] {
        let expect = reference(name);
        let errs: Vec<f64> = [0.35, 0.2, 0.1, 0.05]
            .iter()
            .map(|&h| rel(removed(&moves, h), expect))
            .collect();
        println!("{name}: errors {errs:?}");
        // Cut faces are clipped to the cell, so the error is far below the
        // first-order envelope of a line-centre sample (0.4 h) and shrinks with h.
        for (e, h) in errs.iter().zip([0.35, 0.2, 0.1, 0.05]) {
            assert!(*e < 0.02 * h, "{name}: error {e} above 0.02 h at {h}");
        }
        assert!(errs[3] < 0.0005, "{name}: {errs:?}");
    }
}

#[test]
fn cut_below_the_axis() {
    // Tip 5 below the axis, cutter reaches z = 7: a slab through the centre.
    let moves = [cut([15.0, 0.0, -5.0], [15.0, 0.0, -5.0], 0.0, 0.0)];
    let mut want = 0.0;
    let steps = 20000;
    for i in 0..steps {
        let y = (i as f64 + 0.5) * 6.0 / steps as f64 - 3.0;
        let chord = 2.0 * (9.0 - y * y).sqrt();
        let s = (100.0 - y * y).sqrt();
        want += chord * ((7.0f64).min(s) - (-5.0f64).max(-s));
    }
    want *= 6.0 / steps as f64;
    let got = removed(&moves, 0.08);
    assert!(rel(got, want) < 0.01, "{got} vs {want}");
}

#[test]
fn undercut_keeps_the_overhang() {
    // Cutter spans z in [-2, 0]: material above z = 0 stays.
    let moves = [cut([15.0, 0.0, -2.0], [15.0, 0.0, -2.0], 0.0, 0.0)];
    let s = simulate(&STOCK, &moves, 2.0, &opts(0.08)).unwrap();
    let want = PI * 9.0 * 2.0;
    let got = blank() - s.remaining_volume;
    assert!(rel(got, want) < 0.02, "{got} vs {want}");
    assert!(s.mesh.is_closed());
    // A line over the pocket has material above it and below it, so two intervals.
    let g = Grid::new(&STOCK, 0.08);
    let mut lines = vec![Line::default(); g.n * g.n];
    let plan = plan(&STOCK, &moves, 2.0).unwrap();
    run(&g, &mut lines, &plan, 2.0, 1).unwrap();
    let j = g.n / 2;
    let k = ((-1.0 - g.lo) / g.h) as usize;
    assert!(lines[j * g.n + k].iv.is_empty() || lines[j * g.n + k].iv.len() <= 2);
    let above = ((1.0 - g.lo) / g.h) as usize;
    assert!(
        !lines[j * g.n + above].cut,
        "overhang above the cutter is untouched"
    );
}

#[test]
fn full_turn_removes_an_annulus() {
    let moves = [cut([18.0, 0.0, 8.0], [18.0, 0.0, 8.0], 0.0, 360.0)];
    let want = PI * (100.0 - 64.0) * 6.0;
    let got = removed(&moves, 0.08);
    println!("full turn: {got:.3} vs {want:.3}");
    assert!(rel(got, want) < 0.01, "{got} vs {want}");
}

#[test]
fn rapids_never_cut_and_empty_input_is_the_blank() {
    let mut rapid = indexed();
    rapid.iter_mut().for_each(|s| s.rapid = true);
    let a = simulate(&STOCK, &rapid, FLUTE, &opts(0.5)).unwrap();
    let b = simulate(&STOCK, &[], FLUTE, &opts(0.5)).unwrap();
    assert_eq!(a.remaining_volume, b.remaining_volume);
    assert_eq!(a.cuts, 0);
    assert!(rel(b.remaining_volume, blank()) < 1e-9);
}

#[test]
fn odd_input_is_an_error_not_a_panic() {
    let bad = RoundStock {
        x0: 5.0,
        x1: 5.0,
        radius: 3.0,
        section: millroom_geom::Section { flat: None, wall: None, tenon: None },
    };
    assert!(simulate(&bad, &[], FLUTE, &opts(0.5)).is_err());
    assert!(simulate(&STOCK, &[], 0.0, &opts(0.5)).is_err());
    assert!(simulate(&STOCK, &[], FLUTE, &opts(-1.0)).is_err());
    assert!(simulate(&STOCK, &[], FLUTE, &opts(1e-4)).is_err());
    let mut nan = indexed();
    nan[0].to[1] = f64::NAN;
    assert!(simulate(&STOCK, &nan, FLUTE, &opts(0.5)).is_err());
    let mut flat = indexed();
    flat[0].radius = 0.0;
    let s = simulate(&STOCK, &flat, FLUTE, &opts(0.5)).unwrap();
    assert!(s.limitations.iter().any(|l| l.contains("no tool radius")));
    // A move wholly outside the stock changes nothing.
    let far = [cut([100.0, 50.0, 50.0], [120.0, 50.0, 50.0], 0.0, 0.0)];
    let s = simulate(&STOCK, &far, FLUTE, &opts(0.5)).unwrap();
    assert!(rel(s.remaining_volume, blank()) < 1e-9);
    // Everything removed gives an empty solid.
    let all = [cut([18.0, 0.0, -40.0], [18.0, 0.0, -40.0], 0.0, 0.0)];
    let s = simulate(
        &STOCK,
        &all,
        100.0,
        &Options {
            grid_mm: Some(2.0),
            threads: 0,
        },
    );
    assert!(s.is_ok());
}

#[test]
fn meshes_are_closed_with_outward_winding() {
    for moves in [indexed(), flutes(), sector()] {
        let s = simulate(&STOCK, &moves, FLUTE, &opts(0.2)).unwrap();
        assert!(s.mesh.is_closed());
        let v = s.mesh.volume();
        assert!(v > 0.0, "inward winding");
        assert!(
            rel(v, s.remaining_volume) < 0.02,
            "{v} vs {}",
            s.remaining_volume
        );
        assert!(s.mesh.indices.len() / 3 < 2_000_000);
        assert!(s
            .mesh
            .indices
            .iter()
            .all(|&i| (i as usize) * 3 < s.mesh.positions.len()));
    }
}

#[test]
fn results_do_not_depend_on_threads() {
    let moves: Vec<Segment> = indexed()
        .into_iter()
        .chain(sector())
        .chain(flutes())
        .collect();
    let run = |t| {
        simulate(
            &STOCK,
            &moves,
            FLUTE,
            &Options {
                grid_mm: Some(0.15),
                threads: t,
            },
        )
        .unwrap()
    };
    let a = run(1);
    for t in [2, 3, 8] {
        let b = run(t);
        assert_eq!(a.remaining_volume.to_bits(), b.remaining_volume.to_bits());
        assert_eq!(a.mesh, b.mesh);
    }
}

#[test]
fn adaptive_grid_is_within_two_hundredths_of_a_percent() {
    for (name, moves) in [
        ("indexed", indexed()),
        ("flutes", flutes()),
        ("sector", sector()),
    ] {
        let s = simulate(
            &STOCK,
            &moves,
            FLUTE,
            &Options {
                grid_mm: None,
                threads: 2,
            },
        )
        .unwrap();
        let h = s.resolution.unwrap();
        assert!(h > 0.0 && h < 0.5, "{h}");
        let e = rel(blank() - s.remaining_volume, reference(name));
        println!(
            "adaptive h {h:.4}: {name} error {:.4}% , {} tris",
            e * 100.0,
            s.mesh.indices.len() / 3
        );
        assert!(e < 0.0002, "{name}: {e}");
        assert!(s.mesh.is_closed());
    }
}

#[test]
fn angle_split_keeps_the_stated_bound() {
    let seg = cut([18.0, 0.0, 8.0], [18.0, 0.0, 8.0], 0.0, 90.0);
    let coarse = subdivisions(&seg, FLUTE, 0.1);
    let fine = subdivisions(&seg, FLUTE, 0.01);
    assert!(fine > coarse && coarse > 1);
    assert_eq!(
        subdivisions(&cut([0.0; 3], [5.0, 0.0, 0.0], 30.0, 30.0), FLUTE, 0.1),
        1
    );
}

#[test]
#[ignore]
fn timing_many_short_moves() {
    // 400 000 moves of 0.08 mm: a raster over the top of the stock at A = 0.
    let mut moves = Vec::new();
    let mut x = 2.0;
    let mut dir = 1.0;
    let mut y = -7.0;
    while moves.len() < 400_000 {
        let nx = x + dir * 0.08;
        moves.push(cut([x, y, 9.0], [nx, y, 9.0], 0.0, 0.0));
        x = nx;
        if x > 34.0 || x < 2.0 {
            dir = -dir;
            y += 0.7;
            if y > 7.0 {
                y = -7.0;
            }
        }
    }
    let t = std::time::Instant::now();
    let s = simulate(
        &STOCK,
        &moves,
        FLUTE,
        &Options {
            grid_mm: None,
            threads: 2,
        },
    )
    .unwrap();
    println!(
        "{} moves: {:.2?}, h {:.4}, {} tris, volume {:.1}",
        moves.len(),
        t.elapsed(),
        s.resolution.unwrap(),
        s.mesh.indices.len() / 3,
        s.remaining_volume
    );
    assert!(s.mesh.is_closed());
}

/// Removed volume of a flat cutter whose tip is at radius `rho` from the axis
/// and that moves `len` along X, by integrating over the cutter width `m`.
fn plunge_volume(rho: f64, len: f64) -> f64 {
    let steps = 40000;
    let mut v = 0.0;
    for i in 0..steps {
        let m = (i as f64 + 0.5) * 6.0 / steps as f64 - 3.0;
        let s = (R * R - m * m).sqrt();
        let along = ((rho + FLUTE).min(s) - rho.max(-s)).max(0.0);
        v += (len + 2.0 * (9.0 - m * m).sqrt()) * along;
    }
    v * 6.0 / steps as f64
}

#[test]
fn faces_at_arbitrary_offsets_and_angles() {
    // The removed volume does not depend on A, so every random offset and angle
    // has the same kind of analytic answer.
    let mut seed = 12345u64;
    let mut rnd = |a: f64, b: f64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        a + (b - a) * ((seed >> 11) as f64 / (1u64 << 53) as f64)
    };
    let hs = [0.35, 0.2, 0.1];
    let mut worst = [0.0f64; 3];
    for _ in 0..24 {
        let (rho, a, x) = (rnd(-6.0, 9.5), rnd(0.0, 360.0), rnd(8.0, 22.0));
        let len = if rnd(0.0, 1.0) < 0.5 {
            0.0
        } else {
            rnd(1.0, 8.0)
        };
        let moves = [cut([x, 0.0, rho], [x + len, 0.0, rho], a, a)];
        let want = plunge_volume(rho, len);
        for (i, &h) in hs.iter().enumerate() {
            let e = (removed(&moves, h) - want).abs() / want;
            assert!(e < 0.02 * h.max(0.1) + 0.003, "rho {rho} a {a} h {h}: {e}");
            worst[i] = worst[i].max(e);
        }
    }
    println!("worst error at h {hs:?}: {worst:?}");
    assert!(worst[2] < worst[0] && worst[2] < 0.005, "{worst:?}");
}

#[test]
#[ignore]
fn scan_grids() {
    for h in [0.2, 0.15, 0.12, 0.1, 0.08, 0.065, 0.05, 0.04] {
        let mut row = format!("h {h}:");
        for (name, moves) in [
            ("indexed", indexed()),
            ("flutes", flutes()),
            ("sector", sector()),
        ] {
            let t = std::time::Instant::now();
            let s = simulate(&STOCK, &moves, FLUTE, &opts(h)).unwrap();
            let e = rel(blank() - s.remaining_volume, reference(name));
            row += &format!(
                " {name} {:.4}% {}k tri {:.0?};",
                e * 100.0,
                s.mesh.indices.len() / 3000,
                t.elapsed()
            );
        }
        println!("{row}");
    }
}

#[test]
#[ignore]
fn scan_signed() {
    for h in [0.1, 0.07, 0.05, 0.04, 0.03] {
        let mut row = format!("h {h}:");
        for (rho, a) in [(8.0, 0.0), (7.0, 90.0), (8.0, 37.0), (9.5, 0.0)] {
            let moves = [cut([20.0, 0.0, rho], [20.0, 0.0, rho], a, a)];
            let want = plunge_volume(rho, 0.0);
            let e = (removed(&moves, h) - want) / want;
            row += &format!(" rho {rho} a {a}: {:+.4}%;", e * 100.0);
        }
        println!("{row}");
    }
}

#[test]
fn thin_cutter_is_sampled_at_centres() {
    let thin = Segment {
        radius: 0.8,
        ..cut([18.0, 0.0, 8.0], [18.0, 0.0, 8.0], 0.0, 0.0)
    };
    let s = simulate(&STOCK, &[thin], FLUTE, &opts(0.3)).unwrap();
    assert!(s.mesh.is_closed());
    let removed = blank() - s.remaining_volume;
    assert!(removed > 0.0 && removed < 20.0, "{removed}");
    assert!(s
        .limitations
        .iter()
        .any(|l| l.contains("sampled at line centres")));
}

#[test]
fn a_square_pipe_starts_with_its_own_shape_and_is_cut_through_one_wall() {
    let bar = RoundStock { x0: 0.0, x1: 40.0, radius: 20f64.hypot(15.0), section: millroom_geom::Section { flat: Some([20.0, 15.0]), wall: Some(3.0), tenon: None } };
    let opts = Options { grid_mm: Some(0.25), threads: 2 };
    let full = 40.0 * (40.0 * 30.0 - 34.0 * 24.0);
    let none = simulate(&bar, &[], FLUTE, &opts).unwrap();
    assert!((none.remaining_volume / full - 1.0).abs() < 0.01, "{} {full}", none.remaining_volume);
    let p = &none.mesh.positions;
    assert!((0..p.len() / 3).all(|i| p[3 * i + 1].abs() < 20.0 + 1e-9 && p[3 * i + 2].abs() < 15.0 + 1e-9));
    // a 6 mm hole down to the middle takes one wall only
    let hole = Segment { line: 1, rapid: false, from: [20.0, 0.0, 20.0], to: [20.0, 0.0, 0.0], a0: 0.0, a1: 0.0, radius: 3.0 };
    let cut = simulate(&bar, &[hole], FLUTE, &opts).unwrap();
    let gone = none.remaining_volume - cut.remaining_volume;
    assert!((gone / (std::f64::consts::PI * 9.0 * 3.0) - 1.0).abs() < 0.03, "{gone}");
}
