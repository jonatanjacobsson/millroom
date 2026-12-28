//! Reading a model and its trivial repairs, each with a record.
use crate::mesh::{binary_stl, Mesh, Tri};
use crate::np::{self, P3};
use millroom_py::{is_space, os_error, repr_str, sha256, split_lines, value, Kind, PyError, Res};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub type Step<'a> = &'a (dyn Fn(&Path, f64) -> Res<Vec<[P3; 3]>> + Sync);

/// What `except PlanError` catches, apart from every other error.
pub enum Refused {
    Plan(String),
    Other(PyError),
}

impl From<PyError> for Refused {
    fn from(e: PyError) -> Self {
        Refused::Other(e)
    }
}

fn refuse<T>(text: impl Into<String>) -> Result<T, Refused> {
    Err(Refused::Plan(text.into()))
}

/// `float(text)`
pub fn float(text: &str) -> Res<f64> {
    let t = millroom_py::strip(text);
    let digits: Vec<u8> = t.bytes().collect();
    let underscores = digits.iter().enumerate().all(|(i, c)| {
        let digit = |k: Option<usize>| k.and_then(|k| digits.get(k)).is_some_and(u8::is_ascii_digit);
        *c != b'_' || digit(i.checked_sub(1)) && digit(Some(i + 1))
    });
    match t.replace('_', "").parse() {
        Ok(v) if underscores => Ok(v),
        _ => value(format!("could not convert string to float: {}", repr_str(text))),
    }
}

pub fn stl(raw: &[u8]) -> Result<Vec<[P3; 3]>, Refused> {
    if let Some(tri) = binary_stl(raw) {
        return Ok(tri);
    }
    let text: String = raw.iter().filter(|b| b.is_ascii()).map(|b| *b as char).collect();
    if !text.contains("vertex") {
        return refuse("Not an STL file (neither binary nor ASCII)");
    }
    let mut points: Vec<P3> = vec![];
    for line in split_lines(&text) {
        let words: Vec<&str> = line.split(is_space).filter(|w| !w.is_empty()).collect();
        if let ["vertex", x, y, z] = words[..] {
            points.push([float(x)?, float(y)?, float(z)?]);
        }
    }
    if points.is_empty() || !points.len().is_multiple_of(3) {
        return refuse("ASCII STL has a broken vertex list");
    }
    Ok(points.as_chunks::<3>().0.to_vec())
}

pub fn model(path: &Path, step: Step) -> Result<(Vec<[P3; 3]>, &'static str), Refused> {
    if !path.exists() {
        return refuse(format!("{} does not exist", path.display()));
    }
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    let (tri, kind) = match ext.as_str() {
        ".stp" | ".step" => match step(path, 0.05) {
            Ok(tri) => (tri, "step"),
            Err(e) if e.kind == Kind::Value => return refuse(e.msg),
            Err(e) => return Err(e.into()),
        },
        ".stl" => (stl(&std::fs::read(path).map_err(|e| os_error(&e, path))?)?, "stl"),
        _ => return refuse(format!("Unsupported model format {}; give .stl or .step", repr_str(&ext))),
    };
    if !tri.iter().flatten().flatten().all(|v| v.is_finite()) {
        return refuse("Model has non-finite coordinates");
    }
    Ok((tri, kind))
}

fn weld(tri: &[[P3; 3]], tol: f64) -> Mesh {
    let points = tri.as_flattened();
    let row = |(i, p): (usize, &P3)| (p.map(|v| (v / tol).round_ties_even() as i64), i);
    let mut rows: Vec<([i64; 3], usize)> = points.iter().enumerate().map(row).collect();
    rows.sort_unstable();
    let mut m = Mesh { positions: vec![], faces: vec![[0; 3]; tri.len()] };
    for same in rows.chunk_by(|a, b| a.0 == b.0) {
        same.iter().for_each(|(_, i)| m.faces[i / 3][i % 3] = m.positions.len());
        m.positions.push(points[same[0].1]);
    }
    m
}

fn edges([a, b, c]: Tri) -> [[usize; 2]; 3] {
    [[a, b], [b, c], [c, a]]
}

fn sorted([a, b]: [usize; 2]) -> [usize; 2] {
    [a.min(b), a.max(b)]
}

/// How many triangles share each edge.
fn edge_counts(faces: &[Tri]) -> Vec<usize> {
    let mut all: Vec<_> = faces.iter().flat_map(|f| edges(*f)).map(sorted).collect();
    all.sort_unstable();
    all.chunk_by(|a, b| a == b).map(<[_]>::len).collect()
}

/// Fans over the boundary loops of at most `most` edges. Returns the sizes of the closed and of the open loops.
fn fill_small_holes(faces: &mut Vec<Tri>, most: usize) -> (Vec<usize>, Vec<usize>) {
    let mut seen: HashMap<[usize; 2], (usize, usize)> = HashMap::new();
    let mut first = vec![];
    for e in faces.iter().flat_map(|f| edges(*f)) {
        let at = seen.entry(sorted(e)).or_insert((first.len(), 0));
        if at.1 == 0 {
            first.push(e);
        }
        at.1 += 1;
    }
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut starts = vec![];
    for [u, v] in first {
        if seen[&sorted([u, v])].1 == 1 {
            next.entry(u).or_insert_with(|| {
                starts.push(u);
                vec![]
            });
            next.entry(u).or_default().push(v);
        }
    }
    let (mut used, mut filled, mut big) = (HashSet::new(), vec![], vec![]);
    for start in starts {
        if !used.insert(start) {
            continue;
        }
        let (mut ring, mut at) = (vec![start], start);
        let closed = loop {
            let out = next.get(&at).and_then(|n| n.iter().find(|w| **w == start || !used.contains(w)));
            let Some(&w) = out else { break false };
            if w == start {
                break true;
            }
            at = w;
            ring.push(w);
            used.insert(w);
            if ring.len() > 4000 {
                break false;
            }
        };
        if closed && ring.len() <= most {
            // The ring follows the stored edges; the missing faces run the other way round.
            faces.extend(ring.windows(2).skip(1).map(|w| [ring[0], w[1], w[0]]));
            filled.push(ring.len());
        } else {
            big.push(ring.len());
        }
    }
    (filled, big)
}

/// The order in which CPython 3.12 walks a set of small whole numbers added one by one.
fn set_order(items: &[usize]) -> Vec<usize> {
    fn put(table: &mut [Option<usize>], v: usize) {
        let mask = table.len() - 1;
        let (mut i, mut perturb) = (v & mask, v);
        loop {
            let near = if i + 9 <= mask { 9 } else { 0 };
            if let Some(free) = (i..=i + near).find(|k| table[*k].is_none()) {
                table[free] = Some(v);
                return;
            }
            perturb >>= 5;
            i = (i * 5 + 1 + perturb) & mask;
        }
    }
    let mut table = vec![None; 8];
    for (n, v) in items.iter().enumerate() {
        put(&mut table, *v);
        let used = n + 1;
        if used * 5 >= (table.len() - 1) * 3 {
            let least = if used > 50000 { used * 2 } else { used * 4 };
            let mut size = 8;
            while size <= least {
                size *= 2;
            }
            let old = std::mem::replace(&mut table, vec![None; size]);
            old.into_iter().flatten().for_each(|v| put(&mut table, v));
        }
    }
    table.into_iter().flatten().collect()
}

/// `trimesh.repair.fix_winding`: in each connected part every face follows the first one, breadth first.
fn fix_winding(faces: &mut [Tri]) {
    let all: Vec<[usize; 2]> = faces.iter().flat_map(|f| edges(*f)).collect();
    let key = |e: [usize; 2]| [e[0].max(e[1]), e[0].min(e[1])];
    let mut order: Vec<([usize; 2], usize)> = all.iter().enumerate().map(|(i, e)| (key(*e), i)).collect();
    order.sort_unstable();
    let pairs = order.chunk_by(|a, b| a.0 == b.0).filter(|group| group.len() == 2).map(|p| [p[0].1, p[1].1]);
    if pairs.clone().all(|p| all[p[0]][1] == all[p[1]][0]) {
        return;
    }
    let mut near: Vec<Vec<usize>> = vec![vec![]; faces.len()];
    let mut nodes = vec![];
    for p in pairs {
        let [a, b] = sorted([p[0] / 3, p[1] / 3]);
        if a == b {
            continue;
        }
        for (a, b) in [(a, b), (b, a)] {
            if near[a].is_empty() {
                nodes.push(a);
            }
            if !near[a].contains(&b) {
                near[a].push(b);
            }
        }
    }
    let walk = |start: usize, mut visit: Box<dyn FnMut(usize, usize) + '_>| {
        let (mut seen, mut queue, mut at) = (HashSet::from([start]), vec![start], 0);
        while let Some(&parent) = queue.get(at) {
            at += 1;
            for child in &near[parent] {
                if seen.insert(*child) {
                    visit(parent, *child);
                    queue.push(*child);
                }
            }
        }
        queue
    };
    let mut done = vec![false; faces.len()];
    for first in &nodes {
        if done[*first] {
            continue;
        }
        let part = walk(*first, Box::new(|_, _| ()));
        part.iter().for_each(|f| done[*f] = true);
        // networkx starts at the first node of the graph, but for a small part at the first of a set.
        let start = if 2 * part.len() < nodes.len() { set_order(&set_order(&part))[0] } else { *first };
        walk(
            start,
            Box::new(|parent, child| {
                let ours = edges(faces[parent]);
                let shared = edges(faces[child]).into_iter().filter(|e| ours.iter().any(|o| sorted(*o) == sorted(*e)));
                if shared.min_by_key(|e| key(*e)).is_some_and(|e| ours.contains(&e)) {
                    faces[child].reverse();
                }
            }),
        );
    }
}

pub struct Repaired {
    pub mesh: Mesh,
    pub repairs: Vec<Value>,
    pub problems: Vec<Value>,
}

pub fn repair(tri: &[[P3; 3]], diag: f64) -> Repaired {
    let (mut repairs, mut problems) = (vec![], vec![]);
    let tol = (diag * 1e-7).max(1e-9);
    let mut m = weld(tri, tol);
    if m.positions.len() != tri.len() * 3 {
        let count = tri.len() * 3 - m.positions.len();
        repairs.push(json!({"what": "welded duplicate vertices", "count": count, "tolerance_mm": tol}));
    }
    let before = m.faces.len();
    let positions = &m.positions;
    m.faces.retain(|f| {
        let [a, b, c] = f.map(|i| positions[i]);
        let area = np::norm(np::cross(np::sub(b, a), np::sub(c, a))) / 2.0;
        area > diag * diag * 1e-12 && f[0] != f[1] && f[1] != f[2] && f[0] != f[2]
    });
    if m.faces.len() != before {
        repairs.push(json!({"what": "removed degenerate triangles", "count": before - m.faces.len()}));
    }
    let mut rows: Vec<(Tri, usize)> = m
        .faces
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mut f = *f;
            f.sort_unstable();
            (f, i)
        })
        .collect();
    rows.sort_unstable();
    let mut first: Vec<usize> = rows.chunk_by(|a, b| a.0 == b.0).map(|same| same[0].1).collect();
    drop(rows);
    if first.len() != m.faces.len() {
        repairs.push(json!({"what": "removed duplicate triangles", "count": m.faces.len() - first.len()}));
        first.sort_unstable();
        m.faces = first.iter().map(|i| m.faces[*i]).collect();
    }
    let mut used = vec![false; m.positions.len()];
    m.faces.iter().flatten().for_each(|i| used[*i] = true);
    let unused = used.iter().filter(|u| !**u).count();
    if unused > 0 {
        repairs.push(json!({"what": "removed unused vertices", "count": unused}));
        let mut place = vec![0; used.len()];
        let mut kept = vec![];
        for (i, p) in m.positions.iter().enumerate().filter(|(i, _)| used[*i]) {
            place[i] = kept.len();
            kept.push(*p);
        }
        m.positions = kept;
        m.faces.iter_mut().flatten().for_each(|i| *i = place[*i]);
    }
    let mut counts = edge_counts(&m.faces);
    if counts.contains(&1) {
        let (filled, big) = fill_small_holes(&mut m.faces, 16);
        if !filled.is_empty() {
            repairs.push(json!({"what": "closed small holes with a fan", "count": filled.len(), "loop_edges": filled}));
        }
        if !big.is_empty() {
            let text = format!("{} open boundary loop(s) too large to close without inventing surface", big.len());
            problems.push(json!({"kind": "open_mesh", "loops": big.len(), "edges": big, "text": text}));
        }
        counts = edge_counts(&m.faces);
    }
    let shared = counts.iter().filter(|c| **c > 2).count();
    if shared > 0 {
        let text = "edges shared by more than two triangles";
        problems.push(json!({"kind": "non_manifold", "edges": shared, "text": text}));
    }
    if problems.is_empty() {
        let old = m.faces.clone();
        fix_winding(&mut m.faces);
        let changed = old.iter().zip(&m.faces).filter(|(a, b)| a != b).count();
        if changed > 0 {
            repairs.push(json!({"what": "made triangle winding consistent", "count": changed}));
        }
        if m.volume() < 0.0 {
            m.faces.iter_mut().for_each(|f| f.swap(1, 2));
            repairs.push(json!({"what": "flipped inward winding (negative volume)", "count": m.faces.len()}));
        }
        if m.volume() <= 0.0 {
            problems.push(json!({"kind": "no_volume", "text": "the closed surface encloses no volume"}));
        }
    }
    Repaired { mesh: m, repairs, problems }
}

/// Normal of each triangle, and its length before scaling (twice the area).
pub fn normals(m: &Mesh) -> (Vec<P3>, Vec<f64>) {
    m.faces
        .iter()
        .map(|f| {
            let [a, b, c] = m.corners(*f);
            let n = np::cross(np::sub(b, a), np::sub(c, a));
            let long = np::norm(n);
            (n.map(|v| v / long.max(1e-300)), long)
        })
        .unzip()
}

/// A binary STL with normals, written in one step. Returns its SHA-256.
pub fn write_stl(path: &Path, m: &Mesh) -> Res<String> {
    let mut raw = crate::mesh::stl_bytes(m)?;
    for (row, n) in raw[84..].as_chunks_mut::<50>().0.iter_mut().zip(normals(m).0) {
        for k in 0..3 {
            row[4 * k..4 * k + 4].copy_from_slice(&(n[k] as f32).to_le_bytes());
        }
    }
    super::replace(path, &raw)?;
    Ok(sha256(&raw))
}
