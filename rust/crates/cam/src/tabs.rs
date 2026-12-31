//! Cuts that take away holding tabs. The paths are read from the programs of the operations, so whatever an operation
//! does beside its outline counts too, and its own tabs protect the wood where they stand.
use crate::check::{kind, label};
use crate::flat::*;
use crate::ops::Loop;
use crate::post::show;
use millroom_cutters::{cutter, resolve};
use millroom_geom::Cutter;
use serde_json::Value;

/// Grid over a tab, mm.
const STEP: f64 = 0.1;
/// Wood thinner than this on either side of the kerf is not something a tab holds on to, mm. A rule of thumb, half
/// of the 1 mm that `nest` leaves. A thicker strip counts as whole wood, although a long thin one may bend.
const STRIP: f64 = 0.5;
/// A tab must keep this share of its wood. A rule of thumb: the older kinds drop a tab that comes out shorter than 0.6
/// of its width (`line_tabs` in the draft crate), and a nick at one end does not free a part.
const KEEP: f64 = 0.6;
/// The rounding of a program and of its arcs, mm.
const ROUNDING: f64 = 0.01;
/// A place this near to the middle of a tab's path lies on it, mm: chords and arcs stay within half of that.
const ON_LINE: f64 = 0.03;

/// How a finding of this check reads, so that the loop knows it: it belongs to no line of the program.
const OTHER: &str = "that hold the part of";
const OWN: &str = "that it leaves itself";

pub fn is_finding(text: &str) -> bool {
    [OTHER, OWN].iter().any(|t| text.contains(&format!(" tabs {t}")))
}

/// The tabs along one closed path of the cutter.
#[derive(Clone, Debug)]
pub struct Held {
    pub ring: Ring,
    /// Half the width of the cut at the top of the board.
    pub r: f64,
    /// Z of the top of the tabs, of the bottom of the board, and of the deepest cut.
    pub top: f64,
    pub bottom: f64,
    pub floor: f64,
    /// Middle along the ring, and half the length where the cutter is lifted.
    pub at: Vec<(f64, f64)>,
}

/// A program and the tabs it leaves.
pub type Posted = (String, Vec<Held>);

/// A short straight piece of the path.
type Piece = [[f64; 3]; 2];

/// What one operation or an earlier step cuts, and with what.
struct Way {
    pieces: Vec<Piece>,
    c: Cutter,
}

/// What an earlier step of the series cut on this board: its name, its cutter, and feed moves in the coordinates of this job.
pub struct Earlier {
    pub name: String,
    pub c: Cutter,
    pub moves: Vec<[f64; 6]>,
}

/// The parts of a move that go below `top`, in short steps on a slope: the lowest place within the cutter counts.
fn pieces(a: [f64; 3], b: [f64; 3], top: f64) -> Vec<Piece> {
    if a[2].min(b[2]) >= top - 1e-6 {
        return vec![];
    }
    let n = if dist([a[0], a[1]], [b[0], b[1]]) < 1e-9 { 1 } else { ((a[2] - b[2]).abs() / 0.1).ceil().clamp(1.0, 1e4) as usize };
    let on = |i: usize| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * i as f64 / n as f64);
    (0..n).map(|i| [on(i), on(i + 1)]).filter(|s| s[0][2].min(s[1][2]) < top - 1e-6).collect()
}

/// Every move of a program that goes below `top`.
fn path(source: &str, top: f64) -> Vec<Piece> {
    let mut out: Vec<Piece> = vec![];
    let (mut p, mut g, mut drill) = ([0.0, 0.0, 1e3], 0, 0.0);
    let mut add = |a: [f64; 3], b: [f64; 3]| out.extend(pieces(a, b, top));
    for l in source.lines().filter(|l| !l.starts_with('(')) {
        let (mut q, mut c, mut moved) = (p, [p[0], p[1]], false);
        for t in l.split_whitespace().filter(|t| t.is_ascii()) {
            let Ok(n) = t[1..].parse::<f64>() else { continue };
            match &t[..1] {
                "G" if n <= 3.0 || n == 80.0 || n == 81.0 => g = n as u32,
                "X" => (q[0], moved) = (n, true),
                "Y" => (q[1], moved) = (n, true),
                "Z" if g == 81 => (drill, moved) = (n, true),
                "Z" => (q[2], moved) = (n, true),
                "I" => c[0] += n,
                "J" => c[1] += n,
                _ => {}
            }
        }
        if !moved {
            continue;
        }
        match g {
            81 => add(q, [q[0], q[1], drill]),
            2 | 3 => {
                let way = if g == 3 { 1.0 } else { -1.0 };
                let (a, r) = ((p[1] - c[1]).atan2(p[0] - c[0]), dist([p[0], p[1]], c));
                let mut turn = (way * ((q[1] - c[1]).atan2(q[0] - c[0]) - a)).rem_euclid(std::f64::consts::TAU);
                if turn < 1e-9 {
                    turn = std::f64::consts::TAU;
                }
                let n = (turn / (2.0 * (1.0 - (CHORD / r.max(1e-6)).min(0.5)).acos())).ceil().max(1.0);
                let mut last = p;
                for i in 1..=n as usize {
                    let t = i as f64 / n;
                    let (s, k) = (a + way * turn * t).sin_cos();
                    let next = if i as f64 == n { q } else { [c[0] + r * k, c[1] + r * s, p[2] + (q[2] - p[2]) * t] };
                    add(last, next);
                    last = next;
                }
            }
            _ => add(p, q),
        }
        p = q;
    }
    out
}

/// Places over one tab: along the path from one end to the other, and across the cut.
struct Field {
    at: Vec<Vec<P2>>,
    /// The rows that lie in the cut itself.
    cut: std::ops::Range<usize>,
    bottom: f64,
    height: f64,
}

impl Field {
    fn new(l: &Loop, h: &Held, (mid, half): (f64, f64)) -> Field {
        let (a, b) = (mid - half - 0.5, mid + half + 0.5);
        let n = (h.r / STEP).ceil() as usize;
        let mut across: Vec<f64> = (0..=2 * n).map(|k| h.r * (k as f64 / n as f64 - 1.0)).collect();
        across.insert(0, -h.r - STRIP);
        across.push(h.r + STRIP);
        let line = l.piece(a, b);
        let mut at: Vec<Vec<P2>> = vec![];
        let mut last: Option<f64> = None;
        for w in line.windows(2).filter(|w| dist(w[0], w[1]) > 1e-9) {
            let way = (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]);
            let mut column = |p: P2, way: f64| at.push(across.iter().map(|t| [p[0] - t * way.sin(), p[1] + t * way.cos()]).collect());
            // around a corner the places fan out
            if let Some(old) = last {
                let turn = (way - old + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                let k = (turn.abs() * (h.r + STRIP) / STEP).ceil() as usize;
                (1..k).for_each(|i| column(w[0], old + turn * i as f64 / k as f64));
            }
            let k = (dist(w[0], w[1]) / STEP).ceil() as usize;
            (0..=k).map(|i| i as f64 / k as f64).for_each(|t| column([w[0][0] + t * (w[1][0] - w[0][0]), w[0][1] + t * (w[1][1] - w[0][1])], way));
            last = Some(way);
        }
        Field { at, cut: 1..2 * n + 2, bottom: h.bottom, height: h.top - h.bottom }
    }

    /// How much of the height of the tab a path leaves at every place, 0 to 1. None when it does not come near.
    fn left(&self, path: &[Piece], c: &Cutter, not: impl Fn(&Piece) -> bool) -> Option<Vec<Vec<f64>>> {
        let b = self.at.iter().flatten().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let r = c.radius();
        let near: Vec<&Piece> = path
            .iter()
            .filter(|[a, e]| a[0].min(e[0]) < b[2] + r && a[0].max(e[0]) > b[0] - r && a[1].min(e[1]) < b[3] + r && a[1].max(e[1]) > b[1] - r)
            .filter(|s| !not(s))
            .collect();
        if near.is_empty() {
            return None;
        }
        Some(self.at.iter().map(|row| row.iter().map(|p| ((lowest(*p, &near, c) - self.bottom) / self.height).clamp(0.0, 1.0)).collect()).collect())
    }

    /// The least wood that has to break for the two sides to come apart, as a length at the full height of the tab:
    /// the cheapest way for a crack from the cut before the tab to the cut after it.
    fn crack(&self, left: &[Vec<f64>]) -> f64 {
        let (n, m) = (self.at.len(), self.at[0].len());
        let mut best = vec![f64::INFINITY; n * m];
        let mut todo = std::collections::BinaryHeap::new();
        // whole numbers sort; a millionth of a mm is fine enough
        let key = |v: f64| std::cmp::Reverse((v * 1e6) as u64);
        for k in self.cut.clone() {
            best[k] = 0.0;
            todo.push((key(0.0), k));
        }
        while let Some((d, i)) = todo.pop() {
            let (x, y) = (i / m, i % m);
            if d != key(best[i]) {
                continue;
            }
            if x == n - 1 && self.cut.contains(&y) {
                return best[i];
            }
            for (u, v) in (x.saturating_sub(1)..(x + 2).min(n)).flat_map(|u| (y.saturating_sub(1)..(y + 2).min(m)).map(move |v| (u, v))) {
                // the way out to the strip beside the cut costs nothing
                let in_cut = |k: usize| k.clamp(self.cut.start, self.cut.end - 1);
                let to = best[i] + dist(self.at[x][in_cut(y)], self.at[u][in_cut(v)]) * (left[x][y] + left[u][v]) / 2.0;
                if to + 1e-6 < best[u * m + v] {
                    best[u * m + v] = to;
                    todo.push((key(to), u * m + v));
                }
            }
        }
        0.0
    }
}

/// Lowest place of the cutter's surface over a point.
fn lowest(p: P2, path: &[&Piece], c: &Cutter) -> f64 {
    let r = c.radius() - ROUNDING;
    let mut z = f64::INFINITY;
    for [a, b] in path {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0] * d[0] + d[1] * d[1];
        let t = if l > 1e-18 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
        let far = dist(p, [a[0] + t * d[0], a[1] + t * d[1]]);
        if far < r {
            let low = if l > 1e-18 { a[2] + t * (b[2] - a[2]) } else { a[2].min(b[2]) };
            z = z.min(low + c.height(far).unwrap_or(f64::INFINITY));
        }
    }
    z
}

fn both(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter().zip(b).map(|(a, b)| a.iter().zip(b).map(|(a, b)| a.min(*b)).collect()).collect()
}

/// The path of an undisturbed cut along one stretch of the ring.
fn alone(l: &Loop, h: &Held, (mid, half): (f64, f64)) -> Vec<Piece> {
    let run = |a: f64, b: f64, z: f64| l.piece(a, b).windows(2).map(|w| [[w[0][0], w[0][1], z], [w[1][0], w[1][1], z]]).collect::<Vec<Piece>>();
    let more = (h.r + 1.0).min((l.length() / 2.0 - half).max(0.0));
    [run(mid - half - more, mid - half, h.floor), run(mid - half, mid + half, h.top), run(mid + half, mid + half + more, h.floor)].concat()
}

/// What one operation does to the tabs of another.
struct Harm {
    of: usize,
    by: Vec<usize>,
    count: usize,
    /// Share of the worst one, its width and place.
    worst: (f64, f64, P2),
}

/// One sentence for every operation that cuts away tabs of another one, or its own. `post` gives the program of an
/// operation, None when it cannot be posted: that is refused elsewhere. The tabs of earlier steps are not known here.
pub fn findings(ops: &[(String, &Value)], tool: &Value, earlier: &[Earlier], post: &dyn Fn(usize) -> Option<Posted>) -> Vec<String> {
    let Some(c) = resolve(tool).ok().and_then(|t| cutter(&t).ok()) else { return vec![] };
    let mut posted: Vec<Option<Posted>> = ops.iter().enumerate().map(|(i, (_, v))| matches!(kind(v), "contour" | "inlay" | "profile" | "sheet").then(|| post(i)).flatten()).collect();
    // over the board there is no wood: a taller tab is as high as the board
    posted.iter_mut().flatten().flat_map(|p| &mut p.1).for_each(|h| h.top = h.top.min(0.0));
    let Some(top) = posted.iter().flatten().flat_map(|p| &p.1).map(|h| h.top).reduce(f64::max) else { return vec![] };
    for (i, (_, v)) in ops.iter().enumerate() {
        // these state how deep they go
        let shallow = matches!(kind(v), "area" | "surface" | "engrave" | "groove" | "drill" | "keyhole" | "pocket" | "circle" | "rectangle") && num(v, "depth").is_some_and(|d| -d >= top);
        if posted[i].is_none() && !shallow {
            posted[i] = post(i);
        }
    }
    let own = posted.iter().map(|p| Way { pieces: p.as_ref().map_or(vec![], |p| path(&p.0, top)), c });
    let before = earlier.iter().map(|e| Way { pieces: e.moves.iter().flat_map(|m| pieces([m[0], m[1], m[2]], [m[3], m[4], m[5]], top)).collect(), c: e.c });
    // the operations first, then the earlier steps
    let paths: Vec<Way> = own.chain(before).collect();
    let mut harms: Vec<Harm> = vec![];
    for (i, h) in posted.iter().enumerate().flat_map(|(i, p)| p.iter().flat_map(move |p| p.1.iter().map(move |h| (i, h)))) {
        let l = Loop::new(h.ring.clone());
        let mut gone = None;
        for tab in &h.at {
            let f = Field::new(&l, h, *tab);
            // two of the older kinds are compared by their own rules, except two outlines
            let old = |j: usize| ops.get(j).is_some_and(|o| matches!(kind(o.1), "pocket" | "circle" | "rectangle"));
            let mine = matches!(kind(ops[i].1), "profile" | "sheet");
            let line = l.piece(tab.0 - tab.1 - 0.5, tab.0 + tab.1 + 0.5);
            let on = |p: &[f64; 3]| line.windows(2).any(|w| segment_distance([p[0], p[1]], w[0], w[1]) < ON_LINE);
            let mut by: Vec<(usize, Vec<Vec<f64>>)> = vec![];
            for (j, p) in paths.iter().enumerate().filter(|(j, _)| !(mine && old(*j))) {
                // the way over the tab itself is not a cut by something else
                let left = if j == i { f.left(&p.pieces, &c, |s| s.iter().all(on)) } else { f.left(&p.pieces, &p.c, |_| false) };
                by.extend(left.map(|left| (j, left)));
            }
            if by.is_empty() {
                continue;
            }
            let Some(whole) = f.left(&alone(&l, h, *tab), &c, |_| false) else { continue };
            let full = f.crack(&whole);
            if full < 1e-6 {
                continue;
            }
            let share = |list: &[&Vec<Vec<f64>>]| f.crack(&list.iter().fold(whole.clone(), |a, b| both(&a, b))) / full;
            let all = share(&by.iter().map(|b| &b.1).collect::<Vec<_>>());
            if all >= KEEP {
                continue;
            }
            // a tab holds nothing when the piece inside is cut to chips
            if *gone.get_or_insert_with(|| chips(h, &paths)) {
                break;
            }
            let each: Vec<(usize, f64)> = by.iter().map(|(j, b)| (*j, share(&[b]))).collect();
            let mut guilty: Vec<(Vec<usize>, f64)> = each.iter().filter(|e| e.1 < KEEP).map(|e| (vec![e.0], e.1)).collect();
            if guilty.is_empty() {
                guilty.push((each.iter().filter(|e| e.1 < 0.99).map(|e| e.0).collect(), all));
            }
            for (by, left) in guilty {
                let worst = (left, 2.0 * (tab.1 - h.r), l.point(tab.0));
                match harms.iter_mut().find(|x| x.of == i && x.by == by) {
                    Some(x) => {
                        x.count += 1;
                        if left < x.worst.0 {
                            x.worst = worst;
                        }
                    }
                    None => harms.push(Harm { of: i, by, count: 1, worst }),
                }
            }
        }
    }
    let name = |i: usize| ops.get(i).map_or_else(|| earlier[i - ops.len()].name.clone(), |o| label(&o.0, o.1));
    let tabs = |i: usize| posted[i].iter().flat_map(|p| &p.1).map(|h| h.at.len()).sum::<usize>();
    let mut out = vec![];
    for (n, x) in harms.iter().enumerate() {
        let back = |y: &Harm| x.by == [y.of] && y.by == [x.of] && x.of != y.of;
        if harms[..n].iter().any(back) {
            continue; // said already
        }
        let other = harms.iter().find(|y| back(y));
        // of the two sides the worse one is stated
        let (share, width, p) = other.map(|y| y.worst).filter(|w| w.0 < x.worst.0).unwrap_or(x.worst);
        // rounded down: what is stated is there
        let left = format!("{} of {} mm of wood is left at X{} Y{}", show((share * width * 10.0 + 0.05).floor() / 10.0), show((width * 100.0).round() / 100.0), show((p[0] * 10.0).round() / 10.0), show((p[1] * 10.0).round() / 10.0));
        let count = |x: &Harm| format!("{} of the {} tabs", x.count, tabs(x.of));
        if x.by == [x.of] {
            out.push(format!("{} cuts away {} {OWN}, where its path comes back close by: {left} · state another number of tabs or a smaller tab_width, or move the outlines apart", name(x.of), count(x)));
            continue;
        }
        let who = x.by.iter().map(|j| name(*j)).collect::<Vec<_>>().join(" and ");
        let more = other.map_or(String::new(), |y| format!(", and that one {} of this one", count(y)));
        let outlines = x.by.iter().chain([&x.of]).all(|j| ops.get(*j).is_some_and(|o| matches!(kind(o.1), "contour" | "inlay" | "profile" | "sheet")));
        let help = if outlines {
            format!("leave more than two cutter widths ({} mm) between the outlines, or place the tabs elsewhere", show(4.0 * c.radius()))
        } else {
            "move one of them, or place the tabs elsewhere".into()
        };
        out.push(format!("{who} {} away {} {OTHER} {}{more}: {left} · {help}", if x.by.len() > 1 { "together cut" } else { "cuts" }, count(x), name(x.of)));
    }
    out
}

/// Nothing of the piece inside the ring is left at the height of the tabs.
fn chips(h: &Held, paths: &[Way]) -> bool {
    let inner = [vec![h.ring.clone()]];
    let b = bounds(&inner);
    let step = ((b[2] - b[0]) * (b[3] - b[1]) / 1500.0).sqrt().max(0.5);
    let all: Vec<(Vec<&Piece>, &Cutter)> = paths.iter().map(|w| (w.pieces.iter().collect(), &w.c)).collect();
    let (nx, ny) = (((b[2] - b[0]) / step) as usize, ((b[3] - b[1]) / step) as usize);
    let mut places = (0..=nx).flat_map(|i| (0..=ny).map(move |k| [b[0] + (i as f64 + 0.5) * step, b[1] + (k as f64 + 0.5) * step]));
    // on the ring itself there are the tabs
    !places.any(|p| inside(p, &inner) && to_edge(p, &inner) > h.r && all.iter().all(|(w, c)| lowest(p, w, c) >= h.top - 1e-6))
}
