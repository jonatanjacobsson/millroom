//! The checks of `tests/test_beyblade_job.py`, and that the files are those the Python script wrote.
use super::*;
use crate::num::{dist, hypot, wobble};
use path::open_arc;

/// SHA-256 of the files of `scripts/beyblade_job.py`, 2026-12-23.
const PYTHON: [(&str, &str); 6] = [
    ("drake-1-6mm.nc", "f68c818598d04bde04aef4d36e00147eab36ff67d26591bb918e4e0adfa582c6"),
    ("drake-1-6mm.job.json", "2cdc8e662d30c24f2d682afec79bd6fa88a6ba61cf23084a796d29db990f65ed"),
    ("drake-2-3.5mm.nc", "33791cb2ccb3e75f7ad09e2a3bfb577b5dee6979fff136f760365486bd911e8e"),
    ("drake-2-3.5mm.job.json", "799bdb9b09c131f27f52ce81048b18bbe4b5d829be4f38f7e7c7b7a1f91be6db"),
    ("drake-3-kula.nc", "dc0025d7710ff2eb20a350db02cebe403e4e1a2363103bc66ac34d038a71beb0"),
    ("drake-3-kula.job.json", "6a08905a9feb6ae2fdda0d04ffae458d01ea4c54a2edf4e33594257d4a70118a"),
];

const SUMMARY: [&str; 4] = [
    "1-6mm 5843 lines 202 kB",
    "2-3.5mm 3346 lines 115 kB",
    "3-kula 12115 lines 349 kB",
    "{'wings': (1, 5), 'dragon heads': (1, 5), 'fire core': (1, 3), 'ring upper': (1, 3), 'ring lower': (1, 3), 'nut plate': (1, 4), 'round tip': (1, 3), 'wings lines': 0, 'dragon heads lines': 44, 'fire core lines': 0}",
];

struct Move {
    line: usize,
    rapid: bool,
    feed: f64,
    /// From start to end with arcs opened up and Z from the top of the board.
    points: Vec<[f64; 3]>,
}

fn moves(text: &str) -> Vec<Move> {
    let (mut at, mut feed, mut out) = ([0.0, 0.0, SAFE as f64], 0.0, vec![]);
    for (i, line) in text.lines().enumerate() {
        let Some((word, rest)) = line.split_once(' ').filter(|(w, _)| ["G0", "G1", "G2", "G3"].contains(w)) else { continue };
        let (mut to, mut offset) = (at, [0.0; 2]);
        for w in rest.split(' ') {
            let v: f64 = w[1..].parse().unwrap();
            match &w[..1] {
                "X" => to[0] = v,
                "Y" => to[1] = v,
                "Z" => to[2] = v - T,
                "I" => offset[0] = v,
                "J" => offset[1] = v,
                "F" => feed = v,
                _ => panic!("{line}"),
            }
        }
        let points = if word > "G1" { open_arc(at, to, offset, word == "G3") } else { vec![at, to] };
        out.push(Move { line: i + 1, rapid: word == "G0", feed, points });
        at = to;
    }
    out
}

fn assert_files(files: &Files) {
    assert_eq!(files.len(), PYTHON.len());
    for ((name, bytes), (python, digest)) in files.iter().zip(PYTHON) {
        assert_eq!(name, python);
        assert_eq!(millroom_py::sha256(bytes), digest, "{name}");
    }
}

#[test]
fn files_are_those_of_python() {
    let (files, summary) = make().unwrap();
    assert_files(&files);
    assert_eq!(summary, SUMMARY);
}

/// The C libraries differ in the last bit of a sine. Here every such result is moved by a bit at random.
#[test]
fn last_bits_do_not_matter() {
    for seed in [0x9e3779b97f4a7c15, 0xd1b54a32d192ed03] {
        wobble::seed(seed);
        let (files, _) = make().unwrap();
        wobble::seed(0);
        assert_files(&files);
    }
}

#[test]
fn moves_stay_inside_the_operators_limits() {
    let (programs, _) = programs(&figure::parts()).unwrap();
    assert_eq!(programs.len(), 3);
    for Program { key, text } in &programs {
        // Dust collector before the router.
        assert!(text.find("\nM8\n").unwrap() < text.find(" M3\n").unwrap(), "{key}");
        assert!(!text.contains("M6"));
        let mut down = 0.0f64;
        for Move { line, rapid, feed, points } in moves(text) {
            let run: f64 = points.windows(2).map(|w| hypot(w[1][0] - w[0][0], w[1][1] - w[0][1])).sum();
            let low = points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
            if rapid {
                assert!(run == 0.0 || low >= LOW as f64, "{key} {line}");
            } else {
                assert!(feed <= 2500.0);
                if run > 0.5 {
                    down = down.max((points[0][2] - points[points.len() - 1][2]) / run);
                }
            }
            assert!(low >= -T + SKIN - 1e-6, "{key} {line}");
            if low < 0.0 {
                let inside = |p: &[f64; 3]| (0..2).all(|k| p[k] > 3.0 && p[k] < BOARD[k] as f64 - 3.0);
                assert!(points.iter().all(inside), "{key} {line}");
            }
        }
        assert!(down < 0.11, "{key} {down}");
    }
}

#[test]
fn every_part_is_one_piece_held_by_tabs() {
    let parts = figure::parts();
    let (_, info) = programs(&parts).unwrap();
    for part in &parts {
        let Some((_, Info::Cut(loops, tabs))) = info.iter().find(|(name, _)| name == part.name) else {
            panic!("{} is not cut out", part.name)
        };
        assert_eq!(*loops, 1, "{}", part.name);
        assert!(tabs.len() >= 3, "{}", part.name);
        // They are apart, and not just as many.
        assert!((1..tabs.len()).all(|i| dist(tabs[i], tabs[i - 1]) > TAB_W), "{}", part.name);
    }
}

/// Flat surfaces only, without the rounding: the heads differ, so they carry the risk.
#[test]
fn centre_of_mass_is_on_the_bolt() {
    for part in figure::parts() {
        let m = &part.map;
        let (mut sum, mut x, mut y) = (0.0, 0.0, 0.0);
        for (i, z) in m.z.v.iter().enumerate().filter(|(_, z)| !z.is_nan()) {
            sum += z + T;
            x += (z + T) * m.x[i % m.z.n];
            y += (z + T) * m.x[i / m.z.n];
        }
        assert!(hypot(x, y) / sum < 0.35, "{}", part.name);
    }
}

#[test]
fn options_are_refused() {
    assert_eq!(crate::make("beyblade", &["--only".into()]).unwrap_err().text(), "unrecognized arguments: --only");
    assert!(crate::make("chess", &[]).is_err());
}
