import test from "node:test";
import assert from "node:assert/strict";
import { nearPlane, shadowPace } from "../web/look.mjs";

test("the shadows follow in every picture as long as the device keeps up", () => {
  const pace = shadowPace();
  for (let k = 0; k < 600; k++) { pace.picture(k % 2 === 0); assert.ok(pace.due(k * 16)); } // 30 pictures a second
  assert.equal(pace.slow, false);
});

test("a device that leaves out most pictures gets shadows twice a second", () => {
  const pace = shadowPace();
  for (let k = 0; k < 600; k++) pace.picture(k % 5 === 0);
  assert.equal(pace.slow, true);
  const drawn = Array.from({ length: 100 }, (_, k) => k * 16).filter((now) => pace.due(now));
  assert.deepEqual(drawn, [0, 400, 800, 1200]);
});

test("the depth buffer separates faces 0.05 mm apart in every view", () => {
  const step = (z, near) => (z * z) / (near * 2 ** 24);
  for (const d of [100, 700, 1300]) assert.ok(step(d, nearPlane(d)) < 0.05, d + "");
  assert.ok(step(40000, nearPlane(40000, true)) < 0.05);
  assert.equal(nearPlane(8), 0.5);
});
