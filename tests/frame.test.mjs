import test from "node:test";
import assert from "node:assert/strict";
import * as T from "../web/vendor/three.module.js";
import { bed } from "../web/placement.mjs";
import { rotaryUnitBodies } from "../web/rotaryunit.mjs";
import { BOX, FRAME, boardOrigin, buildTable, frameParts, plainParts, front, sunkOrigin } from "../web/frameunit.mjs";

const meet = (a, b) => [0, 1, 2].every((k) => a[k] < b[k + 3] - 1e-6 && a[k + 3] > b[k] + 1e-6);
const named = (parts, start) => parts.filter((p) => p.name.startsWith(start)).map((p) => p.box);

test("the frame has five boards between six T-tracks, as wide apart as measured", () => {
  const parts = frameParts(), boards = named(parts, "table").slice(0, 5), tracks = named(parts, "T-track");
  assert.equal(tracks.length, 12);
  assert.ok(boards.every((b) => b[5] === bed.z));
  assert.ok(Math.abs(tracks[2][0] - tracks[1][3] - FRAME.bay_width.value) < 1e-9);
  for (const b of boards) for (const t of tracks) assert.ok(!meet(b, t), "a board in a T-track");
});

test("the box stands in the open bay to the right and touches neither track, bearer nor board", () => {
  const parts = frameParts(true), box = named(parts, "box");
  assert.equal(box.length, BOX.bodies.length);
  assert.equal(named(parts, "table").length, 6);
  for (const kind of ["T-track", "bearer", "table", "front tube", "back tube"])
    for (const a of named(parts, kind)) for (const b of box) assert.ok(!meet(a, b), kind + " " + a + " in the box " + b);
});

// A body of the unit in the scene: x along the bar becomes -Y, y becomes X.
function placed(b, stock) {
  const o = sunkOrigin(0), s = b.kind === "cylinder-x"
    ? [b.x0, -b.radius, -b.radius, b.x1, b.radius, b.radius]
    : [0, 1, 2].map((k) => b.center[k] - b.size[k] / 2).concat([0, 1, 2].map((k) => b.center[k] + b.size[k] / 2));
  return [o[0] + s[1], o[1] - s[3], o[2] + s[2], o[0] + s[4], o[1] - s[0], o[2] + s[5]];
}
test("the rotary unit fits in the box: feet on the floor of the grooves, motor in its notch, chuck free", () => {
  const stock = [0, -30, -30, 300, 30, 30], unit = rotaryUnitBodies(stock), box = named(frameParts(true), "box");
  const bodies = [...unit.rotating, ...unit.fixed];
  assert.ok(bodies.length > 15);
  for (const b of bodies) for (const w of box) assert.ok(!meet(placed(b, stock), w), b.name + " in " + w);
  const foot = placed(bodies.find((b) => b.name.startsWith("headstock base")), stock);
  assert.ok(Math.abs(foot[2] - box[2][5]) < 1e-9, "the foot stands on the floor");
  const motor = placed(bodies.find((b) => b.name === "motor"), stock), chuck = placed(bodies.find((b) => b.name.startsWith("chuck")), stock);
  assert.ok(motor[0] > foot[0] && motor[1] > chuck[1], "motor to the right, chuck in front");
});

test("a board lies where the job says, and meshes follow the parts", () => {
  assert.deepEqual(boardOrigin({ middle_x: 570, front_y: -60 }), [bed.cx - 570, front + 60]);
  assert.equal(buildTable(T, true).children.length, frameParts(true).length);
});

test("without the frame there is a plain table, and the box still brings the frame", () => {
  const plain = buildTable(T, false, false);
  assert.equal(plain.name, "plain table");
  assert.equal(plain.children.length, plainParts().length);
  const box = new T.Box3().setFromObject(plain), wood = plainParts()[1].box, boards = frameParts().filter((p) => p.kind === "board").map((p) => p.box);
  assert.ok(Math.abs(box.max.z - bed.z) < 1e-6);
  // its board covers what the boards of the frame cover
  assert.ok(Math.abs(wood[0] - Math.min(...boards.map((b) => b[0]))) < 5 && Math.abs(wood[3] - Math.max(...boards.map((b) => b[3]))) < 5);
  assert.equal(buildTable(T, true, false).children.length, frameParts(true).length);
});
