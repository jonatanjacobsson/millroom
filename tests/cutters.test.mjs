import assert from "node:assert/strict";
import test from "node:test";
import { activeCutters, changesAt, compareCutters, cutterChanges, cutterList, cutterNote, cutterNumbers, gapsOf, jobOf, stateOf, suggestCutter, tableText, tableWishes, withCutters } from "../frontend/src/lib/cutters.js";
import { messageFor } from "../frontend/src/lib/message.js";

const a = { name: "T1 6 mm", diameter: 6, rpm_limit: 24000 }, b = { name: "T2 3 mm", diameter: 3, rpm_limit: 12000 };
const two = ["G21", "(T2 D=3. - ball)", "T1 M6", "S18000 M3", "G1 X10", "T2 (next)", "G1 X20", "M06", "G1 X30", "M30"].join("\n");
const setup = { material: "Pine", stock: [0, 0, -18, 300, 180, 0], fixtures: [] };

test("a cutter is in the router from M6, not from T", () => {
  assert.deepEqual(activeCutters(two), [0, 0, 1, 1, 1, 1, 1, 2, 2, 2]);
  assert.deepEqual(cutterNumbers("(T9 M6)\nG0 X1 ; T3 M6\nM60"), []);
  assert.deepEqual(cutterNumbers("M6 T05"), [5]);
});

test("cutters follow their numbers, from a list or an object", () => {
  assert.deepEqual(withCutters({ ...setup, tools: [{ number: 2, ...b }, { number: 1, ...a }] }, two).tools, { 1: a, 2: b });
  assert.equal(withCutters({ ...setup, tools: { 1: a, 2: b } }, two).tool, a);
  const one = "T5 M6\nG1 X1";
  assert.equal(withCutters({ ...setup, tool: a }, one).tools, undefined, "one cutter keeps the plain job");
  assert.deepEqual(cutterList({ tool: a, tools: { 1: a } }, two), [{ n: 1, tool: a, line: 3 }, { n: 2, tool: null, line: 8 }]);
});

test("a cutter that comes back is fitted again", () => {
  const source = "T1 M6\nG1 X1\nT2 M6\nG1 X2\nT1 M6\nG1 X3";
  assert.deepEqual(cutterChanges({ tools: { 1: a, 2: b } }, source).map((c) => [c.n, c.line]), [[1, 1], [2, 3], [1, 5]]);
  assert.deepEqual(cutterList({ tools: { 1: a, 2: b } }, source).map((c) => c.n), [1, 2]);
  assert.deepEqual(cutterChanges({ tool: a }, "G1 X1"), [{ n: null, tool: a, line: 1 }]);
});

test("the draft asks for every cutter and gives the same job back", () => {
  const job = { ...setup, synthetic: false, brief: "Lid", source: two, tool: a, tools: { 1: a, 2: b } };
  assert.deepEqual(jobOf(stateOf(job)), job);
  assert.deepEqual(gapsOf(stateOf({ ...job, tools: { 1: a } })), ["cutter number 2"]);
});

test("a cutter is suggested only when something points at it", () => {
  assert.equal(cutterNote(two, 2), "T2 D=3. - ball");
  assert.equal(suggestCutter(2, two, [a, b]), b);
  assert.equal(suggestCutter(2, two, [a], { 2: a }), null, "last time's cutter has another diameter than the file says");
  assert.equal(suggestCutter(1, two, [{ ...a, name: "Six" }], { 1: a }), a);
  assert.equal(suggestCutter(1, two, [{ ...a, name: "T11 six" }]), null);
});

test("following names the change it waits at and the next one", () => {
  const at = [{ n: 1, t: 0 }, { n: 2, t: 300 }, { n: 1, t: 600 }];
  assert.deepEqual(changesAt(at, { time: 100, state: "running" }), { near: null, next: at[1] });
  assert.deepEqual(changesAt(at, { time: 290, state: "operator" }), { near: at[1], next: at[2] });
  assert.deepEqual(changesAt(at, { time: 450, state: "operator" }), { near: null, next: at[2] });
  assert.deepEqual(changesAt(at, { time: 100, state: "stopped" }), { near: null, next: null });
});

test("the message for the agent has the words, the setup and the exact findings", () => {
  const text = messageFor({
    title: "Lid", job: setup, report: { status: "BLOCKED", sha256: "abc" }, cutters: [{ n: 1, tool: a }, { n: 2, tool: null }], said: " deeper ", line: 5, lines: two.split("\n"),
    fix: [{ exact: "Rapid intersects stock", lines: "L9", line: 9 }], groups: [{ title: "Shank in wood", ranges: "L5-7", fix: "cut less deep" }],
  });
  for (const part of ["What I want: deeper", "I am looking at line 5.\n  L5: G1 X10", "[0,0,-18,300,180,0]", "T2: sizes not known", "- Shank in wood · L5-7 · cut less deep\n  L5: G1 X10", "- Rapid intersects stock · L9\n  L9: G1 X30", "ask me first", "abc"]) assert.ok(text.includes(part), part);
  const open = messageFor({ title: "Lid", job: { ...setup, tools: { 2: b } }, report: { status: "BLOCKED", sha256: "abc" }, unfinished: true });
  assert.match(open, /did not finish/);
  assert.doesNotMatch(open, /found nothing/);
  assert.ok(open.includes('job.tools, by its number in the program: {"2":'));
});

test("the program's cutters are set beside the machine's list", () => {
  const cutters = [{ n: 5, tool: { name: "6 mm upcut", diameter: 6 } }, { n: 2, tool: { diameter: 3.5 } }, { n: 9, tool: null }, { n: null, tool: {} }];
  const rows = compareCutters(cutters, [{ index: 5, name: "6mm upcut", diameter: 0 }, { index: 2, name: "3 mm", diameter: 3 }, { index: 9, name: "" }]);
  assert.deepEqual(rows.map((r) => r.there), ["6mm upcut", "3 mm, 3 mm", ""]);
  assert.deepEqual(rows.map((r) => !!r.warn), [false, true, true]);
});

test("only what was changed in the machine's list is asked for", () => {
  const rows = [{ index: 1, name: "Planfras", diameter: 34.9, flutes: 0, type: null, notes: "" }];
  const as = (row) => Object.fromEntries(["name", "diameter", "type", "flutes", "notes"].map((k) => [k, tableText(row, k)]));
  assert.deepEqual(tableWishes(rows, { 1: as(rows[0]) }), []);
  assert.deepEqual(tableWishes(rows, { 1: { ...as(rows[0]), name: "Planfras 35 ", diameter: "35" } }), [{ index: 1, name: "Planfras 35", diameter: 35 }]);
  assert.deepEqual(tableWishes(rows, { 1: { ...as(rows[0]), diameter: "" } }), [{ index: 1, diameter: 0 }]);
  assert.deepEqual(tableWishes(rows, { 6: { ...as(undefined), name: "6mm downcut", diameter: "6" } }), [{ index: 6, name: "6mm downcut", diameter: 6 }]);
});
