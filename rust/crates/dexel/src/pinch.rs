//! Make the stair-step mesh manifold where two sheets of the solid touch.
//!
//! Columns that meet only diagonally leave an edge with four faces (a pinch edge) and a vertex whose
//! faces form several fans. A welded mesh then uses a directed edge twice, which a manifold check
//! rejects. Two passes repair it without changing the solid by more than a few micrometres:
//!
//! 1. A vertex whose faces fall into several fans (joined through the solid wedges around pinch
//!    edges) gets one vertex per fan, each moved `SHIFT` toward the inside of its fan.
//! 2. When the fans of an end point still join into one loop (a pocket ends at the pinch), the
//!    two solid wedges of the pinch edge get different copies of the end point. Where the loop
//!    changes copy across an ordinary edge, a thin bridge triangle closes the gap.
//!
//! Geometry is read from the unclamped grid positions `nom`, whose winding the mesher fixed; the
//! stored positions `pos` are the clamped ones and receive the shift.

use std::collections::HashMap;

/// How far a split vertex moves into its own sheet (mm); far above the 1e-7 weld of the checker.
const SHIFT: f64 = 5e-6;
const NONE: u32 = u32::MAX;

type V3 = [f64; 3];
/// A face on an edge: (face, slot of the edge, runs from the lower to the higher vertex id).
type OnEdge = (u32, u8, bool);
/// The two solid wedges of a pinch edge, each as the faces that bound it.
type Wedges = (Vec<u32>, Vec<u32>);

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Face pairing across edges: `partner[f][slot]` is the face joined to `f` over its edge from
/// corner `slot` to corner `slot + 1`, so that consecutive faces bound one solid wedge.
struct Pairing {
    partner: Vec<[u32; 3]>,
    /// Edges with four or more faces.
    pinch: Vec<(u32, u32)>,
}

fn pair_faces(nom: &[V3], idx: &[u32]) -> Pairing {
    let nf = idx.len() / 3;
    // (face, slot, runs from the lower to the higher vertex id) per undirected edge.
    let mut edges: HashMap<(u32, u32), Vec<OnEdge>> = HashMap::new();
    for f in 0..nf {
        for slot in 0..3 {
            let (a, b) = (idx[3 * f + slot], idx[3 * f + (slot + 1) % 3]);
            edges
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((f as u32, slot as u8, a < b));
        }
    }
    let mut partner = vec![[NONE; 3]; nf];
    let mut pinch = Vec::new();
    for (&(u, v), list) in &edges {
        if list.len() == 2 && list[0].2 != list[1].2 {
            partner[list[0].0 as usize][list[0].1 as usize] = list[1].0;
            partner[list[1].0 as usize][list[1].1 as usize] = list[0].0;
            continue;
        }
        if list.len() < 4 || list.len() % 2 == 1 {
            continue;
        }
        pinch.push((u, v));
        let (pu, pv) = (nom[u as usize], nom[v as usize]);
        let ax = sub(pv, pu);
        let len = dot(ax, ax).sqrt();
        if len == 0.0 {
            continue;
        }
        let a = [ax[0] / len, ax[1] / len, ax[2] / len];
        let pick = if a[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let e1 = cross(a, pick);
        let l1 = dot(e1, e1).sqrt();
        let e1 = [e1[0] / l1, e1[1] / l1, e1[2] / l1];
        let e2 = cross(a, e1);
        // Angle of each face about the edge and the turning direction toward its solid side.
        let info: Vec<(f64, f64)> = list
            .iter()
            .map(|&(f, slot, _)| {
                let c = [
                    idx[3 * f as usize] as usize,
                    idx[3 * f as usize + 1] as usize,
                    idx[3 * f as usize + 2] as usize,
                ];
                let w = nom[c[(slot as usize + 2) % 3]];
                let r0 = sub(w, pu);
                let k = dot(r0, a);
                let r = sub(r0, [a[0] * k, a[1] * k, a[2] * k]);
                let n = cross(sub(nom[c[1]], nom[c[0]]), sub(nom[c[2]], nom[c[0]]));
                let turn = dot(a, cross(r, [-n[0], -n[1], -n[2]]));
                (
                    dot(r, e2).atan2(dot(r, e1)),
                    if turn >= 0.0 { 1.0 } else { -1.0 },
                )
            })
            .collect();
        let tau = std::f64::consts::TAU;
        let next = |i: usize| -> Option<usize> {
            let mut best: Option<(f64, usize)> = None;
            for j in 0..list.len() {
                if j == i || list[j].2 == list[i].2 {
                    continue;
                }
                let d = ((info[j].0 - info[i].0) * info[i].1).rem_euclid(tau);
                let d = if d > tau - 1e-9 { 0.0 } else { d };
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, j));
                }
            }
            best.map(|b| b.1)
        };
        for i in 0..list.len() {
            if let Some(j) = next(i) {
                if next(j) == Some(i) {
                    partner[list[i].0 as usize][list[i].1 as usize] = list[j].0;
                }
            }
        }
    }
    Pairing { partner, pinch }
}

/// Faces at each vertex as (face, slot of the corner).
fn faces_at(nv: usize, idx: &[u32]) -> Vec<Vec<(u32, u8)>> {
    let mut at = vec![Vec::new(); nv];
    for f in 0..idx.len() / 3 {
        for slot in 0..3 {
            at[idx[3 * f + slot] as usize].push((f as u32, slot as u8));
        }
    }
    at
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// A copy of vertex `v` shifted toward the faces `corners` (face, slot) that will use it.
fn add_copy(
    pos: &mut Vec<f64>,
    nom: &mut Vec<V3>,
    idx: &[u32],
    v: u32,
    corners: &[(u32, u8)],
) -> u32 {
    let origin = nom[v as usize];
    let mut d = [0.0; 3];
    for &(f, slot) in corners {
        for o in [1usize, 2] {
            let w = nom[idx[3 * f as usize + (slot as usize + o) % 3] as usize];
            let e = sub(w, origin);
            let l = dot(e, e).sqrt();
            if l > 0.0 {
                for k in 0..3 {
                    d[k] += e[k] / l;
                }
            }
        }
    }
    let l = dot(d, d).sqrt();
    let d = if l > 1e-12 {
        [d[0] / l, d[1] / l, d[2] / l]
    } else {
        [0.0; 3]
    };
    let id = nom.len() as u32;
    nom.push(origin);
    let at = [
        pos[3 * v as usize],
        pos[3 * v as usize + 1],
        pos[3 * v as usize + 2],
    ];
    pos.extend_from_slice(&[
        at[0] + d[0] * SHIFT,
        at[1] + d[1] * SHIFT,
        at[2] + d[2] * SHIFT,
    ]);
    id
}

/// Pass 1: one vertex per fan.
fn split_fans(pos: &mut Vec<f64>, nom: &mut Vec<V3>, idx: &mut [u32]) {
    let pr = pair_faces(nom, idx);
    let nv = nom.len();
    let at = faces_at(nv, idx);
    let mut label: HashMap<u32, usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    for (v, list) in at.iter().enumerate() {
        if list.len() < 2 {
            continue;
        }
        label.clear();
        parent.clear();
        for (i, &(f, _)) in list.iter().enumerate() {
            label.insert(f, i);
            parent.push(i);
        }
        for &(f, slot) in list {
            // The two edges of the face at this vertex: slot (v -> next) and slot - 1 (prev -> v).
            for s in [slot as usize, (slot as usize + 2) % 3] {
                let q = pr.partner[f as usize][s];
                if q != NONE {
                    if let (Some(&a), Some(&b)) = (label.get(&f), label.get(&q)) {
                        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                        parent[ra] = rb;
                    }
                }
            }
        }
        let roots: Vec<usize> = (0..list.len()).map(|i| find(&mut parent, i)).collect();
        let first = roots[0];
        let mut others: Vec<usize> = roots.iter().copied().filter(|r| *r != first).collect();
        others.sort_unstable();
        others.dedup();
        for root in others {
            let members: Vec<(u32, u8)> = list
                .iter()
                .zip(&roots)
                .filter(|(_, r)| **r == root)
                .map(|(c, _)| *c)
                .collect();
            let id = add_copy(pos, nom, idx, v as u32, &members);
            for (f, slot) in members {
                idx[3 * f as usize + slot as usize] = id;
            }
        }
    }
}

/// Pass 2: separate the two solid wedges of every remaining pinch edge.
fn split_edges(pos: &mut Vec<f64>, nom: &mut Vec<V3>, idx: &mut Vec<u32>) {
    let pr = pair_faces(nom, idx);
    if pr.pinch.is_empty() {
        return;
    }
    let nv = nom.len();
    let at = faces_at(nv, idx);
    // Wedge pairs of each pinch edge, as the faces joined over it; the wedge holding the lowest
    // face id takes copy 0 at both ends, so both ends agree.
    let mut wedges: HashMap<u32, Vec<Wedges>> = HashMap::new();
    let mut pinch_edge: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
    for &(u, v) in &pr.pinch {
        pinch_edge.insert((u.min(v), u.max(v)));
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        for &(f, corner) in &at[u as usize] {
            for e in [corner as usize, (corner as usize + 2) % 3] {
                let (a, b) = (idx[3 * f as usize + e], idx[3 * f as usize + (e + 1) % 3]);
                if (a == u && b == v) || (a == v && b == u) {
                    let q = pr.partner[f as usize][e];
                    if q != NONE && f < q {
                        pairs.push((f, q));
                    }
                }
            }
        }
        if pairs.len() != 2 {
            continue;
        }
        let lowest = pairs[0].0.min(pairs[0].1) < pairs[1].0.min(pairs[1].1);
        let (w0, w1) = if lowest {
            (pairs[0], pairs[1])
        } else {
            (pairs[1], pairs[0])
        };
        for end in [u, v] {
            wedges
                .entry(end)
                .or_default()
                .push((vec![w0.0, w0.1], vec![w1.0, w1.1]));
        }
    }
    let mut bridges: Vec<u32> = Vec::new();
    let mut verts: Vec<u32> = wedges.keys().copied().collect();
    verts.sort_unstable();
    for v in verts {
        let list = &at[v as usize];
        let mut color: HashMap<u32, u8> = HashMap::new();
        let mut clash = false;
        for (w0, w1) in &wedges[&v] {
            for (set, c) in [(w0, 0u8), (w1, 1u8)] {
                for &f in set {
                    match color.get(&f) {
                        Some(&o) if o != c => clash = true,
                        _ => {
                            color.insert(f, c);
                        }
                    }
                }
            }
        }
        if clash {
            continue;
        }
        // Spread the colours over the fan through ordinary edges.
        let slot_of: HashMap<u32, u8> = list.iter().map(|&(f, s)| (f, s)).collect();
        let is_pinch = |f: u32, s: usize| {
            let (a, b) = (idx[3 * f as usize + s], idx[3 * f as usize + (s + 1) % 3]);
            pinch_edge.contains(&(a.min(b), a.max(b)))
        };
        let mut queue: Vec<u32> = color.keys().copied().collect();
        queue.sort_unstable();
        let mut qi = 0;
        while qi < queue.len() {
            let f = queue[qi];
            qi += 1;
            let c = color[&f];
            let slot = slot_of[&f] as usize;
            for s in [slot, (slot + 2) % 3] {
                if is_pinch(f, s) {
                    continue;
                }
                let q = pr.partner[f as usize][s];
                if q != NONE && slot_of.contains_key(&q) && !color.contains_key(&q) {
                    color.insert(q, c);
                    queue.push(q);
                }
            }
        }
        let copy1: Vec<(u32, u8)> = list
            .iter()
            .copied()
            .filter(|(f, _)| color.get(f) == Some(&1))
            .collect();
        if copy1.is_empty() {
            continue;
        }
        let id = add_copy(pos, nom, idx, v, &copy1);
        let col = |f: u32| color.get(&f).copied().unwrap_or(0);
        let copy_of = |f: u32| if col(f) == 1 { id } else { v };
        // Bridges over the ordinary edges where the copy changes.
        for &(f, slot) in list {
            let s = slot as usize;
            for e in [s, (s + 2) % 3] {
                if is_pinch(f, e) {
                    continue;
                }
                let q = pr.partner[f as usize][e];
                if q == NONE || f > q || !slot_of.contains_key(&q) || col(f) == col(q) {
                    continue;
                }
                let (a, b) = (idx[3 * f as usize + e], idx[3 * f as usize + (e + 1) % 3]);
                let (x, f_out) = if a == v { (b, true) } else { (a, false) };
                let (vf, vq) = (copy_of(f), copy_of(q));
                // f uses v_f -> x when `f_out`; the bridge must supply the opposite directions.
                if f_out {
                    bridges.extend_from_slice(&[vq, x, vf]);
                } else {
                    bridges.extend_from_slice(&[vf, x, vq]);
                }
            }
        }
        for &(f, slot) in &copy1 {
            idx[3 * f as usize + slot as usize] = id;
        }
    }
    idx.extend_from_slice(&bridges);
}

/// Repair the mesh in place; `pos` and `nom` grow with the split vertices.
pub fn make_manifold(pos: &mut Vec<f64>, nom: &mut Vec<V3>, idx: &mut Vec<u32>) {
    split_fans(pos, nom, idx);
    split_edges(pos, nom, idx);
}
