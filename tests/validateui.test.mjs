import test from "node:test";
import assert from "node:assert/strict";
import { model, progressText, progressFraction, rangeText, motionIndex, target, rangeTarget, groupModel, isTerminal } from "../web/validateui.mjs";

const group = (over = {}) => ({
  id: "g1", kind: "collision", code: "flute_rapid_stock", severity: "collision", part: "flute", target: "stock", count: 3,
  unit: "moves", lines: [[4, 6], [20, 20]], tool: 1,
  worst: { line: 5, nc: "G0 X1", point: [1, 2, 3, 0], depth_mm: 2.04 },
  first: { line: 4, nc: "G0 X0", point: [0, 2, 3, 0] },
  fix: { action: "retract_before_rapid", value: null, unit: "mm", needs_user: false, text: "Retract first" }, ...over,
});
const done = (r) => ({ id: "x", state: "done", result: { stats: { moves: 5, seconds: 0.4 }, not_checked: [], groups: [], ...r } });

test("progress reads as counts of moves", () => {
  const s = { state: "running", progress: { done: 120000, total: 440000, phase: "walk" } };
  assert.equal(progressText(s), "Checking 120,000 of 440,000 moves");
  assert.ok(Math.abs(progressFraction(s) - 120000 / 440000) < 1e-9);
  assert.equal(progressText({ state: "running", progress: { done: 0, total: 0, phase: "trace" } }), "Checking · trace");
  assert.equal(progressText({ state: "queued", ahead: 1 }), "Waiting for 1 other check");
  assert.equal(progressFraction({ state: "running", progress: {} }), null);
});

test("only a finished CLEAN answer with nothing unchecked is called clean", () => {
  assert.equal(model(done({ result: "CLEAN" })).tone, "clean");
  assert.notEqual(model(done({ result: "CLEAN", not_checked: [{ what: "rotary", why: "no unit" }] })).tone, "clean");
  assert.equal(model(done({ result: "INCOMPLETE" })).tone, "unchecked");
  for (const state of ["error", "timeout", "cancelled", "interrupted", "running", "queued", null]) {
    const m = model(state ? { state, error: "x" } : null);
    assert.notEqual(m.tone, "clean", String(state));
  }
  assert.match(model({ state: "interrupted" }).headline, /not checked/);
  assert.match(model(done({ result: "CLEAN" })).detail, /does not authorize machining/);
});

test("collisions come first, then margins, limits and process; missing setup is separate", () => {
  const m = model(done({
    result: "FINDINGS",
    groups: [group({ id: "a", severity: "process", code: "tool_undefined" }), group({ id: "b", severity: "margin", count: 2 }),
      group({ id: "c" }), group({ id: "d", severity: "limit", code: "z_travel_top", part: null, target: null })],
    not_checked: [{ what: "limits.travel", why: "not given" }], review: { missing: ["clearance_z_mm"] },
  }));
  assert.deepEqual(m.sections.map((s) => s.key), ["collision", "margin", "limit", "process"]);
  assert.equal(m.tone, "collision");
  assert.equal(m.headline, "3 collisions in 1 group");
  assert.deepEqual(m.notChecked, ["limits.travel · not given"]);
  assert.deepEqual(m.missing, ["clearance_z_mm"]);
});

test("a group shows count, line ranges, depth and the suggested correction", () => {
  const g = groupModel(group());
  assert.equal(g.title, "Cutter flutes · stock");
  assert.equal(g.countText, "3 moves");
  assert.equal(g.ranges, "L4–6, L20");
  assert.equal(g.depthText, "2.0 mm deep");
  assert.equal(g.fix, "Retract first");
  assert.equal(groupModel(group({ fix: { action: "move_fixture", needs_user: true, text: "" } })).needsUser, true);
  assert.equal(groupModel(group({ severity: "margin", worst: { line: 5, depth_mm: 0.4 } })).depthText, "inside margin by 0.40 mm");
  assert.equal(groupModel(group({ estimated: true })).title, "Cutter flutes · stock (estimated size)");
  assert.equal(rangeText([[1, 1], [2, 3], [4, 4], [5, 5], [6, 9]]), "L1, L2–3, L4, L5 and 1 more");
});

test("a click resolves to a line and a point; a line without a motion goes to the next one", () => {
  const g = groupModel(group());
  assert.deepEqual(target(g), { line: 5, point: [1, 2, 3, 0] });
  assert.deepEqual(target(g, "first"), { line: 4, point: [0, 2, 3, 0] });
  assert.deepEqual(rangeTarget(g, 1), { line: 20, point: null });
  const motion = [{ line: 2 }, { line: 4 }, { line: 7 }];
  assert.equal(motionIndex(motion, 4), 1);
  assert.equal(motionIndex(motion, 5), 2);
  assert.equal(motionIndex(motion, 9), -1);
  assert.equal(motionIndex([], 1), -1);
  assert.ok(isTerminal({ state: "done" }) && !isTerminal({ state: "running" }));
});

test("collisions in an INCOMPLETE answer are shown, and the answer is marked not finished", () => {
  const m = model(done({ result: "INCOMPLETE", groups: [group()], not_checked: [{ what: "limits", why: "not given" }] }));
  assert.equal(m.tone, "collision");
  assert.match(m.headline, /3 collisions.*not fully checked/);
});

test("fixtures are not asked for as missing setup", () => {
  const m = model(done({ result: "INCOMPLETE", review: { missing: ["fixtures", "clearance_z_mm"] } }));
  assert.deepEqual(m.missing, ["clearance_z_mm"]);
});
