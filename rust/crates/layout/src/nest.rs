//! Parts laid out on boards. The places are searched on a fine grid that is never smaller than the part, and the
//! finished layout is measured again with the exact outlines.
use crate::place::{expand, moved, n, turned};
use crate::Cutters;
use millroom_cam::flat::*;
use serde_json::{json, Value};

const CELLS: f64 = 1.0e6;

/// Rows of covered cells: (row, from, to), `to` not included.
struct Print {
    runs: Vec<(usize, usize, usize)>,
    w: usize,
    h: usize,
    /// Place of the first cell in the turned part.
    at: P2,
    deg: f64,
    outline: Vec<Shape>,
}

struct Part {
    name: String,
    ops: Vec<Value>,
    prints: Vec<Print>,
    size: f64,
    /// Which one of several alike.
    copy: usize,
}

struct Board {
    name: String,
    stock: [f64; 6],
    free: Vec<u64>,
    words: usize,
    nx: usize,
    ny: usize,
    origin: P2,
    placed: Vec<(usize, usize, P2)>,
}

/// The last covered cell of `[a, b)` in a row.
fn last(row: &[u64], a: usize, b: usize) -> Option<usize> {
    let (wa, wb) = (a / 64, (b - 1) / 64);
    for w in (wa..=wb).rev() {
        let mut v = row[w];
        if w == wb && b % 64 != 0 {
            v &= (1 << (b % 64)) - 1;
        }
        if w == wa {
            v &= !0 << (a % 64);
        }
        if v != 0 {
            return Some(w * 64 + 63 - v.leading_zeros() as usize);
        }
    }
    None
}

impl Board {
    fn cover(&mut self, y: usize, a: usize, b: usize) {
        for x in a..b.min(self.nx) {
            self.free[y * self.words + x / 64] |= 1 << (x % 64);
        }
    }

    /// The lowest place, and the leftmost of those.
    fn find(&self, p: &Print) -> Option<(usize, usize)> {
        if p.w > self.nx || p.h > self.ny {
            return None;
        }
        for y in 0..=self.ny - p.h {
            let mut x = 0;
            'next: while x + p.w <= self.nx {
                for &(r, a, b) in &p.runs {
                    let row = &self.free[(y + r) * self.words..(y + r + 1) * self.words];
                    if let Some(hit) = last(row, x + a, x + b) {
                        x = hit + 1 - a;
                        continue 'next;
                    }
                }
                return Some((x, y));
            }
        }
        None
    }
}

fn print(outline: &[Shape], deg: f64, room: f64, c: f64) -> Print {
    // only the outside: what falls out of a hole is loose and holds nothing
    let grown: Vec<Ring> = offset(outline, room + c * 0.75).into_iter().map(|mut s| s.swap_remove(0)).collect();
    let all: Vec<Shape> = union(grown);
    let b = bounds(&all);
    let (w, h) = ((((b[2] - b[0]) / c).ceil() as usize).max(1), (((b[3] - b[1]) / c).ceil() as usize).max(1));
    let mut runs = vec![];
    for r in 0..h {
        let y = b[1] + (r as f64 + 0.5) * c;
        for s in &all {
            let ring = &s[0];
            let mut cross: Vec<f64> = (0..ring.len())
                .filter_map(|i| {
                    let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
                    ((p[1] <= y) != (q[1] <= y)).then(|| p[0] + (y - p[1]) / (q[1] - p[1]) * (q[0] - p[0]))
                })
                .collect();
            cross.sort_by(f64::total_cmp);
            for k in cross.chunks_exact(2) {
                let (a, e) = (((k[0] - b[0]) / c).floor() as usize, (((k[1] - b[0]) / c).ceil() as usize).min(w));
                if e > a {
                    runs.push((r, a, e));
                }
            }
        }
    }
    // the longest ones first: they are the first to meet something
    runs.sort_by_key(|(_, a, b)| std::cmp::Reverse(b - a));
    Print { runs, w, h, at: [b[0], b[1]], deg, outline: outline.to_vec() }
}

fn six(v: &Value, at: &str) -> Result<[f64; 6], String> {
    millroom_cam::box_of(Some(v)).ok_or(format!("{at} must be six numbers: x0, y0, z0, x1, y1, z1"))
}

pub struct Layout {
    /// Name, stock and operations of every board that is used.
    pub boards: Vec<(String, Value, Vec<Value>)>,
    pub facts: Value,
}

pub fn nest(job: &Value, plan: &Value, cutters: &Cutters) -> Result<Layout, String> {
    let at = "plan";
    let edge = opt(plan, "edge", at)?.unwrap_or(5.0).max(0.0);
    let gap = opt(plan, "gap", at)?.unwrap_or(1.0).max(0.0);
    let boards = match plan.get("boards").and_then(Value::as_array) {
        Some(b) if !b.is_empty() && b.len() <= 50 => b.clone(),
        None if job.get("stock").is_some() => vec![json!({"stock": job["stock"], "count": plan.get("count").cloned().unwrap_or(json!(1))})],
        _ => return Err("plan.boards must be a list of 1 to 50 boards with stock, the ones to use up first".into()),
    };
    let mut rows = vec![];
    for (i, b) in boards.iter().enumerate() {
        let at = format!("plan.boards[{i}]");
        let stock = six(&b["stock"], &at)?;
        let many = b.get("count").map_or(Some(1), Value::as_u64).filter(|n| (1..=50).contains(n)).ok_or(format!("{at}.count must be a whole number from 1 to 50"))?;
        for k in 0..many {
            let name = b["name"].as_str().unwrap_or("board");
            rows.push((if many > 1 { format!("{name} {}", k + 1) } else { name.to_string() }, stock, b.get("blocked").cloned().unwrap_or(json!([]))));
        }
    }
    let thick = rows[0].1[5] - rows[0].1[2];
    if rows.iter().any(|r| (r.1[5] - r.1[2] - thick).abs() > 1e-6) {
        return Err("plan.boards must all have the same thickness".into());
    }
    let most = rows.iter().map(|r| (r.1[3] - r.1[0]) * (r.1[4] - r.1[1])).fold(0.0, f64::max);
    let c = (most / CELLS).sqrt().max(0.5);

    let given = plan.get("parts").and_then(Value::as_array).filter(|p| !p.is_empty()).ok_or("plan.parts must be a list of parts with name, count and operations")?;
    let mut parts = vec![];
    for (i, p) in given.iter().enumerate() {
        let at = format!("plan.parts[{i}]");
        let own = p["operations"].as_array().filter(|o| !o.is_empty()).ok_or(format!("{at}.operations required, with the part's own corner as zero"))?;
        let ops = expand(own, &format!("{at}.operations"))?;
        let name = p["name"].as_str().map_or(format!("part {}", i + 1), String::from);
        let count = p.get("count").map_or(Some(1), Value::as_u64).filter(|n| (1..=500).contains(n)).ok_or(format!("{at}.count must be a whole number from 1 to 500"))?;
        let turns: &[f64] = match p.get("grain").or(plan.get("grain")) {
            // along the board: a part only fits as it is drawn, or half a turn around
            Some(Value::Bool(true)) => &[0.0, 180.0],
            None | Some(Value::Null) | Some(Value::Bool(false)) => &[0.0, 90.0, 180.0, 270.0],
            Some(_) => return Err(format!("{at}.grain must be true (keep the direction it is drawn in) or false")),
        };
        for copy in 1..=count as usize {
            if copy > 1 {
                let first: &Part = parts.last().expect("the one before");
                let prints = first.prints.iter().map(|q| Print { runs: q.runs.clone(), outline: q.outline.clone(), ..*q }).collect();
                let part = Part { name: name.clone(), ops: ops.clone(), prints, size: first.size, copy };
                parts.push(part);
                continue;
            }
            let mut prints: Vec<Print> = vec![];
            for deg in turns {
                let turned: Vec<Value> = ops.iter().enumerate().map(|(k, o)| turned(o, *deg, [0.0, 0.0], &format!("{at}.operations[{k}]"))).collect::<Result<_, _>>()?;
                let own = cutters.taken(&turned, Some(rows[0].1)).map_err(|e| format!("{at}: {e}"))?;
                let mut rings: Vec<Ring> = own.area.into_iter().map(|mut s| s.swap_remove(0)).collect();
                rings.extend(own.dots.iter().map(|d| circle(*d, own.r)));
                if rings.is_empty() {
                    return Err(format!("{at} has nothing that says how large it is"));
                }
                let q = print(&union(rings), *deg, gap / 2.0, c);
                // a part that looks the same half a turn around is tried once
                if !prints.iter().any(|p| (p.w, p.h) == (q.w, q.h) && p.runs == q.runs) {
                    prints.push(q);
                }
            }
            let area = size(&prints[0].outline);
            parts.push(Part { name: name.clone(), ops: ops.clone(), prints, size: area, copy });
        }
        if parts.len() > 1000 {
            return Err("plan.parts gives more than 1000 parts".into());
        }
    }

    let empty = || -> Result<Vec<Board>, String> {
        rows.iter().map(|(name, s, blocked)| {
            // the room beside a part may lie in the edge
            let e = edge - gap / 2.0;
            let origin = [s[0] + e, s[1] + e];
            let (nx, ny) = ((((s[3] - s[0] - 2.0 * e) / c).floor().max(0.0)) as usize, (((s[4] - s[1] - 2.0 * e) / c).floor().max(0.0)) as usize);
            let words = nx.div_ceil(64).max(1);
            let mut b = Board { name: name.clone(), stock: *s, free: vec![0; words * ny], words, nx, ny, origin, placed: vec![] };
            for r in blocked.as_array().into_iter().flatten() {
                let q: Vec<f64> = r.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
                let [x0, y0, x1, y1] = q[..] else { return Err("plan.boards.blocked must be a list of x0, y0, x1, y1".into()) };
                let cell = |v: f64, o: f64, most: usize| (((v - o) / c).max(0.0) as usize).min(most);
                for y in cell(y0, origin[1], ny)..cell(y1 + c, origin[1], ny) {
                    b.cover(y, cell(x0, origin[0], nx), cell(x1 + c, origin[0], nx));
                }
            }
            Ok(b)
        }).collect()
    };
    let orders: [fn(&Part) -> f64; 4] = [|p| p.size, |p| p.prints[0].w.max(p.prints[0].h) as f64, |p| p.prints[0].h as f64, |p| p.prints[0].w as f64];
    let mut best: Option<(Vec<Board>, Vec<usize>, [f64; 3])> = None;
    for order in orders {
        let mut boards = empty()?;
        let mut row: Vec<usize> = (0..parts.len()).collect();
        row.sort_by(|a, b| order(&parts[*b]).total_cmp(&order(&parts[*a])).then(parts[*b].size.total_cmp(&parts[*a].size)));
        let mut left = vec![];
        for i in row {
            let mut done = false;
            for b in &mut boards {
                let found = parts[i].prints.iter().enumerate().filter_map(|(k, p)| b.find(p).map(|(x, y)| ((y + p.h, x + p.w), k, x, y))).min();
                if let Some((_, k, x, y)) = found {
                    let p = &parts[i].prints[k];
                    for &(r, from, to) in &p.runs {
                        b.cover(y + r, x + from, x + to);
                    }
                    b.placed.push((i, k, [b.origin[0] + x as f64 * c - p.at[0], b.origin[1] + y as f64 * c - p.at[1]]));
                    done = true;
                    break;
                }
            }
            if !done {
                left.push(i);
            }
        }
        // all parts, then few boards, then a low pile on the last one
        let used = boards.iter().filter(|b| !b.placed.is_empty()).count() as f64;
        let pile = boards.iter().rev().find(|b| !b.placed.is_empty()).map_or(0.0, |b| b.placed.iter().map(|(i, k, d)| parts[*i].prints[*k].h as f64 * c + d[1]).fold(0.0, f64::max));
        let score = [left.len() as f64, used, pile];
        if best.as_ref().is_none_or(|(_, _, s)| score < *s) {
            best = Some((boards, left, score));
        }
    }
    let (boards, left, _) = best.ok_or("nothing to lay out")?;

    let mut out = vec![];
    let mut facts = vec![];
    for b in &boards {
        if b.placed.is_empty() {
            continue;
        }
        let mut exact: Vec<Vec<Shape>> = vec![];
        let (mut ops, mut rows, mut filled) = (vec![], vec![], 0.0);
        for (i, k, d) in &b.placed {
            let (part, q) = (&parts[*i], &parts[*i].prints[*k]);
            let own: Vec<Shape> = q.outline.iter().map(|s| s.iter().map(|r| r.iter().map(|p| [p[0] + d[0], p[1] + d[1]]).collect()).collect()).collect();
            let room = offset(&own, gap / 2.0 - 1e-3);
            let e = bounds(&own);
            let s = b.stock;
            if exact.iter().any(|o| size(&common(o, &room)) > 1e-3) || e[0] < s[0] + edge - 1e-3 || e[1] < s[1] + edge - 1e-3 || e[2] > s[3] - edge + 1e-3 || e[3] > s[4] - edge + 1e-3 {
                return Err(format!("{} came too close to another part. This is a fault in the layout, not in the job", part.name));
            }
            exact.push(room);
            filled += part.size;
            let label = if part.copy > 1 || parts.iter().any(|p| p.name == part.name && p.copy > 1) { format!("{} {}", part.name, part.copy) } else { part.name.clone() };
            for (j, op) in part.ops.iter().enumerate() {
                let at = format!("{label} operation {}", j + 1);
                let mut op = moved(&turned(op, q.deg, [0.0, 0.0], &at)?, *d, &at)?;
                let name = op["name"].as_str().map_or(label.clone(), |n| format!("{label} {n}"));
                op["name"] = name.chars().take(80).collect::<String>().into();
                ops.push(op);
            }
            rows.push(json!({"part": label, "x": n(d[0]), "y": n(d[1]), "turned": q.deg}));
        }
        let s = b.stock;
        let whole = (s[3] - s[0]) * (s[4] - s[1]);
        facts.push(json!({"board": b.name, "stock": s.map(n), "parts": rows, "used_percent": (filled / whole * 100.0).round(), "offcut": offcut(b, c)}));
        out.push((b.name.clone(), s.map(n).to_vec().into(), ops));
    }
    if out.is_empty() {
        return Err(format!("{} does not fit on any board, not even turned. Take a larger board, or a smaller edge or gap", parts[left[0]].name));
    }
    let mut missing: Vec<String> = vec![];
    for i in &left {
        missing.push(if parts[*i].copy > 1 { format!("{} {}", parts[*i].name, parts[*i].copy) } else { parts[*i].name.clone() });
    }
    let unused: Vec<&str> = boards.iter().filter(|b| b.placed.is_empty()).map(|b| b.name.as_str()).collect();
    Ok(Layout { boards: out, facts: json!({"boards": facts, "do_not_fit": missing, "boards_not_needed": unused}) })
}

/// The largest whole rectangle that is left, for the shelf.
fn offcut(b: &Board, c: f64) -> Value {
    let mut high = vec![0usize; b.nx];
    let mut best = (0usize, [0usize; 4]);
    for y in 0..b.ny {
        for (x, h) in high.iter_mut().enumerate() {
            *h = if b.free[y * b.words + x / 64] >> (x % 64) & 1 == 0 { *h + 1 } else { 0 };
        }
        let mut stack: Vec<usize> = vec![];
        for x in 0..=b.nx {
            let now = if x < b.nx { high[x] } else { 0 };
            while let Some(&top) = stack.last().filter(|t| high[**t] >= now) {
                stack.pop();
                let from = stack.last().map_or(0, |l| l + 1);
                let area = high[top] * (x - from);
                if area > best.0 {
                    best = (area, [from, y + 1 - high[top], x, y + 1]);
                }
            }
            stack.push(x);
        }
    }
    let [x0, y0, x1, y1] = best.1;
    // at the edge of the board the wood goes on to the edge
    let s = b.stock;
    let place = |v: usize, most: usize, o: f64, lo: f64, hi: f64| if v == 0 { lo } else if v == most { hi } else { o + v as f64 * c };
    let r = [place(x0, b.nx, b.origin[0], s[0], s[3]), place(y0, b.ny, b.origin[1], s[1], s[4]), place(x1, b.nx, b.origin[0], s[0], s[3]), place(y1, b.ny, b.origin[1], s[1], s[4])];
    if best.0 == 0 || r[2] - r[0] < 80.0 || r[3] - r[1] < 80.0 {
        return Value::Null;
    }
    json!({"x": n(r[0]), "y": n(r[1]), "width": n((r[2] - r[0]).floor()), "height": n((r[3] - r[1]).floor()), "thickness": n(s[5] - s[2])})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cutters() -> Cutters {
        Cutters { own: Some(json!({"name": "6 mm", "shape": "upcut", "diameter": 6, "flute": 25, "stickout": 35, "shank": 6, "center_cut": true})), named: Default::default() }
    }
    fn part(name: &str, w: f64, h: f64, count: u64) -> Value {
        json!({"name": name, "count": count, "operations": [{"kind": "contour", "x": 0, "y": 0, "width": w, "height": h, "side": "outside", "depth": 12, "stepdown": 3, "clearance": 5, "rpm": 18000, "feed": 1500, "plunge": 300}]})
    }

    #[test]
    fn parts_stay_apart_on_as_few_boards_as_they_need() {
        let plan = json!({"boards": [{"name": "offcut", "stock": [0, 0, -12, 300, 200, 0]}, {"name": "new", "stock": [0, 0, -12, 800, 600, 0], "count": 2}],
                          "parts": [part("side", 280.0, 180.0, 3), part("small", 60.0, 40.0, 10)]});
        let l = nest(&json!({}), &plan, &cutters()).unwrap();
        assert_eq!(l.facts["do_not_fit"], json!([]));
        // 280 + 2 x 6 + 2 x 5 is more than 300: the offcut takes the small ones only
        assert_eq!(l.boards.len(), 2, "{}", l.facts);
        assert_eq!(l.facts["boards_not_needed"], json!(["new 2"]));
        let all: usize = l.facts["boards"].as_array().unwrap().iter().map(|b| b["parts"].as_array().unwrap().len()).sum();
        assert_eq!(all, 13);
        for (_, stock, ops) in &l.boards {
            let s = six(stock, "").unwrap();
            let own: Vec<_> = ops.iter().map(|o| offset(&shapes(o, "").unwrap(), 6.0)).collect();
            for (i, a) in own.iter().enumerate() {
                let b = bounds(a);
                assert!(b[0] >= s[0] + 5.0 - 0.01 && b[1] >= 5.0 - 0.01 && b[2] <= s[3] - 5.0 + 0.01 && b[3] <= s[4] - 5.0 + 0.01, "{b:?}");
                assert!(own[..i].iter().all(|o| size(&common(o, a)) < 1e-6));
            }
        }
        assert!(l.facts["boards"][1]["offcut"]["width"].as_f64().unwrap() > 100.0, "{}", l.facts);
    }

    #[test]
    fn grain_and_what_does_not_fit() {
        let board = json!([{"stock": [0, 0, -12, 500, 150, 0]}]);
        let mut p = part("tall", 100.0, 400.0, 1);
        let free = nest(&json!({}), &json!({"boards": board, "parts": [p.clone()]}), &cutters()).unwrap();
        assert_eq!(free.facts["boards"][0]["parts"][0]["turned"].as_f64().unwrap() % 180.0, 90.0);
        p["grain"] = json!(true);
        assert!(nest(&json!({}), &json!({"boards": board, "parts": [p]}), &cutters()).err().unwrap().contains("does not fit"));
        let many = nest(&json!({}), &json!({"boards": board, "parts": [part("a", 100.0, 100.0, 6)]}), &cutters()).unwrap();
        assert_eq!(many.facts["do_not_fit"].as_array().unwrap().len(), 2);
        // a screw in the way
        let blocked = json!([{"stock": [0, 0, -12, 500, 150, 0], "blocked": [[0, 0, 250, 150]]}]);
        let one = nest(&json!({}), &json!({"boards": blocked, "parts": [part("a", 100.0, 100.0, 1)]}), &cutters()).unwrap();
        assert!(one.facts["boards"][0]["parts"][0]["x"].as_f64().unwrap() >= 256.0);
    }

    #[test]
    fn a_crescent_lies_inside_another() {
        // two L shapes go together in a board that is too small for their boxes side by side
        let l = |k: u64| json!({"name": "L", "count": k, "operations": [{"kind": "contour", "points": [[0, 0], [100, 0], [100, 30], [30, 30], [30, 100], [0, 100]], "depth": 12, "stepdown": 3, "clearance": 5, "rpm": 18000, "feed": 1500, "plunge": 300}]});
        let l = nest(&json!({"stock": [0, 0, -12, 168, 168, 0]}), &json!({"parts": [l(2)]}), &cutters()).unwrap();
        assert_eq!(l.facts["do_not_fit"], json!([]), "{}", l.facts);
    }
}
