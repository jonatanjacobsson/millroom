import test from "node:test";
import assert from "node:assert/strict";
import { fatLines, setEdgesVisible, edgeState } from "../web/edges.mjs";
import { featureEdges, stairSteps } from "../web/look.mjs";

const cube = {
  p: Float32Array.from([0,0,0, 1,0,0, 1,1,0, 0,1,0, 0,0,1, 1,0,1, 1,1,1, 0,1,1]),
  i: Uint32Array.from([0,2,1, 0,3,2, 4,5,6, 4,6,7, 0,1,5, 0,5,4, 1,2,6, 1,6,5, 2,3,7, 2,7,6, 3,0,4, 3,4,7]),
};

test("a cube has twelve crease edges and one instanced quad per edge", () => {
  const e = featureEdges(cube.p, cube.i, 30);
  assert.equal(e.length / 6, 12);
  const lines = fatLines(e, { width: 1.8 });
  assert.equal(lines.geometry.instanceCount, 12);
  assert.equal(lines.userData.width, 1.8);
});

test("the Edges switch hides and shows every edge object together", () => {
  const lines = fatLines(featureEdges(cube.p, cube.i, 30));
  const root = { traverse: (f) => f(lines) };
  setEdgesVisible(root, false);
  assert.equal(lines.visible, false);
  setEdgesVisible(root, true);
  assert.equal(lines.visible, true);
  assert.equal(edgeState.on, true);
});

// Seven level strips of `wide` mm along Y, each `high` mm lower than the one before, with the upright faces between.
function stair(wide, high) {
  const p = [], i = [];
  const quad = (a, b, c, d) => { const n = p.length / 3; p.push(...a, ...b, ...c, ...d); i.push(n, n + 1, n + 2, n, n + 2, n + 3); };
  for (let k = 0; k < 7; k++) {
    const x = k * wide, z = -k * high;
    quad([x, 0, z], [x + wide, 0, z], [x + wide, 20, z], [x, 20, z]);
    if (k < 6) quad([x + wide, 0, z], [x + wide, 0, z - high], [x + wide, 20, z - high], [x + wide, 20, z]);
  }
  return [Float32Array.from(p), Uint32Array.from(i)];
}
const inside = (e) => { let n = 0; for (let k = 0; k < e.length; k += 6) if (e[k + 1] !== e[k + 4]) n++; return n; };

test("the grid steps of a sloping wall get no lines, a real step keeps them", () => {
  const [p, i] = stair(0.3, 0.5);
  assert.equal(stairSteps(p, i).reduce((a, b) => a + b), i.length / 3 - 2); // all but the untouched top
  assert.equal(inside(featureEdges(p, i, 30, 5)), 2); // both sides of the top strip, nothing on the slope
  const [q, j] = stair(5, 3);
  assert.equal(stairSteps(q, j).reduce((a, b) => a + b), 0);
  assert.equal(inside(featureEdges(q, j, 30, 5)), 14);
});
