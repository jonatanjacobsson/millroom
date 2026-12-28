//! The heights of one point after another, as the rows in `rows` must give them: the same bits.
use super::{rows, Prep, Shape, LEAVES, MAX_SLOPE, SUB};
use millroom_geom::{Cutter, Segment, Tip};

impl Prep {
    /// Lowest and highest tip height among the tool positions whose disc covers `(qx, qy)`.
    fn height(&self, qx: f64, qy: f64) -> Option<(f64, f64)> {
        let (rx, ry) = (self.x0 - qx, self.y0 - qy);
        if self.plunge {
            if rx * rx + ry * ry > self.r2 {
                return None;
            }
            return Some((self.z0.min(self.z1), self.z0.max(self.z1)));
        }
        let b = 2.0 * (self.dx * rx + self.dy * ry);
        let c = rx * rx + ry * ry - self.r2;
        let disc = b * b - 4.0 * self.l2 * c;
        if disc < 0.0 {
            return None;
        }
        let sq = disc.sqrt();
        let t1 = ((-b - sq) / (2.0 * self.l2)).max(0.0);
        let t2 = ((-b + sq) / (2.0 * self.l2)).min(1.0);
        if t1 > t2 {
            return None;
        }
        let za = self.z0 + (self.z1 - self.z0) * t1;
        let zb = self.z0 + (self.z1 - self.z0) * t2;
        Some((za.min(zb), za.max(zb)))
    }

    /// Lowest surface left at `(qx, qy)` by a shaped tip, and the highest tip height among the
    /// positions that reach the point (for the flute rule). The surface is
    /// `min over t of z(t) + h(|q - c(t)|)`, convex in `t`.
    fn shaped_height(&self, qx: f64, qy: f64, sh: &Shape) -> Option<(f64, f64)> {
        let (rx, ry) = (self.x0 - qx, self.y0 - qy);
        let big_r = self.r;
        if self.plunge {
            let d2 = rx * rx + ry * ry;
            if d2 > self.r2 {
                return None;
            }
            let (lo, hi) = (self.z0.min(self.z1), self.z0.max(self.z1));
            return Some((lo + sh.h(d2.sqrt()), hi));
        }
        let rv = rx * self.dx + ry * self.dy;
        let b = 2.0 * rv;
        let c = rx * rx + ry * ry - self.r2;
        let disc = b * b - 4.0 * self.l2 * c;
        if disc < 0.0 {
            return None;
        }
        let sq = disc.sqrt();
        let t1 = ((-b - sq) / (2.0 * self.l2)).max(0.0);
        let t2 = ((-b + sq) / (2.0 * self.l2)).min(1.0);
        if t1 > t2 {
            return None;
        }
        let dz = self.z1 - self.z0;
        let za = self.z0 + dz * t1;
        let zb = self.z0 + dz * t2;
        let zh = za.max(zb);
        let tp = -rv / self.l2;
        if dz == 0.0 {
            let t = tp.clamp(t1, t2);
            let (ex, ey) = (rx + t * self.dx, ry + t * self.dy);
            let d = (ex * ex + ey * ey).sqrt().min(big_r);
            return Some((self.z0 + sh.h(d), zh));
        }
        let t = if sh.is_ball() {
            self.ball_min(rx, ry, tp, t1, t2, sh)
        } else {
            self.convex_min(rx, ry, t1, t2, sh)
        };
        let (ex, ey) = (rx + t * self.dx, ry + t * self.dy);
        let d = (ex * ex + ey * ey).sqrt().min(big_r);
        Some((self.z0 + dz * t + sh.h(d), zh))
    }

    /// Minimiser of `z(t) + h(d(t))` for a sphere: stationary point in closed form.
    /// With `k = dz / s` along the path and `w` the distance of the point from the line the
    /// minimum lies `-k sqrt(R^2 - w^2) / sqrt(1 + k^2)` along the path from the closest approach.
    pub(super) fn ball_min(&self, rx: f64, ry: f64, tp: f64, t1: f64, t2: f64, sh: &Shape) -> f64 {
        let k = (self.z1 - self.z0) / self.len;
        let w2 = (rx * rx + ry * ry - tp * tp * self.l2).max(0.0);
        let a = (self.r2 - w2).max(0.0);
        let u = -k * a.sqrt() / (1.0 + k * k).sqrt();
        let _ = sh;
        (tp + u / self.len).clamp(t1, t2)
    }

    /// Minimiser of the convex `z(t) + h(d(t))` on `[t1, t2]` by bisection on its slope.
    pub(super) fn convex_min(&self, rx: f64, ry: f64, t1: f64, t2: f64, sh: &Shape) -> f64 {
        let dz = self.z1 - self.z0;
        let speed = self.len;
        // Right derivative of g at t.
        let slope = |t: f64| -> f64 {
            let (ex, ey) = (rx + t * self.dx, ry + t * self.dy);
            let d = (ex * ex + ey * ey).sqrt();
            let dd = if d < 1e-12 {
                speed
            } else {
                (ex * self.dx + ey * self.dy) / d
            };
            dz + sh.dh(d) * dd
        };
        if slope(t1) >= 0.0 {
            return t1;
        }
        if slope(t2) <= 0.0 {
            return t2;
        }
        let (mut lo, mut hi) = (t1, t2);
        for _ in 0..48 {
            if hi - lo < 1e-11 {
                break;
            }
            let mid = 0.5 * (lo + hi);
            if slope(mid) >= 0.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        0.5 * (lo + hi)
    }
}

impl Shape {
    /// Same as `Cutter::height` without the range check (`r` is clamped to the cutter).
    pub(super) fn h(&self, r: f64) -> f64 {
        let edge = self.radius();
        let r = r.clamp(0.0, edge);
        let sphere = |radius: f64, r: f64| radius - (radius * radius - r * r).max(0.0).sqrt();
        match self.cutter.tip {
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
            Tip::TaperedBall { tip_radius, .. } => {
                let join = tip_radius * self.cos;
                if r <= join {
                    sphere(tip_radius, r)
                } else {
                    tip_radius * (1.0 - self.sin) + (r - join) * self.cos / self.sin
                }
            }
            Tip::Vee { tip_radius, .. } => (r - tip_radius).max(0.0) / self.tan,
            // refused before the simulation starts: the caller sends the pieces of a profile
            Tip::Profile(_) => 0.0,
        }
    }

    /// dh/dr, finite and nondecreasing in `r`.
    pub(super) fn dh(&self, r: f64) -> f64 {
        let edge = self.radius();
        let r = r.clamp(0.0, edge);
        let sphere = |radius: f64, r: f64| {
            let s = (radius * radius - r * r).max(0.0).sqrt();
            if s <= 0.0 {
                MAX_SLOPE
            } else {
                (r / s).min(MAX_SLOPE)
            }
        };
        match self.cutter.tip {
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
            Tip::TaperedBall { tip_radius, .. } => {
                if r <= tip_radius * self.cos {
                    sphere(tip_radius, r)
                } else {
                    self.cos / self.sin
                }
            }
            Tip::Vee { tip_radius, .. } => {
                if r <= tip_radius {
                    0.0
                } else {
                    1.0 / self.tan
                }
            }
            Tip::Profile(_) => 0.0,
        }
    }
}

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        lo + (hi - lo) * (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn segment(&mut self, k: usize, radius: f64) -> Segment {
        let long = [0.05, 1.0, 15.0][k % 3];
        let from = [
            self.next(-3.0, 3.0),
            self.next(-3.0, 3.0),
            self.next(-2.0, 0.0),
        ];
        let mut to = from;
        match k % 5 {
            0 => to[2] -= 1.0,
            1 => to[0] += long,
            2 => (to[0], to[1]) = (from[0] - long, from[1] + self.next(0.0, long)),
            _ => {
                for v in &mut to {
                    *v += self.next(-long, long);
                }
            }
        }
        Segment {
            line: 1,
            rapid: false,
            from,
            to,
            a0: 0.0,
            a1: 0.0,
            radius,
        }
    }
}

fn same(point: Option<(f64, f64)>, zl: f64, zh: f64, what: &str) -> bool {
    match point {
        None => assert_eq!(zl, rows::MISS, "{what}"),
        Some((l, h)) => {
            assert_eq!(
                (l + 0.0).to_bits(),
                (zl + 0.0).to_bits(),
                "{what}: {l} and {zl}"
            );
            assert_eq!(
                (h + 0.0).to_bits(),
                (zh + 0.0).to_bits(),
                "{what}: {h} and {zh}"
            );
        }
    }
    point.is_some()
}

#[test]
fn rows_give_the_heights_of_the_points() {
    let tips = [
        Tip::Flat,
        Tip::Ball,
        Tip::Bull(1.0),
        Tip::TaperedBall {
            tip_radius: 0.8,
            angle: 5.0,
        },
        Tip::Vee {
            tip_radius: 0.1,
            angle: 30.0,
        },
    ];
    let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
    let mut hits = 0;
    for (n, tip) in tips.into_iter().enumerate() {
        let sh = Shape::new(Cutter {
            diameter: 5.0,
            flute: 20.0,
            tip,
        });
        for k in 0..600 {
            let p = Prep::new(&dice.segment(k, sh.radius()));
            let qx: Vec<f64> = (0..21).map(|_| dice.next(-7.0, 7.0)).collect();
            let qy = dice.next(-7.0, 7.0);
            let (mut zl, mut zh, mut d) = (vec![0.0; 21], vec![0.0; 21], vec![0.0; 21]);
            rows::shaped(&p, &sh, &qx, qy, &mut zl, &mut zh);
            rows::dist(&p, &qx, qy, &mut d);
            for (i, x) in qx.iter().enumerate() {
                let what = format!("tip {n}, move {k}, point {i}");
                hits += same(p.shaped_height(*x, qy, &sh), zl[i], zh[i], &what) as usize;
                assert_eq!(p.dist(*x, qy).to_bits(), d[i].to_bits(), "{what}");
            }
            rows::profile(&sh, &d, &mut zl);
            for (r, h) in d.iter().zip(&zl) {
                assert_eq!(sh.h(*r).to_bits(), h.to_bits(), "tip {n}, radius {r}");
            }
            if n == 0 && !p.plunge {
                let x: [f64; SUB] = std::array::from_fn(|i| qx[i]);
                rows::flat(&p, &x, qy, &mut zl, &mut zh);
                for i in 0..SUB {
                    let what = format!("flat, move {k}, point {i}");
                    hits += same(p.height(x[i], qy), zl[i], zh[i], &what) as usize;
                }
            }
        }
    }
    assert!(hits > 5000, "only {hits} points under the cutter");
}

#[test]
fn a_patch_is_bilinear_with_a_bump() {
    let (f, bump) = ([0.3, -1.7, 2.9, 0.11], -0.37);
    let mut out = [0.0; LEAVES];
    rows::patch(&f, bump, &mut out);
    for (k, z) in out.iter().enumerate() {
        let (u, v) = (
            ((k % SUB) as f64 + 0.5) / SUB as f64,
            ((k / SUB) as f64 + 0.5) / SUB as f64,
        );
        let bil = (1.0 - u) * (1.0 - v) * f[0]
            + u * (1.0 - v) * f[1]
            + (1.0 - u) * v * f[2]
            + u * v * f[3];
        let want = bil + bump * 16.0 * u * (1.0 - u) * v * (1.0 - v);
        assert_eq!(z.to_bits(), want.to_bits());
    }
}
