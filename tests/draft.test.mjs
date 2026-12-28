import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  DRAFT_KEY,
  GEOMETRY_LABELS,
  TOOL_LABELS,
  TYPES,
  LABELS,
  MORE_TYPES,
  addOp,
  blankState,
  buildJob,
  fieldId,
  fieldsOf,
  loadDraft,
  missing,
  moveOp,
  removeOp,
  saveDraft,
  stateFromJob,
  toolFieldId,
} from "../web/draft.mjs";
import {
  checkExport,
  groupedFindings,
  prepareBlockers,
  sha256Hex,
} from "../web/export.mjs";

const read = (name) => readFileSync(new URL("../web/" + name, import.meta.url), "utf8");
const tool = { name: "6 mm flat", diameter: 6, flute: 12, stickout: 22, holder: 32, rpm_limit: 12000, center_cut: true };
const cut = { depth: 2, stepdown: 1, clearance: 5, rpm: 8000, feed: 300, plunge: 90 };
const job = {
  brief: "Plate",
  material: "Birch plywood",
  stock: [0, 0, -10, 100, 70, 0],
  fixtures: [],
  tool,
  shape: { kind: "circle", x: 50, y: 35, diameter: 32, stepover: 2.4, ...cut },
};
const memory = () => {
  const map = new Map();
  return { getItem: (k) => map.get(k) ?? null, setItem: (k, v) => map.set(k, String(v)) };
};

test("every DOM id is unique, including generated form fields", () => {
  const ids = [...read("index.html").matchAll(/\sid="([^"]+)"/g)].map((m) => m[1]);
  ids.push(...Object.keys(GEOMETRY_LABELS).map(fieldId));
  ids.push(...Object.keys(TOOL_LABELS).map(toolFieldId));
  assert.deepEqual(ids.filter((id, i) => ids.indexOf(id) !== i), []);
  assert.equal(fieldId("diameter"), "shape-diameter");
  assert.equal(toolFieldId("diameter"), "tool-diameter");
});

test("part diameter and cutter diameter stay apart", () => {
  const state = stateFromJob(job);
  const built = buildJob(state);
  assert.equal(built.shape.diameter, 32);
  assert.equal(built.tool.diameter, 6);
  state.tool = { ...tool, diameter: 4 };
  assert.equal(buildJob(state).tool.diameter, 4);
  assert.equal(buildJob(state).shape.diameter, 32);
});

test("a reload restores the job and tool", () => {
  const storage = memory();
  const state = stateFromJob({ ...job, breakthrough_allowance_mm: 0.3 });
  assert.ok(saveDraft(storage, state));
  assert.deepEqual(buildJob(loadDraft(storage)), buildJob(state));
  assert.equal(loadDraft(storage).tool.name, "6 mm flat");
  storage.setItem(DRAFT_KEY, "not json");
  assert.equal(loadDraft(storage), null);
  storage.setItem(DRAFT_KEY, JSON.stringify({ v: 1, ops: [{ type: "nope", name: "", values: {} }] }));
  assert.equal(loadDraft(storage), null);
});

test("a new part has no demo data and lists what is missing", () => {
  const state = blankState();
  for (const key of ["brief", "material", "stock", "fixtures", "allowance", "source"])
    assert.equal(state[key], "");
  assert.equal(state.tool, null);
  assert.equal(state.synthetic, false);
  assert.deepEqual(state.ops[0].values, {});
  const gaps = missing(state);
  for (const word of ["material", "stock", "tool", "Start X", "RPM"])
    assert.ok(gaps.join("|").includes(word), word);
  assert.throws(() => buildJob(state), /Missing/);
});

test("the breakthrough allowance is only sent when typed", () => {
  const state = stateFromJob(job);
  assert.ok(!("breakthrough_allowance_mm" in buildJob(state)));
  state.allowance = "0";
  assert.equal(buildJob(state).breakthrough_allowance_mm, 0);
});

test("one unnamed operation keeps the single-geometry fields", () => {
  const rectangle = { x: 10, y: 10, width: 40, height: 25, ...cut };
  const single = buildJob(stateFromJob({ ...job, shape: undefined, rectangle }));
  assert.deepEqual(single.rectangle, rectangle);
  assert.ok(!single.shape && !single.operations);
  const lua = buildJob(stateFromJob({ ...job, shape: undefined, rectangle, generator: "lua" }));
  assert.equal(lua.generator, "lua");
  assert.deepEqual(lua.rectangle, rectangle);
});

test("operations can be added, edited, reordered and removed", () => {
  const state = stateFromJob(job);
  addOp(state);
  assert.equal(state.active, 1);
  assert.equal(state.ops[1].values.rpm, "8000");
  assert.equal(state.ops[1].values.x, undefined);
  state.ops[1].type = "profile";
  state.ops[1].name = "outline";
  Object.assign(state.ops[1].values, { x: "10", y: "10", width: "70", height: "45", depth: "4", tabs: "false" });
  let built = buildJob(state);
  assert.deepEqual(built.operations.map((o) => o.kind), ["circle", "profile"]);
  assert.ok(!built.shape && !built.rectangle);
  assert.equal(built.operations[1].tabs, false);
  assert.ok(!("tab_width" in built.operations[1]));
  moveOp(state, 1, -1);
  assert.equal(state.active, 0);
  assert.deepEqual(buildJob(state).operations.map((o) => o.kind), ["profile", "circle"]);
  assert.deepEqual(buildJob(stateFromJob(buildJob(state))), buildJob(state));
  removeOp(state, 0);
  built = buildJob(state);
  assert.equal(built.shape.kind, "circle");
  removeOp(state, 0);
  assert.equal(state.ops.length, 1);
  assert.deepEqual(state.ops[0].values, {});
});

test("sheet shapes and unknown fields pass through unchanged", () => {
  const shape = { kind: "sheet", thickness: 12, parts: [{ x: 0, y: 0, width: 50, height: 40 }] };
  assert.deepEqual(buildJob(stateFromJob({ ...job, shape })).shape, shape);
  const extra = { ...job.shape, note: "keep" };
  assert.equal(buildJob(stateFromJob({ ...job, shape: extra })).shape.note, "keep");
  const source = "G21\nM30\n";
  assert.equal(buildJob(stateFromJob({ ...job, shape: undefined, source })).source, source);
});

test("downloaded text must match its SHA-256 and the review", async () => {
  const nc = "G21 G90\r\nG1 X1 F100\n(Ø test)\nM30\n";
  const sha = createHash("sha256").update(Buffer.from(nc, "utf8")).digest("hex");
  assert.equal(await sha256Hex(nc), sha);
  const file = { filename: "BLOCKED-a.nc", nc, sha256: sha, status: "BLOCKED" };
  assert.deepEqual(await checkExport(file, sha), { verified: true });
  await assert.rejects(checkExport({ ...file, nc: nc + " " }, sha), /does not match/);
  await assert.rejects(checkExport(file, "0".repeat(64)), /differs from the reviewed/);
  await assert.rejects(checkExport({ ...file, nc: undefined }), /incomplete/);
});

test("Prepare says why it is unavailable", () => {
  const report = { status: "MANUAL REVIEW", errors: [], missing: [] };
  assert.deepEqual(prepareBlockers({ job, report }), []);
  assert.match(prepareBlockers(null)[0], /No review/);
  const blocked = prepareBlockers({
    job: { ...job, synthetic: true },
    report: { status: "BLOCKED", errors: ["x"], missing: ["rpm_range"] },
  }).join("\n");
  assert.match(blocked, /Synthetic/);
  assert.match(blocked, /BLOCKED · 1 finding · missing rpm_range/);
  const ops = [{ kind: "pocket" }, { kind: "profile" }];
  assert.match(prepareBlockers({ job: { ...job, shape: undefined, operations: ops }, report })[0], /profile/);
  assert.deepEqual(
    prepareBlockers({ job: { ...job, shape: undefined, operations: [{ kind: "pocket" }] }, report }),
    [],
  );
  for (const type of Object.values(TYPES)) assert.ok(type.kind);
});

test("grouped findings are shown when sent and ignored when not", () => {
  assert.equal(groupedFindings({ report: { errors: ["L1 bad"] } }), null);
  assert.equal(groupedFindings({ report: { findings: [] } }), null);
  assert.deepEqual(
    groupedFindings({
      report: {
        findings: [
          { message: "Rapid intersects stock", count: 3, lines: "L10-11, L20" },
          { message: "Tool not confirmed", count: 1, lines: "" },
        ],
      },
    }),
    ["Rapid intersects stock × 3 · L10-11, L20", "Tool not confirmed"],
  );
});

test("operations for shaped cutters go through the form unchanged", () => {
  const ops = [
    { kind: "surface", stepover: 16, ...cut },
    { kind: "contour", x: 10, y: 10, width: 50, height: 30, radius: 4, side: "inside", tabs: false, ...cut },
    { kind: "contour", x: 10, y: 10, diameter: 30, tabs: 5, ...cut },
    { kind: "area", svg: "M0 0 L9 0 L9 9 Z", width: 40, x: 5, y: 5, stepover: 1, ...cut },
    { kind: "vcarve", text: "Åsa & Bo", height: 20, x: 10, y: 20, font: "serif-bold", clearance: 5, rpm: 8000, feed: 300, plunge: 90 },
    { kind: "engrave", points: [[0, 0], [10.5, -2]], ...cut },
    { kind: "edge", x: 0, y: 0, width: 100, height: 70, size: 3, clearance: 5, rpm: 8000, feed: 300, plunge: 90 },
    { kind: "groove", points: [[50, 0], [50, 70]], width: 15, depth: 9, clearance: 5, rpm: 8000, feed: 300, plunge: 90 },
    { kind: "keyhole", x: 50, y: 20, length: 15, angle: 90, depth: 9, clearance: 5, rpm: 8000, feed: 300, plunge: 90 },
    { kind: "drill", points: [[10, 10]], ...cut },
    { kind: "contour", dxf: "0\nSECTION", layer: "cut", width: 80, x: 5, y: 5, lead: 3, ...cut },
    { kind: "contour", x: 1, y: 1, diameter: 30, lead: true, ...cut },
    { kind: "inlay", part: "plug", text: "A", height: 40, x: 10, y: 20, glue_gap: 0.4, proud: 2, ...cut },
    { kind: "edge", points: [[0, 0], [9, 0], [9, 9]], ...cut }, // no field for it: kept as an agent's cut
  ];
  const { shape: _, ...setup } = job;
  const state = stateFromJob({ ...setup, operations: ops });
  assert.deepEqual(state.ops.map((o) => o.type), ["surface", "contour", "contour", "area", "vcarve", "engrave", "edge", "groove", "keyhole", "drill", "contour", "contour", "inlay", "other"]);
  assert.deepEqual(missing(state), []);
  assert.deepEqual(buildJob(state).operations, ops);
});

test("the new operations name what is missing", () => {
  const { shape: _, ...setup } = job;
  for (const type of Object.keys(MORE_TYPES)) {
    const state = stateFromJob(setup);
    state.ops = [{ type, name: "", values: {}, extra: {} }];
    assert.ok(missing(state).length, type);
    for (const key of fieldsOf(state.ops[0])) assert.ok(LABELS[key], key);
  }
  const state = stateFromJob({ ...setup, shape: { kind: "drill", points: [[1, 2]], ...cut } });
  state.ops[0].values.points = "10, 20\n30";
  assert.deepEqual(missing(state), ["Points"]);
});
