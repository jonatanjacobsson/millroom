//! Planar arc geometry with the exceptions the reference raises.
use std::f64::consts::{PI, TAU};

/// Slack on the step ratio of R-word arcs: the centre comes from a square root, so its angle
/// error is far above libm noise (D-001).
pub const R_STEP_SLACK: f64 = 1e-6;
pub const ARC_STEP_DEG: f64 = 5.0;
pub const RADIUS_TOL_MM: f64 = 0.02;

/// A Python exception. `value` marks ValueError, which some call sites catch.
#[derive(Debug, Clone)]
pub struct PyErr {
    pub value: bool,
    pub msg: String,
}

impl PyErr {
    pub fn value(msg: impl Into<String>) -> Self {
        PyErr {
            value: true,
            msg: msg.into(),
        }
    }
    pub fn other(msg: impl Into<String>) -> Self {
        PyErr {
            value: false,
            msg: msg.into(),
        }
    }
}

pub type Res<T> = Result<T, PyErr>;

pub type P2 = (f64, f64);
pub type P3 = (f64, f64, f64);

/// Python float modulo: the result has the sign of the divisor.
pub fn py_mod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 {
        if (b < 0.0) != (r < 0.0) {
            r + b
        } else {
            r
        }
    } else {
        0.0f64.copysign(b)
    }
}

fn sq(x: f64) -> Res<f64> {
    let r = x * x;
    if r.is_infinite() && x.is_finite() {
        Err(PyErr::other("(34, 'Numerical result out of range')"))
    } else {
        Ok(r)
    }
}

fn wrap_sweep(a0: f64, a1: f64, clockwise: bool) -> f64 {
    let mut sweep = a1 - a0;
    if clockwise {
        if sweep >= 0.0 {
            sweep -= TAU;
        }
    } else if sweep <= 0.0 {
        sweep += TAU;
    }
    sweep
}

/// (cx, cy, radius, start angle, signed sweep)
pub fn sweep(
    start: P2,
    end: P2,
    i: f64,
    j: f64,
    clockwise: bool,
    tol: f64,
) -> Res<(f64, f64, f64, f64, f64)> {
    let cx = start.0 + i;
    let cy = start.1 + j;
    let r0 = (start.0 - cx).hypot(start.1 - cy);
    let r1 = (end.0 - cx).hypot(end.1 - cy);
    if r0 <= 1e-9 {
        return Err(PyErr::value("zero-radius arc"));
    }
    if (r0 - r1).abs() > tol {
        return Err(PyErr::value("unequal endpoint radii"));
    }
    let a0 = (start.1 - cy).atan2(start.0 - cx);
    let a1 = (end.1 - cy).atan2(end.0 - cx);
    let same = (start.0 - end.0).abs() <= 1e-9 && (start.1 - end.1).abs() <= 1e-9;
    let sw = if same {
        if clockwise {
            -TAU
        } else {
            TAU
        }
    } else {
        wrap_sweep(a0, a1, clockwise)
    };
    Ok((cx, cy, r0, a0, sw))
}

pub fn r_center(start: P2, end: P2, radius: f64, clockwise: bool) -> Res<P2> {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let chord = dx.hypot(dy);
    let r = radius.abs();
    if chord <= 1e-12 {
        return Err(PyErr::value("R-word full circle requires I/J centers"));
    }
    if r + 1e-9 < chord / 2.0 {
        return Err(PyErr::value("R-word radius shorter than half chord"));
    }
    let t = r * r - sq(chord / 2.0)?;
    let height = if t > 0.0 { t.sqrt() } else { 0.0 };
    let mx = (start.0 + end.0) / 2.0;
    let my = (start.1 + end.1) / 2.0;
    let ux = -dy / chord;
    let uy = dx / chord;
    let candidates = [
        (mx + ux * height, my + uy * height),
        (mx - ux * height, my - uy * height),
    ];
    for (cx, cy) in candidates {
        let a0 = (start.1 - cy).atan2(start.0 - cx);
        let a1 = (end.1 - cy).atan2(end.0 - cx);
        let sw = wrap_sweep(a0, a1, clockwise);
        if radius < 0.0 {
            if sw.abs() + 1e-9 >= PI {
                return Ok((cx, cy));
            }
        } else if sw.abs() - 1e-9 <= PI {
            return Ok((cx, cy));
        }
    }
    Err(PyErr::value("R-word center not resolved"))
}

/// Sampled points and extrema of one arc. `extrema` order: start, end, path, quarter points.
#[derive(Default)]
pub struct ArcOut {
    pub start: P3,
    pub end: P3,
    pub path: Vec<P3>,
    pub quarters: Vec<P3>,
    pub radius: f64,
    pub sweep: f64,
}

impl ArcOut {
    /// Exact bounding points of the arc: both ends and every axis extreme it covers.
    /// The sampled path lies between them and adds nothing to a bounds check.
    pub fn extrema(&self, compat: bool) -> impl Iterator<Item = &P3> {
        let sampled: &[P3] = if compat { &self.path } else { &[] };
        std::iter::once(&self.start)
            .chain(std::iter::once(&self.end))
            .chain(sampled.iter())
            .chain(self.quarters.iter())
    }
}

#[allow(clippy::too_many_arguments)]
pub fn arc_points(
    start: P2,
    end: P2,
    i: f64,
    j: f64,
    clockwise: bool,
    helix_from: f64,
    helix_to: f64,
    tol: f64,
    want_path: bool,
    step_slack: f64,
    out: &mut ArcOut,
) -> Res<()> {
    let (cx, cy, radius, a0, sw) = sweep(start, end, i, j, clockwise, tol)?;
    let ratio = sw.abs() / (ARC_STEP_DEG * (PI / 180.0));
    if ratio.is_nan() {
        return Err(PyErr::value("cannot convert float NaN to integer"));
    }
    if ratio.is_infinite() {
        return Err(PyErr::other("cannot convert float infinity to integer"));
    }
    // A ratio within `step_slack` above a whole number is that number: libm rounding noise,
    // and for R-word arcs the error of the centre calculation, must not add a step (D-001).
    let steps = (ratio - step_slack).ceil() as i64;
    let steps = steps.max(1);
    out.path.clear();
    out.quarters.clear();
    for k in 1..=if want_path { steps } else { 0 } {
        let u = k as f64 / steps as f64;
        let ang = a0 + sw * u;
        out.path.push((
            cx + radius * ang.cos(),
            cy + radius * ang.sin(),
            helix_from + (helix_to - helix_from) * u,
        ));
    }
    if let Some(last) = out.path.last_mut() {
        *last = (end.0, end.1, helix_to);
    }
    out.start = (start.0, start.1, helix_from);
    out.end = (end.0, end.1, helix_to);
    for quarter in 0..4 {
        let ang = quarter as f64 * PI / 2.0;
        let mut rel = py_mod(ang - a0, TAU);
        let covered = if sw < 0.0 {
            rel = py_mod(a0 - ang, TAU);
            rel <= sw.abs() + 1e-12
        } else {
            rel <= sw + 1e-12
        };
        if covered || sw.abs() >= TAU - 1e-12 {
            let u = if sw.abs() < 1e-15 {
                0.0
            } else {
                let q = rel / sw.abs();
                if q < 1.0 {
                    q
                } else {
                    1.0
                }
            };
            out.quarters.push((
                cx + radius * ang.cos(),
                cy + radius * ang.sin(),
                helix_from + (helix_to - helix_from) * u,
            ));
        }
    }
    out.radius = radius;
    out.sweep = sw;
    Ok(())
}
