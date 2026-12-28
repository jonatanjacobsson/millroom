//! Tool assembly: stacked solids of revolution about the tool axis, in the plane (rho, z).
//! z is the height above the tip, rho the distance from the axis. Each part is a convex polygon.
use millroom_geom::{Cutter, Tip};

const ARC_STEPS: usize = 24;

#[derive(Clone, Debug)]
pub struct Part {
    pub name: &'static str,
    /// The flutes cut material; every other part must not touch it.
    pub cutting: bool,
    /// Counter-clockwise polygon, rho >= 0. The polygon is inscribed in arcs: `sag` is the
    /// largest gap between a chord and the true arc.
    pub pts: Vec<[f64; 2]>,
    pub sag: f64,
    rmax: f64,
    zmin: f64,
    zmax: f64,
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

impl Part {
    pub fn new(name: &'static str, cutting: bool, pts: Vec<[f64; 2]>, sag: f64) -> Part {
        let mut p: Vec<[f64; 2]> = Vec::with_capacity(pts.len());
        for q in pts {
            if p.last()
                .is_none_or(|l| (l[0] - q[0]).hypot(l[1] - q[1]) > 1e-12)
            {
                p.push(q);
            }
        }
        let rmax = p.iter().map(|q| q[0]).fold(0.0, f64::max);
        let zmin = p.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
        let zmax = p.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
        Part {
            name,
            cutting,
            pts: p,
            sag,
            rmax,
            zmin,
            zmax,
        }
    }

    pub fn cylinder(name: &'static str, r: f64, z0: f64, z1: f64) -> Part {
        Part::new(
            name,
            false,
            vec![[0.0, z0], [r, z0], [r, z1], [0.0, z1]],
            0.0,
        )
    }

    pub fn rmax(&self) -> f64 {
        self.rmax
    }
    pub fn zmax(&self) -> f64 {
        self.zmax
    }

    /// Lower bound of the signed distance from the bounding box. -inf inside it.
    pub fn sd_lb(&self, rho: f64, z: f64) -> f64 {
        let dr = rho - self.rmax;
        let dz = (self.zmin - z).max(z - self.zmax);
        if dr < 0.0 && dz < 0.0 {
            return f64::NEG_INFINITY;
        }
        dr.max(0.0).hypot(dz.max(0.0))
    }

    /// Signed distance from (rho, z) to the solid. Negative inside (depth below the surface).
    /// The edge on the axis is not a surface.
    pub fn sd(&self, rho: f64, z: f64) -> f64 {
        let p = [rho, z];
        let n = self.pts.len();
        let mut inside = true;
        let mut out = f64::INFINITY;
        let mut surf = f64::INFINITY;
        for i in 0..n {
            let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
            let cross = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            if cross < 0.0 {
                inside = false;
            }
            let d = seg_dist(p, a, b);
            out = out.min(d);
            if !(a[0] == 0.0 && b[0] == 0.0) {
                surf = surf.min(d);
            }
        }
        if inside {
            -surf
        } else {
            out
        }
    }
}

fn arc(pts: &mut Vec<[f64; 2]>, centre: [f64; 2], r: f64, from: f64, to: f64) -> f64 {
    let steps = ((to - from) / (std::f64::consts::FRAC_PI_2 / ARC_STEPS as f64))
        .ceil()
        .max(1.0) as usize;
    for k in 1..=steps {
        let th = from + (to - from) * k as f64 / steps as f64;
        pts.push([centre[0] + r * th.sin(), centre[1] - r * th.cos()]);
    }
    r * (1.0 - ((to - from) / steps as f64 / 2.0).cos())
}

/// The cutting part: tip shape up to the flute length.
pub fn flute(c: &Cutter) -> Result<Part, String> {
    let r = c.radius();
    let mut pts = vec![[0.0, 0.0]];
    let mut sag = 0.0f64;
    match c.tip {
        Tip::Flat => pts.push([r, 0.0]),
        Tip::Profile(p) => {
            pts.extend(p.iter().filter(|q| q[0] > 0.0));
            pts.push([0.0, c.flute]);
            return Ok(Part::new("flute", true, pts, 0.0));
        }
        Tip::Ball => {
            sag = arc(&mut pts, [0.0, r], r, 0.0, std::f64::consts::FRAC_PI_2);
        }
        Tip::Bull(corner) => {
            pts.push([r - corner, 0.0]);
            sag = arc(
                &mut pts,
                [r - corner, corner],
                corner,
                0.0,
                std::f64::consts::FRAC_PI_2,
            );
        }
        Tip::TaperedBall { tip_radius, angle } => {
            let a = angle.to_radians();
            sag = arc(
                &mut pts,
                [0.0, tip_radius],
                tip_radius,
                0.0,
                std::f64::consts::FRAC_PI_2 - a,
            );
            let zr = tip_radius * (1.0 - a.sin()) + (r - tip_radius * a.cos()) * a.cos() / a.sin();
            pts.push([r, zr]);
        }
        Tip::Vee { tip_radius, angle } => {
            if tip_radius > 0.0 {
                pts.push([tip_radius, 0.0]);
            }
            pts.push([r, (r - tip_radius) / angle.to_radians().tan()]);
        }
    }
    let top = pts.last().map(|p| p[1]).unwrap_or(0.0);
    if top > c.flute + 1e-9 {
        return Err(format!(
            "the flute {} mm is shorter than the tip, which rises {top:.3} mm",
            c.flute
        ));
    }
    pts.push([r, c.flute]);
    pts.push([0.0, c.flute]);
    Ok(Part::new("flute", true, pts, sag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cylinder_distance() {
        let p = Part::cylinder("shank", 3.0, 10.0, 30.0);
        assert!((p.sd(5.0, 20.0) - 2.0).abs() < 1e-12);
        assert!((p.sd(0.0, 5.0) - 5.0).abs() < 1e-12);
        assert!((p.sd(6.0, 34.0) - 5.0).abs() < 1e-12);
        assert!((p.sd(1.0, 20.0) + 2.0).abs() < 1e-12);
        assert!((p.sd(0.0, 20.0) + 3.0).abs() < 1e-12);
    }

    #[test]
    fn vee_profile() {
        let c = Cutter {
            tip: Tip::Vee {
                tip_radius: 0.0,
                angle: 45.0,
            },
            diameter: 6.0,
            flute: 9.0,
        };
        let f = flute(&c).unwrap();
        // The cone is 3 mm high at r = 3 and the distance to its side from (3, 0) is 3 sin(45).
        assert!((f.sd(3.0, 0.0) - 3.0 * 45f64.to_radians().sin()).abs() < 1e-12);
        assert!(f.sd(1.0, 2.0) < 0.0);
    }
}
