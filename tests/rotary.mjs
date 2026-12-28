import test from "node:test";
import assert from "node:assert/strict";
import { segments, rotaryPath } from "../web/toolpath.mjs";
test("two turns about X preserve radius and direction across a pure A block", () => {
  const end = { X: 7, Y: 0, Z: 20, A: -90 };
  const [m] = segments({
    moves: [{ end }, { end: { ...end, A: 630 } }, { end: {} }, { end }],
  });
  const pts = rotaryPath(m);
  assert.equal(pts.length, 145);
  assert.equal(pts[0][1], -20);
  assert.equal(pts[18][2], 20);
  for (const [x, y, z] of pts) {
    assert.equal(x, 7);
    assert.ok(Math.abs(Math.hypot(y, z) - 20) < 1e-8);
  }
});
