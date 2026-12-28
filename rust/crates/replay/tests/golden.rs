mod common;
use common::*;
use millroom_replay::simulate_detailed;
use std::hash::{Hash, Hasher};

fn digest(name: &str, moves: &[millroom_geom::Segment], grid: Option<f64>) -> String {
    let (a, i) = simulate_detailed(&STOCK, moves, &options(grid, 3)).unwrap();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    a.positions.iter().for_each(|v| v.to_bits().hash(&mut h));
    a.indices.hash(&mut h);
    for f in &a.frames {
        f.t.hash(&mut h);
        f.ids.hash(&mut h);
        f.yz.iter().for_each(|v| v.to_bits().hash(&mut h));
    }
    a.volume.to_bits().hash(&mut h);
    i.initial_volume.to_bits().hash(&mut h);
    i.mesh_volume.to_bits().hash(&mut h);
    i.limitations.hash(&mut h);
    format!("{name} {grid:?} {:016x} pieces {}", h.finish(), i.pieces)
}

/// Digests of the flat-path output (positions, triangles, frames, volumes, text) recorded
/// from the engine before shaped tips were added: the flat path must stay byte-identical.
const GOLDEN: &str = "sector None 75927506eafa34ea pieces 225
sector Some(0.1) 9f938eb3ae194d1a pieces 901
indexed None 4fb75ec9cdf00dfc pieces 2
indexed Some(0.1) feb1944b1f5627bf pieces 2
flutes None de794cfc39a8c382 pieces 4
flutes Some(0.1) b599389b2fe87d2b pieces 4
mixed None d0347c1e1bbdb3dc pieces 32400";

#[test]
fn golden_digests() {
    let mut out = Vec::new();
    for n in ["sector", "indexed", "flutes"] {
        for g in [None, Some(0.1)] {
            out.push(digest(n, &fixture(n), g));
        }
    }
    let mut v = Vec::new();
    for k in 0..3000usize {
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
    out.push(digest("mixed", &v, None));
    assert_eq!(out.join("\n"), GOLDEN);
}
