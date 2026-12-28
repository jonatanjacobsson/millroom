//! Jobs of the workshop's spinning tops. The programs are byte for byte those of the Python scripts they come from.
mod beyblade;
mod grid;
mod num;

use millroom_py::Res;

pub type Files = Vec<(String, Vec<u8>)>;

/// The files of a job by name, in the order they are written. `args` are those of the command line, without `--out`.
pub fn make(name: &str, args: &[String]) -> Res<Files> {
    make_with_summary(name, args).map(|(files, _)| files)
}

/// The same with the lines to print.
pub fn make_with_summary(name: &str, args: &[String]) -> Res<(Files, Vec<String>)> {
    if name != "beyblade" {
        return millroom_py::value(format!("Unknown job {name}, use beyblade"));
    }
    if !args.is_empty() {
        return millroom_py::value(format!("unrecognized arguments: {}", args.join(" ")));
    }
    beyblade::make()
}
