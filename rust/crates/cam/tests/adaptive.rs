//! Adaptive clearing, measured on the finished program by a simulator that shares no code with the crate.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::f64::consts::TAU;

fn root(file: &str) -> Value {
    let path = format!("{}/../../../{file}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn tool(id: &str) -> Value {
    let mut t = millroom_cutters::library_row(id).unwrap();
    t["holder"] = 20.into();
    t["rpm_limit"] = 30000.into();
    t["stickout"] = json!((t["flute"].as_f64().unwrap() + 15.0).max(30.0));
    if t["center_cut"].is_null() {
        t["center_cut"] = false.into();
    }
    millroom_cutters::resolve(&t).unwrap()
}

fn post(id: &str, shape: Value) -> Result<String, String> {
    let mut own = json!({"kind": "area", "clearance": 10, "rpm": 18000, "feed": 2000, "plunge": 400});
    own.as_object_mut().unwrap().extend(shape.as_object().unwrap().clone());
    millroom_cam::answer(&json!({"shape": own, "tool": tool(id)})).map(|a| a["source"].as_str().unwrap().to_string())
}

struct Step {
    rapid: bool,
    /// Part of a line that goes down and sideways at once, or of the level turn after it.
    entry: bool,
    from: [f64; 3],
    to: [f64; 3],
}

/// The path in steps of at most 0.05 mm.
fn steps(nc: &str, r: f64) -> Vec<Step> {
    let (mut at, mut out) = ([0.0, 0.0, 50.0], vec![]);
    let mut turn = 0.0;
    for line in nc.lines() {
        let (mut to, mut c, mut g) = (at, [at[0], at[1]], 9);
        for w in line.split('(').next().unwrap().split_whitespace() {
            let v: f64 = w[1..].parse().unwrap();
            match &w[..1] {
                "G" if v < 4.0 => g = v as i32,
                "X" => to[0] = v,
                "Y" => to[1] = v,
                "Z" => to[2] = v,
                "I" => c[0] += v,
                "J" => c[1] += v,
                _ => {}
            }
        }
        if g > 3 {
            continue;
        }
        let q = f64::hypot(at[0] - c[0], at[1] - c[1]);
        let (a, b) = (f64::atan2(at[1] - c[1], at[0] - c[0]), f64::atan2(to[1] - c[1], to[0] - c[0]));
        let sweep = if g == 3 { (b - a).rem_euclid(TAU) } else { -(a - b).rem_euclid(TAU) };
        let long = if g < 2 { f64::hypot(to[0] - at[0], to[1] - at[1]) } else { sweep.abs() * q };
        let n = (long / 0.05).ceil().max(1.0) as usize;
        let place = |k: usize| {
            let t = k as f64 / n as f64;
            let z = at[2] + t * (to[2] - at[2]);
            if g < 2 || k == n { [at[0] + t * (to[0] - at[0]), at[1] + t * (to[1] - at[1]), z] } else { [c[0] + q * (a + t * sweep).cos(), c[1] + q * (a + t * sweep).sin(), z] }
        };
        let down = long > 1e-6 && to[2] < at[2] - 1e-6;
        turn = if down { TAU * r } else if g == 0 { 0.0 } else { turn - long };
        out.extend((0..n).map(|k| Step { rapid: g == 0, entry: down || turn > 0.0, from: place(k), to: place(k + 1) }));
        at = to;
    }
    out
}

struct Found {
    /// Degrees of contact held over 0.15 mm of travel, apart from the way in.
    held: f64,
    /// Length of the path at the depth of a cut.
    length: f64,
    passes: Vec<[f64; 3]>,
}

/// The exact contact: the rim is in wood where no earlier place of the middle lies within one radius, however thin
/// that wood is.
fn run(nc: &str, r: f64) -> Found {
    let mut f = Found { held: 0.0, length: 0.0, passes: vec![] };
    // stretches of the path that must keep to the limit, and where the cutter went up
    let (mut runs, mut ends) = (vec![], vec![]);
    let mut on = false;
    for s in steps(nc, r) {
        let (p, long) = (s.to, f64::hypot(s.to[0] - s.from[0], s.to[1] - s.from[1]));
        if s.rapid {
            assert!(long < 1e-6 || s.from[2].min(s.to[2]) > 0.0, "a rapid move in the wood at {p:?}");
        }
        let cuts = !s.rapid && p[2] < 0.0;
        let counts = cuts && !s.entry && long > 1e-6;
        if counts && !on {
            runs.push((f.passes.len(), 0));
        }
        if on && !counts {
            runs.last_mut().unwrap().1 = f.passes.len();
        }
        on = counts;
        if s.rapid && !f.passes.is_empty() {
            ends.push(f.passes.len() - 1);
        }
        if cuts {
            f.length += long;
            f.passes.push(p);
        }
    }
    // on a smooth line every second place stands for its neighbour, 0.001 mm at the rim
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell = |p: [f64; 3]| ((p[0] / r).floor() as i64, (p[1] / r).floor() as i64);
    ends.dedup();
    let corner = |i: &usize| {
        let [a, b, c] = [i - 1, *i, i + 1].map(|k| f.passes[k]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        (u[0] * v[1] - u[1] * v[0]).abs() > 0.05 * (u[0] * v[0] + u[1] * v[1])
    };
    let mut of: Vec<usize> = (0..f.passes.len()).step_by(2).chain(ends).chain((1..f.passes.len() - 1).filter(corner)).collect();
    of.sort_unstable();
    of.dedup();
    of.iter().for_each(|i| cells.entry(cell(f.passes[*i])).or_default().push(*i));
    let contact = |n: usize| {
        let p = f.passes[n];
        let (c, last) = (cell(p), n.saturating_sub(4));
        // each earlier place frees the part of the rim on its side
        let mut free = [0i32; 361];
        let mut frees = |q: [f64; 3]| {
            let v = [q[0] - p[0], q[1] - p[1]];
            let d = v[0].hypot(v[1]);
            if q[2] < p[2] + 1e-6 && d > 1e-9 && d < 2.0 * r {
                let half = (d / (2.0 * r)).acos().to_degrees() + 1e-3;
                let a = v[1].atan2(v[0]).to_degrees().rem_euclid(360.0);
                let (lo, hi) = ((a - half).ceil() as i32, (a + half).floor() as i32);
                for (lo, hi) in [(lo, hi), (lo - 360, hi - 360), (lo + 360, hi + 360)] {
                    if lo <= hi && hi >= 0 && lo < 360 {
                        free[lo.max(0) as usize] += 1;
                        free[(hi + 1).min(360) as usize] -= 1;
                    }
                }
            }
        };
        f.passes[last..n].iter().for_each(|q| frees(*q));
        for some in (0..25).filter_map(|i| cells.get(&(c.0 + i % 5 - 2, c.1 + i / 5 - 2))) {
            some.iter().take_while(|i| **i < last).for_each(|i| frees(f.passes[*i]));
        }
        let mut on = 0;
        free[..360].iter().filter(|n| { on += **n; on <= 0 }).count() as f64
    };
    // the least of four places, of which one is always the third from the one asked before
    let mut held = 0.0f64;
    for (a, b) in runs {
        for n in (a..if b == 0 { f.passes.len() } else { b }).step_by(3) {
            if contact(n) > held {
                let all: Vec<f64> = (n.saturating_sub(3).max(a)..(n + 4).min(if b == 0 { f.passes.len() } else { b })).map(contact).collect();
                held = all.windows(4).map(|w| w.iter().copied().fold(360.0, f64::min)).fold(held, f64::max);
            }
        }
    }
    f.held = held;
    f
}

/// Most degrees that a job may have: those of a straight cut and 10 more.
fn most(over: f64, r: f64) -> f64 {
    (1.0 - over / r).acos().to_degrees() + 10.0
}

const L: &str = "M0 0 L60 0 L60 18 L20 18 L20 45 L0 45 Z";

#[test]
fn the_contact_stays_small_and_all_is_cleared() {
    let ring = "M0 0 L56 0 L56 44 L0 44 Z M20 14 L20 30 L36 30 L36 14 Z";
    // outline, cutter, radius, stepover, depth, stepdown, places that must be cut
    let cases = [
        (json!({"x": 0, "y": 0, "width": 60, "height": 36}), "up-6", 3.0, 0.9, 8.0, 8.0),
        (json!({"svg": L, "x": 0, "y": 0, "scale": 1}), "up-6", 3.0, 0.6, 10.0, 5.0),
        (json!({"svg": ring, "x": 0, "y": 0, "scale": 1}), "up-6", 3.0, 1.5, 6.0, 6.0),
        (json!({"x": 30, "y": 30, "diameter": 44}), "bull-6", 3.0, 1.2, 6.0, 6.0),
        (json!({"text": "S", "x": 0, "y": 0, "height": 40, "font": "sans-bold"}), "down-3.175", 1.5875, 0.4, 3.0, 3.0),
    ];
    let one = |(mut shape, id, r, over, depth, down): (Value, &str, f64, f64, f64, f64)| {
        for (k, v) in [("depth", json!(depth)), ("stepdown", json!(down)), ("stepover", json!(over))] {
            shape[k] = v;
        }
        let rings = run(&post(id, shape.clone()).unwrap(), r);
        shape["strategy"] = "adaptive".into();
        let nc = post(id, shape.clone()).unwrap();
        let a = run(&nc, r);
        assert!(a.held <= most(over, r), "{id} {shape}: {} degrees, {} allowed", a.held, most(over, r));
        // the simulator does see too much wood: today's rings begin with a slot
        assert!(rings.held > most(over, r) + 30.0, "{}", rings.held);
        // whatever the rings reach at a depth, this one has cut to that depth
        let floor = |f: &Found| f.passes.iter().map(|p| p[2]).fold(0.0, f64::min);
        assert_eq!(floor(&a), -depth);
        let mut cells: HashMap<(i64, i64), Vec<[f64; 3]>> = HashMap::new();
        let cell = |x: f64| (x / r).floor() as i64;
        a.passes.iter().filter(|p| p[2] < 1e-6 - depth).for_each(|p| cells.entry((cell(p[0]), cell(p[1]))).or_default().push(*p));
        for p in rings.passes.iter().filter(|p| p[2] < 1e-6 - depth) {
            for k in 0..12 {
                let t = k as f64 / 12.0 * TAU;
                let q = [p[0] + (r - 0.08) * t.cos(), p[1] + (r - 0.08) * t.sin()];
                let gone = (0..9).filter_map(|i| cells.get(&(cell(q[0]) + i % 3 - 1, cell(q[1]) + i / 3 - 1))).flatten().any(|p| f64::hypot(p[0] - q[0], p[1] - q[1]) < r);
                assert!(gone, "{id} {shape}: wood is left at {q:?}");
            }
        }
        assert!(nc.contains("(ADAPTIVE: contact at most ") && nc.contains("(NOTE: the way in is a helix "), "{nc}");
    };
    let one = &one;
    std::thread::scope(|s| cases.into_iter().for_each(|c| { s.spawn(move || one(c)); }));
}

/// The first version of adaptive clearing was over the limit in these for 0.21 and 0.27 mm of travel, and its own check
/// let them pass: thin crests between two passes fell through its raster.
#[test]
fn thin_crests_count_as_wood() {
    let wedge = "M-17.248 3.053 L-18.767 2.112 L-14.602 -6.392 L-0.645 -20.958 L-2.114 18.635 Z";
    let shard = "M18.509 19.069 L30.596 13.827 L12.937 43.398 L9.615 18.471 L8.893 22.302 L1.409 23.385 L-23.107 37.039 L-24.537 -3.944 L5.813 -40.938 L3.135 -17.734 L15.908 -17.429 Z";
    let cases = [
        (json!({"svg": shard, "x": 0, "y": 0, "scale": 1, "stepover": 1.016, "depth": 6, "stepdown": 6}), "up-12.7", 6.35, 1.016),
        (json!({"svg": wedge, "x": 0, "y": 0, "scale": 1, "stepover": 0.15875, "depth": 3, "stepdown": 3}), "down-3.175", 1.5875, 0.15875),
    ];
    for (mut shape, id, r, over) in cases {
        shape["strategy"] = "adaptive".into();
        let nc = match post(id, shape.clone()) {
            // this one is more than it can do at 5 %, and it says so
            Err(e) if id == "down-3.175" => {
                assert!(e.contains("found a contact of ") && e.contains("Take a larger stepover, 0.476 mm or more"), "{e}");
                continue;
            }
            nc => nc.unwrap(),
        };
        let held = run(&nc, r).held;
        assert!(held <= most(over, r), "{id} {shape}: {held} degrees, {} allowed", most(over, r));
    }
}

#[test]
fn it_stays_inside() {
    let nc = post("up-6", json!({"x": 10, "y": 20, "width": 60, "height": 36, "depth": 8, "stepdown": 8, "stepover": 0.9, "strategy": "adaptive"})).unwrap();
    for p in run(&nc, 3.0).passes {
        assert!(p[0] > 12.97 && p[0] < 67.03 && p[1] > 22.97 && p[1] < 53.03 && p[2] >= -8.0, "{p:?}");
    }
}

#[test]
fn a_neck_is_cut_in_shallow_steps() {
    let neck = |w: f64| format!("M0 0 L30 0 L30 {a} L45 {a} L45 0 L75 0 L75 40 L45 40 L45 {b} L30 {b} L30 40 L0 40 Z", a = 20.0 - w / 2.0, b = 20.0 + w / 2.0);
    let job = |w: f64| post("up-6", json!({"svg": neck(w), "x": 0, "y": 0, "scale": 1, "depth": 9, "stepdown": 9, "stepover": 0.9, "strategy": "adaptive"})).unwrap();
    let nc = job(6.4);
    assert!(nc.contains("narrow places are cut in the full width of the cutter, in steps of at most 1.2 mm)"), "{nc}");
    // in the middle of the neck, each place is at most one step lower than what has been there before
    let mut floor = 0.0f64;
    let mut n = 0;
    for p in run(&nc, 3.0).passes.iter().filter(|p| (p[0] - 37.5).abs() < 0.2) {
        assert!(p[2] > floor - 1.21, "{} mm at once", floor - p[2]);
        n += usize::from(p[2] < floor - 0.5);
        floor = floor.min(p[2]);
    }
    assert!(n > 5 && floor == -9.0, "{n} {floor}");
    // three cutters wide there is room to go around
    let wide = job(18.0);
    assert!(!wide.contains("narrow places"));
    assert!(run(&wide, 3.0).held <= most(0.9, 3.0));
}

#[test]
fn the_way_in_is_no_deeper_than_a_slot() {
    let nc = post("up-6", json!({"x": 0, "y": 0, "width": 40, "height": 40, "depth": 10, "stepdown": 10, "stepover": 0.9, "strategy": "adaptive"})).unwrap();
    // straight down only above the board, or in a hole
    let all = steps(&nc, 3.0);
    let mut fall = 0.0;
    for s in &all {
        let long = f64::hypot(s.to[0] - s.from[0], s.to[1] - s.from[1]);
        if s.entry && s.to[2] < 0.0 && s.to[2] < s.from[2] {
            assert!(s.from[2] - s.to[2] <= 0.1 * long + 0.002, "{:?}", s.to);
            fall += s.from[2] - s.to[2];
        }
    }
    assert!((fall - 10.0).abs() < 0.2, "{fall}");
}

#[test]
fn rings_are_what_they_were() {
    let job = json!({"text": "A8", "x": 0, "y": 0, "height": 50, "font": "sans", "depth": 5, "stepdown": 2, "stepover": 2.4});
    let plain = post("up-6", job.clone()).unwrap();
    for s in [Value::Null, json!("rings")] {
        let mut job = job.clone();
        job["strategy"] = s;
        assert_eq!(post("up-6", job).unwrap(), plain);
    }
    let mut job = job;
    job["strategy"] = "adaptive".into();
    job["stepover"] = 0.9.into();
    let a = post("up-6", job.clone()).unwrap();
    assert_ne!(a, plain);
    assert_eq!(a, post("up-6", job).unwrap(), "the same job gives the same program");
}

#[test]
fn what_it_cannot_do_is_refused_in_words() {
    let job = |id: &str, more: Value| {
        let mut j = json!({"x": 0, "y": 0, "width": 40, "height": 30, "depth": 4, "stepdown": 4, "stepover": 0.4, "strategy": "adaptive"});
        j.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        post(id, j).unwrap_err()
    };
    for s in [json!("trochoidal"), json!(true), json!(1), json!("")] {
        assert!(job("up-6", json!({"strategy": s})).contains("strategy must be rings or adaptive"));
    }
    for id in ["ball-3.175", "v60-12.7"] {
        let e = job(id, json!({"stepover": 0.2, "depth": 1, "stepdown": 1}));
        assert!(e.contains("needs a flat cutter"), "{e}");
    }
    let e = job("up-6", json!({"stepover": 3.6}));
    assert!(e.contains("stepover must be at most half the cutter, 3 mm"), "{e}");
    let e = job("up-6", json!({"width": 5}));
    assert!(e.contains("does not fit inside"), "{e}");
}

#[test]
fn an_endless_drawing_ends_in_words() {
    // a comb of 900 teeth
    let mut d = String::from("M0 0 L2700 0 L2700 60");
    for i in (0..900).rev() {
        d += &format!(" L{} 60 L{} 8 L{} 8 L{} 60", 3 * i + 2, 3 * i + 2, 3 * i + 1, 3 * i + 1);
    }
    let t = std::time::Instant::now();
    let e = post("down-3.175", json!({"svg": d + " L0 60 Z", "x": 0, "y": 0, "scale": 4, "depth": 3, "stepdown": 3, "stepover": 0.16, "strategy": "adaptive"})).unwrap_err();
    assert!(e.contains("too long a program"), "{e}");
    assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
}

#[test]
fn the_review_and_the_collision_check_find_nothing() {
    let stock = [0.0, 0.0, -18.0, 200.0, 120.0, 0.0];
    for (id, shape) in [
        ("up-6", json!({"x": 30, "y": 30, "width": 100, "height": 60, "depth": 12, "stepdown": 12, "stepover": 0.9})),
        ("bull-6", json!({"x": 100, "y": 60, "diameter": 50, "depth": 6, "stepdown": 3, "stepover": 1.2})),
        ("down-3.175", json!({"text": "R8", "x": 30, "y": 30, "height": 50, "font": "serif-bold", "depth": 4, "stepdown": 4, "stepover": 0.6})),
    ] {
        let mut own = json!({"kind": "area", "strategy": "adaptive", "clearance": 10, "rpm": 18000, "feed": 2000, "plunge": 400});
        own.as_object_mut().unwrap().extend(shape.as_object().unwrap().clone());
        let nc = millroom_cam::answer(&json!({"shape": own, "tool": tool(id), "stock": stock})).unwrap()["source"].clone();
        let a = millroom_validate::validate(&json!({
            "nc": nc, "job": {"stock": stock, "fixtures": [], "tool": tool(id)}, "geometry": root("web/setup-geometry.json"),
            "index": root("docs/gcodes.json"), "machine": root("machine.json"),
        })).unwrap();
        let codes: Vec<&str> = a["groups"].as_array().unwrap().iter().map(|g| g["code"].as_str().unwrap()).collect();
        assert!(codes.is_empty(), "{id} {shape}: {codes:?}");
    }
}

#[test]
fn a_finishing_lap_after_it_is_refused() {
    let job = |finish: Value| post("up-6", json!({"x": 0, "y": 0, "width": 40, "height": 30, "depth": 4, "stepdown": 4, "stepover": 0.9, "strategy": "adaptive", "finish": finish}));
    for f in [json!(true), json!(0.3)] {
        let e = job(f).unwrap_err();
        assert!(e.contains("finish does not go with strategy adaptive"), "{e}");
    }
    for f in [json!(false), Value::Null] {
        job(f).unwrap();
    }
}
