//! The cross-section of a bar on the A axis: round, square, or a pipe of either.
use serde_json::Value;

/// Everything about the middle of the bar, at A 0: Y across, Z up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Section {
    /// Half the width in Y and half the height in Z of a square bar. None is a round one.
    pub flat: Option<[f64; 2]>,
    /// Thickness of the wall of a pipe. None is solid.
    pub wall: Option<f64>,
    /// The left end is cut down to a smaller square for the chuck: half its width, half its height, its length.
    pub tenon: Option<[f64; 3]>,
}

impl Section {
    /// `job.section`: `width` and `height` of a square bar, `wall` of a pipe, `tenon` {width, height, length} in the chuck. The stock box goes round the corners.
    pub fn read(v: Option<&Value>, radius: f64) -> Result<Section, String> {
        let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(Section::default()) };
        let read = |k: &str| match v.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(n) => n.as_f64().filter(|n| n.is_finite() && *n > 0.0).map(Some).ok_or(format!("section.{k} must be a number above 0")),
        };
        let flat = match (read("width")?, read("height")?) {
            (None, None) => None,
            (Some(w), Some(h)) => Some([w / 2.0, h / 2.0]),
            _ => return Err("section needs both width and height, or neither for a round bar".into()),
        };
        if flat.is_some_and(|f| (f[0].hypot(f[1]) - radius).abs() > 0.05) {
            return Err(format!("stock must reach the corners of the section: half its diagonal is {:.3} mm", flat.map_or(0.0, |f| f[0].hypot(f[1]))));
        }
        let wall = read("wall")?;
        if wall.is_some_and(|w| w >= flat.map_or(radius, |f| f[0].min(f[1]))) {
            return Err("section.wall must leave a hole in the middle".into());
        }
        let tenon = match v.get("tenon").filter(|t| !t.is_null()) {
            None => None,
            Some(t) => {
                let n = |k: &str| t.get(k).and_then(Value::as_f64).filter(|n| n.is_finite() && *n > 0.0).ok_or(format!("section.tenon.{k} must be a number above 0"));
                let own = [n("width")? / 2.0, n("height")? / 2.0, n("length")?];
                if flat.map_or(own[0].hypot(own[1]) > radius + 1e-6, |f| own[0] > f[0] + 1e-6 || own[1] > f[1] + 1e-6) {
                    return Err("section.tenon must be smaller than the bar".into());
                }
                if wall.is_some_and(|w| own[0].min(own[1]) <= flat.map_or(radius, |f| f[0].min(f[1])) - w) {
                    return Err("section.tenon leaves nothing of the pipe".into());
                }
                Some(own)
            }
        };
        Ok(Section { flat, wall, tenon })
    }

    pub fn plain(&self) -> bool {
        *self == Section::default()
    }

    /// The same without the hole in the middle.
    pub fn outer(&self) -> Section {
        Section { wall: None, ..*self }
    }

    /// Whether there is wood at this place.
    pub fn has(&self, y: f64, z: f64, radius: f64) -> bool {
        let within = |d: f64| match self.flat {
            Some(f) => y.abs() <= f[0] - d && z.abs() <= f[1] - d,
            None => y.hypot(z) <= radius - d,
        };
        within(0.0) && !self.wall.is_some_and(within)
    }

    /// Where the wood starts at this place, from the left end of the bar.
    pub fn from(&self, y: f64, z: f64) -> f64 {
        self.tenon.filter(|t| y.abs() > t[0] || z.abs() > t[1]).map_or(0.0, |t| t[2])
    }

    /// The part in the chuck, when it is smaller than the bar.
    pub fn held(&self) -> Option<Section> {
        self.tenon.map(|t| Section { flat: Some([t[0], t[1]]), wall: None, tenon: None })
    }

    /// Volume of a bar of this length.
    pub fn volume(&self, radius: f64, length: f64) -> f64 {
        let hole = Section { tenon: None, ..*self };
        let hole = hole.outer().area(radius) - hole.area(radius);
        let short = self.tenon.map_or(0.0, |t| (self.area(radius) + hole - 4.0 * t[0] * t[1]) * t[2].min(length));
        self.area(radius) * length - short
    }

    /// From the middle to the outside at an angle from Z towards Y.
    pub fn outside(&self, angle: f64, radius: f64) -> f64 {
        let (s, c) = angle.sin_cos();
        self.flat.map_or(radius, |f| (f[0] / s.abs().max(1e-12)).min(f[1] / c.abs().max(1e-12)))
    }

    /// Area of the cross-section.
    pub fn area(&self, radius: f64) -> f64 {
        let own = |d: f64| match self.flat {
            Some(f) => 4.0 * (f[0] - d) * (f[1] - d),
            None => std::f64::consts::PI * (radius - d).powi(2),
        };
        own(0.0) - self.wall.map_or(0.0, own)
    }

    /// Share of a square cell with wood in it, from a grid of points.
    pub fn share(&self, y: f64, z: f64, side: f64, radius: f64) -> f64 {
        const N: usize = 16;
        let at = |i: usize| side * (i as f64 + 0.5) / N as f64;
        let n = (0..N * N).filter(|i| self.has(y + at(i / N), z + at(i % N), radius)).count();
        n as f64 / (N * N) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_square_pipe() {
        let s = Section::read(Some(&json!({"width": 60, "height": 40, "wall": 5})), 30f64.hypot(20.0)).unwrap();
        assert_eq!(s.area(0.0), 60.0 * 40.0 - 50.0 * 30.0);
        assert!(s.has(28.0, 0.0, 0.0) && !s.has(24.0, 0.0, 0.0) && !s.has(31.0, 0.0, 0.0));
        assert!((s.outside(0.0, 0.0) - 20.0).abs() < 1e-9 && (s.outside(std::f64::consts::FRAC_PI_2, 0.0) - 30.0).abs() < 1e-9);
        assert!(Section::read(Some(&json!({"width": 60, "height": 40})), 30.0).unwrap_err().contains("36.056"));
        assert!(Section::read(Some(&json!({"wall": 30})), 25.0).is_err());
        assert!(Section::read(None, 25.0).unwrap().plain());
    }

    #[test]
    fn a_tenon_in_the_chuck() {
        let bar = |t: Value| Section::read(Some(&json!({"width": 80, "height": 60, "tenon": t})), 50.0);
        let s = bar(json!({"width": 50, "height": 40, "length": 30})).unwrap();
        assert_eq!((s.from(0.0, 0.0), s.from(30.0, 0.0), s.from(0.0, 25.0)), (0.0, 30.0, 30.0));
        assert_eq!(s.volume(50.0, 100.0), 80.0 * 60.0 * 70.0 + 50.0 * 40.0 * 30.0);
        assert!((s.held().unwrap().outside(0.0, 0.0) - 20.0).abs() < 1e-9);
        assert!(bar(json!({"width": 90, "height": 40, "length": 30})).unwrap_err().contains("smaller"));
        assert!(bar(json!({"width": 50, "height": 40})).unwrap_err().contains("length"));
        let pipe = Section::read(Some(&json!({"width": 80, "height": 60, "wall": 10, "tenon": {"width": 60, "height": 50, "length": 10}})), 50.0).unwrap();
        assert_eq!(pipe.volume(50.0, 100.0), (4800.0 - 2400.0) * 90.0 + (3000.0 - 2400.0) * 10.0);
    }
}
