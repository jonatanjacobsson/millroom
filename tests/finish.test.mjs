import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { boardBefore, finishPart, packProgram } from "../web/finish.mjs";
import { createCutting } from "../web/cutting.mjs";

const STOCK = [0, 0, -10, 60, 40, 0], FULL = 60 * 40 * 10, FLAT = { diameter: 6, flute: 12 };
const move = (from, to, more = {}) => ({ line: 1, rapid: false, diameter: 6, from, to, ...more });
const finish = (moves, { cutterOf = () => FLAT, ...more } = {}) => finishPart({ stock: STOCK, program: packProgram(moves, cutterOf), maxNodes: 60000, ...more });
const near = (a, b, tolerance) => assert.ok(Math.abs(a - b) <= tolerance, `${a} is not ${b}`);
const SLOT = (z, y = 20) => move([10, y, z], [50, y, z]);
const AREA = 40 * 6 + Math.PI * 9;

// Volume inside the surface. Every edge must be used as often one way as the other, or there is a gap.
function solid({ positions: p, indices: q }) {
  const edges = new Map(), name = (i) => [0, 1, 2].map((k) => Math.round(p[i * 3 + k] * 1e4)).join();
  let sum = 0;
  for (let t = 0; t < q.length; t += 3) {
    const [a, b, c] = [q[t], q[t + 1], q[t + 2]].map((i) => p.subarray(i * 3, i * 3 + 3));
    sum += (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6;
    const n = [name(q[t]), name(q[t + 1]), name(q[t + 2])];
    for (let k = 0; k < 3; k++) {
      const [from, to] = [n[k], n[(k + 1) % 3]];
      if (from === to) continue;
      const key = from < to ? from + "|" + to : to + "|" + from;
      edges.set(key, (edges.get(key) ?? 0) + (from < to ? 1 : -1));
    }
  }
  return { volume: sum, gaps: [...edges.values()].filter(Boolean).length };
}

test("the surface is closed and holds the wood that is left", () => {
  const ball = () => ({ shape: "ball", diameter: 6, flute: 12 });
  for (const [what, moves, options] of [
    ["untouched board", [move([10, 20, 5], [50, 20, 5])]],
    ["slot", [SLOT(-4)]],
    ["slot right through", [SLOT(-10.5)]],
    ["cut over the side", [move([-10, 20, -4], [70, 20, -4])]],
    ["cut off", [move([-10, 20, -11], [70, 20, -11])]],
    ["ramp", [move([10, 20, 0], [50, 20, -8])]],
    ["round tip", [SLOT(-4), SLOT(-2, 30)], { cutterOf: ball }],
  ]) {
    const part = finish(moves, options), { volume, gaps } = solid(part);
    assert.equal(gaps, 0, what);
    near(volume, part.remainingVolume, 0.002 * FULL);
    assert.equal(part.normals.length, part.positions.length);
    for (let i = 0; i < part.normals.length; i += 3) near(Math.hypot(...part.normals.subarray(i, i + 3)), 1, 1e-3);
  }
});

test("volumes are right within one percent, also with a hole", () => {
  near(finish([SLOT(-4)]).remainingVolume, FULL - AREA * 4, 0.01 * FULL);
  const through = finish([SLOT(-10.5)], { maxNodes: 200000 });
  near(FULL - through.remainingVolume, AREA * 10, 0.02 * AREA * 10);
  assert.equal(through.initialVolume, FULL);
});

test("flat wood is drawn with few triangles", () => {
  const board = finish([move([10, 20, 5], [50, 20, 5])]);
  assert.ok(board.indices.length / 3 < 30000, String(board.indices.length / 3)); // 240000 with every square
});

test("each move keeps its cutter, and fast moves do not cut", () => {
  const cutters = { 1: FLAT, 2: { diameter: 2, flute: 12 } };
  const moves = [SLOT(-3, 10), move([0, 20, -5], [60, 20, -5], { rapid: true }), move([10, 30, -3], [50, 30, -3], { diameter: 2, tool: 2 })];
  moves[0].tool = 1;
  const program = packProgram(moves, (m) => cutters[m.tool]);
  assert.equal(program.which.length, 2);
  near(FULL - finish(moves, { cutterOf: (m) => cutters[m.tool] }).remainingVolume, AREA * 3 + (40 * 2 + Math.PI) * 3, 60);
});

test("a cutter that cuts under the wood is left to the server, also in an earlier step", () => {
  const dovetail = { shape: "dovetail", diameter: 10, flute: 5 };
  assert.equal(packProgram([SLOT(-4)], () => dovetail), null);
  const earlier = [{ tool: { tip: "profile", diameter: 10, flute: 5, profile: [[5, 0], [3, 5]] }, paths: [[10, 20, -4, 50, 20, -4]] }];
  assert.equal(finish([SLOT(-4)], { earlier }), null);
  assert.equal(boardBefore({ stock: STOCK, earlier }), null);
});

test("a later step goes on from what the earlier ones left", () => {
  const earlier = [{ tool: { tip: "flat", ...FLAT }, paths: [[10, 20, -4, 30, 20, -4, 50, 20, -4]] }];
  const part = finish([SLOT(-4), SLOT(-2, 30)], { earlier });
  near(FULL - part.initialVolume, AREA * 4, 40);
  near(part.initialVolume - part.remainingVolume, AREA * 2, 30);
  const start = boardBefore({ stock: STOCK, earlier });
  const live = createCutting({ stock: STOCK, moves: [SLOT(-2, 30)], cutterOf: () => FLAT, start });
  near(FULL - live.volume(), AREA * 4, 20);
  assert.throws(() => createCutting({ stock: STOCK, moves: [], cutterOf: () => FLAT, start, maxNodes: 1000 }), /another grid/);
});

test("the viewer asks for the server's model only when the browser cannot do it", () => {
  const source = readFileSync(new URL("../web/machine.mjs", import.meta.url), "utf8");
  const load = source.slice(source.indexOf("async function loadStock()"));
  assert.ok(load.indexOf("finishHere(job, token)") < load.indexOf('fetch("/api/stock"'));
});
