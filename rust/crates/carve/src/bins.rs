//! Coarse (x, w) raster of where a tool has to work and how much stock is left there.
//! `w` is the rotary angle in degrees (wrapping) or the machine y. It only decides where passes
//! run; the heights of the passes always come from exact drop-cutter.

#[derive(Clone, Debug)]
pub struct Bins {
    pub nx: usize,
    pub nw: usize,
    pub x0: f64,
    pub w0: f64,
    pub dx: f64,
    pub dw: f64,
    pub wrap: bool,
    pub mask: Vec<bool>,
    pub top: Vec<f64>,
}

impl Bins {
    pub fn new(x0: f64, x1: f64, w0: f64, w1: f64, dx: f64, dw: f64, wrap: bool) -> Bins {
        let nx = (((x1 - x0) / dx).ceil() as usize).max(1);
        let nw = (((w1 - w0) / dw).ceil() as usize).max(1);
        Bins {
            nx,
            nw,
            x0,
            w0,
            dx,
            dw,
            wrap,
            mask: vec![false; nx * nw],
            top: vec![f64::NEG_INFINITY; nx * nw],
        }
    }

    fn cell(&self, x: f64, w: f64) -> Option<usize> {
        let i = ((x - self.x0) / self.dx).floor();
        if i < 0.0 || i >= self.nx as f64 {
            return None;
        }
        let mut j = ((w - self.w0) / self.dw).floor();
        if self.wrap {
            j = j.rem_euclid(self.nw as f64);
        } else if j < 0.0 || j >= self.nw as f64 {
            return None;
        }
        Some(i as usize * self.nw + j as usize)
    }

    pub fn half_cell(&self) -> (f64, f64) {
        (0.5 * self.dx, 0.5 * self.dw)
    }

    /// Switch off the cells whose centre satisfies `f(x, w)`.
    pub fn clear_where(&mut self, f: impl Fn(f64, f64) -> bool) {
        for i in 0..self.nx {
            for j in 0..self.nw {
                let (x, w) = (self.x0 + (i as f64 + 0.5) * self.dx, self.w0 + (j as f64 + 0.5) * self.dw);
                if f(x, w) {
                    self.mask[i * self.nw + j] = false;
                }
            }
        }
    }

    pub fn on(&self, x: f64, w: f64) -> bool {
        self.cell(x, w).is_some_and(|c| self.mask[c])
    }

    pub fn top_at(&self, x: f64, w: f64) -> Option<f64> {
        self.cell(x, w).filter(|c| self.mask[*c]).map(|c| self.top[c])
    }

    /// Mark the cells within `rx` in x and `rw` in w of the point, raising the stored top.
    pub fn stamp(&mut self, x: f64, w: f64, rx: f64, rw: f64, top: f64) {
        let nxs = (rx / self.dx).ceil() as i64;
        let nws = ((rw / self.dw).ceil() as i64).min(self.nw as i64);
        let (ci, cj) = (
            ((x - self.x0) / self.dx).floor() as i64,
            ((w - self.w0) / self.dw).floor() as i64,
        );
        for i in ci - nxs..=ci + nxs {
            if i < 0 || i >= self.nx as i64 {
                continue;
            }
            for j in cj - nws..=cj + nws {
                let j = if self.wrap {
                    j.rem_euclid(self.nw as i64)
                } else if j < 0 || j >= self.nw as i64 {
                    continue;
                } else {
                    j
                };
                let c = i as usize * self.nw + j as usize;
                self.mask[c] = true;
                if top > self.top[c] {
                    self.top[c] = top;
                }
            }
        }
    }

    /// x extent of the marked cells.
    pub fn x_range(&self) -> Option<(f64, f64)> {
        let rows: Vec<usize> = (0..self.nx)
            .filter(|i| self.mask[i * self.nw..(i + 1) * self.nw].iter().any(|m| *m))
            .collect();
        Some((
            self.x0 + *rows.first()? as f64 * self.dx,
            self.x0 + (*rows.last()? + 1) as f64 * self.dx,
        ))
    }

    pub fn w_range(&self) -> Option<(f64, f64)> {
        let cols: Vec<usize> = (0..self.nw)
            .filter(|j| (0..self.nx).any(|i| self.mask[i * self.nw + j]))
            .collect();
        Some((
            self.w0 + *cols.first()? as f64 * self.dw,
            self.w0 + (*cols.last()? + 1) as f64 * self.dw,
        ))
    }

    pub fn max_top(&self) -> f64 {
        self.mask
            .iter()
            .zip(&self.top)
            .filter(|(m, _)| **m)
            .map(|(_, t)| *t)
            .fold(f64::NEG_INFINITY, f64::max)
    }
}
