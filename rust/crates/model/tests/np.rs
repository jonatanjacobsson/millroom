//! Against the recorded answers of numpy and scipy (`make_np.py`).
use millroom_model::np::{self, grid, grid::Grid, KdTree, Rng};
use serde_json::{from_value, Value};
use std::io::Read;

fn recorded() -> Value {
    let raw = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/np.json.gz")).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(&raw[..]).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn get<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    from_value(v.clone()).unwrap()
}

fn close(a: &[f64], b: &[f64], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    for (i, (a, b)) in a.iter().zip(b).enumerate() {
        assert!((a - b).abs() <= 1e-12 * b.abs().max(1.0), "{what} {i}: {a} {b}");
    }
}

#[test]
fn random_numbers() {
    for r in recorded()["rng"].as_array().unwrap() {
        let seed = r["seed"].as_u64().unwrap();
        assert_eq!(Rng::new(seed).randoms(5), get::<Vec<f64>>(&r["random"]));
        assert_eq!(Rng::new(seed).choice(&get::<Vec<f64>>(&r["p"]), 30), get::<Vec<usize>>(&r["choice"]));
        for (n, size, ids) in get::<Vec<(usize, usize, Vec<usize>)>>(&r["samples"]) {
            assert_eq!(Rng::new(seed).sample(n, size), ids, "{seed} {n} {size}");
        }
    }
}

#[test]
fn numbers() {
    let all = recorded();
    for s in all["sums"].as_array().unwrap() {
        let v: Vec<f64> = get(&s["v"]);
        assert_eq!(np::sum(&v), s["sum"].as_f64().unwrap(), "{}", v.len());
        if !v.is_empty() {
            close(&[0.0, 5.0, 33.3, 50.0, 95.0, 100.0].map(|q| np::percentile(&v, q)), &get::<Vec<f64>>(&s["q"]), "q");
        }
    }
    let l = &all["lines"];
    let (xs, ys): (Vec<f64>, Vec<f64>) = (get(&l["xs"]), get(&l["ys"]));
    let x: Vec<f64> = get(&l["x"]);
    close(&x.iter().map(|x| np::interp(*x, &xs, &ys)).collect::<Vec<_>>(), &get::<Vec<f64>>(&l["interp"]), "interp");
    for (a, b, n, v) in get::<Vec<(f64, f64, usize, Vec<f64>)>>(&l["linspace"]) {
        assert_eq!(np::linspace(a, b, n), v);
    }
    for (a, b, s, v) in get::<Vec<(f64, f64, f64, Vec<f64>)>>(&l["arange"]) {
        assert_eq!(np::arange(a, b, s), v);
    }
    for (v, n, r) in get::<Vec<(f64, i32, f64)>>(&l["round"]) {
        assert_eq!(np::round(v, n), r);
    }
    let u = np::unique(&get::<Vec<[i64; 3]>>(&all["unique"]["rows"]));
    assert_eq!(u.first, get::<Vec<usize>>(&all["unique"]["first"]));
    assert_eq!(u.inverse, get::<Vec<usize>>(&all["unique"]["inverse"]));
    assert_eq!(u.counts, get::<Vec<usize>>(&all["unique"]["counts"]));
    let mut hull = np::hull(&get::<Vec<[f64; 2]>>(&all["hull"]["points"]));
    hull.sort_unstable();
    assert_eq!(hull, get::<Vec<usize>>(&all["hull"]["corners"]));
}

#[test]
fn grids() {
    for g in recorded()["grids"].as_array().unwrap() {
        let shape = get(&g["shape"]);
        let mask = Grid { shape, data: get::<Vec<u8>>(&g["mask"]).iter().map(|v| *v == 1).collect() };
        let d = grid::distance(&mask, 0.37);
        close(&d.data, &get::<Vec<f64>>(&g["distance"]), "distance");
        assert_eq!(grid::label(&mask, false).0.data, get::<Vec<u32>>(&g["faces"]));
        assert_eq!(grid::label(&mask, true).0.data, get::<Vec<u32>>(&g["corners"]));
        let filled: Vec<u8> = grid::fill_holes(&mask).data.iter().map(|v| *v as u8).collect();
        assert_eq!(filled, get::<Vec<u8>>(&g["filled"]));
        close(&grid::maximum3(&d).data, &get::<Vec<f64>>(&g["max"]), "max");
        let at: Vec<[f64; 3]> = get(&g["at"]);
        let v: Vec<f64> = at.iter().map(|p| grid::linear(&d, *p, -5.0)).collect();
        close(&v, &get::<Vec<f64>>(&g["linear"]), "linear");
    }
}

#[test]
fn neighbours() {
    let all = recorded();
    let t = &all["tree"];
    let tree = KdTree::new(&get::<Vec<[f64; 3]>>(&t["points"]));
    let (dk, ik): (Vec<Vec<f64>>, Vec<Vec<usize>>) = (get(&t["distance"]), get(&t["index"]));
    let within: Vec<Vec<usize>> = get(&t["within"]);
    for (n, q) in get::<Vec<[f64; 3]>>(&t["at"]).into_iter().enumerate() {
        let (d, i): (Vec<f64>, Vec<usize>) = tree.nearest(q, 5).into_iter().unzip();
        close(&d, &dk[n], "nearest");
        assert_eq!(i, ik[n]);
        assert_eq!(tree.within(q, 0.8), within[n]);
    }
}
