//! The posted program of a carve path: what `scripts/carve_post.py` gets from FreeCAD's `refactored_masso_g3` post,
//! byte for byte, without FreeCAD. Never writes to a machine.
use millroom_py::{repr_float, value, Res};
use std::fmt::Write;

/// `[tool, rapid, x, y, z, a, feed]`, the feed NaN for rapids.
pub type Row = [f64; 7];

pub struct Tool {
    pub number: i64,
    pub sku: String,
    pub rpm: f64,
}

/// Coordinates closer than this are the same place for the post.
const SAME: f64 = 1e-5;

/// The feed word of a cut. FreeCAD keeps mm/s, and reads the feed of a block that only turns A as degrees.
fn feed_word(feed: f64, moves_xyz: bool) -> Option<f64> {
    let per_second = feed / 60.0;
    let per_minute = per_second / (1.0 / 60.0);
    (per_minute > 0.0).then_some(if moves_xyz { per_minute } else { per_second * 60.0 })
}

pub fn program(name: &str, tools: &[Tool], rows: &[Row], spin_up_s: Option<f64>, vacuum: bool) -> Res<String> {
    let Some(first) = tools.first() else { return value("A program needs a tool") };
    let mut out = String::with_capacity(2048 + 60 * rows.len());
    // The header of the job container: its fixture and its first tool.
    let _ = write!(
        out,
        "(Begin preamble)\nG17 G54 G40 G49 G80 G90\nG21\n\
         (Begin operation: Fixture)\n(Machine units: mm/min)\nG54\n(Finish operation: Fixture)\n\
         (Begin operation: TC: Default Tool)\n(Machine units: mm/min)\n(TC: Default Tool)\n\
         (Begin toolchange)\nM5\nT{0} M6\nG43 H{0}\n(Finish operation: TC: Default Tool)\n\
         (Begin operation: Millroom simulation only)\n(Machine units: mm/min)\n\
         (SIMULATION ONLY - BLOCKED - MILLROOM {1})\n\
         (SYNTHETIC SPEEDS AND FEEDS - NOT RECOMMENDATIONS)\n\
         (A AND XYZ COMBINED FEED MEANING UNVERIFIED)\n\
         (ROUTER SWITCHED BY THE CONTROLLER OUTLET - S DOES NOT SET SPEED, THE DIAL DOES)\n\
         (OUTLET BEHAVIOUR AT FEED HOLD AND E-STOP UNTESTED)\n",
        first.number,
        name.to_uppercase()
    );
    let mut current = None;
    let mut at = [123456789.0; 3];
    for [tool, rapid, x, y, z, a, feed] in rows {
        let number = *tool as i64;
        if current != Some(number) {
            if current.is_some() {
                // M5 alone in mid-program is not proven to stop the router: M5, M9, M0, then change.
                let _ = write!(
                    out,
                    "M5\nM9\n(STOP - UNPLUG ROUTER - CHANGE TO T{number} - SET Z BY HAND)\nM0\n\
                     (Begin toolchange)\nM5\nT{number} M6\nG43 H{number}\n"
                );
            } else if number != first.number {
                return value("The first carve row must use the first listed tool");
            }
            let Some(own) = tools.iter().find(|t| t.number == number) else {
                return value(format!("The path uses T{number}, which is not listed"));
            };
            let _ = writeln!(out, "(CMT {} - SYNTHETIC RPM)", own.sku);
            if vacuum {
                out.push_str("M8\n"); // drives the VAC outlet; first, because M3 waits for the router to spin up
            }
            let _ = writeln!(out, "M3 S{:.0}", own.rpm);
            if let Some(s) = spin_up_s.filter(|s| *s > 0.0) {
                let _ = writeln!(out, "(WAIT FOR SPIN-UP - G4 P IN MILLISECONDS)\nG4 P{}", repr_float(1000.0 * s));
            }
            current = Some(number);
        }
        let to = [*x, *y, *z];
        let _ = write!(out, "{} X{x:.3} Y{y:.3} Z{z:.3} A{a:.3}", if *rapid != 0.0 { "G0" } else { "G1" });
        if *rapid == 0.0 {
            if let Some(f) = feed_word(*feed, at.iter().zip(to).any(|(p, q)| (p - q).abs() > SAME)) {
                let _ = write!(out, " F{f:.3}");
            }
        }
        out.push('\n');
        at = to;
    }
    out.push_str(if vacuum { "M5\nM9\n" } else { "M5\n" });
    out.push_str("(Finish operation: Millroom simulation only)\n(Begin postamble)\nM05\nG17 G54 G90 G80 G40\nM2\n");
    Ok(out)
}

/// `np.save` of the path.
pub fn npy(rows: &[Row]) -> Vec<u8> {
    let count = rows.len().to_string();
    let mut head = format!("{{'descr': '<f8', 'fortran_order': False, 'shape': ({count}, 7), }}");
    // numpy leaves room for the row count to grow to 21 digits, then fills up to a multiple of 64.
    head.push_str(&" ".repeat(21usize.saturating_sub(count.len())));
    head.push_str(&" ".repeat(64 - (10 + head.len() + 1) % 64));
    head.push('\n');
    let mut out = Vec::with_capacity(10 + head.len() + 56 * rows.len());
    out.extend(b"\x93NUMPY\x01\x00");
    out.extend((head.len() as u16).to_le_bytes());
    out.extend(head.as_bytes());
    rows.iter().flatten().for_each(|v| out.extend(v.to_le_bytes()));
    out
}

/// `np.load` of such a file.
pub fn from_npy(raw: &[u8]) -> Option<Vec<Row>> {
    let rest = raw.strip_prefix(b"\x93NUMPY\x01\x00")?;
    let size = u16::from_le_bytes(rest.get(..2)?.try_into().ok()?) as usize;
    let head = std::str::from_utf8(rest.get(2..2 + size)?).ok()?;
    let count = head.strip_prefix("{'descr': '<f8', 'fortran_order': False, 'shape': (")?.split_once(", 7)")?.0;
    let data = &rest[2 + size..];
    if data.len() != count.parse::<usize>().ok()?.checked_mul(56)? {
        return None;
    }
    let number = |r: &[u8; 56], i: usize| f64::from_le_bytes(std::array::from_fn(|k| r[8 * i + k]));
    Some(data.as_chunks::<56>().0.iter().map(|r| std::array::from_fn(|i| number(r, i))).collect())
}
