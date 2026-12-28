//! Protected bodies: fixtures or finished surfaces that no part of the tool may approach.
use crate::grid::{Grid, Hit, PartPose, Search, V3};

pub enum Shape {
    Mesh(Grid),
    Box {
        lo: V3,
        hi: V3,
    },
    /// Hollow cylinder about a vertical axis. `r_in` 0 is a solid cylinder.
    Tube {
        c: [f64; 2],
        r_in: f64,
        r_out: f64,
        z0: f64,
        z1: f64,
    },
}

pub struct Body {
    pub name: String,
    pub shape: Shape,
    /// Leaf size of the implicit shapes, the same as the stock cell.
    pub leaf: f64,
}

#[derive(PartialEq)]
enum Cls {
    Empty,
    Mixed,
    Full,
}

impl Shape {
    fn bounds(&self) -> (V3, V3) {
        match self {
            Shape::Mesh(g) => g.bounds(),
            Shape::Box { lo, hi } => (*lo, *hi),
            Shape::Tube {
                c, r_out, z0, z1, ..
            } => (
                [c[0] - r_out, c[1] - r_out, *z0],
                [c[0] + r_out, c[1] + r_out, *z1],
            ),
        }
    }

    fn classify(&self, lo: V3, hi: V3) -> Cls {
        match self {
            Shape::Mesh(_) => Cls::Mixed,
            Shape::Box { .. } => Cls::Full,
            Shape::Tube {
                c,
                r_in,
                r_out,
                z0,
                z1,
            } => {
                if hi[2] < *z0 || lo[2] > *z1 {
                    return Cls::Empty;
                }
                let near = |a: usize| (c[a] - lo[a]).max(hi[a] - c[a]).max(0.0);
                let far = |a: usize| {
                    if c[a] < lo[a] {
                        lo[a] - c[a]
                    } else if c[a] > hi[a] {
                        c[a] - hi[a]
                    } else {
                        0.0
                    }
                };
                let rmax = near(0).hypot(near(1));
                let rmin = far(0).hypot(far(1));
                if rmax < *r_in || rmin > *r_out {
                    return Cls::Empty;
                }
                if rmin >= *r_in && rmax <= *r_out && lo[2] >= *z0 && hi[2] <= *z1 {
                    Cls::Full
                } else {
                    Cls::Mixed
                }
            }
        }
    }
}

impl Body {
    pub fn nearest(&self, pp: &PartPose, s: &mut Search) {
        match &self.shape {
            Shape::Mesh(g) => g.nearest(pp, s),
            shape => {
                let (lo, hi) = shape.bounds();
                self.split(shape, lo, hi, pp, s);
            }
        }
    }

    fn split(&self, shape: &Shape, lo: V3, hi: V3, pp: &PartPose, s: &mut Search) {
        if shape.classify(lo, hi) == Cls::Empty {
            return;
        }
        let c = [
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            (lo[2] + hi[2]) / 2.0,
        ];
        let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let r = 0.5 * (ext[0] * ext[0] + ext[1] * ext[1] + ext[2] * ext[2]).sqrt();
        let sag = pp.part.sag;
        if pp.box_gap(lo, hi) >= s.limit() || pp.sd_lb(c) - r - sag >= s.limit() {
            return;
        }
        let d = pp.sd(c);
        let lb = d - r - sag;
        if lb >= s.limit() {
            return;
        }
        let axis = (0..3).fold(0, |m, a| if ext[a] > ext[m] { a } else { m });
        if ext[axis] <= self.leaf {
            s.best = Some(Hit {
                lb,
                est: d,
                centre: c,
                half: r,
            });
            return;
        }
        if s.budget == 0 {
            s.truncated = true;
            return;
        }
        s.budget -= 1;
        let mid = (lo[axis] + hi[axis]) / 2.0;
        let (mut h1, mut l2) = (hi, lo);
        h1[axis] = mid;
        l2[axis] = mid;
        // Visit the nearer half first.
        let m1 = [
            (lo[0] + h1[0]) / 2.0,
            (lo[1] + h1[1]) / 2.0,
            (lo[2] + h1[2]) / 2.0,
        ];
        let m2 = [
            (l2[0] + hi[0]) / 2.0,
            (l2[1] + hi[1]) / 2.0,
            (l2[2] + hi[2]) / 2.0,
        ];
        if pp.sd(m1) <= pp.sd(m2) {
            self.split(shape, lo, h1, pp, s);
            self.split(shape, l2, hi, pp, s);
        } else {
            self.split(shape, l2, hi, pp, s);
            self.split(shape, lo, h1, pp, s);
        }
    }
}
