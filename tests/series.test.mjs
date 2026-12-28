import test from "node:test";
import assert from "node:assert/strict";
import { projectsOf, stem, stepsOf } from "../web/series.mjs";
import { blankState, buildJob, stateFromJob, missing } from "../web/draft.mjs";
import { suggestRemoteName } from "../web/controller.mjs";

test("steps before the open one count as cut", () => {
  const rows = [{ number: 88, steps: [{ step: 1 }, { step: 2 }, { step: 3 }] }];
  assert.deepEqual(stepsOf(rows, { number: 88, step: 2 }).map((s) => s.state), ["cut", "now", "next"]);
  assert.deepEqual(stepsOf(rows, null), []);
  assert.equal(stem("088-01-dragon.nc"), "088-01-dragon");
});

test("the form keeps the series fields, and half a series is missing", () => {
  const job = { brief: "x", material: "Pine", stock: [0, 0, 0, 9, 9, 9], tool: { name: "t" }, source: "G0 Z5", series: { number: 88, step: 2, name: "dragon", turned: "x" } };
  assert.deepEqual(buildJob(stateFromJob(job)).series, job.series);
  assert.equal(buildJob(stateFromJob({ ...job, series: undefined })).series, undefined);
  assert.ok(missing({ ...stateFromJob(job), seriesStep: "" }).some((m) => /step in the job series/.test(m)));
  assert.equal(blankState().seriesNumber, "");
});

test("a downloaded step is stored under its series name", () => {
  assert.equal(suggestRemoteName("088-01-dragon-BLOCKED-1a2b3c4d.nc"), "088-01-dragon.nc");
  assert.equal(suggestRemoteName("BLOCKED-dragon-1a2b3c4d.nc"), "BLOCKED-dragon-1a2b3c4d.nc");
});

test("boards are listed under the project they belong to", () => {
  const board = (number, names, more) => ({ number, steps: names.map((name, i) => ({ step: i + 1, name, file: number + ".nc", stock: [0, 0, -12, 300, 230, 0] })), ...more });
  const out = projectsOf([
    board(100, ["ball seat 6 mm"], { project: "Ball", board: "Seat", picture: "product-1a2b3c4d.jpg" }),
    board(99, ["dragon 6 mm", "dragon ball"]),
    board(98, ["ball half 6 mm", "ball half 6 mm loose", "ball half fine"], { project: "Ball", board: "Halves" }),
  ]);
  assert.deepEqual(out.map((p) => [p.name, p.boards.map((b) => b.number)]), [["Ball", [98, 100]], ["Dragon", [99]]]);
  assert.deepEqual(out[0].boards[0].steps.map((s) => s.short), ["6 mm", "6 mm loose", "Fine"]);
  assert.deepEqual(out.map((p) => p.picture), ["/api/series/100/product-1a2b3c4d.jpg", ""]);
  assert.equal(out[0].boards[1].size, "300 × 230 × 12 mm");
  const bar = { number: 1, steps: [{ step: 1, name: "bar", file: "1.nc", stock: [0, -25, -25, 120, 25, 25], section: { width: 40, height: 30 } }] };
  assert.equal(projectsOf([bar])[0].boards[0].size, "120 × 40 × 30 mm");
});
