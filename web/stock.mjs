// Material-removal simulation. Manifold CSG is the remaining-stock kernel.
import Module from "./vendor/manifold/manifold.js";
import { poseAt, sampleCount, setupTool, toolFrame, yieldTick } from "./sim.mjs";

const CUTTER_SEGMENTS = 32;
const SWEEP_BATCH = 4000;

let wasmReady;
export async function manifold() {
  if (!wasmReady) {
    wasmReady = Module().then((wasm) => {
      wasm.setup();
      return wasm;
    });
  }
  return wasmReady;
}

function clamp(v, a, b) {
  return Math.max(a, Math.min(b, v));
}

function resolutionFor(stock, rotary) {
  const span = Math.max(
    stock[3] - stock[0],
    stock[4] - stock[1],
    stock[5] - stock[2],
  );
  return rotary ? clamp(span / 110, 0.7, 1.6) : clamp(span / 180, 0.45, 1.6);
}

function heightField(stock, res) {
  const nx = Math.max(4, Math.ceil((stock[3] - stock[0]) / res));
  const ny = Math.max(4, Math.ceil((stock[4] - stock[1]) / res));
  const dx = (stock[3] - stock[0]) / nx;
  const dy = (stock[4] - stock[1]) / ny;
  const height = new Float32Array(nx * ny);
  height.fill(stock[5]);
  return { kind: "height", stock, nx, ny, dx, dy, height };
}

function voxelField(stock, res, rotary) {
  const nx = Math.max(4, Math.ceil((stock[3] - stock[0]) / res));
  const ny = Math.max(4, Math.ceil((stock[4] - stock[1]) / res));
  const nz = Math.max(4, Math.ceil((stock[5] - stock[2]) / res));
  const dx = (stock[3] - stock[0]) / nx;
  const dy = (stock[4] - stock[1]) / ny;
  const dz = (stock[5] - stock[2]) / nz;
  const data = new Uint8Array(nx * ny * nz);
  const radius = rotary ? stock[4] : 0;
  for (let iz = 0; iz < nz; iz++) {
    const z = stock[2] + (iz + 0.5) * dz;
    for (let iy = 0; iy < ny; iy++) {
      const y = stock[1] + (iy + 0.5) * dy;
      for (let ix = 0; ix < nx; ix++) {
        const inside = rotary ? y * y + z * z <= radius * radius + 1e-6 : true;
        data[ix + nx * (iy + ny * iz)] = inside ? 1 : 0;
      }
    }
  }
  return { kind: "voxel", stock, nx, ny, nz, dx, dy, dz, data };
}

function volumeOf(field) {
  if (field.kind === "height") {
    let v = 0;
    const z0 = field.stock[2];
    for (let i = 0; i < field.height.length; i++)
      v += Math.max(0, field.height[i] - z0) * field.dx * field.dy;
    return v;
  }
  let n = 0;
  for (let i = 0; i < field.data.length; i++) n += field.data[i];
  return n * field.dx * field.dy * field.dz;
}

function cutHeight(field, x, y, z, radius) {
  const { stock, nx, ny, dx, dy, height } = field;
  const i0 = clamp(Math.floor((x - radius - stock[0]) / dx), 0, nx - 1);
  const i1 = clamp(Math.floor((x + radius - stock[0]) / dx), 0, nx - 1);
  const j0 = clamp(Math.floor((y - radius - stock[1]) / dy), 0, ny - 1);
  const j1 = clamp(Math.floor((y + radius - stock[1]) / dy), 0, ny - 1);
  const r2 = radius * radius;
  const tip = Math.max(stock[2], z);
  for (let j = j0; j <= j1; j++) {
    const cy = stock[1] + (j + 0.5) * dy;
    for (let i = i0; i <= i1; i++) {
      const cx = stock[0] + (i + 0.5) * dx;
      if ((cx - x) ** 2 + (cy - y) ** 2 <= r2) {
        const k = i + nx * j;
        if (tip < height[k]) height[k] = tip;
      }
    }
  }
}

function cutVoxel(field, tip, axis, radius, flute) {
  const { stock, nx, ny, nz, dx, dy, dz, data } = field;
  const end = [
    tip[0] + axis[0] * flute,
    tip[1] + axis[1] * flute,
    tip[2] + axis[2] * flute,
  ];
  const min = [
    Math.min(tip[0], end[0]) - radius,
    Math.min(tip[1], end[1]) - radius,
    Math.min(tip[2], end[2]) - radius,
  ];
  const max = [
    Math.max(tip[0], end[0]) + radius,
    Math.max(tip[1], end[1]) + radius,
    Math.max(tip[2], end[2]) + radius,
  ];
  const i0 = clamp(Math.floor((min[0] - stock[0]) / dx), 0, nx - 1);
  const i1 = clamp(Math.floor((max[0] - stock[0]) / dx), 0, nx - 1);
  const j0 = clamp(Math.floor((min[1] - stock[1]) / dy), 0, ny - 1);
  const j1 = clamp(Math.floor((max[1] - stock[1]) / dy), 0, ny - 1);
  const k0 = clamp(Math.floor((min[2] - stock[2]) / dz), 0, nz - 1);
  const k1 = clamp(Math.floor((max[2] - stock[2]) / dz), 0, nz - 1);
  const ax = end[0] - tip[0],
    ay = end[1] - tip[1],
    az = end[2] - tip[2];
  const alen = ax * ax + ay * ay + az * az || 1;
  const r2 = radius * radius;
  for (let iz = k0; iz <= k1; iz++) {
    const z = stock[2] + (iz + 0.5) * dz;
    for (let iy = j0; iy <= j1; iy++) {
      const y = stock[1] + (iy + 0.5) * dy;
      for (let ix = i0; ix <= i1; ix++) {
        const idx = ix + nx * (iy + ny * iz);
        if (!data[idx]) continue;
        const x = stock[0] + (ix + 0.5) * dx;
        let t = ((x - tip[0]) * ax + (y - tip[1]) * ay + (z - tip[2]) * az) / alen;
        t = clamp(t, 0, 1);
        const px = tip[0] + ax * t,
          py = tip[1] + ay * t,
          pz = tip[2] + az * t;
        if ((x - px) ** 2 + (y - py) ** 2 + (z - pz) ** 2 <= r2) data[idx] = 0;
      }
    }
  }
}

function applyMove(field, move, tool, rotary) {
  if (move.rapid) return;
  const radius = (move.diameter ?? tool.diameter) / 2;
  const flute = tool.flute;
  const n = sampleCount(move, { stepMm: Math.max(0.35, radius * 0.45), stepDeg: 5 });
  for (let s = 0; s <= n; s++) {
    const pose = poseAt(move, s / n);
    if (field.kind === "height") cutHeight(field, pose.point[0], pose.point[1], pose.point[2], radius);
    else {
      const frame = toolFrame(pose.point, pose.angle, rotary);
      cutVoxel(field, frame.tip, frame.axis, radius, flute);
    }
  }
}

export function makeField(stock, resolution, rotary, kind) {
  return kind === "voxel" || rotary
    ? voxelField(stock, resolution, rotary)
    : heightField(stock, resolution);
}

export function restoreField(field, snap) {
  restore(field, snap);
}

export function cutMoves(field, moves, job, rotary, start, end) {
  const tool = setupTool(job.tool, job.tool.diameter);
  const last = Math.min(moves.length, Math.max(0, end));
  for (let i = Math.max(0, start); i < last; i++) {
    applyMove(field, moves[i], setupTool(job.tool, moves[i].diameter ?? tool.diameter), rotary);
  }
}

function snapshot(field) {
  return field.kind === "height" ? field.height.slice() : field.data.slice();
}

function restore(field, snap) {
  if (field.kind === "height") field.height.set(snap);
  else field.data.set(snap);
}

function heightMesh(field) {
  const { stock, nx, ny, dx, dy, height } = field;
  const positions = [];
  const indices = [];
  const z0 = stock[2];
  const gone = (z) => z <= z0 + 1e-4;
  const cell = (i, j) =>
    i < 0 || j < 0 || i >= nx || j >= ny ? z0 : height[i + nx * j];
  const quad = (a, b, c, d) => {
    const base = positions.length / 3;
    positions.push(...a, ...b, ...c, ...d);
    indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
  };
  const wall = (x0, y0, x1, y1, za, zb) => {
    const lo = Math.min(za, zb);
    const hi = Math.max(za, zb);
    if (hi - lo <= 1e-4) return;
    quad([x0, y0, lo], [x1, y1, lo], [x1, y1, hi], [x0, y0, hi]);
  };
  for (let j = 0; j < ny; j++) {
    for (let i = 0; i < nx; i++) {
      const z = height[i + nx * j];
      const x0 = stock[0] + i * dx;
      const x1 = x0 + dx;
      const y0 = stock[1] + j * dy;
      const y1 = y0 + dy;
      if (!gone(z)) {
        quad([x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]);
        quad([x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]);
      }
      const east = cell(i + 1, j);
      const north = cell(i, j + 1);
      if (i === nx - 1) {
        if (!gone(z)) wall(x1, y0, x1, y1, z0, z);
      } else if (gone(z) !== gone(east) || Math.abs(z - east) > 1e-4) {
        if (!gone(z) || !gone(east)) wall(x1, y0, x1, y1, gone(z) ? z0 : z, gone(east) ? z0 : east);
      }
      if (j === ny - 1) {
        if (!gone(z)) wall(x0, y1, x1, y1, z0, z);
      } else if (gone(z) !== gone(north) || Math.abs(z - north) > 1e-4) {
        if (!gone(z) || !gone(north)) wall(x0, y1, x1, y1, gone(z) ? z0 : z, gone(north) ? z0 : north);
      }
      if (i === 0 && !gone(z)) wall(x0, y0, x0, y1, z0, z);
      if (j === 0 && !gone(z)) wall(x0, y0, x1, y0, z0, z);
    }
  }
  return { positions: new Float32Array(positions), indices: new Uint32Array(indices) };
}

function voxelMesh(field) {
  const { stock, nx, ny, nz, dx, dy, dz, data } = field;
  const positions = [];
  const indices = [];
  const occupied = (x, y, z) =>
    x >= 0 && y >= 0 && z >= 0 && x < nx && y < ny && z < nz
      ? data[x + nx * (y + ny * z)]
      : 0;
  const faces = [
    [1, 0, 0, [1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]],
    [-1, 0, 0, [0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
    [0, 1, 0, [0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]],
    [0, -1, 0, [0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
    [0, 0, 1, [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
    [0, 0, -1, [0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]],
  ];
  for (let iz = 0; iz < nz; iz++)
    for (let iy = 0; iy < ny; iy++)
      for (let ix = 0; ix < nx; ix++) {
        if (!occupied(ix, iy, iz)) continue;
        for (const [dxn, dyn, dzn, ...corners] of faces) {
          if (occupied(ix + dxn, iy + dyn, iz + dzn)) continue;
          const base = positions.length / 3;
          for (const [cx, cy, cz] of corners)
            positions.push(
              stock[0] + (ix + cx) * dx,
              stock[1] + (iy + cy) * dy,
              stock[2] + (iz + cz) * dz,
            );
          indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
        }
      }
  return { positions: new Float32Array(positions), indices: new Uint32Array(indices) };
}

export function meshFromField(field) {
  return field.kind === "height" ? heightMesh(field) : voxelMesh(field);
}

async function manifoldBlank(job, rotary) {
  const wasm = await manifold();
  const { Manifold } = wasm;
  const stock = job.stock;
  if (!rotary) {
    const solid = Manifold.cube(
      [stock[3] - stock[0], stock[4] - stock[1], stock[5] - stock[2]],
      false,
    ).translate([stock[0], stock[1], stock[2]]);
    return { wasm, solid, volume: solid.volume() };
  }
  const length = stock[3] - stock[0];
  const solid = Manifold.cylinder(length, stock[4], stock[4], 48, false)
    .rotate([0, 90, 0])
    .translate([stock[0], 0, 0]);
  return { wasm, solid, volume: solid.volume() };
}

function drop(solid) {
  if (solid && typeof solid.delete === "function") solid.delete();
}

function meshFromSolid(solid) {
  let source = solid;
  let simplified = null;
  if (!solid.isEmpty() && solid.numTri() > 36000) {
    simplified = solid.simplify(0.04);
    source = simplified;
  }
  const mesh = source.getMesh();
  const positions = new Float32Array(mesh.numVert * 3);
  for (let i = 0; i < mesh.numVert; i++) {
    const p = mesh.position(i);
    positions[i * 3] = p[0];
    positions[i * 3 + 1] = p[1];
    positions[i * 3 + 2] = p[2];
  }
  const out = {
    positions,
    indices: new Uint32Array(mesh.triVerts),
  };
  drop(simplified);
  return out;
}

function cloneMesh(mesh) {
  return {
    positions: mesh.positions.slice(),
    indices: mesh.indices.slice(),
  };
}

function cutterSolid(Manifold, tip, axis, radius, flute) {
  const length = Math.max(flute, radius);
  const cyl = Manifold.cylinder(length, radius, radius, CUTTER_SEGMENTS, false);
  const ax = axis[0],
    ay = axis[1],
    az = axis[2];
  const alen = Math.hypot(ax, ay, az) || 1;
  const zx = ax / alen,
    zy = ay / alen,
    zz = az / alen;
  let xx, xy, xz;
  if (Math.abs(zx) < 0.9) {
    xx = 0;
    xy = zz;
    xz = -zy;
  } else {
    xx = -zz;
    xy = 0;
    xz = zx;
  }
  const xlen = Math.hypot(xx, xy, xz) || 1;
  xx /= xlen;
  xy /= xlen;
  xz /= xlen;
  const yx = zy * xz - zz * xy;
  const yy = zz * xx - zx * xz;
  const yz = zx * xy - zy * xx;
  const placed = cyl.transform([
    xx,
    xy,
    xz,
    0,
    yx,
    yy,
    yz,
    0,
    zx,
    zy,
    zz,
    0,
    tip[0],
    tip[1],
    tip[2],
    1,
  ]);
  drop(cyl);
  return placed;
}

function samePoint(a, b) {
  return Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]) < 1e-7;
}

function sweepSolid(Manifold, move, tool, rotary) {
  const radius = (move.diameter ?? tool.diameter) / 2;
  const flute = tool.flute;
  const turned = rotary && Math.abs((move.a1 ?? 0) - (move.a0 ?? 0)) > 1e-6;
  if (!turned) {
    const start = toolFrame(move.from, move.a0 ?? 0, rotary);
    const end = toolFrame(move.to, move.a1 ?? 0, rotary);
    const c0 = cutterSolid(Manifold, start.tip, start.axis, radius, flute);
    if (samePoint(start.tip, end.tip) && samePoint(start.axis, end.axis)) return c0;
    const c1 = cutterSolid(Manifold, end.tip, end.axis, radius, flute);
    const hull = Manifold.hull([c0, c1]);
    drop(c0);
    drop(c1);
    return hull;
  }
  const dang = Math.abs((move.a1 ?? 0) - (move.a0 ?? 0));
  if (dang <= 12) {
    const start = toolFrame(move.from, move.a0 ?? 0, rotary);
    const end = toolFrame(move.to, move.a1 ?? 0, rotary);
    const c0 = cutterSolid(Manifold, start.tip, start.axis, radius, flute);
    if (samePoint(start.tip, end.tip) && samePoint(start.axis, end.axis)) return c0;
    const c1 = cutterSolid(Manifold, end.tip, end.axis, radius, flute);
    const hull = Manifold.hull([c0, c1]);
    drop(c0);
    drop(c1);
    return hull;
  }
  const n = sampleCount(move, { stepMm: Math.max(0.8, radius * 0.7), stepDeg: 10 });
  let acc = null;
  let last = null;
  for (let s = 0; s <= n; s++) {
    const pose = poseAt(move, s / n);
    const frame = toolFrame(pose.point, pose.angle, rotary);
    const cyl = cutterSolid(Manifold, frame.tip, frame.axis, radius, flute);
    if (!last) {
      acc = cyl;
      last = cyl;
      continue;
    }
    const piece = Manifold.hull([last, cyl]);
    let next = piece;
    if (acc !== last) {
      next = acc.add(piece);
      drop(piece);
      drop(acc);
    }
    drop(last);
    acc = next;
    last = cyl;
  }
  if (last && last !== acc) drop(last);
  return acc;
}

function cutterHitsRotary(tip, axis, radius, flute, stock) {
  const reach = stock[4] + radius + 0.05;
  const x0 = stock[0] - radius;
  const x1 = stock[3] + radius;
  for (let s = 0; s <= 4; s++) {
    const d = (flute * s) / 4;
    const x = tip[0] + axis[0] * d;
    const y = tip[1] + axis[1] * d;
    const z = tip[2] + axis[2] * d;
    if (x >= x0 && x <= x1 && y * y + z * z <= reach * reach) return true;
  }
  return false;
}

function entersStock(move, stock, rotary, tool) {
  if (!rotary) return Math.min(move.from[2], move.to[2]) < stock[5] - 1e-6;
  const radius = (move.diameter ?? tool.diameter) / 2;
  const n = Math.abs((move.a1 ?? 0) - (move.a0 ?? 0)) > 1e-6 ? 6 : 2;
  for (let s = 0; s <= n; s++) {
    const pose = poseAt(move, s / n);
    const frame = toolFrame(pose.point, pose.angle, true);
    if (cutterHitsRotary(frame.tip, frame.axis, radius, tool.flute, stock)) return true;
  }
  return false;
}

function colinear(a, b) {
  if (a.rapid || b.rapid) return false;
  if ((a.diameter ?? 0) !== (b.diameter ?? 0)) return false;
  if (Math.abs((a.a1 ?? 0) - (a.a0 ?? 0)) > 1e-6) return false;
  if (Math.abs((b.a1 ?? 0) - (b.a0 ?? 0)) > 1e-6) return false;
  if (!samePoint(a.to, b.from)) return false;
  const u = [a.to[0] - a.from[0], a.to[1] - a.from[1], a.to[2] - a.from[2]];
  const v = [b.to[0] - b.from[0], b.to[1] - b.from[1], b.to[2] - b.from[2]];
  const ul = Math.hypot(...u);
  const vl = Math.hypot(...v);
  if (ul < 1e-9 || vl < 1e-9) return true;
  const dot = (u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (ul * vl);
  return dot > 0.9995;
}

function subtractSweeps(Manifold, solid, sweeps) {
  if (!sweeps.length) return solid;
  const united = sweeps.length === 1 ? sweeps[0] : Manifold.union(sweeps);
  const next = solid.subtract(united);
  if (united !== sweeps[0]) drop(united);
  for (const sweep of sweeps) drop(sweep);
  drop(solid);
  return next;
}

export async function csgSlot({
  stock = [0, 0, -12, 40, 30, 0],
  from = [10, 15, -2],
  to = [30, 15, -2],
  diameter = 6,
} = {}) {
  const wasm = await manifold();
  const { Manifold } = wasm;
  let solid = Manifold.cube(
    [stock[3] - stock[0], stock[4] - stock[1], stock[5] - stock[2]],
    false,
  ).translate([stock[0], stock[1], stock[2]]);
  const radius = diameter / 2;
  const depth = stock[5] - from[2];
  const start = Manifold.cylinder(depth + 0.2, radius, radius, 32, false).translate([
    from[0],
    from[1],
    from[2],
  ]);
  const end = Manifold.cylinder(depth + 0.2, radius, radius, 32, false).translate([
    to[0],
    to[1],
    to[2],
  ]);
  const sweep = Manifold.hull([start, end]);
  const next = solid.subtract(sweep);
  const result = {
    initial: solid.volume(),
    remaining: next.volume(),
    removed: solid.volume() - next.volume(),
    triangles: next.numTri(),
  };
  start.delete();
  end.delete();
  sweep.delete();
  solid.delete();
  next.delete();
  return result;
}

export async function simulateStock({
  job,
  moves,
  rotary = false,
  onProgress = null,
  checkpointEvery = 0.02,
} = {}) {
  if (moves.length > 12000) checkpointEvery = Math.max(checkpointEvery, 0.25);
  else if (moves.length > 4000) checkpointEvery = Math.max(checkpointEvery, 0.08);
  const tool = setupTool(job.tool, job.tool.diameter);
  const blank = await manifoldBlank(job, rotary);
  const { Manifold } = blank.wasm;
  let solid = blank.solid;
  const initial = solid.volume();
  const checkpoints = [
    { t: 0, volume: initial, mesh: meshFromSolid(solid) },
  ];
  const mark = Math.max(1, Math.floor(Math.max(1, moves.length) * checkpointEvery));
  let pending = [];
  let open = null;
  const emit = (move) => {
    const sweep = sweepSolid(
      Manifold,
      move,
      setupTool(job.tool, move.diameter ?? tool.diameter),
      rotary,
    );
    if (sweep) pending.push(sweep);
  };
  const flush = () => {
    if (open) {
      emit(open);
      open = null;
    }
    if (!pending.length) return;
    solid = subtractSweeps(Manifold, solid, pending);
    pending = [];
    if (!solid.isEmpty() && solid.numTri() > 24000) {
      const simpler = solid.simplify(0.03);
      drop(solid);
      solid = simpler;
    }
  };
  for (let i = 0; i < moves.length; i++) {
    const move = moves[i];
    if (!move.rapid && entersStock(move, job.stock, rotary, tool)) {
      if (open && colinear(open, move)) {
        open.to = move.to.slice();
        open.a1 = move.a1;
      } else {
        if (open) emit(open);
        open = { ...move, from: move.from.slice(), to: move.to.slice() };
      }
      if (pending.length >= SWEEP_BATCH) flush();
    } else if (open) {
      emit(open);
      open = null;
    }
    if ((i + 1) % mark === 0 || i === moves.length - 1) {
      flush();
      checkpoints.push({
        t: i + 1,
        volume: solid.isEmpty() ? 0 : solid.volume(),
        mesh: meshFromSolid(solid),
      });
    }
    if (onProgress && i % 40 === 0) {
      onProgress({ phase: "stock", done: i + 1, total: moves.length });
      await yieldTick();
    }
  }
  flush();
  const remaining = solid.isEmpty() ? 0 : solid.volume();
  const mesh = meshFromSolid(solid);
  if (!checkpoints.length || checkpoints[checkpoints.length - 1].t !== moves.length) {
    checkpoints.push({ t: moves.length, volume: remaining, mesh: cloneMesh(mesh) });
  }
  drop(solid);
  const result = {
    fieldKind: "manifold",
    kernel: "manifold",
    resolution: null,
    stock: job.stock.slice(),
    rotary,
    initialVolume: initial,
    initialFieldVolume: initial,
    remainingVolume: remaining,
    removedVolume: Math.max(0, initial - remaining),
    mesh,
    checkpoints,
    restore(t) {
      return meshAt(result, t);
    },
    limitations: [
      "Remaining stock is a Manifold CSG solid. Each feed move subtracts a flat-endmill sweep.",
      "Rapids do not remove material. Arc moves use the traced tessellation.",
      "Estimated stock and tooling. Remaining material is not a setup certificate.",
    ],
  };
  return result;
}

export function meshAt(sim, t) {
  let chosen = sim.checkpoints[0];
  for (const item of sim.checkpoints) if (item.t <= t) chosen = item;
  if (t >= (sim.checkpoints[sim.checkpoints.length - 1]?.t ?? 0) && sim.mesh)
    return { t, volume: sim.remainingVolume, mesh: sim.mesh };
  return { t: chosen.t, volume: chosen.volume, mesh: chosen.mesh };
}
