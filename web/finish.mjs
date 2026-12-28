// The finished part, cut in the browser on a finer grid than the one that follows the slider (cutting.mjs).
// It runs in finish.worker.mjs. Millroom shows it; the review and the collision check never use it.
import { EPS, LIVE_NODES, createCutting, envelope } from "./cutting.mjs";

export const FINE_NODES = 1000000; // 0.28 mm between the points on a 250 x 320 board
const BLOCK = 16; // squares on each side of a flat piece that is drawn as one
const WALL = 3; // steeper than 60 degrees is a wall: the square of its tangent

// The program in arrays that go to a worker without being copied: feed moves only, with the cutter of each.
// Null when some cutter cannot be drawn from above.
export function packProgram(moves, cutterOf) {
  const cutters = [], seen = new Map(), feeds = moves.filter((m) => !m.rapid);
  const xyz = new Float64Array(feeds.length * 6), which = new Uint16Array(feeds.length);
  for (let k = 0; k < feeds.length; k++) {
    const m = feeds[k], raw = cutterOf(m), diameter = m.diameter ?? null;
    let byDiameter = seen.get(raw);
    if (!byDiameter) seen.set(raw, (byDiameter = new Map()));
    if (!byDiameter.has(diameter)) {
      if (!envelope(raw, diameter)) return null;
      byDiameter.set(diameter, cutters.length);
      cutters.push({ raw: JSON.parse(JSON.stringify(raw ?? {})), diameter });
    }
    which[k] = byDiameter.get(diameter);
    xyz.set(m.from, k * 6);
    xyz.set(m.to, k * 6 + 3);
  }
  return { xyz, which, cutters };
}
function unpack({ xyz, which, cutters }) {
  const moves = Array.from(which, (n, k) => ({
    rapid: false, tool: n, diameter: cutters[n].diameter,
    from: [xyz[k * 6], xyz[k * 6 + 1], xyz[k * 6 + 2]], to: [xyz[k * 6 + 3], xyz[k * 6 + 4], xyz[k * 6 + 5]],
  }));
  return { moves, cutterOf: (m) => cutters[m.tool].raw };
}
// What the server says that earlier steps cut: [{ tool, paths }], each path a row of x, y, z, x, y, z, …
function earlierProgram(cuts) {
  const moves = [];
  cuts.forEach(({ paths }, tool) => {
    for (const p of paths) for (let i = 3; i < p.length; i += 3) moves.push({ rapid: false, tool, from: p.slice(i - 3, i), to: p.slice(i, i + 3) });
  });
  return { moves, cutterOf: (m) => cuts[m.tool].tool };
}
// The board after a program: { nx, ny, cell, top, under, volume() }. Null when a cutter cannot be drawn from above.
function cutBoard(stock, { moves, cutterOf }, maxNodes, start = null) {
  const c = createCutting({ stock, moves, cutterOf, start, maxNodes, picture: false });
  c?.seek(moves.length);
  return c;
}

// The board after the earlier steps, on the grid that follows the slider.
export function boardBefore({ stock, earlier }) {
  const c = cutBoard(stock, earlierProgram(earlier), LIVE_NODES);
  return c && { top: c.top, under: c.under };
}
export function finishPart({ stock, program, earlier = [], maxNodes = FINE_NODES }) {
  const before = earlier.length ? cutBoard(stock, earlierProgram(earlier), maxNodes) : null;
  if (earlier.length && !before) return null;
  const c = cutBoard(stock, unpack(program), maxNodes, before);
  if (!c) return null;
  const full = (stock[3] - stock[0]) * (stock[4] - stock[1]) * (stock[5] - stock[2]);
  return { ...boardMesh(stock, c), cell: c.cell, initialVolume: before ? before.volume() : full, remainingVolume: c.volume() };
}

// A closed surface around the board. Flat pieces of BLOCK x BLOCK squares become a few triangles. Where such a
// piece meets another kind it keeps every point along the edge, so that no gaps can show.
// Each point has the direction of the surface around it, for the light. Walls have points of their own: the edge
// between a wall and a floor stays sharp. Left to the graphics chip, slopes seen from the side get dark dots.
export function boardMesh([x0, y0, z0, x1, y1], { nx, ny, top, under }) {
  const n = nx * ny, dx = (x1 - x0) / (nx - 1), dy = (y1 - y0) / (ny - 1);
  const bx = Math.floor((nx - 1) / BLOCK), by = Math.floor((ny - 1) / BLOCK);
  const place = new Int32Array(n * 4).fill(-1); // upper and under side, then the same for walls
  let positions = new Float32Array(1 << 16), normals = new Float32Array(1 << 16), indices = new Uint32Array(1 << 16), points = 0, used = 0;
  const grown = (old, need) => {
    if (old.length >= need) return old;
    const more = new old.constructor(Math.max(need, old.length * 2));
    more.set(old);
    return more;
  };
  const height = (v) => (v < n ? top[v] : under[v - n]);
  const point = (v, slot) => { // v below n is on the upper side, the rest on the under side
    if (place[slot] >= 0) return place[slot];
    const at = v % n, i = at % nx;
    positions = grown(positions, points * 3 + 3);
    normals = grown(normals, points * 3 + 3);
    positions[points * 3] = x0 + i * dx;
    positions[points * 3 + 1] = y0 + ((at - i) / nx) * dy;
    positions[points * 3 + 2] = height(v);
    return (place[slot] = points++);
  };
  const triangle = (a, b, c) => {
    const ia = (a % n) % nx, ja = ((a % n) - ia) / nx, ib = (b % n) % nx, jb = ((b % n) - ib) / nx, ic = (c % n) % nx, jc = ((c % n) - ic) / nx;
    const ux = (ib - ia) * dx, uy = (jb - ja) * dy, uz = height(b) - height(a), vx = (ic - ia) * dx, vy = (jc - ja) * dy, vz = height(c) - height(a);
    const kx = uy * vz - uz * vy, ky = uz * vx - ux * vz, kz = ux * vy - uy * vx;
    if (kx * kx + ky * ky + kz * kz < 1e-18) return; // no wood between the two sides
    const own = kz * kz * WALL < kx * kx + ky * ky ? 2 * n : 0;
    const p = point(a, a + own), q = point(b, b + own), r = point(c, c + own);
    for (const at of [p, q, r]) {
      normals[at * 3] += kx;
      normals[at * 3 + 1] += ky;
      normals[at * 3 + 2] += kz;
    }
    indices = grown(indices, used + 3);
    indices[used++] = p; indices[used++] = q; indices[used++] = r;
  };
  const gone = (v) => top[v] <= under[v] + EPS;
  // `up` is false for the under side, which is seen from below
  const face = (up, a, b, c) => (up ? triangle(a, b, c) : triangle(n + a, n + c, n + b));

  // 0: draw every square, 1: flat wood, 2: a hole
  const kinds = [top, under].map((z) => {
    const kind = new Uint8Array(bx * by);
    for (let q = 0; q < by; q++) for (let p = 0; p < bx; p++) {
      const first = q * BLOCK * nx + p * BLOCK, hole = gone(first), level = z[first];
      let same = true;
      for (let j = 0; same && j <= BLOCK; j++) for (let v = first + j * nx, end = v + BLOCK; v <= end; v++)
        if (hole ? !gone(v) : z[v] !== level || gone(v)) { same = false; break; }
      if (same) kind[q * bx + p] = hole ? 2 : 1;
    }
    return kind;
  });
  for (const up of [true, false]) {
    const kind = kinds[up ? 0 : 1];
    const whole = (p, q) => p >= 0 && q >= 0 && p < bx && q < by && kind[q * bx + p] === 1;
    for (let q = 0; q < by; q++) for (let p = 0; p < bx; p++) {
      if (kind[q * bx + p] !== 1) continue;
      const a = q * BLOCK * nx + p * BLOCK, corners = [a, a + BLOCK, a + BLOCK * nx + BLOCK, a + BLOCK * nx];
      const plain = [whole(p, q - 1), whole(p + 1, q), whole(p, q + 1), whole(p - 1, q)], step = [1, nx, -1, -nx];
      if (plain.every(Boolean)) {
        face(up, corners[0], corners[1], corners[2]);
        face(up, corners[0], corners[2], corners[3]);
        continue;
      }
      const middle = a + (BLOCK / 2) * (nx + 1);
      for (let e = 0; e < 4; e++) {
        if (plain[e]) face(up, middle, corners[e], corners[(e + 1) % 4]);
        else for (let k = 0; k < BLOCK; k++) face(up, middle, corners[e] + k * step[e], corners[e] + (k + 1) * step[e]);
      }
    }
    for (let j = 0; j < ny - 1; j++) for (let i = 0; i < nx - 1; i++) {
      const p = Math.floor(i / BLOCK), q = Math.floor(j / BLOCK);
      if (p < bx && q < by && kind[q * bx + p]) { i = p * BLOCK + BLOCK - 1; continue; }
      const a = j * nx + i, b = a + 1, c = a + nx, d = c + 1, ga = gone(a), gd = gone(d);
      if (!(ga && gd && gone(b))) face(up, a, b, d);
      if (!(ga && gd && gone(c))) face(up, a, d, c);
    }
  }
  const wall = (a, b) => {
    if (gone(a) && gone(b)) return;
    triangle(n + a, n + b, b);
    triangle(n + a, b, a);
  };
  for (let i = 0; i < nx - 1; i++) { wall(i, i + 1); wall((ny - 1) * nx + i + 1, (ny - 1) * nx + i); }
  for (let j = 0; j < ny - 1; j++) { wall((j + 1) * nx, j * nx); wall(j * nx + nx - 1, (j + 1) * nx + nx - 1); }
  for (let k = 0; k < points * 3; k += 3) {
    const long = Math.hypot(normals[k], normals[k + 1], normals[k + 2]) || 1;
    normals[k] /= long; normals[k + 1] /= long; normals[k + 2] /= long;
  }
  return { positions: positions.slice(0, points * 3), normals: normals.slice(0, points * 3), indices: indices.slice(0, used) };
}
