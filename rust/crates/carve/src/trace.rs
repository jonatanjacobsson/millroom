//! Passes along straight (x, y, a) segments: exact heights, adaptive points, runs.
use crate::bins::Bins;
use crate::dropc::Index;
use crate::follow::Way;
use crate::par::pmap;
use crate::tool::Prof;

#[derive(Clone, Copy, Debug)]
pub struct Seg {
    pub p0: [f64; 3],
    pub p1: [f64; 3],
    /// Marks a gap: nothing is cut and the runs on both sides stay apart.
    pub brk: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub a: f64,
    /// Drop-cutter height before the level clamp.
    pub zc: f64,
}

pub struct Env<'a> {
    pub ix: &'a Index,
    pub prof: &'a Prof,
    pub floor: f64,
    pub tol: f64,
    pub threads: usize,
    /// Bins are indexed by (x, a) when true, else by (x, y).
    pub rotary_w: bool,
    /// Rows: the way they follow; y in the bins is then beside it.
    pub way: Option<&'a Way>,
    /// Arc length per degree of A, for spacing only.
    pub arc_per_deg: f64,
}

impl Env<'_> {
    pub fn w(&self, x: f64, y: f64, a: f64) -> f64 {
        if self.rotary_w {
            a
        } else {
            y - self.way.map_or(0.0, |w| w.side(x))
        }
    }

    pub fn zc(&self, x: f64, y: f64, a: f64) -> f64 {
        let h = self.ix.drop(self.prof, x, y, a);
        if h.z.is_finite() {
            h.z.max(self.floor)
        } else {
            self.floor
        }
    }
}

impl Seg {
    pub fn at(&self, t: f64) -> [f64; 3] {
        [
            self.p0[0] + t * (self.p1[0] - self.p0[0]),
            self.p0[1] + t * (self.p1[1] - self.p0[1]),
            self.p0[2] + t * (self.p1[2] - self.p0[2]),
        ]
    }

    pub fn len(&self, arc_per_deg: f64) -> f64 {
        (self.p1[0] - self.p0[0])
            .hypot(self.p1[1] - self.p0[1])
            .hypot((self.p1[2] - self.p0[2]) * arc_per_deg)
    }
}

pub struct Piece {
    pub pts: Vec<Pt>,
    pub starts_seg: bool,
    pub ends_seg: bool,
}

fn eval(env: &Env, seg: &Seg, level: Option<f64>, t: f64) -> Pt {
    let [x, y, a] = seg.at(t);
    let zc = env.zc(x, y, a);
    Pt { x, y, z: level.map_or(zc, |l| l.max(zc)), a, zc }
}

/// Points of one interval of a segment. Every drop is exact; points are only added where the
/// straight move between neighbours would be off by more than `tol` (checked at 1/4, 1/2, 3/4).
fn interval(env: &Env, seg: &Seg, level: Option<f64>, t0: f64, t1: f64, len: f64) -> Vec<Pt> {
    let feat = env.prof.feat.clamp(0.2, 3.5);
    let du = (0.4 * feat / len).clamp(1e-9, 1.0);
    let umin = (0.004 / len).max(1e-12);
    let tol = 0.45 * env.tol;
    let n = (((t1 - t0) / du).ceil() as usize).max(1);
    let grid: Vec<Pt> = (0..=n)
        .map(|i| eval(env, seg, level, t0 + (t1 - t0) * i as f64 / n as f64))
        .collect();
    let tt = |i: usize| t0 + (t1 - t0) * i as f64 / n as f64;
    let mut out = vec![grid[0]];
    let mut stack: Vec<(f64, Pt, f64, Pt)> = Vec::new();
    for i in 0..n {
        stack.push((tt(i), grid[i], tt(i + 1), grid[i + 1]));
        // Depth-first, left half first, so points come out in order.
        while let Some((ta, a, tb, b)) = stack.pop() {
            let mut bad = None;
            if tb - ta > umin {
                for q in [0.5, 0.25, 0.75] {
                    let tq = ta + q * (tb - ta);
                    let p = eval(env, seg, level, tq);
                    if (p.z - (a.z + q * (b.z - a.z))).abs() > tol {
                        bad = Some((tq, p, q));
                        break;
                    }
                }
            }
            match bad {
                None => out.push(b),
                Some((_, p, q)) => {
                    let tm = 0.5 * (ta + tb);
                    let m = if (q - 0.5).abs() < 1e-12 { p } else { eval(env, seg, level, tm) };
                    stack.push((tm, m, tb, b));
                    stack.push((ta, a, tm, m));
                }
            }
        }
    }
    simplify(out, tol, seg, t0, t1)
}

/// Douglas-Peucker on the evaluated points, error measured in z along the parameter.
fn simplify(pts: Vec<Pt>, tol: f64, seg: &Seg, _t0: f64, _t1: f64) -> Vec<Pt> {
    let n = pts.len();
    if n <= 2 {
        return pts;
    }
    // The segment parameter is linear in x, y and a; use the largest axis as the abscissa.
    let key = |p: &Pt| {
        let d = [seg.p1[0] - seg.p0[0], seg.p1[1] - seg.p0[1], (seg.p1[2] - seg.p0[2]) / 360.0];
        let k = (0..3).max_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs())).unwrap_or(0);
        [p.x, p.y, p.a / 360.0][k]
    };
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((i, j)) = stack.pop() {
        if j <= i + 1 {
            continue;
        }
        let (ka, kb) = (key(&pts[i]), key(&pts[j]));
        let span = kb - ka;
        let mut worst = (0.0, i);
        for m in i + 1..j {
            let f = if span.abs() < 1e-15 { 0.5 } else { (key(&pts[m]) - ka) / span };
            let e = (pts[m].z - (pts[i].z + f * (pts[j].z - pts[i].z))).abs();
            if e > worst.0 {
                worst = (e, m);
            }
        }
        if worst.0 > tol {
            keep[worst.1] = true;
            stack.push((i, worst.1));
            stack.push((worst.1, j));
        }
    }
    pts.into_iter().zip(keep).filter(|p| p.1).map(|p| p.0).collect()
}

/// Pieces of every segment inside the bins mask.
pub fn pieces(env: &Env, bins: &Bins, segs: &[Seg], level: Option<f64>) -> Vec<Vec<Piece>> {
    pmap(segs.len(), env.threads, |i| {
        let seg = &segs[i];
        if seg.brk {
            return Vec::new();
        }
        let len = seg.len(env.arc_per_deg).max(1e-9);
        let steps = ((len / 0.2).ceil() as usize).clamp(1, 2_000_000);
        let on = |k: usize| {
            let [x, y, a] = seg.at(k as f64 / steps as f64);
            bins.on(x, env.w(x, y, a))
        };
        let mut out = Vec::new();
        let mut k = 0;
        while k <= steps {
            if !on(k) {
                k += 1;
                continue;
            }
            let s = k;
            while k <= steps && on(k) {
                k += 1;
            }
            let (s, e) = (s.saturating_sub(1), (k).min(steps));
            let (t0, t1) = (s as f64 / steps as f64, e as f64 / steps as f64);
            out.push(Piece {
                pts: interval(env, seg, level, t0, t1, len),
                starts_seg: s == 0,
                ends_seg: e == steps,
            });
        }
        out
    })
}

/// Join pieces that continue from one segment into the next.
pub fn join(all: Vec<Vec<Piece>>) -> Vec<Vec<Pt>> {
    let mut runs: Vec<Vec<Pt>> = Vec::new();
    let mut open = false;
    for seg in all {
        if seg.is_empty() {
            open = false;
        }
        for (i, piece) in seg.into_iter().enumerate() {
            if i == 0 && piece.starts_seg && open {
                let last = runs.last_mut().expect("open run");
                let skip = usize::from(last.last().is_some_and(|l| {
                    (l.x - piece.pts[0].x).abs() < 1e-9 && (l.y - piece.pts[0].y).abs() < 1e-9
                }));
                last.extend(piece.pts.into_iter().skip(skip));
            } else {
                runs.push(piece.pts);
            }
            open = piece.ends_seg;
        }
    }
    runs
}

/// Keep the parts of a run that still cut: where the surface is below the previous level and
/// stock remains above this level. One extra point is kept on each side.
pub fn trim(run: Vec<Pt>, extend: bool, keep: impl Fn(&Pt) -> bool) -> Vec<Vec<Pt>> {
    let flags: Vec<bool> = run.iter().map(&keep).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < run.len() {
        if !flags[i] {
            i += 1;
            continue;
        }
        let s = i;
        while i < run.len() && flags[i] {
            i += 1;
        }
        let (a, b) = if extend { (s.saturating_sub(1), i.min(run.len() - 1)) } else { (s, i - 1) };
        out.push(run[a..=b].to_vec());
    }
    out
}
