import test from "node:test";
import assert from "node:assert/strict";
import { createCutting, envelope } from "../web/cutting.mjs";

const FLAT = { diameter: 6, flute: 12 };
const move = (from, to, more = {}) => ({ line: 1, rapid: false, diameter: 6, from, to, ...more });
const make = (moves, more = {}) => createCutting({ stock: [0, 0, -10, 60, 40, 0], moves, cutterOf: () => FLAT, maxNodes: 60000, ...more });
const at = (c, x, y) => c.top[Math.round((y / 40) * (c.ny - 1)) * c.nx + Math.round((x / 60) * (c.nx - 1))];
const near = (a, b, tolerance) => assert.ok(Math.abs(a - b) <= tolerance, `${a} is not ${b}`);
const SLOT = [move([10, 20, -4], [50, 20, -4])];
const FULL = 60 * 40 * 10;

test("the wood is gone only as far as the cutter has come", () => {
  const c = make(SLOT);
  c.seek(0.5);
  near(at(c, 20, 20), -4, 1e-6);
  assert.equal(at(c, 45, 20), 0);
  c.seek(1);
  near(at(c, 45, 20), -4, 1e-6);
  near(FULL - c.volume(), (40 * 6 + Math.PI * 9) * 4, 40); // points exactly on the edge of the cutter count as cut
});

test("fast moves, and cuts deeper than the flute, leave the wood", () => {
  const c = make([move([10, 20, -4], [50, 20, -4], { rapid: true }), move([10, 10, -5], [50, 10, -5])], { cutterOf: () => ({ diameter: 6, flute: 3 }) });
  assert.equal(c.seek(2), null);
  assert.equal(c.volume(), FULL);
});

test("going back gives the same board as going there directly, also after working ahead", () => {
  const moves = Array.from({ length: 200 }, (_, i) => move([5 + i / 4, 8 + (i % 7) * 3, -(i % 5)], [5 + (i + 1) / 4, 8 + ((i + 1) % 7) * 3, -((i + 1) % 5)]));
  const a = make(moves), b = make(moves);
  while (a.warm(5));
  assert.equal(a.volume(), FULL); // what is shown has not moved
  for (const t of [200, 57.3, 120, 0, 57.3]) {
    a.seek(t);
    const direct = make(moves);
    direct.seek(t);
    b.seek(t);
    assert.deepEqual(a.top, direct.top);
    assert.deepEqual(b.top, direct.top);
    assert.deepEqual(a.positions, direct.positions);
    assert.deepEqual(a.indices, direct.indices);
  }
});

test("a cut through the board is a hole, and the solid stays closed", () => {
  const c = make([move([10, 20, -11], [50, 20, -11])]);
  assert.equal(c.seek(1).holes, true);
  const edges = new Map();
  const place = (v) => [0, 1, 2].map((k) => c.positions[v * 3 + k].toFixed(4)).join();
  for (let k = 0; k < c.indices.length; k += 3) {
    const t = [0, 1, 2].map((q) => place(c.indices[k + q]));
    if (new Set(t).size < 3) continue;
    for (let q = 0; q < 3; q++) {
      const a = t[q], b = t[(q + 1) % 3];
      edges.set(a + "|" + b, (edges.get(a + "|" + b) ?? 0) + 1);
    }
  }
  for (const [key, count] of edges) assert.equal(edges.get(key.split("|").reverse().join("|")), count, key);
  near(FULL - c.volume(), (40 * 6 + Math.PI * 9) * 10, 100);
});

test("ramps and round tips cut to the right height", () => {
  const ramp = make([move([10, 20, 0], [50, 20, -8])]);
  ramp.seek(1);
  near(at(ramp, 30, 20), -8 * (23 / 40), 0.05); // the edge of the flat end is ahead of its centre
  const ball = make([move([10, 20, -4], [50, 20, -4])], { cutterOf: () => ({ shape: "ball", diameter: 6, flute: 12 }) });
  ball.seek(1);
  near(at(ball, 30, 20), -4, 0.01);
  near(at(ball, 30, 22), -4 + 3 - Math.sqrt(9 - 4), 0.06);
});

test("each move has its own cutter, and an unknown shape is not guessed", () => {
  const moves = [move([10, 10, -3], [50, 10, -3], { tool: 1 }), move([10, 30, -3], [50, 30, -3], { tool: 2, diameter: 2 })];
  const c = make(moves, { cutterOf: (m) => ({ diameter: m.tool === 1 ? 6 : 2, flute: 12 }) });
  c.seek(2);
  near(at(c, 30, 12), -3, 1e-6);
  assert.equal(at(c, 30, 32), 0);
  assert.equal(make(SLOT, { cutterOf: () => ({ shape: "ball", diameter: 6 }) }), null);
  assert.equal(envelope({ shape: "dovetail", diameter: 10, flute: 5 }), null);
  assert.equal(envelope({ shape: "dovetail", diameter: 10, flute: 5, profile: [[5, 0], [3, 5]] }), null);
});

test("a later step starts from the board that is left", () => {
  const first = make(SLOT);
  first.seek(1);
  const second = make([move([10, 30, -2], [50, 30, -2])], { start: first });
  near(second.volume(), first.volume(), 1);
  second.seek(1);
  near(at(second, 30, 20), -4, 1e-4);
  near(at(second, 30, 30), -2, 1e-6);
});
