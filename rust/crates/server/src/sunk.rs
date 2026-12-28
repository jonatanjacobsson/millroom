//! The rotary unit in its box, sunk into the bay to the right of the QCW frame (web/rotary-box.json), for a job
//! with `"mount": "qcw_box"`. Its bar lies along the machine's Y with the chuck at the back, and the program is
//! written that way: X across the bar, Y along it, Y0 where the bar goes into the chuck when the stock starts at 0.
//! Everything that judges or draws a bar has it along X, chuck to the left. The program is turned for them:
//! X there is -Y of the machine, Y there is X. Lines keep their numbers.
use crate::app::App;
use crate::util::{float, list, read_json};
use millroom_py::{get, value, Res};
use regex::{Captures, Regex};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::sync::LazyLock;

pub const MOUNT: &str = "qcw_box";

/// How far the table goes out from the box, for the collision check.
const TABLE: f64 = 700.0;

/// Whether the job has its bar in the box. Any other word is refused, so that a slip is not taken for a bar along X.
pub fn is_sunk(job: &Value) -> Res<bool> {
    match get(job, "mount") {
        None => Ok(false),
        Some(m) if m == MOUNT => Ok(true),
        _ => value(format!("mount must be \"{MOUNT}\", or left out for a rotary unit along X on top of the table")),
    }
}

/// The same words on other axes: `to` gives the new letter and whether the sign turns.
fn turn(source: &str, to: fn(u8) -> (char, bool)) -> Res<String> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\([^)]*\)|;.*|([XYIJ])(\s*)([-+]?)(\d+\.?\d*|\.\d+)").unwrap());
    static PLANE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\([^)]*\)|;.*|(G0*(?:18|19|28|30|53|68|51)(?:\.\d)?)(?:\D|$)").unwrap());
    let mut out = String::with_capacity(source.len());
    for (i, line) in source.split_inclusive('\n').enumerate() {
        if let Some(g) = PLANE.captures_iter(line).find_map(|c| c.get(1)) {
            return value(format!("L{} {} cannot be turned to the other axis", i + 1, g.as_str()));
        }
        out.push_str(&WORD.replace_all(line, |c: &Captures| {
            let Some(letter) = c.get(1) else { return c[0].to_string() };
            let (axis, other) = to(letter.as_str().as_bytes()[0].to_ascii_uppercase());
            let zero = c[4].bytes().all(|b| matches!(b, b'0' | b'.'));
            let sign = if zero || (&c[3] == "-") == other { "" } else { "-" };
            format!("{axis}{}{sign}{}", &c[2], &c[4])
        }));
    }
    Ok(out)
}

/// The program of the machine as the checks take it, bar along X.
pub fn along_x(source: &str) -> Res<String> {
    turn(source, |c| match c {
        b'X' => ('Y', false),
        b'Y' => ('X', true),
        b'I' => ('J', false),
        _ => ('I', true),
    })
}

/// A program for a bar along X as the machine has to run it with the bar in the box.
pub fn along_y(source: &str) -> Res<String> {
    turn(source, |c| match c {
        b'X' => ('Y', true),
        b'Y' => ('X', false),
        b'I' => ('J', true),
        _ => ('I', false),
    })
}

/// The program as the checks take it.
pub fn seen<'a>(job: &Value, source: &'a str) -> Res<Cow<'a, str>> {
    Ok(if is_sunk(job)? { along_x(source)?.into() } else { source.into() })
}

/// Feed and travel of the axes, X and Y in each other's place like in the program.
pub fn limits(mut l: Value) -> Value {
    for k in ["feed", "travel", "manual", "g54"] {
        let Some(m) = l.get_mut(k).and_then(Value::as_object_mut) else { continue };
        let (x, y) = (m.remove("X"), m.remove("Y"));
        let back = y.map(|v| match &v {
            Value::Array(a) => a.iter().rev().map(|n| n.as_f64().map_or(Value::Null, |n| json!(0.0 - n))).collect(),
            Value::Number(n) if k == "g54" => json!(0.0 - n.as_f64().unwrap_or(0.0)),
            _ => v,
        });
        m.extend(back.map(|v| ("X".to_string(), v)).into_iter().chain(x.map(|v| ("Y".to_string(), v))));
    }
    l
}

impl App {
    /// The box, the table around it and the height of the table over the axis, in the frame of a bar that starts at `x0`.
    pub fn sunk_bodies(&self, x0: f64) -> Res<Value> {
        let b = read_json(&self.root.join("web/rotary-box.json"))?;
        let (ax, az, end) = (float(&b["axis"]["x"])?, float(&b["axis"]["z"])?, float(&b["bar_end_y"])?);
        let place = |v: [f64; 6]| [x0 + end - v[4], v[0] - ax, v[2] - az, x0 + end - v[1], v[3] - ax, v[5] - az];
        let mut bodies = vec![];
        let (mut left, mut right, mut long) = (0f64, 0f64, 0f64);
        for p in list(&b, "bodies") {
            let v = crate::workshop::check_box(&p["box"], "rotary-box.json")?;
            (left, right, long) = (left.min(v[0]), right.max(v[3]), long.max(v[4]));
            bodies.push(json!({"name": p["name"], "box": place(v)}));
        }
        let (wide, thick) = (left - TABLE, -17.0);
        for (name, v) in [
            ("table, left of the box", [wide, -TABLE, thick, left, long + TABLE, 0.0]),
            ("table, right of the box", [right, -TABLE, thick, right + TABLE, long + TABLE, 0.0]),
        ] {
            bodies.push(json!({"name": name, "box": place(v)}));
        }
        Ok(json!({"table": -az, "bodies": bodies}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_turned_to_the_other_axis_and_back() {
        let x = "(X1 Y2)\nG0 X10 Y-5.5 Z3 A90\nG2 X0 Y.5 I-1 J2 ; X9\nG1 X-0.25Y0F300\n";
        let y = "(X1 Y2)\nG0 Y-10 X-5.5 Z3 A90\nG2 Y0 X.5 J1 I2 ; X9\nG1 Y0.25X0F300\n";
        assert_eq!(along_y(x).unwrap(), y);
        assert_eq!(along_x(y).unwrap(), x);
        assert_eq!(along_x("G1 X+5 Y+5").unwrap(), "G1 Y5 X-5");
    }
    #[test]
    fn the_axes_swap_their_limits() {
        let l = limits(json!({"feed": {"X": 1, "Y": 2, "Z": 3}, "travel": {"X": [0, 1250], "Y": [0, 816]}}));
        assert_eq!(l, json!({"feed": {"X": 2, "Y": 1, "Z": 3}, "travel": {"X": [-816.0, 0.0], "Y": [0, 1250]}}));
    }
    #[test]
    fn what_cannot_be_turned_is_refused() {
        assert!(along_x("G21\nG18 G2 X1 Z1 I1 K0").unwrap_err().to_string().contains("L2 G18"));
        assert!(along_x("G53 G0 Z0").is_err());
        assert!(along_x("(NO G18 HERE)\nG1 X180 F190 ; G53").is_ok());
        assert!(is_sunk(&json!({"mount": "y"})).is_err());
        assert!(!is_sunk(&json!({})).unwrap() && is_sunk(&json!({"mount": "qcw_box"})).unwrap());
    }
}
