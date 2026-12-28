//! Shaped cutters against references that share no code with the engine: brute-force sampling of
//! cutter poses (the cutter is tested as a solid of revolution, `h(r) <= s <= flute`) and exact
//! integrals.
use super::*;
use std::f64::consts::PI;

const R: f64 = 10.0;
const STOCK: RoundStock = RoundStock {
    x0: 0.0,
    x1: 36.0,
    radius: R,
    section: millroom_geom::Section { flat: None, wall: None, tenon: None },
};

fn opts(h: f64) -> Options {
    Options {
        grid_mm: Some(h),
        threads: 2,
    }
}

fn seg(from: [f64; 3], to: [f64; 3], a0: f64, a1: f64) -> Segment {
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

/// Tool index and the (tip, axis) poses along one move.
type Poses = (usize, Vec<([f64; 3], [f64; 2])>);

fn ball() -> Cutter {
    Cutter {
        tip: Tip::Ball,
        diameter: 6.0,
        flute: 12.0,
    }
}
fn vee() -> Cutter {
    Cutter {
        tip: Tip::Vee {
            tip_radius: 0.0,
            angle: 30.0,
        },
        diameter: 6.0,
        flute: 12.0,
    }
}
fn taper() -> Cutter {
    Cutter {
        tip: Tip::TaperedBall {
            tip_radius: 1.0,
            angle: 10.0,
        },
        diameter: 6.0,
        flute: 14.0,
    }
}
fn bull() -> Cutter {
    Cutter {
        tip: Tip::Bull(1.0),
        diameter: 6.0,
        flute: 12.0,
    }
}
fn flat() -> Cutter {
    Cutter {
        tip: Tip::Flat,
        diameter: 6.0,
        flute: 12.0,
    }
}

fn blank() -> f64 {
    PI * R * R * 36.0
}

fn removed_with(moves: &[(Segment, usize)], tools: &[Cutter], h: f64) -> (f64, Solid) {
    let segs: Vec<Segment> = moves.iter().map(|m| m.0).collect();
    let ids: Vec<u16> = moves.iter().map(|m| m.1 as u16).collect();
    let shank: Vec<f64> = tools.iter().map(|c| c.radius()).collect();
    let s = simulate_tools(&STOCK, &segs, tools, &shank, &ids, &opts(h)).unwrap();
    (blank() - s.remaining_volume, s)
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

/// Largest radius of the cutter at height `s`, by bisection on `Cutter::height`.
fn rstar(c: &Cutter, s: f64) -> Option<f64> {
    if s < 0.0 || s > c.flute {
        return None;
    }
    let (mut lo, mut hi) = (0.0, c.radius());
    if c.height(hi)? <= s {
        return Some(hi);
    }
    for _ in 0..60 {
        let m = 0.5 * (lo + hi);
        if c.height(m)? <= s {
            lo = m;
        } else {
            hi = m;
        }
    }
    Some(lo)
}

/// Removed volume by sampling `poses` cutter poses per move and merging the X intervals on every
/// line of a `step` grid (cell centres inside the circle, scaled to the exact circle area).
fn brute(moves: &[(Segment, usize)], tools: &[Cutter], step: f64, poses: usize) -> f64 {
    let n = (2.0 * R / step).round() as usize;
    let h = 2.0 * R / n as f64;
    let mut total = 0.0;
    let mut area = 0.0;
    // Pose list per move in the material frame: tip, axis.
    let mut samples: Vec<Poses> = Vec::new();
    for (m, t) in moves.iter().filter(|m| !m.0.rapid) {
        let steps = if m.from == m.to && m.a0 == m.a1 {
            1
        } else {
            poses
        };
        let v: Vec<_> = (0..=steps)
            .map(|i| {
                let u = i as f64 / steps as f64;
                let p = [
                    m.from[0] + u * (m.to[0] - m.from[0]),
                    m.from[1] + u * (m.to[1] - m.from[1]),
                    m.from[2] + u * (m.to[2] - m.from[2]),
                ];
                let a = m.a0 + u * (m.a1 - m.a0);
                let tip = material(p, a);
                let ax = material([0.0, 0.0, 1.0], a);
                (tip, [ax[1], ax[2]])
            })
            .collect();
        samples.push((*t, v));
    }
    for j in 0..n {
        let y = -R + (j as f64 + 0.5) * h;
        for k in 0..n {
            let z = -R + (k as f64 + 0.5) * h;
            if y.hypot(z) > R {
                continue;
            }
            area += h * h;
            let mut ivs: Vec<(f64, f64)> = Vec::new();
            for (t, poses) in &samples {
                let c = &tools[*t];
                for (tip, e) in poses {
                    let (dy, dz) = (y - tip[1], z - tip[2]);
                    let s = dy * e[0] + dz * e[1];
                    let m = -dy * e[1] + dz * e[0];
                    if let Some(rs) = rstar(c, s) {
                        let w2 = rs * rs - m * m;
                        if w2 > 0.0 {
                            let w = w2.sqrt();
                            ivs.push((tip[0] - w, tip[0] + w));
                        }
                    }
                }
            }
            ivs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut cur: Option<(f64, f64)> = None;
            let mut len = 0.0;
            let push = |iv: (f64, f64), len: &mut f64| {
                *len += (iv.1.min(STOCK.x1) - iv.0.max(STOCK.x0)).max(0.0)
            };
            for iv in ivs {
                match cur {
                    Some((a, b)) if iv.0 <= b => cur = Some((a, b.max(iv.1))),
                    Some(c) => {
                        push(c, &mut len);
                        cur = Some(iv);
                    }
                    None => cur = Some(iv),
                }
            }
            if let Some(c) = cur {
                push(c, &mut len);
            }
            total += len * h * h;
        }
    }
    total * PI * R * R / area
}

/// Vertical plunge or horizontal groove along X of a shaped tip. Integral over the plane of the
/// height between the cylinder top and the lowest cutter surface, for a cutter at constant height.
fn groove(c: &Cutter, x0: f64, x1: f64, tip_z: f64) -> f64 {
    let steps = 1200;
    let (wx0, wx1) = (x0 - c.radius(), x1 + c.radius());
    let (dx, dy) = ((wx1 - wx0) / steps as f64, 2.0 * c.radius() / steps as f64);
    let mut v = 0.0;
    for i in 0..steps {
        let x = wx0 + (i as f64 + 0.5) * dx;
        for j in 0..steps {
            let y = -c.radius() + (j as f64 + 0.5) * dy;
            let along = (x0 - x).max(x - x1).max(0.0);
            let d = along.hypot(y);
            let Some(hh) = c.height(d) else { continue };
            if x < STOCK.x0 || x > STOCK.x1 {
                continue;
            }
            // Material with z in [tip_z + hh, tip_z + flute] and inside the cylinder.
            let top = (R * R - y * y).sqrt();
            let bottom = (tip_z + hh).max(-top);
            let upper = (tip_z + c.flute).min(top);
            v += (upper - bottom).max(0.0) * dx * dy;
        }
    }
    v
}

#[test]
fn plunge_and_groove_match_the_integral() {
    for (name, c) in [
        ("ball", ball()),
        ("vee", vee()),
        ("tapered ball", taper()),
        ("bull", bull()),
    ] {
        for (kind, x1) in [("plunge", 18.0), ("groove", 26.0)] {
            let moves = [(seg([18.0, 0.0, 8.0], [x1, 0.0, 8.0], 0.0, 0.0), 0)];
            let want = groove(&c, 18.0, x1, 8.0);
            let mut errs = Vec::new();
            for h in [0.2, 0.1, 0.05] {
                errs.push(rel(removed_with(&moves, &[c], h).0, want));
            }
            println!("{name} {kind}: removed {want:.4} mm3, errors at h 0.2/0.1/0.05: {errs:.5?}");
            assert!(errs[2] < 0.006, "{name} {kind}: {errs:?}");
            assert!(errs[2] <= errs[0] * 1.1 + 1e-4, "{name} {kind}: {errs:?}");
        }
    }
}

#[test]
fn flat_cutter_in_tool_mode_equals_the_flat_engine() {
    let moves = [
        seg([9.0, 0.0, 16.0], [9.0, 0.0, 8.0], 0.0, 0.0),
        seg([9.0, 0.0, 8.0], [20.0, 0.0, 8.0], 0.0, 0.0),
        seg([24.0, 0.0, 8.0], [24.0, 0.0, 8.0], 0.0, 90.0),
    ];
    let a = simulate(&STOCK, &moves, 12.0, &opts(0.1)).unwrap();
    let tooled: Vec<(Segment, usize)> = moves.iter().map(|m| (*m, 0)).collect();
    let (_, b) = removed_with(&tooled, &[flat()], 0.1);
    assert_eq!(a.remaining_volume.to_bits(), b.remaining_volume.to_bits());
    assert_eq!(a.mesh, b.mesh);
}

#[test]
fn sloped_moves_match_pose_sampling() {
    for (name, c) in [("ball", ball()), ("vee", vee()), ("tapered", taper())] {
        let moves = [(seg([8.0, 0.0, 10.0], [26.0, 0.0, 7.0], 0.0, 0.0), 0)];
        let want = brute(&moves, &[c], 0.04, 1500);
        let got = removed_with(&moves, &[c], 0.05).0;
        println!(
            "sloped {name}: {got:.3} vs sampled {want:.3}: {:.4}",
            rel(got, want)
        );
        assert!(rel(got, want) < 0.01, "{name}");
    }
}

#[test]
fn ring_cut_around_the_cylinder_matches_the_pappus_integral() {
    // Ball centre 3 mm above the tip; the tip at radius 8 cuts 2 mm into the cylinder.
    let (rho, d) = (3.0f64, 11.0f64);
    let steps = 200_000;
    let mut want = 0.0;
    for i in 0..steps {
        let x = (i as f64 + 0.5) * 2.0 * rho / steps as f64 - rho;
        let low = d - (rho * rho - x * x).sqrt();
        if low < R {
            want += PI * (R * R - low * low) * 2.0 * rho / steps as f64;
        }
    }
    let moves = [(seg([18.0, 0.0, 8.0], [18.0, 0.0, 8.0], 0.0, 360.0), 0)];
    let mut errs = Vec::new();
    for h in [0.2, 0.1, 0.05] {
        errs.push(rel(removed_with(&moves, &[ball()], h).0, want));
    }
    println!("ball ring {want:.4} mm3: errors at h 0.2/0.1/0.05: {errs:.5?}");
    assert!(errs[2] < 0.005 && errs[2] < errs[0], "{errs:?}");
    // Ten turns of A in 36 degree moves give the same ring.
    let steps: Vec<(Segment, usize)> = (0..10)
        .map(|i| {
            (
                seg(
                    [18.0, 0.0, 8.0],
                    [18.0, 0.0, 8.0],
                    36.0 * i as f64,
                    36.0 * (i + 1) as f64,
                ),
                0,
            )
        })
        .collect();
    let split = removed_with(&steps, &[ball()], 0.1).0;
    assert!(rel(split, want) < 0.006, "{split} vs {want}");
}

#[test]
fn a_and_xyz_change_together() {
    // A spiral groove: A turns 150 degrees while X advances and the tip dips.
    let moves = [
        (seg([10.0, 0.0, 12.0], [10.0, 0.0, 8.5], 0.0, 0.0), 0),
        (seg([10.0, 0.0, 8.5], [24.0, 0.0, 7.5], 0.0, 150.0), 0),
    ];
    let want = brute(&moves, &[ball()], 0.05, 3000);
    let mut errs = Vec::new();
    for h in [0.2, 0.1, 0.05] {
        errs.push(rel(removed_with(&moves, &[ball()], h).0, want));
    }
    println!("ball spiral {want:.3} mm3: errors at h 0.2/0.1/0.05: {errs:.5?}");
    assert!(errs[2] < 0.01, "{errs:?}");
}

#[test]
fn undercut_from_another_angle_is_kept_exactly() {
    // A ball at A = 0 sinks into the top; a vee at A = 90 cuts a side groove under the overhang
    // left by it; a bull nose at A = 200 crosses both. The lines along X keep every overhang.
    let tools = [ball(), vee(), bull()];
    let moves = [
        (seg([14.0, 0.0, 12.0], [14.0, 0.0, 6.0], 0.0, 0.0), 0),
        (seg([10.0, 0.0, 6.5], [22.0, 0.0, 6.5], 90.0, 90.0), 1),
        (seg([13.0, 0.0, 12.0], [13.0, 0.0, 7.0], 200.0, 200.0), 2),
        (seg([13.0, 0.0, 7.0], [17.0, 0.0, 7.0], 200.0, 200.0), 2),
    ];
    let want = brute(&moves, &tools, 0.04, 400);
    let (got, s) = removed_with(&moves, &tools, 0.05);
    println!("three angles: {got:.3} vs {want:.3}: {:.4}", rel(got, want));
    assert!(rel(got, want) < 0.01);
    assert!(s.mesh.is_closed());
}

#[test]
fn each_move_uses_its_own_cutter() {
    let a = [(seg([18.0, 0.0, 8.0], [18.0, 0.0, 8.0], 0.0, 0.0), 0)];
    let b = [(seg([18.0, 0.0, 8.0], [18.0, 0.0, 8.0], 0.0, 0.0), 1)];
    let tools = [ball(), vee()];
    let (va, _) = removed_with(&a, &tools, 0.1);
    let (vb, _) = removed_with(&b, &tools, 0.1);
    assert!((va - vb).abs() > 1.0);
    assert!(rel(va, groove(&ball(), 18.0, 18.0, 8.0)) < 0.01);
    assert!(rel(vb, groove(&vee(), 18.0, 18.0, 8.0)) < 0.01);
}

#[test]
fn shank_strike_is_reported_and_not_cut() {
    // 4 mm flute on a cutter whose tip sits 6 mm below the axis: the shank runs through the
    // cylinder above the flute.
    let short = Cutter {
        flute: 4.0,
        ..ball()
    };
    let moves = [(seg([18.0, 0.0, -6.0], [18.0, 0.0, -6.0], 0.0, 0.0), 0)];
    let (got, s) = removed_with(&moves, &[short], 0.1);
    let free = groove(&short, 18.0, 18.0, -6.0);
    assert!(rel(got, free) < 0.02, "{got} vs {free}");
    let note = s.limitations.iter().find(|l| l.contains("SHANK STRIKE"));
    assert!(note.is_some(), "{:?}", s.limitations);
    // A cutter whose flute covers the whole reach never strikes.
    let high = [(seg([18.0, 0.0, 8.0], [18.0, 0.0, 8.0], 0.0, 0.0), 0)];
    let (_, ok) = removed_with(&high, &[ball()], 0.1);
    assert!(!ok.limitations.iter().any(|l| l.contains("SHANK STRIKE")));
}

#[test]
fn plunge_flute_clears_the_shank_path() {
    // The flute sweeps the whole column on the way down, so the shank (as wide as the cutter)
    // never meets material: no strike, same volume as with a flute long enough to cover the reach.
    let short = Cutter {
        flute: 4.0,
        ..ball()
    };
    let moves = [(seg([18.0, 0.0, 12.0], [18.0, 0.0, 5.0], 0.0, 0.0), 0)];
    let long = Cutter {
        flute: 24.0,
        ..ball()
    };
    for grid in [0.2, 0.1, 0.05] {
        let (got, s) = removed_with(&moves, &[short], grid);
        let (want, _) = removed_with(&moves, &[long], grid);
        assert!((got - want).abs() < 1e-6, "{grid}: {got} vs {want}");
        assert!(
            !s.limitations.iter().any(|l| l.contains("SHANK STRIKE")),
            "{grid}: {:?}",
            s.limitations
        );
    }
}

#[test]
fn shank_arriving_before_the_flute_is_still_a_strike() {
    // The tip retracts upward from a depth where the shank already sits in the stock (the start
    // pose was reached by a rapid): the shank leads, so the strike is real and the material kept.
    let short = Cutter {
        flute: 4.0,
        ..ball()
    };
    let moves = [(seg([18.0, 0.0, 5.0], [18.0, 0.0, 12.0], 0.0, 0.0), 0)];
    let (got, s) = removed_with(&moves, &[short], 0.1);
    assert!(
        s.limitations.iter().any(|l| l.contains("SHANK STRIKE")),
        "{:?}",
        s.limitations
    );
    assert!(got > 0.0);
}

#[test]
fn three_angle_mesh_with_flat_tools_is_closed() {
    let tools = [flat(), flat(), flat()];
    let moves = [
        (seg([14.0, 0.0, 12.0], [14.0, 0.0, 6.0], 0.0, 0.0), 0),
        (seg([10.0, 0.0, 6.5], [22.0, 0.0, 6.5], 90.0, 90.0), 1),
        (seg([13.0, 0.0, 12.0], [13.0, 0.0, 7.0], 200.0, 200.0), 2),
        (seg([13.0, 0.0, 7.0], [17.0, 0.0, 7.0], 200.0, 200.0), 2),
    ];
    let (_, s) = removed_with(&moves, &tools, 0.05);
    assert!(s.mesh.is_closed());
}

/// What `part_check` demands: after welding at 1e-7 mm every directed edge is used once and has
/// its opposite, and no face collapses.
fn strictly_manifold(m: &millroom_geom::Mesh) -> Result<(), String> {
    use std::collections::{HashMap, HashSet};
    let weld = |i: u32| {
        let p = &m.positions[3 * i as usize..3 * i as usize + 3];
        [0, 1, 2].map(|k| (p[k] / 1e-7).round() as i64)
    };
    let mut ids: HashMap<[i64; 3], u32> = HashMap::new();
    let mut map = |i: u32| {
        let n = ids.len() as u32;
        *ids.entry(weld(i)).or_insert(n)
    };
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    for t in m.indices.as_chunks::<3>().0 {
        let c = [map(t[0]), map(t[1]), map(t[2])];
        if c[0] == c[1] || c[1] == c[2] || c[0] == c[2] {
            return Err("a face collapses when welded".into());
        }
        for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
            if !seen.insert((a, b)) {
                return Err(format!("directed edge {a}->{b} used twice"));
            }
        }
    }
    for &(a, b) in &seen {
        if !seen.contains(&(b, a)) {
            return Err(format!("edge {a}->{b} has no opposite"));
        }
    }
    Ok(())
}

fn signed_volume(m: &millroom_geom::Mesh) -> f64 {
    let p = |i: u32| {
        let k = 3 * i as usize;
        [m.positions[k], m.positions[k + 1], m.positions[k + 2]]
    };
    m.indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

#[test]
fn meshes_stay_manifold_where_columns_touch_diagonally() {
    // Three indexed angles with flat tools, and a ball ring walked in 10 degree steps: both leave
    // channels that meet columns only along an edge.
    let tools = [flat(), flat(), flat(), ball()];
    let mut moves = vec![
        (seg([14.0, 0.0, 12.0], [14.0, 0.0, 6.0], 0.0, 0.0), 0),
        (seg([10.0, 0.0, 6.5], [22.0, 0.0, 6.5], 90.0, 90.0), 1),
        (seg([13.0, 0.0, 12.0], [13.0, 0.0, 7.0], 200.0, 200.0), 2),
        (seg([13.0, 0.0, 7.0], [17.0, 0.0, 7.0], 200.0, 200.0), 2),
    ];
    for h in [0.2, 0.1] {
        let (_, s) = removed_with(&moves, &tools, h);
        strictly_manifold(&s.mesh).unwrap_or_else(|e| panic!("3 angles, grid {h}: {e}"));
    }
    moves.clear();
    moves.push((seg([18.0, 0.0, 12.0], [18.0, 0.0, 7.0], 0.0, 0.0), 3));
    for a in 0..36 {
        let (a0, a1) = (10.0 * a as f64, 10.0 * (a + 1) as f64);
        moves.push((
            seg(
                [18.0 + a0 / 60.0, 0.0, 7.0],
                [18.0 + a1 / 60.0, 0.0, 7.0],
                a0,
                a1,
            ),
            3,
        ));
    }
    for h in [0.2, 0.1] {
        let (got, s) = removed_with(&moves, &tools, h);
        strictly_manifold(&s.mesh).unwrap_or_else(|e| panic!("ring, grid {h}: {e}"));
        // The mesh volume differs from the exact one only by the stair-step half cell (3e-4 at
        // grid 0.2); the repair itself moves vertices by micrometres.
        let (mesh, exact) = (signed_volume(&s.mesh), s.remaining_volume);
        assert!((mesh - exact).abs() < 5e-4 * exact, "{mesh} vs {exact}");
        let _ = got;
    }
}

#[test]
fn bad_tool_input_is_an_error() {
    let m = [seg([1.0, 0.0, 1.0], [2.0, 0.0, 1.0], 0.0, 0.0)];
    let o = opts(0.5);
    assert!(simulate_tools(&STOCK, &m, &[ball()], &[3.0], &[], &o).is_err());
    assert!(simulate_tools(&STOCK, &m, &[ball()], &[3.0], &[1], &o).is_err());
    assert!(simulate_tools(&STOCK, &m, &[ball()], &[], &[0], &o).is_err());
    assert!(simulate_tools(&STOCK, &m, &[ball()], &[-1.0], &[0], &o).is_err());
}

/// A finishing spiral: A turns 1 degree per move while X advances `pitch` per turn.
fn spiral(tool_ids: usize) -> Vec<(Segment, usize)> {
    let (pitch, per_turn) = (0.3, 360);
    let mut v = Vec::new();
    let mut x = 3.0;
    let mut a = 0.0;
    while x < 33.0 {
        let nx = x + pitch / per_turn as f64;
        v.push((seg([x, 0.0, 8.5], [nx, 0.0, 8.5], a, a + 1.0), tool_ids));
        x = nx;
        a += 1.0;
    }
    v
}

#[test]
#[ignore]
fn timing_spiral() {
    let moves = spiral(0);
    println!("{} moves", moves.len());
    for (name, c) in [
        ("flat", flat()),
        ("ball", ball()),
        ("taper", taper()),
        ("vee", vee()),
    ] {
        let t = std::time::Instant::now();
        let segs: Vec<Segment> = moves.iter().map(|m| m.0).collect();
        let ids = vec![0u16; segs.len()];
        let s = simulate_tools(
            &STOCK,
            &segs,
            &[c],
            &[c.radius()],
            &ids,
            &Options {
                grid_mm: None,
                threads: 4,
            },
        )
        .unwrap();
        println!(
            "{name}: {:.2?}, h {:.4}, removed {:.1}, tris {}",
            t.elapsed(),
            s.resolution.unwrap(),
            blank() - s.remaining_volume,
            s.mesh.indices.len() / 3
        );
    }
}
