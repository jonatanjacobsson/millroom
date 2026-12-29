//! What lies under the board: the wood of the table, T-tracks, bearers and tubes (web/table-frame.json).
//! Keeps the cutter and the screws that hold the board out of them, and the cutter out of the screws.
use crate::util::{float, list};
use millroom_py::{format_g as g, get, number, truthy, value, Res};
use serde_json::{json, Value};

/// Nearer than this to metal counts as a hit.
const SAFE: f64 = 1.0;
/// Half the head and half the shaft of a screw, and how far the head may stand up.
const HEAD: f64 = 5.0;
const SHAFT: f64 = 2.5;
const PROUD: f64 = 3.0;

struct Frame {
    /// Open below the wood, and wood at all, in X. True for every pitch the frame may have.
    free: Vec<[f64; 2]>,
    wood: Vec<[f64; 2]>,
    free_y: [f64; 2],
    wood_y: [f64; 2],
    thick: f64,
    track: f64,
}

struct Screw {
    at: [f64; 2],
    length: f64,
}

#[derive(Default)]
pub struct Found {
    pub issues: Vec<String>,
    pub limits: Vec<String>,
    pub summary: Option<Value>,
}

fn size(v: &Value, name: &str) -> Res<f64> {
    match number(v) {
        Some(n) if n.f().abs() < 1e6 => Ok(n.f()),
        _ => value(format!("{name} must be a number in mm")),
    }
}

fn within(a: f64, b: f64, spans: &[[f64; 2]]) -> bool {
    spans.iter().any(|s| s[0] <= a && b <= s[1])
}

impl Frame {
    fn new(place: &Value, sizes: &Value) -> Res<Frame> {
        if !place.is_object() {
            return value("frame needs middle_x and front_y: the middle of the middle bay and the front edge of the table's wood, in program coordinates");
        }
        let (middle, front) = (size(&place["middle_x"], "frame.middle_x")?, size(&place["front_y"], "frame.front_y")?);
        let of = |k: &str| float(&sizes[k]["value"]);
        let pitch = [float(&sizes["bay_pitch"]["least"])?, float(&sizes["bay_pitch"]["most"])?];
        let half = (float(&sizes["bays"])? as i64 - 1) / 2;
        let spans = |width: f64| {
            (-half..=half)
                .map(|k| {
                    let c = pitch.map(|p| middle + k as f64 * p);
                    [c[0].max(c[1]) - width / 2.0, c[0].min(c[1]) + width / 2.0]
                })
                .collect()
        };
        let (length, tube) = (of("length_y")?, of("tube_y")?);
        Ok(Frame {
            free: spans(of("free_width")?),
            wood: spans(of("wood_width")?),
            free_y: [front + tube, front + length - tube],
            wood_y: [front, front + length],
            thick: of("wood_thickness")?,
            track: of("track_below_table")?,
        })
    }

    /// What something of that size meets when it goes `deep` below the table surface.
    fn meets(&self, x: [f64; 2], y: [f64; 2], deep: f64) -> Option<&'static str> {
        if deep > self.track - SAFE && !within(x[0], x[1], &self.wood) {
            return Some("a T-track");
        }
        if deep > self.thick - SAFE {
            if !within(x[0], x[1], &self.free) {
                return Some("a bearer of the frame");
            }
            if !within(y[0], y[1], &[self.free_y]) {
                return Some("a tube of the frame");
            }
        }
        None
    }
}

fn screws(job: &Value) -> Res<Vec<Screw>> {
    let Some(raw) = get(job, "screws") else { return Ok(vec![]) };
    let Some(all) = raw.as_array().filter(|a| a.len() <= 200) else {
        return value("screws must be a list of at most 200, each {x, y, length}");
    };
    all.iter()
        .enumerate()
        .map(|(i, s)| {
            let of = |k: &str| size(&s[k], &format!("screws[{i}].{k}"));
            let length = of("length")?;
            if length <= 0.0 {
                return value(format!("screws[{i}].length must be above 0"));
            }
            Ok(Screw { at: [of("x")?, of("y")?], length })
        })
        .collect()
}

fn distance(a: &[f64; 3], b: &[f64; 3], p: &[f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
    (a[0] + t * dx - p[0]).hypot(a[1] + t * dy - p[1])
}

fn point(v: &Value) -> Option<[f64; 3]> {
    Some([v.get("X")?.as_f64()?, v.get("Y")?.as_f64()?, v.get("Z")?.as_f64()?])
}

/// `sizes` is web/table-frame.json; `known` whether it holds for this machine; `radius` the cutter that is fitted at a line.
pub fn check(
    job: &Value, sizes: Option<&Value>, known: bool, stock: &[f64; 6], report: &Value, radius: impl Fn(u64) -> f64,
) -> Res<Found> {
    let mut out = Found::default();
    let screws = screws(job)?;
    let place = get(job, "frame").filter(|f| truthy(f));
    let frame = match (place, sizes) {
        (Some(_), _) if !known => None,
        (Some(p), Some(s)) => Some(Frame::new(p, s)?),
        (Some(_), None) => return value("web/table-frame.json is missing, so job.frame cannot be checked"),
        _ => None,
    };
    if !known && (place.is_some() || !screws.is_empty()) {
        out.limits.push(
            "What lies under the table's surface is not checked: only the QCW frame of the Journeyman has been measured, \
             and this machine is not stated to stand on it (More, Your machine)"
                .into(),
        );
    }
    if frame.is_none() && screws.is_empty() {
        return Ok(out);
    }
    let (table, top) = (stock[2], stock[5]);
    for (i, s) in screws.iter().enumerate() {
        let n = i + 1;
        let deep = s.length - (top - table);
        if deep <= 0.0 {
            out.issues.push(format!("Screw {n} is {} mm long and does not reach the table under the board", g(s.length)));
            continue;
        }
        let Some(f) = &frame else { continue };
        let around = |v: f64, r: f64| [v - r, v + r];
        let (x, y) = (around(s.at[0], SHAFT), around(s.at[1], SHAFT));
        if !within(x[0], x[1], &f.wood) || !within(y[0], y[1], &[f.wood_y]) {
            out.issues.push(format!("Screw {n} at X{} Y{} has no wood under it: a T-track or the edge of the table", g(s.at[0]), g(s.at[1])));
        } else if let Some(what) = f.meets(x, y, deep) {
            out.issues.push(format!(
                "Screw {n} at X{} Y{} reaches {what} · use at most {} mm there, or move it",
                g(s.at[0]),
                g(s.at[1]),
                g(top - table + f.thick - SAFE)
            ));
        }
    }
    let mut prev: Option<[f64; 3]> = None;
    for m in list(report, "moves") {
        let line = m["line"].as_u64().unwrap_or(0);
        let r = radius(line);
        let one = std::slice::from_ref(&m["end"]);
        let samples = m.get("path").filter(|p| truthy(p)).and_then(Value::as_array).map_or(one, Vec::as_slice);
        for sample in samples {
            let Some(b) = point(sample) else { continue };
            let a = prev.replace(b).unwrap_or(b);
            let low = a[2].min(b[2]);
            if let Some(f) = frame.as_ref().filter(|_| low < table) {
                let span = |i: usize| [a[i].min(b[i]) - r, a[i].max(b[i]) + r];
                if let Some(what) = f.meets(span(0), span(1), table - low) {
                    out.issues.push(format!("L{line} Cutter reaches {what} under the board"));
                } else if table - low > f.thick {
                    out.issues.push(format!("L{line} Cutter goes through the wood of the table"));
                }
            }
            if low < top + PROUD {
                for (i, s) in screws.iter().enumerate() {
                    if distance(&a, &b, &s.at) < r + HEAD + SAFE {
                        out.issues.push(format!("L{line} Cutter reaches screw {}", i + 1));
                    }
                }
            }
        }
    }
    out.issues.dedup();
    if let Some(f) = &frame {
        out.limits.push(
            "The frame under the board is from a drawing, a photo and the owner's measurements of one bay (web/table-frame.json). \
             It holds only when the board lies where job.frame says · measure from the board to a T-track before the first screw"
                .into(),
        );
        out.summary = Some(json!({
            "free_x": f.free, "free_y": f.free_y, "wood_x": f.wood, "screws": screws.len(),
            "longest_screw_mm": top - table + f.thick - SAFE, "deepest_z_over_track": table - f.track + SAFE, "deepest_z": table - f.thick + SAFE,
        }));
    } else if known {
        out.limits.push("job.frame is not stated: the screws are checked against the cutter, not against T-tracks and bearers under the table".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes() -> Value {
        serde_json::from_str(include_str!("../../../../web/table-frame.json")).unwrap()
    }
    fn run(job: Value, moves: Value) -> Found {
        // 12 mm board, zero at its corner, the middle bay under its middle
        check(&job, Some(&sizes()), true, &[0.0, 0.0, -12.0, 1000.0, 600.0, 0.0], &json!({"moves": moves}), |_| 3.0).unwrap()
    }
    fn screw(x: f64, y: f64, length: f64) -> Vec<String> {
        run(json!({"frame": {"middle_x": 500, "front_y": -100}, "screws": [{"x": x, "y": y, "length": length}]}), json!([])).issues
    }
    fn at(x: f64, y: f64, z: f64) -> Value {
        json!({"line": 1, "rapid": false, "end": {"X": x, "Y": y, "Z": z}})
    }

    #[test]
    fn a_screw_must_stay_in_the_wood_between_the_bearers() {
        assert!(screw(500.0, 300.0, 40.0).is_empty(), "open under the middle of a bay");
        assert!(screw(595.0, 300.0, 40.0)[0].contains("bearer"));
        assert!(screw(595.0, 300.0, 25.0).is_empty(), "a short one stays in the wood over the bearer");
        assert!(screw(622.0, 300.0, 25.0)[0].contains("T-track"));
        assert!(screw(500.0, -70.0, 40.0)[0].contains("tube"));
        assert!(screw(500.0, 300.0, 10.0)[0].contains("does not reach"));
    }
    #[test]
    fn every_pitch_that_the_frame_may_have_counts() {
        // two bays away the middles are 482.6 to 494 off: 412 is free for one pitch only
        assert!(screw(500.0 - 488.0, 300.0, 40.0).is_empty());
        assert!(screw(500.0 - 488.0 - 80.0, 300.0, 40.0)[0].contains("bearer"));
        assert!(screw(500.0 - 488.0 + 80.0, 300.0, 40.0)[0].contains("bearer"));
    }
    #[test]
    fn the_cutter_stays_out_of_the_frame_and_the_screws() {
        let frame = json!({"middle_x": 500, "front_y": -100});
        let cut = |x: f64, z: f64| run(json!({"frame": frame}), json!([at(x, 300.0, 5.0), at(x, 300.0, z)])).issues;
        assert!(cut(622.0, -12.5).is_empty());
        assert!(cut(622.0, -19.0)[0].contains("T-track"));
        assert!(cut(595.0, -28.5)[0].contains("bearer"));
        assert!(cut(500.0, -30.0)[0].contains("through the wood"));
        let job = json!({"screws": [{"x": 500, "y": 300, "length": 25}]});
        let near = run(job.clone(), json!([at(450.0, 308.0, -2.0), at(550.0, 308.0, -2.0)]));
        assert_eq!(near.issues, ["L1 Cutter reaches screw 1"]);
        assert!(near.limits[0].contains("not stated"));
        assert!(run(job.clone(), json!([at(450.0, 310.0, -2.0), at(550.0, 310.0, -2.0)])).issues.is_empty());
        assert!(run(job, json!([at(450.0, 300.0, 4.0), at(550.0, 300.0, 4.0)])).issues.is_empty());
    }
    #[test]
    fn nothing_changes_for_a_job_that_states_neither() {
        let f = run(json!({}), json!([at(622.0, 300.0, -40.0)]));
        assert!(f.issues.is_empty() && f.limits.is_empty() && f.summary.is_none());
        assert!(check(&json!({"frame": true}), Some(&sizes()), true, &[0.0; 6], &json!({"moves": []}), |_| 3.0).is_err());
    }
    #[test]
    fn a_machine_without_the_frame_is_not_checked_against_it() {
        let run = |job: Value| check(&job, Some(&sizes()), false, &[0.0, 0.0, -12.0, 1000.0, 600.0, 0.0], &json!({"moves": [at(622.0, 300.0, -40.0)]}), |_| 3.0).unwrap();
        let frame = json!({"middle_x": 500, "front_y": -100});
        let f = run(json!({"frame": frame, "screws": [{"x": 622, "y": 100, "length": 25}]}));
        assert!(f.issues.is_empty() && f.summary.is_none(), "{:?}", f.issues);
        assert!(f.limits.len() == 1 && f.limits[0].contains("not checked"));
        assert_eq!(run(json!({"frame": frame})).limits, f.limits);
        assert_eq!(run(json!({"screws": [{"x": 622, "y": 300, "length": 25}]})).issues, ["L1 Cutter reaches screw 1"]);
        assert!(run(json!({})).limits.is_empty());
    }
}
