import assert from "node:assert/strict";
import test from "node:test";
import { ICONS } from "../frontend/src/lib/cutterart.js";
import { etaText, expect, learn, progress, STAGES } from "../frontend/src/lib/eta.js";
import { BOARD, cutterOf, Mill, sectionsOf } from "../frontend/src/lib/milling.js";

test("the bar only goes forward and never fills by an estimate", () => {
  const e = expect(200000);
  let last = -1;
  for (const stage of STAGES) for (let t = 0; t < e[stage] * 6; t += e[stage] / 7) {
    const { part } = progress(e, stage, t);
    if (t <= e[stage]) assert.ok(part >= last - 1e-9 || t === 0, stage + " " + t);
    assert.ok(part < 1);
    last = part;
  }
  assert.ok(progress(e, "draw", 0).part > progress(e, "check", 1e9).part);
});

test("the time left counts down, and says so when the estimate was wrong", () => {
  const e = expect(1000000);
  const at = (ms) => progress(e, "check", ms);
  assert.ok(at(0).left > at(4000).left);
  assert.match(etaText(at(0)), /^About \d+ seconds left$/);
  assert.equal(etaText(at(e.check * 1.3 + 1001)), "Taking longer than expected");
  assert.equal(etaText({ left: 400 }), "Nearly done");
  assert.equal(etaText({ left: 180000 }), "About 3 minutes left");
});

test("a counted download gives its own time", () => {
  const { left, late } = progress(expect(2000), "receive", 30000, 0.75);
  assert.ok(left > 10000 && left < 12000);
  assert.equal(late, false);
});

test("a slow server is learned, a short program is not counted", () => {
  const speed = learn({}, 100000, { check: expect(100000).check * 5 });
  assert.equal(Math.round(speed.check), 5);
  assert.equal(expect(200000, speed).check, expect(200000).check * speed.check);
  assert.equal(learn(speed, 100, { check: 9e9 }), speed);
  assert.equal(learn(speed, 100000, {}).check, speed.check);
});

const tool = (shape, diameter, name = shape) => ({ shape, diameter, name });
test("the picture has the cutters and the work of the job", () => {
  const several = sectionsOf({}, ["face", "upcut", "vee", "upcut", "drill"].map((s, i) => ({ n: i + 1, tool: tool(s, 6) })));
  assert.deepEqual(several.map((s) => [s.shape, s.style]), [["face", "flatten"], ["upcut", "pocket"], ["vee", "grooves"], ["upcut", "outline"]]);
  const one = sectionsOf({ tool: tool("upcut", 6), operations: [{ kind: "pocket" }, { kind: "circle", diameter: 6 }, { kind: "pocket" }] });
  assert.deepEqual(one.map((s) => s.style), ["pocket", "holes"]);
  assert.equal(sectionsOf({ tool: tool("ball", 6), source: "G0" })[0].style, "carve");
  // A replay has no job, and a cutter in the program may be unknown.
  assert.equal(sectionsOf(null)[0].shape, "straight");
  assert.equal(sectionsOf({}, [{ n: 1, tool: null }, { n: 2, tool: tool("mystery", 6) }]).length, 2);
});

test("every cutter shape cuts its board, stays in it and starts on a new one", () => {
  for (const shape of Object.keys(ICONS)) for (const diameter of [1, 6, 60]) {
    const mill = new Mill(sectionsOf({ tool: tool(shape, diameter) }));
    let boards = 0, cut = 0;
    for (let k = 0; k < 60 * 60 && !boards; k++) {
      mill.step(1 / 60);
      cut = Math.max(cut, -Math.min(...mill.wood));
      assert.ok(Number.isFinite(mill.x + mill.z));
      if (mill.shift > 0) boards++;
    }
    assert.ok(cut > 1 && cut <= BOARD.t, shape + " " + diameter + " cuts " + cut);
    assert.equal(boards, 1, shape + " gets to the next board within a minute");
    assert.ok(mill.wood.every((z) => z === 0));
  }
});

test("a V cutter leaves a V and a flat one a flat bottom", () => {
  const vee = cutterOf(tool("vee", 12)).leaves, flat = cutterOf(tool("upcut", 6)).leaves;
  assert.ok(vee.every((z, i) => !i || z > vee[i - 1]));
  assert.ok(flat.every((z) => z === 0));
});
