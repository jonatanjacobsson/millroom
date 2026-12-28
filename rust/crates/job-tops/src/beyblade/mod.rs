//! Dragon top in 13 mm plywood, three programs with one cutter each. X and Y zero stay, Z is set again.
//!
//! 1. 6 mm down-cut: surfaces, holes and cutting out with tabs
//! 2. 3.5 mm spiral: the corners and gaps the 6 mm cutter cannot enter
//! 3. tapered ball, 1.6 mm tip: hollow wing cells, domed heads, horns, eyes, scales and flames
//!
//! Each part is a height map (0 = top of the board). The posted Z counts from the table under the board: Z0 is the
//! same surface after every cutter change, and the depth above the table does not depend on the board. A level is
//! cleared along lines of equal distance to the walls, so the cutter never comes closer than its radius to wood that
//! must stay. All entries are ramps of at most SLOPE because the cutters are not confirmed as centre cutting.
//! Everything is cut from one face.
mod cut;
mod detail;
mod figure;
mod path;
#[cfg(test)]
mod tests;

use crate::num::P2;
use crate::Files;
use figure::Part;
use millroom_py::{dumps_as, json, Res};
use path::Out;
use serde_json::{json, Value};

/// Thickness of the board, radius of the first cutter, size of a grid cell, width of the top / 100 mm.
const T: f64 = 13.0;
const R: f64 = 3.0;
const PX: f64 = 0.1;
const K: f64 = 1.5;
/// mm/min: clearing, ramps down and the ball.
const FEED: u32 = 2500;
const RAMP: u32 = 800;
const FINE: u32 = 1500;
/// Of ramps down.
const SLOPE: f64 = 0.1;
/// Down per pass, and between neighbouring passes.
const STEP: f64 = 3.0;
const OVER: f64 = 2.5;
const TAB_W: f64 = 8.0;
const TAB_H: f64 = 2.5;
/// Heights above the board for moves over everything, and where the way down slows.
const SAFE: u32 = 15;
const LOW: u32 = 2;
/// Left under everything: cutting into the table is not agreed for this job.
const SKIN: f64 = 0.2;
const BOARD: [u32; 2] = [400, 280];

struct Program {
    key: &'static str,
    text: String,
}

const STICK: &str = "THE TIP MUST STICK OUT MORE THAN 15 MM";

/// For the review.
fn tool(key: &str) -> Value {
    match key {
        "1-6mm" => json!({"name": "6 mm downcut - stickout from the operator, flute ASSUMED", "diameter": 6.0, "flute": 22,
            "shank": 6, "stickout": 25, "holder": 25, "rpm_limit": 24000, "center_cut": false}),
        "2-3.5mm" => json!({"name": "CMT 191.635.11, 3.5 mm - flute ASSUMED, for the view only", "diameter": 3.5, "flute": 12,
            "shank": 6, "stickout": 27, "holder": 25, "rpm_limit": 24000, "center_cut": false}),
        _ => json!({"name": "CMT 152.060.162, tapered ball 1.6 mm - stickout ASSUMED, for the view only", "diameter": 5.5,
            "shape": "tapered_ball", "tip_radius": 0.8, "angle_deg": 4.5, "flute": 25, "shank": 6, "stickout": 35,
            "holder": 25, "rpm_limit": 24000, "center_cut": false}),
    }
}

/// What the summary tells about a part.
enum Info {
    /// How many outlines it has, and the middle of each tab.
    Cut(usize, Vec<P2>),
    Lines(usize),
}

type Summary = Vec<(String, Info)>;

fn programs(parts: &[Part]) -> Res<(Vec<Program>, Summary)> {
    let (mut big, mut mid, mut ball) = (Out::default(), Out::default(), Out::default());
    let mut info = vec![];
    let title = |o: &mut Out, part: &Part, what: &str| o.lines.push(format!("({} - {what})", part.name.to_uppercase()));
    for part in parts {
        title(&mut big, part, "SURFACES AND HOLES");
        cut::clear(&mut big, part, &cut::BIG, None);
    }
    for part in parts {
        title(&mut big, part, "CUT OUT");
        let (loops, tabs) = cut::outline(&mut big, part)?;
        info.push((part.name.to_string(), Info::Cut(loops, tabs)));
    }
    for part in parts.iter().filter(|p| detail::has_details(p.name)) {
        title(&mut mid, part, "CORNERS");
        let first = cut::reached(&part.map, R);
        let left = cut::clear(&mut mid, part, &cut::SMALL, Some(&first)).unwrap_or(first);
        title(&mut ball, part, "DETAILS");
        detail::relief(&mut ball, part, &left);
        let lines = detail::engrave(&mut ball, part, &left, &figure::lines(part.name));
        info.push((format!("{} lines", part.name), Info::Lines(lines)));
    }
    let programs = [("1-6mm", "6 MM DOWNCUT", big), ("2-3.5mm", "3.5 MM SPIRAL", mid), ("3-kula", "TAPERED BALL 1.6 MM", ball)];
    let program = |(i, (key, title, o)): (usize, (&'static str, &'static str, Out))| Program {
        key,
        text: from_table(&text(i + 1, title, &o.lines)),
    };
    Ok((programs.into_iter().enumerate().map(program).collect(), info))
}

fn text(number: usize, title: &str, moves: &[String]) -> String {
    let [w, h] = BOARD;
    let mut out = vec![
        format!("(DRAGON TOP 15 CM - PROGRAM {number} OF 3 - {title})"),
        "(NOT APPROVED TO RUN - CHECK SETUP FIRST)".into(),
        format!("(PLYWOOD {T} MM - AT LEAST {w} X {h} MM)"),
        "(X0 Y0 FRONT LEFT CORNER OF THE PLYWOOD - Z0 ON THE TABLE)".into(),
        "(SAME X0 Y0 IN ALL THREE - SET Z0 ON THE TABLE AGAIN AFTER EVERY CUTTER CHANGE)".into(),
        format!("({STICK})"),
        "(ROUTER DIAL 3.5 - NO TOOL CHANGE IN THE PROGRAM)".into(),
    ];
    if number == 1 {
        out.push(format!("(LOWEST CUT Z{SKIN} ABOVE THE TABLE - THE TOP OF THE PLYWOOD IS Z{T})"));
        out.push(format!("(TABS {TAB_W} WIDE AND {TAB_H} THICK - LEAVE THE PARTS IN PLACE UNTIL PROGRAM 3 IS DONE)"));
    }
    out.extend(["G21 G90 G17 G40 G54".into(), format!("G0 Z{SAFE}"), "M8".into(), "S19500 M3".into()]);
    out.extend_from_slice(moves);
    out.extend([format!("G0 Z{SAFE}"), "M9".into(), "M5".into(), "M30".into(), String::new()]);
    out.join("\n")
}

/// The same program with Z counted from the table instead of the top of the board.
fn from_table(text: &str) -> String {
    let line = |line: &str| -> String {
        let moves = ["G0 ", "G1 ", "G2 ", "G3 "].iter().any(|g| line.starts_with(g));
        let Some((before, rest)) = line.split_once('Z').filter(|_| moves) else { return line.into() };
        let (z, after) = rest.split_once(' ').map_or((rest, String::new()), |(z, after)| (z, format!(" {after}")));
        let z: f64 = z.parse().expect("Z is written by this program");
        format!("{before}Z{}{after}", path::number(millroom_py::round(z + T, 3)))
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

fn job(p: &Program) -> Value {
    json!({
        "brief": format!("Drak-Beyblade 15 cm, program {}", p.key),
        "material": "Plywood",
        "source": p.text,
        "stock": [0, 0, 0, BOARD[0], BOARD[1], T],
        "fixtures": [],
        "tool": tool(p.key),
    })
}

/// The three programs with their jobs, and the lines to print.
pub fn make() -> Res<(Files, Vec<String>)> {
    let (programs, info) = programs(&figure::parts())?;
    let (mut files, mut summary) = (vec![], vec![]);
    for p in &programs {
        let (key, text) = (p.key, &p.text);
        files.push((format!("drake-{key}.nc"), text.clone().into_bytes()));
        let job = dumps_as(&job(p), json::Style { ascii: false, ..json::INDENT }) + "\n";
        files.push((format!("drake-{key}.job.json"), job.into_bytes()));
        summary.push(format!("{key} {} lines {} kB", text.matches('\n').count(), text.len() / 1024));
    }
    let info = info.iter().map(|(name, info)| match info {
        Info::Cut(loops, tabs) => format!("'{name}': ({loops}, {})", tabs.len()),
        Info::Lines(n) => format!("'{name}': {n}"),
    });
    summary.push(format!("{{{}}}", info.collect::<Vec<_>>().join(", ")));
    Ok((files, summary))
}
