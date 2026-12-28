// The wood that is left at any place in a three-axis program, worked out in the browser while the slider moves.
// The board is a grid of points with a height each. The rules are those of rust/crates/heightfield: fast moves
// do not cut, and a cut that would leave wood hanging above the flute is not made. It is a picture on a grid:
// coarse along the slider, finer for the finished part (finish.worker.mjs). Review and collision check do not use it.
import { FLAT_SHAPES, cutterProfile, knownMm } from "./tool.mjs";

const STEPS = 128; // places on the radius where the shape of a cutter is looked up
const FRAMES = 24; // saved boards, so that going back does not start from the beginning
export const EPS = 1e-4;
const GOLDEN = (Math.sqrt(5) - 1) / 2;
export const LIVE_NODES = 250000; // light enough to cut along with the slider on a phone

// { r, flute, rise } where rise[i] is the height of the cutting edge above the tip at radius r * i / STEPS,
// or null for a flat end. Null when the shape is not known, or when it cuts under the wood.
export function envelope(raw = {}, diameter = null) {
  const flute = knownMm(raw.flute) ?? Infinity, shape = raw.shape ?? "straight";
  const profile = cutterProfile(raw);
  if (!profile) {
    const d = knownMm(diameter) ?? knownMm(raw.diameter);
    return d && FLAT_SHAPES.includes(shape) && (raw.tip ?? "flat") === "flat" ? { r: d / 2, flute, rise: null } : null;
  }
  if (profile.some((p, i) => i && (p[0] < profile[i - 1][0] - 1e-6 || p[1] < profile[i - 1][1] - 1e-6))) return null;
  const r = profile.at(-1)[0], rise = new Float32Array(STEPS + 2);
  if (!(r > 0)) return null;
  for (let i = 0, k = 1; i <= STEPS + 1; i++) {
    const at = Math.min(r, (r * i) / STEPS);
    while (k < profile.length - 1 && profile[k][0] < at - 1e-9) k++;
    const [r0, z0] = profile[k - 1], [r1, z1] = profile[k];
    rise[i] = r1 - r0 < 1e-9 ? z0 : z0 + (z1 - z0) * Math.max(0, Math.min(1, (at - r0) / (r1 - r0)));
  }
  return { r, flute, rise };
}

// `stock` is [x0, y0, z0, x1, y1, z1], `moves` those of toolpath.mjs, `cutterOf(move)` gives the cutter's sizes and
// `start` is the board after earlier programs: a mesh, or the { top, under } of another one with the same grid.
// With `picture` false there are only heights: no triangles, and nothing kept for going back.
// Null when some cutter cannot be drawn this way.
export function createCutting({ stock, moves, cutterOf, start = null, maxNodes = LIVE_NODES, picture = true }) {
  const [x0, y0, z0, x1, y1, z1] = stock, w = x1 - x0, h = y1 - y0;
  if (![w, h, z1 - z0].every((v) => v > 0)) return null;
  const shapes = new Map(), shapeOf = [];
  for (const m of moves) {
    if (m.rapid) { shapeOf.push(null); continue; }
    const raw = cutterOf(m), key = m.diameter ?? 0;
    let byDiameter = shapes.get(raw);
    if (!byDiameter) shapes.set(raw, (byDiameter = new Map()));
    if (!byDiameter.has(key)) byDiameter.set(key, envelope(raw, m.diameter));
    const shape = byDiameter.get(key);
    if (!shape) return null;
    shapeOf.push(shape);
  }
  const cell = Math.max(0.1, Math.sqrt((w * h) / maxNodes));
  const nx = Math.max(2, Math.floor(w / cell) + 1), ny = Math.max(2, Math.floor(h / cell) + 1), n = nx * ny;
  const dx = w / (nx - 1), dy = h / (ny - 1);

  const top = new Float32Array(n).fill(z1), under = new Float32Array(n).fill(z0);
  if (start?.top) {
    if (start.top.length !== n) throw Error("The board to start from has another grid");
    top.set(start.top);
    under.set(start.under);
  } else if (start) heightsOf(start);
  const positions = picture ? new Float32Array(n * 6) : null; // the upper side, then the under side
  if (picture) for (let j = 0, v = 0; j < ny; j++) for (let i = 0; i < nx; i++, v++) {
    positions[v * 3] = positions[(n + v) * 3] = Math.fround(x0 + i * dx);
    positions[v * 3 + 1] = positions[(n + v) * 3 + 1] = Math.fround(y0 + j * dy);
    positions[v * 3 + 2] = top[v];
    positions[(n + v) * 3 + 2] = under[v];
  }
  const quads = (nx - 1) * (ny - 1), rim = 2 * (nx - 1 + ny - 1);
  const indices = picture ? new Uint32Array(quads * 12 + rim * 6) : null;
  if (picture) {
    for (let j = 0; j < ny - 1; j++) for (let i = 0; i < nx - 1; i++) quad(i, j);
    sides();
  }

  const every = picture ? Math.max(1, Math.ceil(moves.length / FRAMES)) : Infinity, frames = [top.slice()];
  let board = top; // the heights being cut: the ones shown, or those of warm()
  let ahead = null, aheadDone = 0;
  let done = 0, at = 0; // whole moves cut, and the place in the program
  let low = Infinity, high = -1, holes = false; // rows changed since the last picture

  // Highest and lowest wood at each point of a closed mesh; points outside it have none.
  function heightsOf({ positions: p, indices: q }) {
    top.fill(-Infinity);
    under.fill(Infinity);
    for (let k = 0; k < q.length; k += 3) {
      const a = q[k] * 3, b = q[k + 1] * 3, c = q[k + 2] * 3;
      const ax = p[a], ay = p[a + 1], bx = p[b] - ax, by = p[b + 1] - ay, cx = p[c] - ax, cy = p[c + 1] - ay;
      const area = bx * cy - by * cx;
      if (Math.abs(area) < 1e-9) continue;
      const i0 = Math.max(0, Math.ceil((ax + Math.min(0, bx, cx) - x0) / dx - 1e-3)), i1 = Math.min(nx - 1, Math.floor((ax + Math.max(0, bx, cx) - x0) / dx + 1e-3));
      const j0 = Math.max(0, Math.ceil((ay + Math.min(0, by, cy) - y0) / dy - 1e-3)), j1 = Math.min(ny - 1, Math.floor((ay + Math.max(0, by, cy) - y0) / dy + 1e-3));
      for (let j = j0; j <= j1; j++) for (let i = i0; i <= i1; i++) {
        const px = x0 + i * dx - ax, py = y0 + j * dy - ay;
        const u = (px * cy - py * cx) / area, v = (bx * py - by * px) / area;
        if (u < -1e-3 || v < -1e-3 || u + v > 1.001) continue;
        const z = p[a + 2] + u * (p[b + 2] - p[a + 2]) + v * (p[c + 2] - p[a + 2]), at = j * nx + i;
        if (z > top[at]) top[at] = z;
        if (z < under[at]) under[at] = z;
      }
    }
    for (let v = 0; v < n; v++) if (!(top[v] > under[v] + EPS)) top[v] = under[v] = z0;
  }
  // Both sides of one square of the grid. A triangle with no wood at any corner is left out.
  function quad(i, j) {
    const a = j * nx + i, b = a + 1, c = a + nx, d = c + 1, k = (j * (nx - 1) + i) * 6, l = quads * 6 + k;
    const gone = (v) => top[v] <= under[v] + EPS;
    const ga = gone(a), gb = gone(b), gc = gone(c), gd = gone(d);
    const one = !(ga && gb && gd), two = !(ga && gd && gc);
    put(k, one, a, b, d); put(k + 3, two, a, d, c);
    put(l, one, n + a, n + d, n + b); put(l + 3, two, n + a, n + c, n + d);
  }
  function put(k, on, a, b, c) {
    indices[k] = on ? a : 0;
    indices[k + 1] = on ? b : 0;
    indices[k + 2] = on ? c : 0;
  }
  function sides() {
    let k = quads * 12;
    const wall = (a, b) => { put(k, true, n + a, n + b, b); put(k + 3, true, n + a, b, a); k += 6; };
    for (let i = 0; i < nx - 1; i++) { wall(i, i + 1); wall((ny - 1) * nx + i + 1, (ny - 1) * nx + i); }
    for (let j = 0; j < ny - 1; j++) { wall((j + 1) * nx, j * nx); wall(j * nx + nx - 1, (j + 1) * nx + nx - 1); }
  }
  function lower(v, i, j, z, reach) {
    const now = board[v];
    if (z >= now - 1e-6 || now <= under[v] + EPS || now > reach) return;
    const open = z <= under[v] + EPS;
    board[v] = open ? under[v] : z;
    if (board !== top || !picture) return;
    positions[v * 3 + 2] = top[v];
    if (j < low) low = j;
    if (j > high) high = j;
    if (!open) return;
    holes = true;
    for (let b = Math.max(0, j - 1); b <= Math.min(ny - 2, j); b++) for (let a = Math.max(0, i - 1); a <= Math.min(nx - 2, i); a++) quad(a, b);
  }
  // The first `part` (0 to 1) of move `k`.
  function cut(k, part) {
    const s = shapeOf[k];
    if (!s) return;
    const { from, to } = moves[k], { r, rise, flute } = s, r2 = r * r + 1e-9;
    const ax = from[0], ay = from[1], az = from[2], ex = (to[0] - ax) * part, ey = (to[1] - ay) * part, ez = (to[2] - az) * part;
    if (Math.min(az, az + ez) >= z1) return;
    const long = ex * ex + ey * ey, reachXY = Math.sqrt(long), reach = Math.max(az, az + ez) + flute + EPS, flat = Math.abs(ez) < 1e-9;
    const height = (u, px, py) => {
      const qx = px - u * ex, qy = py - u * ey;
      if (!rise) return az + u * ez;
      const f = (Math.sqrt(qx * qx + qy * qy) / r) * STEPS, i = Math.min(STEPS, f | 0);
      return az + u * ez + rise[i] + (rise[i + 1] - rise[i]) * Math.min(1, f - i);
    };
    const j0 = Math.max(0, Math.ceil((ay + Math.min(0, ey) - r - y0) / dy)), j1 = Math.min(ny - 1, Math.floor((ay + Math.max(0, ey) + r - y0) / dy));
    for (let j = j0; j <= j1; j++) {
      const py = y0 + j * dy - ay;
      // the part of the move that comes within the radius of this row
      let u0 = 0, u1 = 1;
      if (Math.abs(ey) > 1e-12) {
        const p = (py - r) / ey, q = (py + r) / ey;
        u0 = Math.max(0, Math.min(p, q));
        u1 = Math.min(1, Math.max(p, q));
        if (u0 > u1) continue;
      }
      const xa = ax + Math.min(u0 * ex, u1 * ex) - r, xb = ax + Math.max(u0 * ex, u1 * ex) + r;
      const i0 = Math.max(0, Math.ceil((xa - x0) / dx)), i1 = Math.min(nx - 1, Math.floor((xb - x0) / dx));
      for (let i = i0; i <= i1; i++) {
        const px = x0 + i * dx - ax;
        const near = long > 0 ? Math.max(0, Math.min(1, (px * ex + py * ey) / long)) : 0;
        const qx = px - near * ex, qy = py - near * ey, d2 = qx * qx + qy * qy;
        if (d2 > r2) continue;
        const tip = Math.min(az, az + ez), now = board[j * nx + i];
        if (tip >= now) continue;
        if (rise) {
          // no lower than this, whatever the place along the move
          const f = (Math.sqrt(d2) / r) * STEPS;
          if (tip + rise[Math.min(STEPS, f | 0)] >= now) continue;
        }
        let z;
        if (flat) z = height(near, px, py);
        else if (long < 1e-12) z = height(ez < 0 ? 1 : 0, px, py);
        else {
          // the cutter is over this point from a to b; a lower tip against a point further out on the cutter
          const half = Math.sqrt(Math.max(0, r2 - d2) / long);
          let a = Math.max(0, near - half), b = Math.min(1, near + half);
          if (rise) {
            // golden section: one new place each time
            let p = b - GOLDEN * (b - a), q = a + GOLDEN * (b - a), zp = height(p, px, py), zq = height(q, px, py);
            for (let c = 0; c < 14 && (b - a) * reachXY > 0.1 * cell; c++) {
              if (zp < zq) { b = q; q = p; zq = zp; p = b - GOLDEN * (b - a); zp = height(p, px, py); }
              else { a = p; p = q; zp = zq; q = a + GOLDEN * (b - a); zq = height(q, px, py); }
            }
          }
          z = Math.min(height(a, px, py), height(b, px, py));
        }
        lower(j * nx + i, i, j, z, reach);
      }
    }
  }
  function keep(heights, moves) {
    if (moves % every === 0 && frames.length === moves / every) frames.push(heights.slice());
  }
  function restore(f) {
    top.set(frames[f]);
    done = f ? f * every : 0;
    if (!picture) return;
    for (let v = 0; v < n; v++) positions[v * 3 + 2] = top[v];
    for (let j = 0; j < ny - 1; j++) for (let i = 0; i < nx - 1; i++) quad(i, j);
    low = 0;
    high = ny - 1;
    holes = true;
  }

  return {
    nx, ny, cell, positions, indices, top, under,
    // Cut up to place `t`, counted in moves. Gives the rows that changed as { first, last, holes }, or null.
    seek(t) {
      const want = Math.max(0, Math.min(moves.length, t)), whole = Math.floor(want);
      low = Infinity; high = -1; holes = false;
      const f = Math.min(frames.length - 1, Math.floor(whole / every));
      if (want < at || (f && f * every > done)) restore(f);
      for (; done < whole; ) {
        cut(done, 1);
        done++;
        keep(top, done);
      }
      if (want > whole) cut(whole, want - whole);
      at = want;
      return high < 0 ? null : { first: low, last: high, holes };
    },
    // Work ahead for some milliseconds, so that a jump along the slider is quick. False when all is done.
    warm(ms) {
      const last = Math.floor((moves.length - 1) / every);
      if (frames.length > last) { ahead = null; return false; }
      const from = (frames.length - 1) * every;
      if (!ahead || aheadDone < from) { ahead = frames.at(-1).slice(); aheadDone = from; }
      board = ahead;
      for (const until = performance.now() + ms; aheadDone < last * every && performance.now() < until; ) {
        cut(aheadDone, 1);
        aheadDone++;
        keep(ahead, aheadDone);
      }
      board = top;
      return true;
    },
    // Where the changed rows are in `positions` and `indices`, as [start, count].
    ranges({ first, last }) {
      const a = Math.max(0, first - 1), b = Math.min(ny - 2, last), start = a * (nx - 1) * 6, count = (b - a + 1) * (nx - 1) * 6;
      return { positions: [first * nx * 3, (last - first + 1) * nx * 3], indices: [[start, count], [quads * 6 + start, count]] };
    },
    volume() {
      let sum = 0;
      for (let j = 0, v = 0; j < ny; j++) for (let i = 0; i < nx; i++, v++) sum += (top[v] - under[v]) * (i && i < nx - 1 ? 1 : 0.5) * (j && j < ny - 1 ? 1 : 0.5);
      return sum * dx * dy;
    },
  };
}
