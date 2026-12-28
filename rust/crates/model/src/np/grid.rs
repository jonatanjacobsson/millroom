//! Three-dimensional grids in C order (the last axis runs fastest), and `scipy.ndimage`.
use std::collections::VecDeque;

pub type Shape = [usize; 3];

#[derive(Clone, Debug, PartialEq)]
pub struct Grid<T> {
    pub shape: Shape,
    pub data: Vec<T>,
}

impl<T: Copy> Grid<T> {
    pub fn new(shape: Shape, v: T) -> Self {
        Grid { shape, data: vec![v; shape[0] * shape[1] * shape[2]] }
    }

    pub fn at(&self, i: usize, j: usize, k: usize) -> usize {
        (i * self.shape[1] + j) * self.shape[2] + k
    }

    pub fn place(&self, n: usize) -> Shape {
        let [_, b, c] = self.shape;
        [n / (b * c), n / c % b, n % c]
    }

    pub fn map<U>(&self, f: impl Fn(T) -> U) -> Grid<U> {
        Grid { shape: self.shape, data: self.data.iter().map(|v| f(*v)).collect() }
    }

    fn strides(&self) -> Shape {
        [self.shape[1] * self.shape[2], self.shape[2], 1]
    }

    /// Calls `f` with every neighbour of cell `n`: the 6 across faces, or all 26.
    fn around(&self, n: usize, full: bool, mut f: impl FnMut(usize)) {
        let at = self.place(n);
        for d in 0..27 {
            let step = [d / 9, d / 3 % 3, d % 3];
            let moved = step.iter().filter(|s| **s != 1).count();
            if moved == 0 || (!full && moved > 1) {
                continue;
            }
            if (0..3).all(|k| (1..=self.shape[k]).contains(&(at[k] + step[k]))) {
                f(self.at(at[0] + step[0] - 1, at[1] + step[1] - 1, at[2] + step[2] - 1));
            }
        }
    }
}

/// `label(mask)`: connected parts numbered from 1 in the order of their first cell, and how many there are.
/// `full` counts cells that touch at a corner as connected (`structure=np.ones((3, 3, 3))`).
pub fn label(mask: &Grid<bool>, full: bool) -> (Grid<u32>, u32) {
    let mut out = Grid::new(mask.shape, 0u32);
    let (mut count, mut queue) = (0, VecDeque::new());
    for n in 0..mask.data.len() {
        if !mask.data[n] || out.data[n] != 0 {
            continue;
        }
        count += 1;
        out.data[n] = count;
        queue.push_back(n);
        while let Some(at) = queue.pop_front() {
            mask.around(at, full, |m| {
                if mask.data[m] && out.data[m] == 0 {
                    out.data[m] = count;
                    queue.push_back(m);
                }
            });
        }
    }
    (out, count)
}

/// `binary_fill_holes(mask)`
pub fn fill_holes(mask: &Grid<bool>) -> Grid<bool> {
    let mut outside = Grid::new(mask.shape, false);
    let mut queue = VecDeque::new();
    for n in 0..mask.data.len() {
        let at = mask.place(n);
        if !mask.data[n] && (0..3).any(|k| at[k] == 0 || at[k] + 1 == mask.shape[k]) {
            outside.data[n] = true;
            queue.push_back(n);
        }
    }
    while let Some(at) = queue.pop_front() {
        mask.around(at, false, |m| {
            if !mask.data[m] && !outside.data[m] {
                outside.data[m] = true;
                queue.push_back(m);
            }
        });
    }
    outside.map(|v| !v)
}

/// `distance_transform_edt(mask, sampling=pitch)`: from each true cell to the nearest false one. Infinite without any.
pub fn distance(mask: &Grid<bool>, pitch: f64) -> Grid<f64> {
    distance_cells(mask).map(|n| if n == u64::MAX { f64::INFINITY } else { (n as f64).sqrt() * pitch })
}

/// The same as an exact squared distance in cells. `u64::MAX` without any false cell.
pub fn distance_cells(mask: &Grid<bool>) -> Grid<u64> {
    let mut out = mask.map(|v| if v { u64::MAX } else { 0 });
    let strides = out.strides();
    let mut line = vec![];
    let (mut at, mut from) = (vec![], vec![]);
    for axis in [2, 1, 0] {
        let (len, stride) = (out.shape[axis], strides[axis]);
        for start in 0..out.data.len() {
            if out.place(start)[axis] != 0 {
                continue;
            }
            line.clear();
            line.extend((0..len).map(|i| out.data[start + i * stride]));
            // The lower envelope of the parabolas line[i] + (x - i)^2, by whole numbers: at[n] is where parabola
            // from[n] becomes the lowest.
            at.clear();
            from.clear();
            for i in 0..len {
                if line[i] == u64::MAX {
                    continue;
                }
                loop {
                    let Some(&j) = from.last() else {
                        at.push(0);
                        from.push(i);
                        break;
                    };
                    let (fi, fj) = ((line[i] + (i * i) as u64) as i64, (line[j] + (j * j) as u64) as i64);
                    // The first x where i is strictly lower than j.
                    let x = (fi - fj).div_euclid(2 * (i - j) as i64) + 1;
                    if x <= at.last().copied().unwrap_or(0) as i64 {
                        at.pop();
                        from.pop();
                        continue;
                    }
                    if x < len as i64 {
                        at.push(x as usize);
                        from.push(i);
                    }
                    break;
                }
            }
            if from.is_empty() {
                continue;
            }
            let mut n = 0;
            for x in 0..len {
                while n + 1 < from.len() && at[n + 1] <= x {
                    n += 1;
                }
                let d = x.abs_diff(from[n]) as u64;
                out.data[start + x * stride] = line[from[n]] + d * d;
            }
        }
    }
    out
}

/// `maximum_filter(grid, size=3)`
pub fn maximum3(grid: &Grid<f64>) -> Grid<f64> {
    let mut out = grid.clone();
    for axis in 0..3 {
        let (last, stride) = (out.shape[axis] - 1, out.strides()[axis]);
        let old = out.clone();
        for n in 0..old.data.len() {
            let i = old.place(n)[axis];
            let below = if i > 0 { old.data[n - stride] } else { f64::NEG_INFINITY };
            let above = if i < last { old.data[n + stride] } else { f64::NEG_INFINITY };
            out.data[n] = old.data[n].max(below).max(above);
        }
    }
    out
}

/// `map_coordinates(grid, at, order=1, mode="constant", cval=outside)` for one place, in cells.
pub fn linear(grid: &Grid<f64>, at: [f64; 3], outside: f64) -> f64 {
    let mut low = [0; 3];
    let mut part = [0.0; 3];
    for k in 0..3 {
        let last = grid.shape[k] as f64 - 1.0;
        if !(0.0..=last).contains(&at[k]) {
            return outside;
        }
        let i = at[k].floor().min((last - 1.0).max(0.0));
        low[k] = i as usize;
        part[k] = at[k] - i;
    }
    let mut s = 0.0;
    for d in 0..8 {
        let step = [d >> 2 & 1, d >> 1 & 1, d & 1];
        let w: f64 = (0..3).map(|k| if step[k] == 1 { part[k] } else { 1.0 - part[k] }).product();
        if w != 0.0 {
            s += w * grid.data[grid.at(low[0] + step[0], low[1] + step[1], low[2] + step[2])];
        }
    }
    s
}
