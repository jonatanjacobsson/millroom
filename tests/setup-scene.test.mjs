import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as T from "../web/vendor/three.module.js";
import { baseGeometry as base, geometryFor } from "../web/setupgeo.mjs";
import { buildHead, buildFrame } from "../web/setupview.mjs";
import { headBodies, plateBox } from "../web/setupunit.mjs";
import { scanCollisions } from "../web/collide.mjs";
import { blankState, buildJob, missing, stateFromJob } from "../web/draft.mjs";

const TABLE = 28; // bed.z in machine.mjs: the table surface of the scene
const tool = { diameter: 3.5, flute: 12, stickout: 27, holder: 32 };
const near = (a, b, msg, eps = 1e-6) => assert.ok(Math.abs(a - b) < eps, msg + ": " + a + " vs " + b);

// The same placement machine.mjs uses: the head origin is the nut underside (follows Z), the frame sits
// at the table and follows X and Y only.
function scene(job, { cx, cy, nutZ }) {
  const geo = geometryFor(job);
  const head = buildHead(T, geo), frame = buildFrame(T, geo);
  head.group.position.set(cx, cy, nutZ);
  frame.group.position.set(cx, cy, TABLE);
  head.group.updateMatrixWorld(true);
  frame.group.updateMatrixWorld(true);
  const box = (parts, name) => {
    const b = new T.Box3();
    for (const m of parts.meshes) if (m.name === name) b.expandByObject(m);
    assert.ok(!b.isEmpty(), "mesh " + name);
    return b;
  };
  return { geo, head: (n) => box(head, n), frame: (n) => box(frame, n), headParts: head, frameParts: frame };
}

const CASES = [
  { plate: undefined, topNut: 164 },
  { plate: 86, topNut: 186 },
];

for (const c of CASES) {
  for (const down of [0, 100]) {
    test("built geometry matches setup-geometry.json · plate " + (c.plate ?? "default") + " · Z " + down + " mm below top", () => {
      const job = c.plate === undefined ? {} : { plate_height_mm: c.plate };
      const g = geometryFor(job);
      const v = g.visual;
      near(g.z.nut_to_table_at_top, c.topNut, "nut height at Z top");
      const nutZ = TABLE + g.z.nut_to_table_at_top - down, cx = 586.75, cy = 447.05;
      const s = scene(job, { cx, cy, nutZ });
      // Nut: 25 mm over corners, underside at the measured height above the table.
      const nut = s.head("collet nut"), size = nut.getSize(new T.Vector3());
      near(Math.max(size.x, size.y), g.nut.diameter, "nut over corners");
      near(nut.min.z - TABLE, g.z.nut_to_table_at_top - down, "nut underside above table");
      near(nut.getCenter(new T.Vector3()).x, cx, "nut on the cutter axis x");
      near(nut.getCenter(new T.Vector3()).y, cy, "nut on the cutter axis y");
      // Router: flange from 27, wide body from 35, 65 mm, clamp from 78, overall 200.
      near(s.head("flange").min.z - nutZ, g.body.start_above_nut, "flange / body start (27)");
      near(s.head("router body").min.z - nutZ, g.body.start_measured, "wide body start (35)");
      near(s.head("router body").getSize(new T.Vector3()).x, g.body.diameter, "body diameter");
      near(s.head("clamp").min.z - nutZ, g.clamp.start_above_nut, "clamp start (78)");
      near(s.head("router housing").max.z - nutZ, v.router_total_above_nut.value, "overall height above the nut");
      // Plate: underside at its height above the table, measured size, front edge behind the cutter.
      const plate = s.frame("Z plate"), ps = plate.getSize(new T.Vector3());
      near(plate.min.z - TABLE, g.plate.height, "plate underside above table");
      near(ps.x, g.plate.width_x, "plate width");
      near(ps.y, g.plate.depth_y, "plate depth");
      near(ps.z, v.plate.thickness, "plate thickness");
      near(plate.min.y - cy, g.plate.front_from_cutter_centre, "plate front edge behind the cutter centre");
      near((plate.min.x + plate.max.x) / 2, cx, "plate centred on the cutter in X");
      // Rods, screw, side plates and motor stand on the plate and are shifted with it.
      for (const name of ["Z rods", "ball screw", "side plates", "top plate", "Z motor"])
        assert.ok(s.frame(name).min.z >= plate.max.z - 1e-6 || name === "side plates" || name === "Z rods", name);
      near(s.frame("Z rods").min.z - plate.max.z, 0, "rods start on the plate top");
      near(s.frame("Z rods").getSize(new T.Vector3()).z, v.rod.length_above_plate, "rod length");
      near(s.frame("Z motor").getSize(new T.Vector3()).x, v.motor.frame, "motor frame");
      // Collision bodies agree with the built meshes (tip = nut underside - stickout).
      const tipZ = nutZ - tool.stickout;
      const bodies = Object.fromEntries(headBodies(g, tool.stickout).map((b) => [b.name, b]));
      near(tipZ + bodies["collet nut"].c[2] - bodies["collet nut"].len / 2, nut.min.z, "nut body bottom");
      near(tipZ + bodies["clamp"].c[2] - bodies["clamp"].size[2] / 2, s.head("clamp").min.z, "clamp body bottom");
      near(tipZ + bodies["router body"].c[2] - bodies["router body"].len / 2, nutZ + g.body.start_above_nut, "body from 27 mm");
      near(bodies["router body"].r * 2, g.body.diameter, "body body diameter");
      const pb = plateBox([cx, cy], g, TABLE);
      near(pb.min[2], plate.min.z, "plate body bottom");
      near(pb.min[1], plate.min.y, "plate body front");
    });
  }
}

test("plate and Z assembly ignore Z; the head moves with Z; all follow X and Y", () => {
  const job = {};
  const a = scene(job, { cx: 100, cy: 200, nutZ: 190 }), b = scene(job, { cx: 100, cy: 200, nutZ: 120 });
  const c = scene(job, { cx: 130, cy: 150, nutZ: 190 });
  for (const n of ["Z plate", "Z rods", "ball screw", "side plates", "top plate", "Z motor"]) {
    assert.deepEqual(a.frame(n).min.toArray(), b.frame(n).min.toArray(), n + " ignores Z");
    near(c.frame(n).min.x - a.frame(n).min.x, 30, n + " follows X");
    near(c.frame(n).min.y - a.frame(n).min.y, -50, n + " follows Y");
  }
  for (const n of ["collet nut", "router body", "clamp", "router housing"]) {
    near(a.head(n).min.z - b.head(n).min.z, 70, n + " follows Z");
    near(c.head(n).min.x - a.head(n).min.x, 30, n + " follows X");
  }
});

test("Z plate height shifts the whole Z assembly by the difference from 64", () => {
  const a = scene({}, { cx: 0, cy: 0, nutZ: 190 }), b = scene({ plate_height_mm: 86 }, { cx: 0, cy: 0, nutZ: 190 });
  for (const n of ["Z plate", "Z rods", "ball screw", "side plates", "top plate", "Z motor"])
    near(b.frame(n).min.z - a.frame(n).min.z, 22, n);
  assert.equal(geometryFor({}).plate.height, 64);
  assert.equal(geometryFor({ plate_height_mm: null }).plate.height, 64);
  for (const bad of [0, -5, 300, "86", NaN]) assert.throws(() => geometryFor({ plate_height_mm: bad }), /plate_height_mm/);
  // the shared base is never mutated
  assert.equal(base.plate.height, 64);
  assert.equal(base.z.nut_to_table_at_top, 164);
});

test("existing scene agrees with the measured numbers (frame, table, head)", () => {
  const meta = JSON.parse(readFileSync(new URL("../web/elite.json", import.meta.url)));
  const bin = readFileSync(new URL("../web/elite.bin", import.meta.url));
  const bounds = {};
  let off = 0;
  for (const [g, col, n, f] of meta) {
    const v = new Float32Array(bin.buffer.slice(bin.byteOffset + off, bin.byteOffset + off + n * 12));
    off += n * 12 + f * 12;
    const key = g + " " + col, e = bounds[key] ?? (bounds[key] = [[1e9, 1e9, 1e9], [-1e9, -1e9, -1e9]]);
    for (let i = 0; i < n; i++) for (let k = 0; k < 3; k++) {
      e[0][k] = Math.min(e[0][k], v[i * 3 + k]);
      e[1][k] = Math.max(e[1][k], v[i * 3 + k]);
    }
  }
  const [xmin, xmax] = bounds["x body"];
  const cx = 586.75, cy = 447.05; // tool centre in machine.mjs
  const plate = scene({}, { cx, cy, nutZ: TABLE + 164 }).frame("Z plate");
  // The plate hangs below the X carriage and lies inside its footprint; the nut at Z top is within the carriage height.
  assert.ok(plate.min.z < xmin[2], "plate underside " + plate.min.z + " is below the carriage " + xmin[2]);
  assert.ok(plate.min.y > xmin[1] && plate.max.y < xmax[1], "plate inside carriage Y");
  assert.ok(plate.min.x > xmin[0] && plate.max.x < xmax[0], "plate inside carriage X");
  assert.ok(TABLE + 164 > xmin[2] && TABLE + 164 < xmax[2], "nut at Z top within the carriage height");
  near((xmin[0] + xmax[0]) / 2, cx, "carriage centred on the tool x", 1);
});

test("collisions name the router part or the plate", async () => {
  // planar: stock bottom is the table; a 100 mm tall block is above the 64 mm plate
  const high = { stock: [0, 0, -100, 80, 55, 0], fixtures: [], tool };
  const walk = (y, extra = {}) => scanCollisions({ job: { ...high, ...extra }, moves: [
    { line: 3, rapid: true, a0: 0, a1: 0, from: [40, y, 60], to: [40, y, 60] }] });
  const hit = await walk(-30);
  assert.ok(hit.findings.some((f) => f.includes("Z plate") && f.includes("intersects stock")), hit.findings.join("|"));
  assert.equal((await walk(-30, { plate_height_mm: 140 })).findings.some((f) => f.includes("Z plate")), false);
  assert.equal((await walk(-150)).findings.some((f) => f.includes("Z plate")), false);
  // router parts hanging from the tip
  const fixture = (z0, z1) => ({ stock: [0, 0, -12, 80, 55, 0], fixtures: [[30, -10, z0, 50, 10, z1]], tool });
  const at = (job) => scanCollisions({ job, moves: [{ line: 7, rapid: true, a0: 0, a1: 0, from: [40, 0, 0], to: [40, 0, 0] }] });
  const nutZ = tool.stickout;
  const names = async (z0, z1) => (await at(fixture(z0, z1))).findings.join("|");
  assert.match(await names(nutZ + 2, nutZ + 10), /Collet nut intersects fixture 1/);
  assert.match(await names(nutZ + 40, nutZ + 45), /Router body intersects fixture 1/);
  assert.match(await names(nutZ + 100, nutZ + 110), /Clamp intersects fixture 1/);
  assert.match(await names(nutZ + 180, nutZ + 190), /Router housing intersects fixture 1/);
  assert.equal(/Router|Clamp|Collet/.test(await names(nutZ + 210, nutZ + 220)), false);
  // rotary: the nut reaches a jaw, named in the finding
  const rotary = await scanCollisions({
    job: { stock: [0, -20, -20, 100, 20, 20], fixtures: [], tool: { ...tool, stickout: 8 } }, rotary: true,
    moves: [{ line: 9, rapid: true, a0: 0, a1: 0, from: [0, 0, 20], to: [0, 0, 20] }] });
  assert.ok(rotary.findings.some((f) => /Collet nut intersects (jaw|chuck)/.test(f)), rotary.findings.join("|"));
});

test("plate_height_mm: optional form field, old jobs unchanged", () => {
  const job = { material: "m", stock: [0, 0, -12, 80, 55, 0], fixtures: [], tool, rectangle: { x: 1, y: 1, width: 10, height: 10, depth: 2, stepdown: 1, clearance: 5, rpm: 8000, feed: 300, plunge: 90 } };
  const state = stateFromJob(job);
  assert.equal(state.plateHeight, "");
  assert.equal("plate_height_mm" in buildJob({ ...state, brief: "b" }), false);
  const withField = stateFromJob({ ...job, plate_height_mm: 86 });
  assert.equal(withField.plateHeight, "86");
  assert.equal(buildJob({ ...withField, brief: "b" }).plate_height_mm, 86);
  assert.ok(missing({ ...state, plateHeight: "400" }).some((m) => /plate height/.test(m)));
  assert.ok(missing({ ...state, plateHeight: "-1" }).some((m) => /plate height/.test(m)));
  assert.equal(missing({ ...state, plateHeight: "" }).some((m) => /plate height/.test(m)), false);
  delete state.plateHeight; // a state saved before the field existed
  assert.equal("plate_height_mm" in buildJob({ ...state, brief: "b" }), false);
});
