//! Generators of two offline jobs: the measuring plate (`test_plate`) and the train track pieces (`track_fit`).
//! Nothing here authorizes machining.
pub mod nc;
pub mod outline;
pub mod plate;
pub mod track;

use millroom_py::{json, value, Res};
use serde_json::Value;

pub type Files = Vec<(String, Vec<u8>)>;

/// The files of a job by name, in the order they are written. `args` are those of the command line, without `--out`.
pub fn make(name: &str, args: &[String]) -> Res<Files> {
    Ok(make_with_summary(name, args)?.0)
}

/// The files, and the lines to print about them.
pub fn make_with_summary(name: &str, args: &[String]) -> Res<(Files, Vec<String>)> {
    match name {
        "test_plate" => test_plate(thickness(args)?.unwrap_or(18.0)),
        "track_fit" => match thickness(args)? {
            Some(t) => track_fit(t),
            None => value("the following arguments are required: --thickness"),
        },
        _ => value(format!("unknown job {name}, choose test_plate or track_fit")),
    }
}

fn test_plate(thickness: f64) -> Res<(Files, Vec<String>)> {
    let (mut files, mut summary) = (vec![], vec![]);
    for (name, program) in plate::PROGRAMS {
        let text = program();
        summary.push(format!("{name} {} lines", text.lines().count()));
        push(&mut files, name, &text, &plate::job(&text, thickness), true);
    }
    Ok((files, summary))
}

fn track_fit(thickness: f64) -> Res<(Files, Vec<String>)> {
    let (mut files, mut summary) = (vec![], vec![]);
    for (name, pieces) in track::PROGRAMS {
        let p = track::program(name, pieces, thickness)?;
        let stem = format!("{name}-{}mm", nc::n(thickness));
        let tabs: Vec<String> = p.tabs.iter().map(|(piece, k)| format!("'{}': {k}", piece.name())).collect();
        let lines = p.text.lines().count();
        summary.push(format!("{stem} board ({}, {}) tabs {{{}}} {lines} lines", p.board.0, p.board.1, tabs.join(", ")));
        push(&mut files, &stem, &p.text, &track::job(&p.text, p.board, thickness), false);
    }
    Ok((files, summary))
}

fn push(files: &mut Files, stem: &str, text: &str, job: &Value, ascii: bool) {
    let style = json::Style { sort: false, indent: Some(2), compact: false, ascii };
    files.push((format!("{stem}.nc"), text.into()));
    files.push((format!("{stem}.job.json"), (json::dumps_as(job, style) + "\n").into_bytes()));
}

/// The only option of both jobs, `--thickness MM` or `--thickness=MM`; the last one counts.
fn thickness(args: &[String]) -> Res<Option<f64>> {
    let (mut found, mut rest) = (None, args.iter());
    while let Some(arg) = rest.next() {
        let text = match arg.strip_prefix("--thickness") {
            Some("") => match rest.next() {
                Some(next) if !next.starts_with("--") => next,
                _ => return value("argument --thickness: expected one argument"),
            },
            Some(tail) if tail.starts_with('=') => &tail[1..],
            _ => return value(format!("unrecognized arguments: {arg}")),
        };
        let Ok(v) = millroom_py::strip(text).parse::<f64>() else {
            return value(format!("argument --thickness: invalid float value: {}", millroom_py::repr_str(text)));
        };
        if !v.is_finite() {
            return value(format!("argument --thickness: must be a finite number, not {text}"));
        }
        found = Some(v);
    }
    Ok(found)
}
