//! The output is that of scripts/test_plate.py and scripts/track_fit.py, byte for byte.
use millroom_job_plates::outline::Piece;
use millroom_job_plates::track::{single, Pace, Single};
use millroom_job_plates::{make, make_with_summary};

/// `job|thickness|file|sha256` and `job|thickness|summary|line`, in the order Python writes them.
/// `single|piece x_left thickness height below hole tab_width tab_height feed throat step ramp|nc|sha256`.
const DIGESTS: &str = include_str!("fixtures/digests.txt");

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|x| x.to_string()).collect()
}

fn rows() -> impl Iterator<Item = [&'static str; 4]> {
    DIGESTS.lines().map(|l| l.splitn(4, '|').collect::<Vec<_>>().try_into().expect("four fields"))
}

#[test]
fn files_and_summary_match_the_digests() {
    let mut runs: Vec<(&str, &str)> = rows().map(|r| (r[0], r[1])).filter(|r| r.0 != "single").collect();
    runs.dedup();
    assert!(runs.len() >= 9);
    for (job, thickness) in runs {
        let (files, summary) = make_with_summary(job, &args(&["--thickness", thickness])).unwrap();
        let mine = || rows().filter(|r| (r[0], r[1]) == (job, thickness));
        let want: Vec<_> = mine().filter(|r| r[2] != "summary").map(|r| (r[2].to_string(), r[3].to_string())).collect();
        let got: Vec<_> = files.iter().map(|(name, raw)| (name.clone(), millroom_py::sha256(raw))).collect();
        assert_eq!(got, want, "{job} {thickness}");
        let want: Vec<_> = mine().filter(|r| r[2] == "summary").map(|r| r[3]).collect();
        assert_eq!(summary, want, "{job} {thickness}");
    }
}

#[test]
fn single_pieces_match_the_digests() {
    let mut count = 0;
    for r in rows().filter(|r| r[0] == "single") {
        let f: Vec<&str> = r[1].split(' ').collect();
        let v = |i: usize| f[i].parse::<f64>().unwrap();
        let s = Single {
            piece: [Piece::Long, Piece::Medium, Piece::Short].into_iter().find(|p| p.name() == f[0]).unwrap(),
            x_left: v(1),
            board: (500, 250),
            thickness: v(2),
            height: v(3),
            below: v(4),
            hole: v(5),
            tab_width: v(6),
            tab_height: v(7),
            feed: v(8) as u32,
            throat: f[9].parse().ok(),
            pace: Pace { step: v(10), ramp: v(11) as u32 },
        };
        assert_eq!(millroom_py::sha256(single(&s).unwrap().text.as_bytes()), r[3], "{}", r[1]);
        count += 1;
    }
    assert!(count >= 5);
}

/// Whole files, so a difference can be read.
#[test]
fn small_files_match_in_full() {
    let text = |job, name: &str, a: &[&str]| {
        let files = make(job, &args(a)).unwrap();
        String::from_utf8(files.into_iter().find(|f| f.0 == name).expect("the file is written").1).unwrap()
    };
    let track = |name| text("track_fit", name, &["--thickness=12"]);
    assert_eq!(track("1-passprov-12mm.nc"), include_str!("fixtures/1-passprov-12mm.nc"));
    assert_eq!(track("1-passprov-12mm.job.json"), include_str!("fixtures/1-passprov-12mm.job.json"));
    // 18 mm is the default thickness of the plate
    let plate = |name| text("test_plate", name, &[]);
    assert_eq!(plate("5-borrcykler.nc"), include_str!("fixtures/5-borrcykler.nc"));
    assert_eq!(plate("5-borrcykler.job.json"), include_str!("fixtures/5-borrcykler.job.json"));
}

#[test]
fn refusals() {
    let error = |job, a: &[&str]| make(job, &args(a)).unwrap_err().message();
    assert_eq!(error("track_fit", &[]), "the following arguments are required: --thickness");
    assert_eq!(error("track_fit", &["--thickness"]), "argument --thickness: expected one argument");
    assert_eq!(error("test_plate", &["--thickness", "x"]), "argument --thickness: invalid float value: 'x'");
    assert_eq!(error("test_plate", &["--thick", "3"]), "unrecognized arguments: --thick");
    for bad in ["nan", "inf", "-inf"] {
        assert!(error("track_fit", &["--thickness", bad]).contains("finite"));
        assert!(error("test_plate", &["--thickness", bad]).contains("finite"));
    }
    assert!(error("carving", &[]).contains("unknown job"));
}
