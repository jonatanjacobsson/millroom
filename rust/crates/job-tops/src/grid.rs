//! Square grids in the plane, rows of increasing y with x running fastest, and the parts of `scipy.ndimage` the jobs use.
use crate::num::P2;
use std::ops::Range;

#[derive(Clone)]
pub struct Grid<T> {
    /// Cells along each side.
    pub n: usize,
    pub v: Vec<T>,
}

pub type Mask = Grid<bool>;

const THREADS: usize = 6;

/// `np.clip(np.rint(v).astype(int), 0, n - 1)`
pub fn cell(v: f64, n: usize) -> usize {
    (v.round_ties_even().max(0.0) as usize).min(n - 1)
}

impl<T: Copy + Send + Sync> Grid<T> {
    pub fn new(n: usize, v: T) -> Self {
        Grid { n, v: vec![v; n * n] }
    }

    pub fn map<U>(&self, f: impl Fn(T) -> U) -> Grid<U> {
        Grid { n: self.n, v: self.v.iter().map(|v| f(*v)).collect() }
    }

    pub fn with<U: Copy, W>(&self, o: &Grid<U>, f: impl Fn(T, U) -> W) -> Grid<W> {
        Grid { n: self.n, v: self.v.iter().zip(&o.v).map(|(a, b)| f(*a, *b)).collect() }
    }

    /// Place of the cell nearest to a point in grid coordinates.
    pub fn nearest(&self, p: P2) -> usize {
        cell(p[1], self.n) * self.n + cell(p[0], self.n)
    }

    pub fn row(&self, y: usize) -> &[T] {
        &self.v[y * self.n..(y + 1) * self.n]
    }

    /// `grid[mask] = v`
    pub fn put(&mut self, mask: &Mask, v: T) {
        for (z, m) in self.v.iter_mut().zip(&mask.v) {
            if *m {
                *z = v;
            }
        }
    }

    /// Makes a grid from a function that fills row y, with several threads. Each has a buffer of its own that keeps its
    /// room from row to row: musl's allocator lets only one thread in at a time.
    fn rows<U: Copy + Default + Send, B: Default>(&self, fill: impl Fn(usize, &mut [U], &mut B) + Sync) -> Grid<U> {
        let n = self.n;
        let threads = std::thread::available_parallelism().map_or(1, |v| v.get()).min(THREADS);
        let part = n.div_ceil(threads);
        let mut v = vec![U::default(); n * n];
        std::thread::scope(|scope| {
            for (k, rows) in v.chunks_mut(part * n).enumerate() {
                let fill = &fill;
                scope.spawn(move || {
                    let mut buffer = B::default();
                    for (y, row) in rows.chunks_exact_mut(n).enumerate() {
                        fill(k * part + y, row, &mut buffer);
                    }
                });
            }
        });
        Grid { n, v }
    }
}

impl Grid<f64> {
    pub fn max(&self) -> f64 {
        self.v.iter().copied().fold(f64::NEG_INFINITY, f64::max)
    }
}

impl Mask {
    pub fn any(&self) -> bool {
        self.v.contains(&true)
    }

    pub fn not(&self) -> Mask {
        self.map(|v| !v)
    }

    pub fn and(&self, o: &Mask) -> Mask {
        self.with(o, |a, b| a & b)
    }

    pub fn or(&self, o: &Mask) -> Mask {
        self.with(o, |a, b| a | b)
    }

    /// One round of `binary_dilation` (`grow`) or `binary_erosion` with the four neighbours. Outside the grid is false.
    fn step(&self, grow: bool) -> Mask {
        let n = self.n;
        let edge = vec![false; n];
        self.rows(|y, out: &mut [bool], _: &mut ()| {
            let above = if y > 0 { self.row(y - 1) } else { &edge };
            let below = if y + 1 < n { self.row(y + 1) } else { &edge };
            let row = self.row(y);
            for x in 0..n {
                let left = x > 0 && row[x - 1];
                let right = x + 1 < n && row[x + 1];
                out[x] = if grow {
                    row[x] | left | right | above[x] | below[x]
                } else {
                    row[x] & left & right & above[x] & below[x]
                };
            }
        })
    }

    /// `binary_dilation(mask, iterations=times)`
    pub fn dilate(&self, times: usize) -> Mask {
        (0..times).fold(self.clone(), |m, _| m.step(true))
    }

    /// `binary_opening(mask, iterations=times)`
    pub fn open(&self, times: usize) -> Mask {
        (0..times).fold(self.clone(), |m, _| m.step(false)).dilate(times)
    }

    /// Marks with `mark` the cells of `free` that hang together with cell `at`, across the four sides.
    fn flood(&self, at: usize, out: &mut Grid<u32>, mark: u32, stack: &mut Vec<usize>) {
        let n = self.n;
        if !self.v[at] || out.v[at] != 0 {
            return;
        }
        out.v[at] = mark;
        stack.push(at);
        while let Some(at) = stack.pop() {
            let x = at % n;
            let near = [
                (x > 0).then(|| at - 1),
                (x + 1 < n).then_some(at + 1),
                at.checked_sub(n),
                (at + n < n * n).then_some(at + n),
            ];
            for m in near.into_iter().flatten() {
                if self.v[m] && out.v[m] == 0 {
                    out.v[m] = mark;
                    stack.push(m);
                }
            }
        }
    }

    /// `label(mask)`: connected parts numbered from 1.
    pub fn label(&self) -> Grid<u32> {
        let (mut out, mut count, mut stack) = (Grid::new(self.n, 0), 0, vec![]);
        for at in 0..self.v.len() {
            if self.v[at] && out.v[at] == 0 {
                count += 1;
                self.flood(at, &mut out, count, &mut stack);
            }
        }
        out
    }

    /// `binary_fill_holes(mask)`
    pub fn fill_holes(&self) -> Mask {
        let (n, free) = (self.n, self.not());
        let (mut out, mut stack) = (Grid::new(n, 0), vec![]);
        for i in 0..n {
            for at in [i, (n - 1) * n + i, i * n, i * n + n - 1] {
                free.flood(at, &mut out, 1, &mut stack);
            }
        }
        out.map(|v| v == 0)
    }

    /// `f(distance_transform_edt(mask))`: from each true cell to the nearest false one, in cells. The squares are whole
    /// numbers, so the root is the same as scipy's.
    pub fn distance<U: Copy + Default + Send>(&self, f: impl Fn(f64) -> U + Sync) -> Grid<U> {
        let n = self.n;
        if !self.v.contains(&false) {
            // What scipy answers without any false cell: the distance to row -1, column 0.
            return self.rows(|y, out: &mut [U], _: &mut ()| {
                out.iter_mut().enumerate().for_each(|(x, d)| *d = f((((y + 1) * (y + 1) + x * x) as f64).sqrt()));
            });
        }
        // Along the columns first, down and up.
        const FAR: u32 = 1 << 30;
        let mut near = self.map(|v| if v { FAR } else { 0 });
        for y in 1..n {
            let (above, row) = near.v[(y - 1) * n..(y + 1) * n].split_at_mut(n);
            row.iter_mut().zip(above).for_each(|(d, a)| *d = (*d).min(*a + 1));
        }
        for y in (1..n).rev() {
            let (row, below) = near.v[(y - 1) * n..(y + 1) * n].split_at_mut(n);
            row.iter_mut().zip(below).for_each(|(d, b)| *d = (*d).min(*b + 1));
        }
        // Then along each row the lower envelope of the parabolas near[i]^2 + (x - i)^2: from[k] is the lowest from
        // at[k] on.
        self.rows(|y, out: &mut [U], (at, from): &mut (Vec<i64>, Vec<usize>)| {
            let near = near.row(y);
            let height = |i: usize| near[i] as i64 * near[i] as i64;
            at.clear();
            from.clear();
            for i in (0..n).filter(|i| near[*i] < FAR) {
                loop {
                    let (Some(&j), Some(&start)) = (from.last(), at.last()) else {
                        at.push(0);
                        from.push(i);
                        break;
                    };
                    let rise = height(i) + (i * i) as i64 - height(j) - (j * j) as i64;
                    let x = rise.div_euclid(2 * (i - j) as i64) + 1;
                    if x <= start {
                        at.pop();
                        from.pop();
                        continue;
                    }
                    if x < n as i64 {
                        at.push(x);
                        from.push(i);
                    }
                    break;
                }
            }
            let mut k = 0;
            for (x, d) in out.iter_mut().enumerate() {
                while k + 1 < at.len() && at[k + 1] <= x as i64 {
                    k += 1;
                }
                let side = x as i64 - from[k] as i64;
                *d = f(((height(from[k]) + side * side) as f64).sqrt());
            }
        })
    }
}

/// `label(ok)` in one dimension: the stretches of true.
pub fn stretches(ok: &[bool]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    for (i, _) in ok.iter().enumerate().filter(|(_, v)| **v) {
        match out.last_mut() {
            Some(r) if r.end == i => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// `mode="reflect"`: the edge cell is repeated.
fn reflect(i: isize, n: usize) -> usize {
    let (i, n) = (i.rem_euclid(2 * n as isize) as usize, n);
    if i < n { i } else { 2 * n - 1 - i }
}

/// `gaussian_filter(d, 2.5)`. The weights are those of scipy, written out because they depend on the library's `exp`.
/// First the furthest neighbours, the one in the middle last.
pub fn gaussian(d: &Grid<f64>) -> Grid<f64> {
    const FAR: usize = 10;
    const W: [f64; FAR + 1] = [
        5.353335404957566e-05,
        0.00024476655016593526,
        0.0009536577932600396,
        0.00316625537790225,
        0.008958023586943172,
        0.021596896435839737,
        0.04436938128462576,
        0.07767625567014681,
        0.11587935662902278,
        0.14731153365443625,
        0.1595806793272152,
    ];
    let n = d.n;
    let down = d.rows(|y, out: &mut [f64], _: &mut ()| {
        out.iter_mut().zip(d.row(y)).for_each(|(o, v)| *o = v * W[FAR]);
        for (k, w) in W[..FAR].iter().enumerate() {
            let step = (FAR - k) as isize;
            let (a, b) = (d.row(reflect(y as isize - step, n)), d.row(reflect(y as isize + step, n)));
            for ((o, a), b) in out.iter_mut().zip(a).zip(b) {
                *o += (a + b) * w;
            }
        }
    });
    down.rows(|y, out: &mut [f64], wide: &mut Vec<f64>| {
        widen(down.row(y), FAR, wide);
        for (x, o) in out.iter_mut().enumerate() {
            let near = &wide[x..x + 2 * FAR + 1];
            *o = (0..FAR).fold(near[FAR] * W[FAR], |s, k| s + (near[k] + near[2 * FAR - k]) * W[k]);
        }
    })
}

/// Puts a row with `far` more cells at both ends in `out`.
fn widen(row: &[f64], far: usize, out: &mut Vec<f64>) {
    let cell = |i: usize| row[reflect(i as isize - far as isize, row.len())];
    out.clear();
    out.extend((0..far).map(cell));
    out.extend_from_slice(row);
    out.extend((row.len() + far..row.len() + 2 * far).map(cell));
}

/// `maximum_filter` over the cells for which `wide(dy)` is at least the step sideways, rows from -far to far.
fn maximum(d: &Grid<f64>, far: usize, wide: impl Fn(usize) -> usize + Sync) -> Grid<f64> {
    let n = d.n;
    // The highest value of each row within w cells sideways, for the widths that are used.
    let widths: Vec<usize> = (0..=far).map(&wide).collect();
    let mut sorted = widths.clone();
    sorted.sort_unstable();
    sorted.dedup();
    let rows: Vec<Grid<f64>> = sorted
        .iter()
        .map(|w| {
            d.rows(|y, out: &mut [f64], row: &mut Vec<f64>| {
                widen(d.row(y), *w, row);
                out.copy_from_slice(&row[..n]);
                for k in 1..=2 * w {
                    out.iter_mut().zip(&row[k..]).for_each(|(o, v)| *o = o.max(*v));
                }
            })
        })
        .collect();
    let level: Vec<&Grid<f64>> = widths.iter().map(|w| &rows[sorted.partition_point(|s| s < w)]).collect();
    d.rows(|y, out: &mut [f64], _: &mut ()| {
        out.copy_from_slice(level[0].row(y));
        for (dy, level) in level.iter().enumerate().skip(1) {
            for at in [y as isize - dy as isize, y as isize + dy as isize] {
                out.iter_mut().zip(level.row(reflect(at, n))).for_each(|(o, v)| *o = o.max(*v));
            }
        }
    })
}

/// `maximum_filter` over the cells at most `r` cells away.
pub fn maximum_disc(d: &Grid<f64>, r: usize) -> Grid<f64> {
    maximum(d, r, |dy| (r * r - dy * dy).isqrt())
}

/// `minimum_filter(d, size)` and `maximum_filter(d, size)` for an odd size.
pub fn extremes(d: &Grid<f64>, size: usize) -> (Grid<f64>, Grid<f64>) {
    let low = maximum(&d.map(|v| -v), size / 2, |_| size / 2).map(|v| -v);
    (low, maximum(d, size / 2, |_| size / 2))
}

/// Closed lines f = level in grid coordinates (x, y), interpolated between cells.
pub fn contours(f: &Grid<f64>, level: f64) -> Vec<Vec<P2>> {
    const NONE: u32 = u32::MAX;
    // By the corners of a cell at or above the level: the sides a line enters and leaves through. Sides: 0 lower,
    // 1 right, 2 upper, 3 left.
    const TABLE: [&[(usize, usize)]; 16] = [
        &[],
        &[(3, 0)],
        &[(0, 1)],
        &[(3, 1)],
        &[(1, 2)],
        &[(3, 0), (1, 2)],
        &[(0, 2)],
        &[(3, 2)],
        &[(2, 3)],
        &[(2, 0)],
        &[(0, 1), (2, 3)],
        &[(2, 1)],
        &[(1, 3)],
        &[(1, 0)],
        &[(0, 3)],
        &[],
    ];
    let n = f.n;
    let (mut points, mut next): (Vec<P2>, Vec<u32>) = (vec![], vec![]);
    let mut starts: Vec<u32> = vec![];
    // Numbers of the points on the sides already met: along the lower and upper side of this row of cells, and the
    // left and right side of this cell.
    let (mut lower, mut upper) = (vec![NONE; n], vec![NONE; n]);
    for y in 0..n - 1 {
        let (r0, r1) = (f.row(y), f.row(y + 1));
        let mut left = NONE;
        for x in 0..n - 1 {
            let above = |v: f64| usize::from(v >= level);
            let c = above(r0[x]) + above(r0[x + 1]) * 2 + above(r1[x + 1]) * 4 + above(r1[x]) * 8;
            let mut right = NONE;
            for (from, to) in TABLE[c] {
                let mut side = |e: usize| {
                    let (slot, f0, f1) = match e {
                        0 => (&mut lower[x], r0[x], r0[x + 1]),
                        1 => (&mut right, r0[x + 1], r1[x + 1]),
                        2 => (&mut upper[x], r1[x], r1[x + 1]),
                        _ => (&mut left, r0[x], r1[x]),
                    };
                    if *slot == NONE {
                        *slot = points.len() as u32;
                        let t = (level - f0) / (f1 - f0);
                        points.push(match e {
                            0 => [x as f64 + t, y as f64],
                            1 => [(x + 1) as f64, y as f64 + t],
                            2 => [x as f64 + t, (y + 1) as f64],
                            _ => [x as f64, y as f64 + t],
                        });
                        next.push(NONE);
                    }
                    *slot
                };
                let (a, b) = (side(*from), side(*to));
                // The higher side is always on the same hand, so a line leaves each point once.
                assert_eq!(next[a as usize], NONE, "a contour that splits");
                next[a as usize] = b;
                starts.push(a);
            }
            left = right;
        }
        std::mem::swap(&mut lower, &mut upper);
        upper.fill(NONE);
    }
    let mut loops = vec![];
    for start in starts {
        let (mut at, mut line) = (start, vec![]);
        while next[at as usize] != NONE {
            line.push(points[at as usize]);
            at = std::mem::replace(&mut next[at as usize], NONE);
        }
        if !line.is_empty() {
            loops.push(line);
        }
    }
    loops
}
