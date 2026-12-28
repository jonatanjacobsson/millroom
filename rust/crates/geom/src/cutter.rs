//! Rotationally symmetric cutter shapes. The cutter axis is +Z and the tip is at Z 0.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tip {
    Flat,
    /// Sphere of radius `diameter / 2`.
    Ball,
    /// Flat end with this corner radius.
    Bull(f64),
    /// Sphere of radius `tip_radius`, then a tangent cone of `angle` degrees per side.
    TaperedBall {
        tip_radius: f64,
        angle: f64,
    },
    /// Cone of `angle` degrees per side from a flat tip of this radius (0 is sharp).
    Vee {
        tip_radius: f64,
        angle: f64,
    },
    /// Any turned shape: the outline from the tip up as (radius, height), heights never falling.
    /// Two points at one height are a step. See `outline`.
    Profile(&'static [[f64; 2]]),
}

/// Checks an outline and keeps it for the rest of the process. The same outline is kept once.
pub fn outline(points: &[[f64; 2]], diameter: f64, flute: f64) -> Result<Tip, String> {
    static KEPT: std::sync::Mutex<Vec<&'static [[f64; 2]]>> = std::sync::Mutex::new(Vec::new());
    if !(2..=200).contains(&points.len()) {
        return Err("a cutter profile needs 2 to 200 points".into());
    }
    if points.iter().flatten().any(|v| !v.is_finite() || *v < 0.0) {
        return Err("a cutter profile needs numbers of 0 or more".into());
    }
    if points[0][1] != 0.0 || points.windows(2).any(|w| w[1][1] < w[0][1]) {
        return Err("a cutter profile starts at height 0 and never goes down".into());
    }
    let widest = points.iter().map(|p| p[0]).fold(0.0, f64::max);
    if (2.0 * widest - diameter).abs() > 1e-3 {
        return Err(format!(
            "the cutter profile is {} mm wide but the diameter is {diameter} mm",
            2.0 * widest
        ));
    }
    if (points[points.len() - 1][1] - flute).abs() > 1e-3 {
        return Err(format!(
            "the cutter profile ends at {} mm but the flute is {flute} mm",
            points[points.len() - 1][1]
        ));
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = kept.iter().find(|p| **p == points) {
        return Ok(Tip::Profile(p));
    }
    if kept.len() >= 4096 {
        return Err("too many different cutter profiles".into());
    }
    let p: &'static [[f64; 2]] = Box::leak(points.to_vec().into_boxed_slice());
    kept.push(p);
    Ok(Tip::Profile(p))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cutter {
    pub tip: Tip,
    /// Largest cutting diameter.
    pub diameter: f64,
    /// Cutting length from the tip.
    pub flute: f64,
}

impl Cutter {
    pub fn radius(&self) -> f64 {
        self.diameter / 2.0
    }

    /// Height of the cutting surface above the tip at distance `r` from the axis. None outside the cutter.
    pub fn height(&self, r: f64) -> Option<f64> {
        let edge = self.radius();
        if !(0.0..=edge).contains(&r) {
            return None;
        }
        let sphere = |radius: f64, r: f64| radius - (radius * radius - r * r).max(0.0).sqrt();
        Some(match self.tip {
            Tip::Flat => 0.0,
            Tip::Ball => sphere(edge, r),
            Tip::Bull(corner) => {
                let flat = edge - corner;
                if r <= flat {
                    0.0
                } else {
                    sphere(corner, r - flat)
                }
            }
            Tip::TaperedBall { tip_radius, angle } => {
                let (s, c) = angle.to_radians().sin_cos();
                let join = tip_radius * c;
                if r <= join {
                    sphere(tip_radius, r)
                } else {
                    tip_radius * (1.0 - s) + (r - join) * c / s
                }
            }
            Tip::Vee { tip_radius, angle } => (r - tip_radius).max(0.0) / angle.to_radians().tan(),
            Tip::Profile(p) => {
                if r <= p[0][0] {
                    return Some(0.0);
                }
                for w in p.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    if b[0] >= r && b[0] > a[0] {
                        return Some(a[1] + (b[1] - a[1]) * ((r - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0));
                    }
                }
                p[p.len() - 1][1]
            }
        })
    }

    /// Radius at height `z` above the tip. At a step the wider side counts.
    pub fn reach(&self, z: f64) -> f64 {
        let edge = self.radius();
        let sphere = |r: f64, z: f64| (r * r - (r - z.min(r)).powi(2)).max(0.0).sqrt();
        let z = z.max(0.0);
        match self.tip {
            Tip::Flat => edge,
            Tip::Ball => sphere(edge, z),
            Tip::Bull(c) => edge - c + sphere(c, z),
            Tip::TaperedBall { tip_radius, angle } => {
                let (s, c) = angle.to_radians().sin_cos();
                let join = tip_radius * (1.0 - s);
                if z <= join {
                    sphere(tip_radius, z)
                } else {
                    (tip_radius * c + (z - join) * s / c).min(edge)
                }
            }
            Tip::Vee { tip_radius, angle } => (tip_radius + z * angle.to_radians().tan()).min(edge),
            Tip::Profile(p) => {
                let mut best: f64 = 0.0;
                for w in p.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    if z < a[1] || z > b[1] {
                        continue;
                    }
                    best = best.max(if b[1] > a[1] {
                        a[0] + (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1])
                    } else {
                        a[0].max(b[0])
                    });
                }
                if z >= p[p.len() - 1][1] {
                    best = best.max(p[p.len() - 1][0]);
                }
                best
            }
        }
    }

    /// A V cutter whose point is so narrow that nothing in the middle is left uncut on the way down.
    pub fn pointed(&self) -> bool {
        matches!(self.tip, Tip::Vee { tip_radius, .. } if tip_radius <= 0.25)
    }

    /// Wider lower down than higher up: dovetail, T-slot and keyhole cutters.
    pub fn undercut(&self) -> bool {
        matches!(self.tip, Tip::Profile(p) if p.windows(2).any(|w| w[1][0] < w[0][0] - 1e-9))
    }

    /// Narrowest radius between the heights `lo` and `hi` above the tip, within the flute.
    pub fn neck(&self, lo: f64, hi: f64) -> f64 {
        let Tip::Profile(p) = self.tip else {
            return self.reach(lo);
        };
        let (lo, hi) = (lo.clamp(0.0, self.flute), hi.clamp(0.0, self.flute));
        // just above lo and just below hi, so a step at either end counts on its inner side only
        let e = 1e-7;
        let mut best = self.reach((lo + e).min(self.flute)).min(self.reach((hi - e).max(lo)));
        for q in p.iter().filter(|q| q[1] > lo + e && q[1] < hi - e) {
            best = best.min(q[0]);
        }
        best
    }

    /// Radius where the flute ends and the shank begins.
    pub fn top_radius(&self) -> f64 {
        match self.tip {
            Tip::Profile(p) => p[p.len() - 1][0],
            _ => self.radius(),
        }
    }

    /// Height of the cutting surface at `r` when the board rises `depth` above the tip. None when a
    /// narrower part of the cutter lies between that surface and the top of the board: the wood
    /// above an undercut stays.
    pub fn opens(&self, r: f64, depth: f64) -> Option<f64> {
        let h = self.height(r)?;
        (depth <= h || self.neck(h, depth) >= r - 1e-9).then_some(h)
    }

    /// The same solid as convex cutters, each with the height of its own tip above this tip. Only for
    /// a cutter without undercut.
    pub fn pieces(&self) -> Vec<(f64, Cutter)> {
        let Tip::Profile(p) = self.tip else {
            return vec![(0.0, *self)];
        };
        let mut out: Vec<(f64, Cutter)> = Vec::new();
        let mut last = [0.0, 0.0];
        for &q in p {
            if q[0] > last[0] + 1e-9 && self.flute - last[1] > 1e-6 {
                let tip = if q[1] - last[1] < 1e-6 {
                    Tip::Flat
                } else {
                    Tip::Vee {
                        tip_radius: last[0],
                        angle: ((q[0] - last[0]) / (q[1] - last[1])).atan().to_degrees(),
                    }
                };
                out.push((
                    last[1],
                    Cutter {
                        tip,
                        diameter: 2.0 * q[0],
                        flute: self.flute - last[1],
                    },
                ));
            }
            last = q;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shaped(p: &[[f64; 2]]) -> Cutter {
        let diameter = 2.0 * p.iter().map(|q| q[0]).fold(0.0, f64::max);
        let flute = p[p.len() - 1][1];
        Cutter { tip: outline(p, diameter, flute).unwrap(), diameter, flute }
    }

    #[test]
    fn outlines() {
        // a chamfer cutter with a flat pilot, then a step
        let c = shaped(&[[2.0, 0.0], [2.0, 3.0], [6.0, 7.0], [8.0, 7.0], [8.0, 10.0]]);
        assert_eq!(c.height(1.0), Some(0.0));
        assert_eq!(c.height(4.0), Some(5.0));
        assert_eq!(c.height(7.0), Some(7.0));
        assert_eq!((c.reach(1.0), c.reach(5.0), c.reach(7.0), c.reach(9.0)), (2.0, 4.0, 8.0, 8.0));
        assert!(!c.undercut());
        let pieces = c.pieces();
        for k in 0..=80 {
            let r = k as f64 / 10.0;
            let lowest = pieces.iter().filter_map(|(z, c)| c.height(r).map(|h| z + h)).fold(f64::INFINITY, f64::min);
            assert!((lowest - c.height(r).unwrap()).abs() < 1e-9, "{r}: {lowest}");
        }
    }

    #[test]
    fn undercuts_keep_the_wood_above() {
        let t = shaped(&[[8.0, 0.0], [8.0, 6.0], [3.0, 6.0], [3.0, 15.0]]);
        assert!(t.undercut());
        assert_eq!(t.opens(7.0, 5.0), Some(0.0));
        assert_eq!(t.opens(7.0, 9.0), None);
        assert_eq!(t.opens(2.5, 9.0), Some(0.0));
        assert_eq!(t.top_radius(), 3.0);
        let dovetail = shaped(&[[6.0, 0.0], [4.0, 10.0]]);
        assert_eq!(dovetail.opens(4.9, 5.0), Some(0.0));
        assert_eq!(dovetail.opens(5.2, 5.0), None);
        assert!(outline(&[[1.0, 0.0], [1.0, -1.0]], 2.0, 1.0).is_err());
        assert!(outline(&[[1.0, 0.0], [1.0, 5.0]], 3.0, 5.0).is_err());
    }

    #[test]
    fn heights() {
        let at = |tip, diameter, r| {
            let flute = 25.0;
            Cutter {
                tip,
                diameter,
                flute,
            }
            .height(r)
        };
        assert_eq!(at(Tip::Flat, 6.0, 3.0), Some(0.0));
        assert_eq!(at(Tip::Flat, 6.0, 3.1), None);
        assert!((at(Tip::Ball, 6.0, 3.0).unwrap() - 3.0).abs() < 1e-12);
        assert!((at(Tip::Bull(1.0), 6.0, 3.0).unwrap() - 1.0).abs() < 1e-12);
        let vee = Tip::Vee {
            tip_radius: 0.0,
            angle: 45.0,
        };
        assert!((at(vee, 6.0, 2.0).unwrap() - 2.0).abs() < 1e-12);
        // The cone is tangent to the sphere: height and slope are continuous at the joint.
        let taper = Tip::TaperedBall {
            tip_radius: 0.8,
            angle: 4.5,
        };
        let join = 0.8 * 4.5f64.to_radians().cos();
        let h = |r| at(taper, 6.0, r).unwrap();
        assert!((h(join - 1e-9) - h(join + 1e-9)).abs() < 1e-6);
        let slope = 1.0 / 4.5f64.to_radians().tan();
        assert!(((h(join + 1e-6) - h(join)) / 1e-6 - slope).abs() < 1e-3);
    }
}
