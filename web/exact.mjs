// Exact finished part for flat stock cut with a flat endmill at constant Z (2.5D): per depth level the
// union of swept discs (capsules) as a clean 2D outline, extruded and subtracted from the stock block.
// Arcs are tessellated finely (sagitta <= 0.01 mm). Returns null reason when the program is not 2.5D.
// Illustrative; the grid kernel stays the reference and this view is only used when volumes agree.
import { manifold } from "./stock.mjs";
import { FLAT_SHAPES } from "./tool.mjs";

const SAG = 0.01;
const LEVEL = 1e-3;

export function circleSegments(r) {
  const n = Math.ceil(Math.PI / Math.acos(Math.max(0, 1 - SAG / Math.max(r, SAG * 2))));
  return Math.min(256, Math.max(24, Math.ceil(n / 4) * 4));
}

// Decide whether the program is 2.5D with a flat cutter and collect swept shapes per level.
export function planLevels(job, moves) {
  const t = job.tool || {};
  if ([t, ...Object.values(job.tools ?? {})].some((c) => !FLAT_SHAPES.includes(c.shape ?? "straight") || c.tip_radius || (c.tip ?? "flat") !== "flat")) return { reason: "cutter is not a plain flat endmill" };
  const [x0, y0, z0, x1, y1, z1] = job.stock;
  const levels = new Map();
  let count = 0;
  for (const m of moves) {
    if (m.rapid) continue;
    const a = m.from, b = m.to;
    if (!a || !b) continue;
    const lo = Math.min(a[2], b[2]);
    if (lo >= z1 - LEVEL) continue; // above the stock
    const flat = Math.abs(a[2] - b[2]) < LEVEL;
    const vertical = Math.hypot(a[0] - b[0], a[1] - b[1]) < 1e-6;
    if (!flat && !vertical) return { reason: "ramp or 3D move at line " + m.line };
    const diameter = m.diameter > 0 ? m.diameter : t.diameter;
    if (!(diameter > 0)) return { reason: "cutter diameter missing at line " + m.line };
    const z = Math.max(lo, z0 - 1);
    const key = Math.round(z / LEVEL);
    let level = levels.get(key);
    if (!level) levels.set(key, (level = { z, segs: [] }));
    level.segs.push([a[0], a[1], b[0], b[1], diameter / 2]);
    count++;
  }
  return { levels: [...levels.values()].sort((p, q) => p.z - q.z), count, box: { x0, y0, z0, x1, y1, z1 } };
}

// Merge chains of collinear segments so a long pass is one capsule.
function merge(segs) {
  const out = [];
  for (const s of segs) {
    const last = out[out.length - 1];
    if (last && last[4] === s[4] && last[2] === s[0] && last[3] === s[1]) {
      const ax = last[2] - last[0], ay = last[3] - last[1], bx = s[2] - s[0], by = s[3] - s[1];
      const cross = ax * by - ay * bx, dot = ax * bx + ay * by;
      if (Math.abs(cross) < 1e-9 * Math.hypot(ax, ay) * Math.hypot(bx, by) && dot > 0) {
        last[2] = s[2]; last[3] = s[3];
        continue;
      }
    }
    out.push(s.slice());
  }
  return out;
}

export async function exactSolid(job, moves, { expected } = {}) {
  const plan = planLevels(job, moves);
  if (plan.reason) return { ok: false, reason: plan.reason };
  if (!plan.levels.length) return { ok: false, reason: "no cutting moves" };
  const wasm = await manifold();
  const { CrossSection, Manifold } = wasm;
  const { x0, y0, z0, x1, y1, z1 } = plan.box;
  const pieces = [];
  const keep = [];
  const track = (o) => (keep.push(o), o);
  try {
    for (const level of plan.levels) {
      const shapes = [];
      const discs = new Map();
      for (const [ax, ay, bx, by, r] of merge(level.segs)) {
        const n = circleSegments(r);
        const disc = (x, y) => {
          const k = r + "," + x.toFixed(4) + "," + y.toFixed(4);
          if (!discs.has(k)) discs.set(k, track(CrossSection.circle(r, n).translate([x, y])));
          return discs.get(k);
        };
        const len = Math.hypot(bx - ax, by - ay);
        if (len < 1e-6) { shapes.push(disc(ax, ay)); continue; }
        // stadium as hull of both end discs: exact offset of the segment
        shapes.push(track(CrossSection.hull([disc(ax, ay), disc(bx, by)])));
      }
      const region = track(CrossSection.union(shapes)).simplify(1e-4);
      keep.push(region);
      const height = z1 + 1 - level.z;
      pieces.push(track(Manifold.extrude(region, height)).translate([0, 0, level.z]));
    }
    const removed = pieces.length === 1 ? pieces[0] : Manifold.union(pieces);
    const block = Manifold.cube([x1 - x0, y1 - y0, z1 - z0], false).translate([x0, y0, z0]);
    const solid = block.subtract(removed);
    const volume = solid.volume();
    const mesh = solid.getMesh();
    const positions = new Float32Array(mesh.vertProperties.length / mesh.numProp * 3);
    for (let i = 0; i < positions.length / 3; i++) for (let k = 0; k < 3; k++) positions[i * 3 + k] = mesh.vertProperties[i * mesh.numProp + k];
    const indices = Uint32Array.from(mesh.triVerts);
    const genus = solid.genus();
    for (const o of new Set([solid, block, removed, ...pieces, ...keep])) { try { o.delete?.(); } catch {} }
    const initial = (x1 - x0) * (y1 - y0) * (z1 - z0);
    const result = { ok: true, positions, indices, volume, initial, genus, levels: plan.levels.length, segments: plan.count };
    if (expected != null) {
      const tolerance = Math.max(0.01 * initial, 0.02 * Math.abs(initial - expected), 50);
      result.expected = expected;
      result.agrees = Math.abs(volume - expected) <= tolerance;
      result.difference = volume - expected;
    }
    return result;
  } catch (error) {
    return { ok: false, reason: "exact solid failed: " + error.message };
  }
}

// Planar faces: connected triangles with the same normal and plane offset. Used by tests and the status line.
export function faceGroups(positions, indices, eps = 1e-3) {
  const tris = indices.length / 3, parent = Array.from({ length: tris }, (_, i) => i);
  const find = (i) => { while (parent[i] !== i) i = parent[i] = parent[parent[i]]; return i; };
  const info = [];
  for (let t = 0; t < tris; t++) {
    const [a, b, c] = [0, 1, 2].map((k) => indices[t * 3 + k] * 3);
    const u = [0, 1, 2].map((k) => positions[b + k] - positions[a + k]);
    const v = [0, 1, 2].map((k) => positions[c + k] - positions[a + k]);
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    const l = Math.hypot(...n) || 1;
    n = n.map((x) => x / l);
    info.push({ n, d: n[0] * positions[a] + n[1] * positions[a + 1] + n[2] * positions[a + 2] });
  }
  const edges = new Map();
  const q = (i) => [0, 1, 2].map((k) => Math.round(positions[i * 3 + k] * 1e4)).join(",");
  for (let t = 0; t < tris; t++) {
    const vs = [0, 1, 2].map((k) => q(indices[t * 3 + k]));
    for (const [p, r] of [[0, 1], [1, 2], [2, 0]]) {
      const key = vs[p] < vs[r] ? vs[p] + "|" + vs[r] : vs[r] + "|" + vs[p];
      const o = edges.get(key);
      if (o === undefined) edges.set(key, t);
      else {
        const A = info[t], B = info[o];
        if (Math.abs(A.n[0] * B.n[0] + A.n[1] * B.n[1] + A.n[2] * B.n[2] - 1) < eps && Math.abs(A.d - B.d) < eps)
          parent[find(t)] = find(o);
      }
    }
  }
  return new Set(parent.map((_, i) => find(i))).size;
}

// Boundary edges of the surface: 0 means watertight (every edge shared by two triangles).
export function openEdges(positions, indices) {
  const q = (i) => [0, 1, 2].map((k) => Math.round(positions[i * 3 + k] * 1e4)).join(",");
  const count = new Map();
  for (let t = 0; t < indices.length; t += 3) {
    const vs = [0, 1, 2].map((k) => q(indices[t + k]));
    for (const [a, b] of [[0, 1], [1, 2], [2, 0]]) {
      const key = vs[a] < vs[b] ? vs[a] + "|" + vs[b] : vs[b] + "|" + vs[a];
      count.set(key, (count.get(key) || 0) + 1);
    }
  }
  let open = 0;
  for (const n of count.values()) if (n !== 2) open++;
  return open;
}
