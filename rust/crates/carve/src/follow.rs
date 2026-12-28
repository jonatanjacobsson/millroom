//! The way of a pass along X: A and the middle of the lanes in Y, as functions of x. A fixed angle is the simple
//! case. On a part that twists, A turns so that one side stays level under the cutter, and where that side is not
//! in the middle Y goes with it: X, Y, Z and A in one move.
use crate::reach::Sample;

const BINS: usize = 360;
/// A turn or a sideways move below this is not worth a way of its own.
const MIN_TURN: f64 = 10.0;
const MIN_SIDE: f64 = 0.5;

#[derive(Clone, Debug)]
pub struct Way {
    pub a0: f64,
    /// (x, turn, side), rising x. Empty for a fixed angle.
    knots: Vec<(f64, f64, f64)>,
}

impl Way {
    pub fn fixed(a0: f64) -> Way {
        Way { a0, knots: Vec::new() }
    }

    pub fn turns(&self) -> bool {
        !self.knots.is_empty()
    }

    /// The same turn from another angle.
    pub fn from(&self, a0: f64) -> Way {
        Way { a0, ..self.clone() }
    }

    fn at(&self, x: f64) -> (f64, f64) {
        let k = &self.knots;
        let (Some(first), Some(last)) = (k.first(), k.last()) else { return (0.0, 0.0) };
        if x <= first.0 {
            return (first.1, first.2);
        }
        if x >= last.0 {
            return (last.1, last.2);
        }
        let i = k.partition_point(|p| p.0 <= x);
        let (p, q) = (k[i - 1], k[i]);
        let t = (x - p.0) / (q.0 - p.0);
        (p.1 + t * (q.1 - p.1), p.2 + t * (q.2 - p.2))
    }

    pub fn a(&self, x: f64) -> f64 {
        if self.turns() { self.a0 + self.at(x).0 } else { self.a0 }
    }

    pub fn side(&self, x: f64) -> f64 {
        self.at(x).1
    }

    /// The x where the way bends, between s0 and s1, in that order.
    pub fn bends(&self, s0: f64, s1: f64) -> Vec<f64> {
        let (lo, hi) = (s0.min(s1), s0.max(s1));
        let mut v: Vec<f64> = self.knots.iter().map(|k| k.0).filter(|x| *x > lo + 1e-6 && *x < hi - 1e-6).collect();
        if s1 < s0 {
            v.reverse();
        }
        v
    }

    /// The same way, with Y in the middle of what it cuts. `spots` are (x, y, area).
    pub fn beside(mut self, spots: &[(f64, f64, f64)]) -> Way {
        if !self.turns() {
            return self;
        }
        let (lo, hi) = spots.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, p| (m.0.min(p.0), m.1.max(p.0)));
        let n = (((hi - lo) / 5.0).ceil() as usize).clamp(1, 400);
        let mut ends = vec![(f64::INFINITY, f64::NEG_INFINITY); n];
        for (x, y, _) in spots {
            let e = &mut ends[(((x - lo) / (hi - lo).max(1e-9) * n as f64) as usize).min(n - 1)];
            *e = (e.0.min(*y), e.1.max(*y));
        }
        let mid: Vec<Option<f64>> = ends.iter().map(|e| (e.0 <= e.1).then_some(0.5 * (e.0 + e.1))).collect();
        let mid = even(&filled(&mid), 4);
        let range = mid.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, v| (m.0.min(*v), m.1.max(*v)));
        if range.1 - range.0 < MIN_SIDE {
            return self;
        }
        let xs: Vec<f64> = (0..n).map(|i| lo + (hi - lo) * (i as f64 + 0.5) / n as f64).collect();
        let sides: Vec<(f64, f64)> = xs.into_iter().zip(mid).collect();
        let turn = Way { a0: 0.0, knots: self.knots.clone() };
        let side = Way { a0: 0.0, knots: sides.iter().map(|p| (p.0, p.1, 0.0)).collect() };
        let mut all: Vec<f64> = turn.knots.iter().map(|k| k.0).chain(thin(&sides, 0.1).into_iter().map(|p| p.0)).collect();
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        self.knots = all.into_iter().map(|x| (x, turn.at(x).0, side.at(x).0)).collect();
        self
    }
}

/// How the part twists along X, or None when it does not: its sides, seen along the axis, turn from one slice to the
/// next. A round section has no sides and says nothing; the turn there goes on from its neighbours.
pub fn twist(samples: &[Sample], step: f64) -> Option<Way> {
    let (lo, hi) = samples.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, s| (m.0.min(s.p[0]), m.1.max(s.p[0])));
    let n = (((hi - lo) / 4.0).ceil() as usize).clamp(1, (samples.len() / 250).clamp(1, 400));
    if n < 6 {
        return None;
    }
    let dx = (hi - lo) / n as f64;
    // Per slice: how much area faces each way.
    let mut faces = vec![vec![0.0; BINS]; n];
    for s in samples {
        let across = s.n[1].hypot(s.n[2]);
        if across > 0.7 {
            let i = (((s.p[0] - lo) / dx) as usize).min(n - 1);
            // The A that turns this normal straight up.
            let a = s.n[1].atan2(s.n[2]).to_degrees().rem_euclid(360.0);
            let f = a - 0.5;
            let (b, t) = (f.floor(), f - f.floor());
            faces[i][(b as i64).rem_euclid(BINS as i64) as usize] += s.w * (1.0 - t);
            faces[i][(b as i64 + 1).rem_euclid(BINS as i64) as usize] += s.w * t;
        }
    }
    let sharp: Vec<Vec<f64>> = faces.iter().map(|f| ring(f)).collect();
    // How far the flattest sides stand out from a round section, 0 when round.
    let clear: Vec<bool> = sharp.iter().map(|f| f.iter().map(|v| v * v).sum::<f64>().sqrt() > 0.08).collect();
    if clear.iter().filter(|c| **c).count() * 3 < n {
        return None;
    }
    let mut turn = vec![0.0; n];
    let rate: Vec<Option<f64>> = (1..n).map(|i| (clear[i - 1] && clear[i]).then(|| shift(&sharp[i - 1], &sharp[i], 0.0, 25.0))).collect();
    let rate = even(&filled(&rate), 2);
    for i in 1..n {
        turn[i] = turn[i - 1] + rate[i - 1];
    }
    // The sum of small steps drifts: hold every slice against all of them together.
    let mut whole = vec![0.0; BINS];
    for _ in 0..3 {
        whole = vec![0.0; BINS];
        for i in (0..n).filter(|i| clear[*i]) {
            for (b, w) in whole.iter_mut().enumerate() {
                *w += read(&sharp[i], b as f64 + turn[i]);
            }
        }
        let off: Vec<Option<f64>> = (0..n).map(|i| clear[i].then(|| shift(&whole, &sharp[i], turn[i], 12.0) - turn[i])).collect();
        for (t, d) in turn.iter_mut().zip(even(&filled(&off), 2)) {
            *t += d;
        }
    }
    let range = turn.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, v| (m.0.min(*v), m.1.max(*v)));
    if range.1 - range.0 < MIN_TURN {
        return None;
    }
    // The angles are tried in steps: put the largest side on one.
    let peak = (0..BINS).max_by(|a, b| whole[*a].total_cmp(&whole[*b]))? as f64 + 0.5;
    let lead = peak - (peak / step).round() * step;
    let line: Vec<(f64, f64)> = (0..n).map(|i| (lo + dx * (i as f64 + 0.5), turn[i] + lead)).collect();
    // Out to the ends, at the rate next to them.
    let (p, q, r, s) = (line[0], line[1], line[n - 2], line[n - 1]);
    let mut out = vec![(lo, p.1 - 0.5 * (q.1 - p.1))];
    out.extend(line);
    out.push((hi, s.1 + 0.5 * (s.1 - r.1)));
    Some(Way { a0: 0.0, knots: thin(&out, 0.25).into_iter().map(|(x, a)| (x, a, 0.0)).collect() })
}

/// Smoothed, without its mean and in proportion to the area.
fn ring(f: &[f64]) -> Vec<f64> {
    let total: f64 = f.iter().sum();
    if total <= 0.0 {
        return vec![0.0; BINS];
    }
    let g: Vec<f64> = (-6..=6).map(|k| (-0.5 * (k as f64 / 2.0).powi(2)).exp()).collect();
    let sum: f64 = g.iter().sum();
    (0..BINS)
        .map(|b| {
            let v: f64 = g.iter().enumerate().map(|(k, w)| w * f[(b + BINS + k - 6) % BINS]).sum();
            v / sum / total - 1.0 / BINS as f64
        })
        .collect()
}

fn read(f: &[f64], at: f64) -> f64 {
    let (b, t) = (at.floor(), at - at.floor());
    let i = (b as i64).rem_euclid(BINS as i64) as usize;
    f[i] * (1.0 - t) + f[(i + 1) % BINS] * t
}

/// The turn from `f` to `g` within `reach` degrees of `guess`.
fn shift(f: &[f64], g: &[f64], guess: f64, reach: f64) -> f64 {
    let fit = |d: f64| f.iter().enumerate().map(|(b, v)| v * read(g, b as f64 + d)).sum::<f64>();
    let n = (reach * 2.0) as i64;
    let score: Vec<f64> = (-n..=n).map(|k| fit(guess + 0.5 * k as f64)).collect();
    let best = (0..score.len()).max_by(|a, b| score[*a].total_cmp(&score[*b])).unwrap_or(n as usize);
    let mut d = best as f64;
    if best > 0 && best + 1 < score.len() {
        let (l, m, r) = (score[best - 1], score[best], score[best + 1]);
        if (l - 2.0 * m + r).abs() > 1e-15 {
            d += (0.5 * (l - r) / (l - 2.0 * m + r)).clamp(-0.5, 0.5);
        }
    }
    guess + 0.5 * (d - n as f64)
}

/// Gaps take the value between their neighbours.
fn filled(v: &[Option<f64>]) -> Vec<f64> {
    let known: Vec<(usize, f64)> = v.iter().enumerate().filter_map(|(i, x)| x.map(|x| (i, x))).collect();
    (0..v.len())
        .map(|i| {
            let k = known.partition_point(|p| p.0 < i);
            match (k.checked_sub(1).map(|k| known[k]), known.get(k)) {
                (_, Some(q)) if q.0 == i => q.1,
                (Some(p), Some(q)) => p.1 + (q.1 - p.1) * (i - p.0) as f64 / (q.0 - p.0) as f64,
                (Some(p), None) => p.1,
                (None, Some(q)) => q.1,
                (None, None) => 0.0,
            }
        })
        .collect()
}

/// The mean over `r` neighbours on both sides, fewer at the ends and as many on each side.
fn even(v: &[f64], r: usize) -> Vec<f64> {
    (0..v.len())
        .map(|i| {
            let r = r.min(i).min(v.len() - 1 - i);
            v[i - r..=i + r].iter().sum::<f64>() / (2 * r + 1) as f64
        })
        .collect()
}

/// Only the points a straight line would miss by more than `tol`.
fn thin(p: &[(f64, f64)], tol: f64) -> Vec<(f64, f64)> {
    let mut keep = vec![false; p.len()];
    let mut stack = vec![(0, p.len() - 1)];
    keep[0] = true;
    keep[p.len() - 1] = true;
    while let Some((i, j)) = stack.pop() {
        let far = (i + 1..j)
            .map(|k| (k, (p[k].1 - p[i].1 - (p[j].1 - p[i].1) * (p[k].0 - p[i].0) / (p[j].0 - p[i].0)).abs()))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((k, _)) = far.filter(|f| f.1 > tol) {
            keep[k] = true;
            stack.extend([(i, k), (k, j)]);
        }
    }
    p.iter().zip(keep).filter(|k| k.1).map(|k| *k.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dropc::rot;

    /// Points on a square bar, half `h`, that turns by `rate` degrees per mm.
    fn bar(h: f64, rate: f64) -> Vec<Sample> {
        let mut out = Vec::new();
        for i in 0..2000 {
            let x = i as f64 * 0.1;
            for side in 0..4 {
                for k in 0..10 {
                    let v = h * ((k as f64 + 0.5) / 5.0 - 1.0);
                    let (s, c) = (-(rate * x + 90.0 * side as f64)).to_radians().sin_cos();
                    out.push(Sample { p: rot([x, v, h], s, c), n: rot([0.0, 0.0, 1.0], s, c), w: 1.0, level: h });
                }
            }
        }
        out
    }

    #[test]
    fn a_twisted_bar_is_followed() {
        for rate in [0.45, -0.3] {
            let samples = bar(10.0, rate);
            let way = twist(&samples, 5.0).expect("it twists");
            let up = |s: &Sample| s.n[1].atan2(s.n[2]).to_degrees() - way.a(s.p[0]);
            for s in samples.iter().step_by(997) {
                // The four sides stay where they are, seen from the way.
                let off = (up(s) - up(&samples[40_000])).rem_euclid(90.0);
                assert!(off.min(90.0 - off) < 0.6, "x {} off {off}", s.p[0]);
            }
        }
    }

    #[test]
    fn a_straight_bar_and_a_round_one_are_not() {
        assert!(twist(&bar(10.0, 0.0), 5.0).is_none());
        let round: Vec<Sample> = (0..40_000)
            .map(|i| {
                let (s, c) = (i as f64 * 137.507_764).to_radians().sin_cos();
                Sample { p: [i as f64 * 0.005, 9.0 * s, 9.0 * c], n: [0.0, s, c], w: 1.0, level: 9.0 }
            })
            .collect();
        assert!(twist(&round, 5.0).is_none());
    }
}
