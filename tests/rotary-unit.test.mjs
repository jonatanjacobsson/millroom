import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { rotaryUnit, rotaryUnitBodies, jawSeat, rotateAboutX, heightConflict, plateClearance, zPlateBox, jawOpening, dims, status, NOTICE, TO_MEASURE } from "../web/rotaryunit.mjs";
import { material } from "../web/toolpath.mjs";
import { scanCollisions } from "../web/collide.mjs";
import { baseGeometry as geo, geometryFor } from "../web/setupgeo.mjs";

const stock = [0, -20, -20, 100, 20, 20];

test("dimension table: generated module matches the JSON source", () => {
  const table = JSON.parse(readFileSync(new URL("../research/rotary/dimensions.json", import.meta.url)));
  for (const [k, d] of Object.entries(table)) {
    if (k.startsWith("_")) continue;
    assert.equal(dims[k], d.v, k);
    assert.equal(status[k], d.status, k);
    assert.ok(["drawing", "listing", "estimated", "unknown", "owner-measured", "photo"].includes(d.status), k);
  }
  assert.equal(dims.centerHeight, 65);
  assert.match(NOTICE, /not measured/);
  assert.equal(TO_MEASURE.length, 5);
});

test("fixed and rotating parts are separate bodies", () => {
  const { parts } = rotaryUnit(stock);
  const rot = parts.filter((p) => p.group === "rotating").map((p) => p.name);
  const fix = parts.filter((p) => p.group === "fixed").map((p) => p.name);
  for (const n of ["chuck body", "jaw 1", "jaw 4", "chuck flange", "spindle", "pulley", "live center cone"]) assert.ok(rot.includes(n), n);
  for (const n of ["headstock base", "headstock housing", "motor plate", "motor", "belt",
    "tailstock base", "tailstock body", "quill", "handwheel", "quill lock", "live center body"]) assert.ok(fix.includes(n), n);
  assert.equal(rot.filter((n) => fix.includes(n)).length, 0);
  const bodies = rotaryUnitBodies(stock);
  assert.ok(bodies.rotating.length && bodies.fixed.length);
  assert.ok(bodies.rotating.every((b) => b.group === "rotating") && bodies.fixed.every((b) => b.group === "fixed"));
});

test("jaws close on the stock diameter and report the listed range", () => {
  for (const r of [15, 20, 35, 40]) {
    const { parts, info } = rotaryUnit([0, -r, -r, 80, r, r]);
    assert.equal(info.opening.radius, r);
    for (const j of parts.filter((p) => p.name.startsWith("jaw"))) {
      // one of the three steps holds, and no jaw sticks out farther than measured
      const from = j.prims.map((p) => Math.hypot(p.c[1], p.c[2]) - p.size[1] / 2), to = j.prims.map((p) => Math.hypot(p.c[1], p.c[2]) + p.size[1] / 2);
      assert.ok(from.some((v) => Math.abs(v - r) < 1e-9), "a step of the jaw on the stock surface");
      assert.ok(Math.max(...to) <= dims.jawReach + 1e-9);
      // the end of the bar rests at most on the step below
      for (const [i, p] of j.prims.entries()) if (from[i] < r - 1e-9) assert.ok(p.c[0] + p.size[0] / 2 <= 1e-9);
    }
  }
  assert.equal(jawOpening(20).inRange, true);
  assert.equal(jawOpening(10).inRange, false);
  assert.ok(rotaryUnit([0, -50, -50, 80, 50, 50]).info.warnings.length > 0);
});

test("jaws grip the stock end and the tailstock follows the stock end", () => {
  for (const len of [60, 100, 250]) {
    const s = [10, -20, -20, 10 + len, 20, 20];
    const { info } = rotaryUnit(s);
    assert.ok(Math.abs(info.front - (s[0] + info.gripLength)) < 1e-9);
    assert.ok(Math.abs(info.face + info.jawProjection - info.front) < 1e-9);
    assert.ok(Math.abs(info.tip - (s[3] - dims.centerDepth)) < 1e-9);
    assert.ok(info.quillExtension <= dims.quillStroke && info.quillOk);
  }
});

test("rotation direction matches material()", () => {
  const p = [5, 12, -3];
  for (const a of [0, 30, 90, -90, 200, 720 + 15]) {
    const machine = rotateAboutX(p, a);
    const back = material(machine, a);
    for (let k = 0; k < 3; k++) assert.ok(Math.abs(back[k] - p[k]) < 1e-9);
  }
  const quarter = rotateAboutX([0, 1, 0], 90);
  assert.ok(Math.abs(quarter[1]) < 1e-12 && Math.abs(quarter[2] - 1) < 1e-12);
});

test("placement: axis at the center height above the base plate and fixed parts left of the stock", () => {
  const { parts } = rotaryUnit(stock);
  const base = parts.find((p) => p.name === "headstock base").prims[0];
  assert.ok(Math.abs(base.c[2] - base.size[2] / 2 + dims.centerHeight) < 1e-9, "plate bottom at -center height");
  // Drawing D1: 115 mm overall height = 65 center height + the 100 mm chuck radius 50.
  assert.equal(dims.centerHeight + dims.chuckDia / 2, dims.headTotalH);
  const housing = parts.find((p) => p.name === "headstock housing").prims[0];
  assert.equal(housing.size[1], 84);
  assert.ok(Math.abs(housing.c[2] - housing.size[2] / 2 + dims.centerHeight - dims.housingBottom) < 1e-9);
  const motor = parts.find((p) => p.name === "motor").prims[0];
  assert.ok(motor.c[1] - motor.size[1] / 2 > housing.size[1] / 2, "motor sits beside the block");
  const tail = parts.find((p) => p.name === "tailstock body").prims[0];
  assert.equal(tail.size[0], dims.tailBodyL);
  assert.equal(dims.tailTop + dims.centerHeight, dims.tailTotalH);
  assert.ok(tail.c[0] - tail.size[0] / 2 > stock[3]);
  const chuck = parts.find((p) => p.name === "chuck body").prims[0];
  assert.equal(chuck.r, dims.chuckDia / 2);
  assert.ok(chuck.c[0] + chuck.len / 2 < stock[3] && chuck.c[0] < stock[0] + dims.gripLength);
});

test("collision bodies are simple, flagged, and cover the unit", () => {
  const { rotating, fixed, info } = rotaryUnitBodies(stock);
  for (const b of [...rotating, ...fixed]) {
    assert.ok(b.kind === "cylinder-x" || b.kind === "oriented-box", b.name);
    assert.equal(typeof b.estimate, "boolean");
  }
  assert.ok(fixed.some((b) => b.name === "quill" && b.estimate));
  assert.ok(rotating.some((b) => b.name === "chuck body 1" && !b.estimate));
  assert.equal(rotating.filter((b) => b.name.startsWith("jaw")).length, 16);
  assert.ok(info.tip < stock[3]);
});

const tool = { diameter: 6, flute: 12, stickout: 22, holder: 32 };
const move = (extra) => ({ line: 5, rapid: false, a0: 0, a1: 0, ...extra });

test("fixed tailstock stays put while jaws turn with A in the scan", async () => {
  const job = { stock, fixtures: [], tool };
  // Cutter touching the live center cone at A=0 and A=90: tailstock is hit at both, regardless of A.
  for (const a of [0, 90]) {
    const r = await scanCollisions({ job, rotary: true, moves: [move({ from: [105, 0, 4], to: [105, 0, 4], a0: a, a1: a })] });
    assert.ok(r.findings.some((f) => f.includes("live center")), "A=" + a + " " + r.findings.join("|"));
  }
  // A jaw sits on +Y at A=0: a cutter at y=48 hits it; at A=90 the jaw has turned to +Z, so y=48 is free.
  const at = (a) => scanCollisions({ job, rotary: true,
    moves: [move({ from: [0, 48, 0], to: [0, 48, 0], a0: a, a1: a })] });
  assert.ok((await at(0)).findings.some((f) => f.includes("jaw")));
  assert.equal((await at(90)).findings.some((f) => f.includes("jaw 1")), false);
  const turned = await scanCollisions({ job, rotary: true, moves: [move({ from: [0, 0, 28], to: [0, 0, 28], a0: 90, a1: 90 })] });
  assert.ok(turned.findings.some((f) => f.includes("jaw")), "jaw 1 reached at +Z after a quarter turn");
});

test("the script writes the listing and both STL files of the unit as it is drawn now", () => {
  const dir = mkdtempSync(join(tmpdir(), "millroom-rotary-"));
  try {
    execFileSync(process.execPath, [fileURLToPath(new URL("../scripts/rotary_model.mjs", import.meta.url)), "--out", dir]);
    const listed = JSON.parse(readFileSync(join(dir, "unit.json")));
    assert.deepEqual(listed.parts.map((p) => p.name), rotaryUnit(listed.stock).parts.map((p) => p.name));
    assert.ok(existsSync(join(dir, "rotary_unit_fixed.stl")) && existsSync(join(dir, "rotary_unit_rotating.stl")));
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("Z plate conflict is computed from setup-geometry.json and stays not verified", () => {
  const g = geo.plate.front_from_cutter_centre;
  assert.equal(plateClearance(50), g - 50);
  assert.equal(plateClearance(36), g - 36);
  const text = heightConflict(dims, 36);
  assert.match(text, /^Not verified/);
  assert.ok(text.includes("by " + (g - 50) + " mm"));
  assert.ok(text.includes("by " + (g - 36) + " mm"));
  assert.match(text, /not Z/);
  assert.equal(heightConflict({ ...dims, centerHeight: 200 }, 36), null);
  assert.equal(rotaryUnit([0, -36, -36, 80, 36, 36]).info.heightConflict, heightConflict(dims, 36));
  assert.doesNotMatch(text, /dust boot/);
  // A higher plate (job plate_height_mm) clears the chuck: underside 65+50+ above the axis plane.
  assert.equal(heightConflict(dims, 36, geometryFor({ plate_height_mm: 200 })), null);
});

test("Z plate follows X and Y, never Z", () => {
  const a = zPlateBox([10, 5, 40]), b = zPlateBox([10, 5, -3]), c = zPlateBox([30, 15]);
  assert.deepEqual(a, b);
  assert.equal(c.min[0] - a.min[0], 20);
  assert.equal(c.min[1] - a.min[1], 10);
  assert.equal(c.min[2], a.min[2]);
  assert.equal(a.min[1] - 5, geo.plate.front_from_cutter_centre);
  assert.equal(a.max[0] - a.min[0], geo.plate.width_x);
  assert.equal(a.max[1] - a.min[1], geo.plate.depth_y);
  assert.equal(a.min[2], geo.plate.height - dims.centerHeight);
  assert.ok(rotaryUnitBodies(stock).follower.some((f) => f.name === "Z plate" && f.estimate));
});

test("scan: plate touches the stock once the cutter is the clearance to the front", async () => {
  const job = { stock: [0, -36, -36, 100, 36, 36], fixtures: [], tool };
  const clear = geo.plate.front_from_cutter_centre - 36;
  const run = (y, z = 80) => scanCollisions({ job, rotary: true, moves: [move({ from: [50, y, z], to: [50, y, z], rapid: true })] });
  const stockHit = async (y) => (await run(y)).findings.some((f) => f.includes("Z plate") && f.endsWith("stock"));
  assert.equal((await run(0)).findings.some((f) => f.includes("Z plate")), false);
  assert.equal(await stockHit(-(clear - 0.5)), false);
  const jawClear = geo.plate.front_from_cutter_centre - jawSeat(36).outer;
  assert.ok((await run(-(jawClear + 1))).findings.some((f) => f.includes("Z plate") && f.includes("jaw")));
  const hit = await run(-(clear + 0.5));
  assert.ok(hit.findings.some((f) => f.includes("Z plate") && f.includes("stock")), hit.findings.join("|"));
  assert.ok((await run(-(clear + 0.5), 200)).findings.some((f) => f.includes("Z plate")), "Z does not change it");
  // A higher plate (job plate_height_mm) passes over the rotary stock.
  const high = await scanCollisions({ job: { ...job, plate_height_mm: 200 }, rotary: true,
    moves: [move({ from: [50, -(clear + 0.5), 80], to: [50, -(clear + 0.5), 80], rapid: true })] });
  assert.equal(high.findings.some((f) => f.includes("Z plate")), false);
});

test("the jaws stand on the flats of a tenon, and the bar is drawn with it", async () => {
  const bar = [0, -50, -50, 150, 50, 50], tenon = { width: 60, height: 40, length: 45 };
  const jaws = (opts) => rotaryUnit(bar, opts).info.seats;
  jaws({ tenon }).forEach((q, j) => assert.deepEqual([q.step, q.tip], j % 2 ? [1, 3] : [1, 13]));
  jaws({}).forEach((q) => assert.deepEqual([q.step, q.outer], [2, 63]));
  const T = await import("../web/vendor/three.module.js"), { squareBar } = await import("../web/rotaryview.mjs");
  const g = squareBar(T, bar, { width: 80, height: 60, tenon });
  g.computeBoundingBox();
  assert.deepEqual([g.boundingBox.min.toArray(), g.boundingBox.max.toArray()], [[0, -40, -30], [150, 40, 30]]);
  const p = g.getAttribute("position").array, low = [];
  for (let i = 0; i < p.length; i += 3) if (p[i] < 44) low.push(Math.abs(p[i + 1]));
  assert.equal(Math.max(...low), 30);
});

test("the motor turns six times for one turn of A, and the teeth of the belt stay in the grooves of both pulleys", async () => {
  const T = await import("../web/vendor/three.module.js"), { buildRotaryUnit, beltPath } = await import("../web/rotaryview.mjs");
  const path = beltPath(), u = buildRotaryUnit(T, stock), teeth = u.fixed.getObjectByName("belt · teeth"), m = new T.Matrix4(), p = new T.Vector3();
  assert.ok(Math.abs(path.length - 5 * dims.beltTeeth) < 0.3, "HTD 350-5M: " + path.length);
  assert.equal(dims.pulleyTeeth / dims.motorPulleyTeeth, dims.gearRatio);
  const off = (angle, count) => { const s = (2 * Math.PI) / count, r = ((angle % s) + s) % s; return Math.min(r, s - r) * ((count * 5) / (2 * Math.PI)); };
  for (const a of [0, 7, 90, -123.4, 3600.5]) {
    u.turn(a);
    const A = (a * Math.PI) / 180, on = [0, 0];
    assert.ok(Math.abs(u.motorTurns.rotation.x - 6 * A) < 1e-9);
    for (let i = 0; i < teeth.count; i++) {
      teeth.getMatrixAt(i, m); p.setFromMatrixPosition(m);
      const big = Math.hypot(p.y, p.z), small = Math.hypot(p.y - dims.motorY, p.z - dims.motorZ);
      if (Math.abs(big - path.R) < 1e-3) { on[0]++; assert.ok(off(Math.atan2(p.z, p.y) - A, 60) < 0.3, "spindle pulley at A" + a); }
      if (Math.abs(small - path.r) < 1e-3) { on[1]++; assert.ok(off(Math.atan2(p.z - dims.motorZ, p.y - dims.motorY) - 6 * A - u.motorPhase, 10) < 0.3, "motor pulley at A" + a); }
    }
    assert.ok(on[0] >= 38 && on[1] >= 3, on.join());
  }
});

test("the drawn unit stays inside the bodies of the check, apart from wires and small parts", async () => {
  const T = await import("../web/vendor/three.module.js"), { buildRotaryUnit } = await import("../web/rotaryview.mjs");
  const u = buildRotaryUnit(T, stock), bodies = rotaryUnitBodies(stock), v = new T.Vector3();
  const inside = (b) => b.kind === "cylinder-x" ? v.x > b.x0 - 0.6 && v.x < b.x1 + 0.6 && Math.hypot(v.y, v.z) < b.radius + 0.6
    : (() => { const c = Math.cos(-b.rotationX), s = Math.sin(-b.rotationX), y = v.y * c - v.z * s, z = v.y * s + v.z * c, r = Math.hypot(b.center[1], b.center[2]);
      const at = b.rotationX ? [b.center[0], r, 0] : b.center; return [v.x, y, z].every((q, k) => Math.abs(q - at[k]) < b.size[k] / 2 + 0.6); })();
  for (const [name, group] of [["jaws · jaw", "rotating"], ["chuck body · chuck", "rotating"], ["live center body · ground", "fixed"], ["motor · cap", "fixed"]]) {
    const g = u[group].getObjectByName(name).geometry.attributes.position, all = [...bodies.rotating, ...bodies.fixed];
    for (let i = 0; i < g.count; i++) { v.fromBufferAttribute(g, i); assert.ok(all.some(inside), name + " " + v.toArray().map((q) => q.toFixed(1))); }
  }
});

test("the tailstock is drawn with the sizes read from the owner's photos", async () => {
  const T = await import("../web/vendor/three.module.js"), { buildRotaryUnit } = await import("../web/rotaryview.mjs");
  const u = buildRotaryUnit(T, stock), g = u.fixed.getObjectByName("tailstock · blasted"), floor = -dims.centerHeight, tf = u.info.tailFront;
  g.material.side = T.DoubleSide;
  const ray = new T.Raycaster(), hits = (from, way) => { ray.set(new T.Vector3(...from), new T.Vector3(...way)); return ray.intersectObject(g).map((h) => h.point); };
  const wide = (up) => { const y = hits([tf + 40, -200, floor + up], [0, 1, 0]).map((p) => p.y); return Math.max(...y) - Math.min(...y); };
  const near = (a, b, what) => assert.ok(Math.abs(a - b) < 0.1, what + " " + a);
  near(wide(10), 100, "foot"); near(wide(30), 42, "neck"); near(wide(80), 50, "block");
  const down = (x, y) => hits([x, y, 100], [0, 0, -1]).map((p) => p.z - floor);
  near(Math.max(...down(tf + 40, 45)), 15, "foot thickness");
  near(Math.min(...down(tf + 40, 0)), 4.8, "hollow under the foot");
  for (const x of [20, 60, 100]) for (const s of [-1, 1]) {
    assert.equal(down(tf + x, s * 40).length, 0, "slot " + x);
    assert.equal(down(tf + x, s * 25.6).length > 0, true, "slot ends 24 mm in");
  }
});

test("the levers of the tailstock reach neither the unit nor the box", async () => {
  const T = await import("../web/vendor/three.module.js"), { MeshBVH } = await import("../web/vendor/three-mesh-bvh.module.js"), { buildRotaryUnit, HOLD } = await import("../web/rotaryview.mjs");
  const box = JSON.parse(readFileSync(new URL("../web/rotary-box.json", import.meta.url), "utf8")), wall = (name) => box.bodies.find((b) => b.name === name).box;
  assert.equal(buildRotaryUnit(T, stock).fixed.getObjectByName("tailstock levers · black"), undefined, "only in the box");
  const u = buildRotaryUnit(T, stock, { hold: true }), p = new T.Vector3(), floor = -dims.centerHeight, foot = floor + dims.tailBaseT;
  const lever = u.fixed.getObjectByName("tailstock levers · black").geometry.attributes.position, gaps = {};
  u.fixed.traverse((o) => {
    if (!o.isMesh || !/^(tailstock|handwheel) · /.test(o.name)) return;
    const tree = new MeshBVH(o.geometry);
    for (let i = 0; i < lever.count; i++) {
      p.fromBufferAttribute(lever, i);
      if (p.z < foot + HOLD.top + 6) continue; // where it presses on the foot
      const away = tree.closestPointToPoint(p).distance, key = o.name + (p.y > 0 ? " motor side" : " other side");
      gaps[key] = Math.min(gaps[key] ?? 1e9, away);
    }
  });
  const y = Array.from({ length: lever.count }, (_, i) => lever.getY(i)), axis = box.axis.x;
  gaps["left wall"] = Math.min(...y) - (wall("box side, left")[3] - axis); gaps["right wall"] = wall("box side, right, front")[0] - axis - Math.max(...y);
  if (process.env.GAPS) console.log(gaps);
  for (const [name, gap] of Object.entries(gaps)) assert.ok(gap > 2, name + ": " + gap.toFixed(1) + " mm");
  // the bolt: enough thread in the lever, and its end stays inside the hub
  const out = HOLD.bolt - HOLD.washer - HOLD.wood - dims.tailBaseT - HOLD.top;
  assert.ok(out >= 7 && out <= 11, "thread in the lever: " + out);
  const upper = wall("box floor, upper"), lower = wall("box floor, lower");
  assert.ok(Math.abs(upper[5] - 2 - lower[2] - HOLD.wood) < 2.01 && Math.abs(upper[5] - lower[2] - HOLD.wood) < 1e-9, "wood under the foot");
});
