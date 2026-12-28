//! The picture of a bar on the A axis: how far out the wood goes at each place along it and angle round it.
//! Only to recognise a job by, like the rest of `picture`. The hole of a pipe is not drawn.
use crate::picture::{shrink, CUT, FINE, WIDTH, WOOD};
use millroom_geom::{Cutter, Section};
use std::f64::consts::{PI, TAU};

const ALONG: usize = 360;
const ROUND: usize = 540;

pub struct Bar {
    x0: f64,
    cell: f64,
    nx: usize,
    radius: f64,
    out: Vec<f32>,
    own: Vec<bool>,
}

impl Bar {
    pub fn new(s: &[f64; 6], section: &Section) -> Bar {
        let cell = (s[3] - s[0]).max(s[5]) / ALONG as f64;
        let nx = ((s[3] - s[0]) / cell).ceil().max(2.0) as usize;
        let mut out = Vec::with_capacity(nx * ROUND);
        let held = section.held();
        for i in 0..nx {
            let thin = section.tenon.is_some_and(|t| (i as f64 + 0.5) * cell < t[2]);
            let here = if thin { held.unwrap_or(*section) } else { *section };
            // the section counts its angle from Z, this from Y
            out.extend((0..ROUND).map(|j| here.outside(PI / 2.0 - angle(j), s[5]) as f32));
        }
        Bar { x0: s[0], cell, nx, radius: s[5], own: vec![false; out.len()], out }
    }

    /// Moves as X Y Z A from and to.
    pub fn cut(&mut self, tool: &Cutter, moves: &[[f64; 8]], own: bool) {
        let mut last = [f64::NAN; 4];
        for m in moves {
            let turned = (m[7] - m[3]).abs().to_radians() * m[2].abs().max(m[6].abs()).min(self.radius);
            let length = (0..3).map(|k| (m[k + 4] - m[k]).powi(2)).sum::<f64>().sqrt().max(turned);
            // closer than this only repeats itself
            let steps = (length / self.cell.max(tool.radius() / 5.0)).ceil().clamp(1.0, 20_000.0) as usize;
            let from = usize::from(last == m[..4]);
            last = [m[4], m[5], m[6], m[7]];
            for k in from..=steps {
                let t = k as f64 / steps as f64;
                self.stamp(tool, [0, 1, 2, 3].map(|a| m[a] + (m[a + 4] - m[a]) * t), own);
            }
        }
    }

    fn stamp(&mut self, tool: &Cutter, [x, y, z, a]: [f64; 4], own: bool) {
        if z > self.radius {
            return;
        }
        let reach = tool.radius().max(self.cell * 0.5);
        let first = ((x - reach - self.x0) / self.cell - 0.5).ceil().max(0.0) as usize;
        let step = TAU / ROUND as f64;
        for i in first..self.nx {
            let dx = self.x0 + (i as f64 + 0.5) * self.cell - x;
            if dx > reach {
                break;
            }
            let half = (reach * reach - dx * dx).max(0.0).sqrt();
            let (left, right) = (y - half, y + half);
            // the angles the cutter covers, seen from the middle of the bar
            let top = self.radius.max(z + self.cell);
            let turns = [(left, z), (right, z), (left, top), (right, top)].map(|(y, z)| {
                let t = z.atan2(y);
                if t < -PI / 2.0 { t + TAU } else { t }
            });
            let from = turns.iter().copied().fold(f64::INFINITY, f64::min);
            let to = turns.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            for n in (from / step).floor() as i64..=(to / step).ceil() as i64 {
                let (s, c) = (n as f64 * step).sin_cos();
                let (near, far) = match c {
                    c if c > 1e-9 => (left / c, right / c),
                    c if c < -1e-9 => (right / c, left / c),
                    _ if left <= 0.0 && right >= 0.0 => (0.0, f64::INFINITY),
                    _ => continue,
                };
                // over wood that is gone already
                let j = (n as f64 - a.to_radians() / step).round().rem_euclid(ROUND as f64) as usize % ROUND;
                let k = i * ROUND + j;
                if near.max(if s > 1e-9 { z / s } else { 0.0 }) as f32 >= self.out[k] {
                    continue;
                }
                // how far a place on the ray is inside the cutter: it goes up to one peak and down again
                let inside = |r: f64| r * s - z - tool.height(dx.hypot(r * c - y).min(tool.radius())).unwrap_or(0.0);
                let most = far.min(self.out[k] as f64);
                let mut r = near.max(0.0);
                if inside(r) < 0.0 {
                    let middle = if c.abs() > 1e-9 { (y / c).clamp(r, most) } else { most };
                    let tries = [middle, middle + (most - middle) * 0.25, middle + (most - middle) * 0.5, most];
                    let Some(mut hit) = tries.into_iter().find(|r| inside(*r) >= 0.0) else { continue };
                    for _ in 0..14 {
                        let half = (r + hit) / 2.0;
                        if inside(half) < 0.0 { r = half } else { hit = half }
                    }
                    r = hit;
                }
                if (r as f32) < self.out[k] - 0.005 {
                    self.out[k] = r as f32;
                    self.own[k] = own;
                }
            }
        }
    }

    /// Seen like a board: from the front, a little from the right and above, at A 0.
    pub fn draw(&self) -> (Vec<u8>, usize, usize) {
        let (turn_s, turn_c) = 24f64.to_radians().sin_cos();
        let (tilt_s, tilt_c) = 50f64.to_radians().sin_cos();
        let middle = self.nx as f64 * self.cell / 2.0;
        let place = |i: usize, r: f64, j: usize| {
            let (s, c) = angle(j).sin_cos();
            [(i as f64 + 0.5) * self.cell - middle, r * c, r * s]
        };
        // to the right, up and towards the viewer
        let seen = |[x, y, z]: [f64; 3]| {
            let v = y * turn_c - x * turn_s;
            [x * turn_c + y * turn_s, v * tilt_s + z * tilt_c, z * tilt_s - v * tilt_c]
        };
        let mut faces: Vec<([[f64; 3]; 3], [f64; 3])> = Vec::with_capacity(self.out.len() * 2 + ROUND * 2);
        let at = |i: usize, j: usize| place(i, self.out[i * ROUND + j % ROUND] as f64, j);
        for (i, j) in (0..self.nx - 1).flat_map(|i| (0..ROUND).map(move |j| (i, j))) {
            let color = if self.own[i * ROUND + j] { CUT } else { WOOD };
            let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            faces.push(([q[0], q[1], q[2]], color));
            faces.push(([q[0], q[2], q[3]], color));
        }
        for (i, j) in [0, self.nx - 1].into_iter().flat_map(|i| (0..ROUND).map(move |j| (i, j))) {
            faces.push(([place(i, 0.0, j), at(i, j), at(i, j + 1)], WOOD));
        }
        let mut edge = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in faces.iter().flat_map(|f| f.0).map(seen) {
            edge = [edge[0].min(p[0]), edge[1].min(p[1]), edge[2].max(p[0]), edge[3].max(p[1])];
        }
        let big = WIDTH * FINE;
        let pixel = (edge[2] - edge[0]) / big as f64;
        let high = (((edge[3] - edge[1]) / pixel).ceil().max(1.0) as usize).div_ceil(FINE) * FINE;
        let mut image = vec![[0f32; 4]; big * high];
        let mut depth = vec![f64::NEG_INFINITY; big * high];
        for (corners, color) in faces {
            let [a, b, c] = corners.map(seen).map(|p| [(p[0] - edge[0]) / pixel, (edge[3] - p[1]) / pixel, p[2]]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-12 {
                continue;
            }
            let [p, q, r] = corners;
            let (u, v) = ([0, 1, 2].map(|k| q[k] - p[k]), [0, 1, 2].map(|k| r[k] - p[k]));
            let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let size = n.iter().map(|n| n * n).sum::<f64>().sqrt().max(1e-12);
            // the side towards the viewer
            if seen(n)[2] < 0.0 {
                n = n.map(|n| -n);
            }
            let light = 0.42 + 0.68 * ((-0.55 * n[0] - 0.25 * n[1] + 0.80 * n[2]) / size).max(0.0);
            let shade = color.map(|c| (c * light).clamp(0.0, 1.0) as f32);
            let span = |k: usize, most: usize| {
                let (low, top) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
                ((low - 0.5).ceil().max(0.0) as usize, ((top - 0.5).floor() + 1.0).clamp(0.0, most as f64) as usize)
            };
            let ((x0, x1), (y0, y1)) = (span(0, big), span(1, high));
            for (row, col) in (y0..y1).flat_map(|row| (x0..x1).map(move |col| (row, col))) {
                let (x, y) = (col as f64 + 0.5, row as f64 + 0.5);
                let s = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / area;
                let t = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / area;
                if s < -1e-9 || t < -1e-9 || s + t > 1.0 + 1e-9 {
                    continue;
                }
                let near = a[2] + s * (b[2] - a[2]) + t * (c[2] - a[2]);
                let k = row * big + col;
                if near > depth[k] {
                    depth[k] = near;
                    image[k] = [shade[0], shade[1], shade[2], 1.0];
                }
            }
        }
        shrink(&image, high)
    }
}

fn angle(j: usize) -> f64 {
    j as f64 * TAU / ROUND as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use millroom_geom::Tip;

    #[test]
    fn a_flat_is_cut_on_the_side_that_is_up() {
        let mut b = Bar::new(&[0.0, -25.0, -25.0, 100.0, 25.0, 25.0], &Section::default());
        let tool = Cutter { tip: Tip::Flat, diameter: 6.0, flute: 20.0 };
        b.cut(&tool, &[[20.0, 0.0, 20.0, 90.0, 80.0, 0.0, 20.0, 90.0]], true);
        // at A 90 the side that was at the back (Y+) points up
        let k = |deg: usize| 180 * ROUND + deg * ROUND / 360;
        assert!((b.out[k(0)] - 20.0).abs() < 0.01 && b.own[k(0)]);
        assert!([90, 180, 270].iter().all(|d| b.out[k(*d)] == 25.0 && !b.own[k(*d)]));
        // the side of the cutter stands 3 mm out: at 10 degrees the ray is past it
        assert_eq!(b.out[k(10)], 25.0);
        // a pointed cutter beside the middle leaves its point's depth too
        let vee = Cutter { tip: Tip::Vee { tip_radius: 0.0, angle: 30.0 }, diameter: 6.0, flute: 20.0 };
        b.cut(&vee, &[[20.0, 10.0, 15.0, 0.0, 80.0, 10.0, 15.0, 0.0]], true);
        let deep = (0..ROUND).map(|j| b.out[180 * ROUND + j]).fold(f32::INFINITY, f32::min) as f64;
        assert!((deep - 10f64.hypot(15.0)).abs() < 0.3, "{deep}");
        let (pixels, w, h) = b.draw();
        assert!(w == WIDTH && pixels.len() == w * h * 4 && pixels.chunks(4).any(|p| p[3] == 255));
    }
}
