//! The Diplomat scraper wall in POM-C: the generators `scripts/diplomat_*.py`, byte for byte.
//!
//! Offline drafts only; nothing here authorizes machining. Feeds, speed and stepdown are SYNTHETIC starting values,
//! not tested in POM or plywood.
//!
//! - `diplomat_job`: the two original parts, dagplatta and fals, and a check against the CAD numbers.
//! - `diplomat_slit`: one POM wear part around the opening with a plywood upper board.
//! - `diplomat_split`: the wall in two POM halves with tongue and groove.
//! - `diplomat_plan`: the two halves again with better cutting data, plus a test coupon: the complete job list.
mod edges;
mod job;
mod math;
mod plan;
mod shared;
mod slit;
mod split;

use millroom_py::{value, Res};

/// File name and contents, in the order they are written.
pub type Files = Vec<(String, Vec<u8>)>;

/// The files of a job by name, in the order they are written. `args` are those of the command line, without `--out`.
pub fn make(name: &str, args: &[String]) -> Res<Files> {
    make_with_summary(name, args).map(|(files, _)| files)
}

/// The files and the lines that the Python script prints: deepest cut, rapids through stock, minutes.
///
/// `args` pick programs by key (`4-framsida`) in `diplomat_split` and `diplomat_plan`; without any, all are made.
/// The other two always make all their programs and ignore `args`, as in Python.
pub fn make_with_summary(name: &str, args: &[String]) -> Res<(Files, Vec<String>)> {
    match name {
        "diplomat_job" => Ok(job::make()),
        "diplomat_slit" => Ok(slit::make()),
        "diplomat_split" => split::make(args),
        "diplomat_plan" => plan::make(args),
        _ => value(format!("Unknown Diplomat job {name}")),
    }
}
