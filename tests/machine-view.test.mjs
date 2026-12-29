import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as T from "../web/vendor/three.module.js";
import { buildMachine } from "../web/machineview.mjs";
import { dims } from "../web/machineparts.mjs";
import { frameParts, buildTable } from "../web/frameunit.mjs";
import { baseGeometry } from "../web/setupgeo.mjs";
import { ballScrew, collector, loft, maker, moved } from "../web/shapes.mjs";
import { box, cut, either, skin } from "../web/soft.mjs";
import { generated } from "../scripts/machine_dims.mjs";

const HOME = [586.75, 447.05], close = (a, b, e = 1e-6) => assert.ok(Math.abs(a - b) < e, `${a} is not ${b}`);
const table = JSON.parse(readFileSync(new URL("../research/onefinity/machine-dimensions.json", import.meta.url)));
const machine = buildMachine(T, HOME);
const groups = ["fixed", "gantry", "carriage", "slider", "head"];
const boxOf = (o) => { o.updateMatrixWorld(true); return new T.Box3().setFromObject(o); };
const named = (group, name) => { let found; group.traverse((o) => { if (o.name === name) found ??= o; }); assert.ok(found, name); return found; };

test("every size says where it is from, and the browser has the same table", () => {
  const known = ["owner-measured", "photo", "drawing", "listed", "estimated", "unknown"];
  for (const [k, row] of Object.entries(table)) if (!k.startsWith("_")) {
    assert.ok(known.includes(row.status), k + " " + row.status);
    assert.ok(row.src, k);
    assert.ok(Number.isFinite(row.v), k);
  }
  assert.equal(readFileSync(new URL("../web/machinedims.mjs", import.meta.url), "utf8"), generated());
});

test("what the owner measured is drawn as it was measured", () => {
  const { plate, body } = baseGeometry;
  assert.deepEqual([dims.plateZ, dims.plateW, dims.plateD, dims.plateFront], [plate.height, plate.width_x, plate.depth_y, plate.front_from_cutter_centre]);
  assert.deepEqual([dims.bodyFrom, dims.bodyR * 2], [body.start_measured, body.diameter]);
  const measured = Object.entries(table).filter(([, r]) => r.status === "owner-measured").map(([k]) => k);
  assert.deepEqual(measured.sort(), ["bodyFrom", "plateD", "plateFront", "plateW", "plateZ"]);
  close(boxOf(machine.slider).min.z, plate.height, 0.1);
});

test("the drawing is sound and light enough for a phone", () => {
  let triangles = 0, meshes = 0;
  for (const root of [...groups.map((k) => machine[k]), machine.frame(false)]) root.traverse((o) => {
    if (!o.isMesh) return;
    const g = o.geometry;
    assert.ok(g.attributes.position.array.every(Number.isFinite), o.name);
    assert.ok(g.attributes.normal, o.name);
    triangles += ((g.index?.count ?? g.attributes.position.count) / 3) * (o.count ?? 1);
    meshes++;
  });
  assert.ok(triangles < 200000, triangles + " triangles");
  assert.ok(meshes < 115, meshes + " meshes");
});

test("a screw turns once for each lead, so that its thread follows the nut", () => {
  const { x, y, z } = machine.screws, turn = 2 * Math.PI;
  machine.move(dims.leadX / 4, dims.leadY / 4, dims.leadZ / 4);
  for (const s of [x, ...y, z]) close(s.rotation.x, -turn / 4);
  machine.move(3 * dims.leadX, -2 * dims.leadY, dims.leadZ * 9);
  for (const s of [x, ...y, z]) close(Math.sin(s.rotation.x), 0);
  // right-handed: going round with the thread goes forward along the screw
  const g = ballScrew(T, 0, 100, 8, 16, 4), p = g.attributes.position, uv = g.attributes.uv;
  const at = (i) => ({ a: Math.atan2(p.getZ(i), p.getY(i)), u: uv.getX(i), v: uv.getY(i), x: p.getX(i) });
  const near = at(3), next = at(4), da = Math.atan2(Math.sin(next.a - near.a), Math.cos(next.a - near.a));
  assert.ok(da * (next.u - near.u) > 0);
  close(near.v, (near.x / 16) * 4, 1e-5);
  machine.move(0, 0, 164);
  // each screw lies along its own axis
  assert.ok(new T.Vector3(1, 0, 0).transformDirection((machine.slider.updateMatrixWorld(true), z.matrixWorld)).z > 0.999);
  assert.ok(new T.Vector3(1, 0, 0).transformDirection((machine.fixed.updateMatrixWorld(true), y[0].matrixWorld)).y > 0.999);
});

test("a chain keeps its length and hangs between its two ends", () => {
  for (const [chain, ends, axis] of [[machine.chains.x, [136, 600, 1355], 0], [machine.chains.y, [208, 640, 1021], 1]]) for (const end of ends) {
    chain.move(end);
    const mesh = chain.group.children[0], matrix = new T.Matrix4(), points = Array.from({ length: mesh.count }, (_, i) => { mesh.getMatrixAt(i, matrix); close(matrix.determinant(), 1, 1e-5); return new T.Vector3().setFromMatrixPosition(matrix); });
    const step = chain.total / chain.count;
    for (let i = 1; i < points.length; i++) { const d = points[i].distanceTo(points[i - 1]); assert.ok(d <= step + 0.01 && d > step * 0.97, d + " at " + i); }
    close(points.at(-1).getComponent(axis), end, step);
    close(points.at(-1).z - points[0].z, 2 * dims.chainR, 0.01);
  }
  machine.move(0, 0, 164);
});

test("carriage, slider and router meet", () => {
  // back of the flange against the front of the carriage
  close(boxOf(named(machine.slider, "Z slider · anodised")).max.y + HOME[1], HOME[1] + dims.xTubeBehind - 44, 0.01);
  // with Z at the top the bearings are just under the top plate
  const top = dims.plateZ + dims.plateT + dims.flangeH, bearing = 164 + dims.mountFrom + dims.slideBearingL;
  assert.ok(Math.abs(bearing - top) < 1.5, `${bearing} ${top}`);
  // and a plate that is bolted higher takes the whole slider with it
  machine.setPlate(dims.plateZ + 22.2);
  close(boxOf(machine.slider).min.z, dims.plateZ + 22.2, 0.1);
  machine.setPlate(dims.plateZ);
});

test("the drawn frame fills the same place as the bodies of the collision check, also with the box in it", () => {
  for (const sunk of [false, true]) {
    const drawn = machine.frame(sunk), plain = buildTable(T, sunk);
    assert.equal(plain.children.length, frameParts(sunk).length);
    assert.equal(drawn.userData.drawing, true);
    for (const kind of ["board", ...(sunk ? ["plywood"] : [])]) {
      const want = new T.Box3();
      for (const { kind: k, box: b } of frameParts(sunk)) if (k === kind) want.union(new T.Box3(new T.Vector3(...b.slice(0, 3)), new T.Vector3(...b.slice(3))));
      const got = boxOf(named(drawn, "QCW frame · " + kind));
      for (const side of ["min", "max"]) for (const a of ["x", "y", "z"]) close(got[side][a], want[side][a], 0.01);
    }
    assert.ok(boxOf(named(drawn, "QCW frame · profile")).max.z < boxOf(plain).max.z); // the tracks stay below the boards
  }
  assert.equal(machine.fixed.userData.drawing, true);
});

test("a machine without the frame stands with its feet on a plain table, without the stand", () => {
  const plain = machine.frame(false, false), box = boxOf(plain), feet = boxOf(named(machine.fixed, "Y rails · anodised"));
  assert.equal(plain.userData.drawing, true);
  assert.throws(() => named(plain, "QCW frame · rubber"));
  assert.ok(box.min.z > dims.lift - 100);
  const top = boxOf(named(plain, "table top"));
  close(top.max.z, dims.lift, 1e-3);
  for (const a of ["x", "y"]) assert.ok(top.min[a] <= feet.min[a] && top.max[a] >= feet.max[a], a);
  assert.ok(named(machine.frame(true, false), "QCW frame · rubber"), "the box in its bay brings the frame");
});

test("the stand carries the four end blocks, stands level and leans outwards", () => {
  const drawn = machine.frame(false), floor = dims.lift - dims.standFloor, feet = named(drawn, "QCW frame · rubber"), box = boxOf(feet), p = feet.geometry.attributes.position;
  close(box.min.z, floor, 1e-3);
  const on = [];
  for (let i = 0; i < p.count; i++) if (p.getZ(i) < floor + 0.01) on.push([p.getX(i), p.getY(i)]);
  const middle = (dims.railLeft + dims.railRight) / 2, corners = new Set(on.map(([x, y]) => (x < middle) + " " + (y < 541)));
  assert.equal(corners.size, 4);
  assert.ok(box.min.x < dims.railLeft - 100 && box.max.x > dims.railRight + 100);
  close(box.min.x + box.max.x, 2 * middle, 0.01);
  // nothing of the stand comes up to the boards
  assert.ok(boxOf(named(drawn, "QCW frame · anodised")).max.z <= dims.lift + 0.01);
  // a seller lists the whole stand as 68.5 x 42.5 x 32 inches
  for (const [got, inches] of [[box.max.x - box.min.x, 68.5], [dims.standFloor, 32]]) assert.ok(Math.abs(got / 25.4 - inches) < 0.8, got / 25.4 + " " + inches);
});

test("shapes: a loft is closed, and moved parts land where they are sent", () => {
  const ring = (z, r) => Array.from({ length: 8 }, (_, i) => [r * Math.cos((i * Math.PI) / 4), r * Math.sin((i * Math.PI) / 4), z]);
  const g = loft(T, [ring(0, 5), ring(4, 6), ring(9, 5)]), p = g.attributes.position, edges = new Map(), key = (i) => [p.getX(i), p.getY(i), p.getZ(i)].map((v) => v.toFixed(3)).join();
  for (let i = 0; i < g.index.count; i += 3) for (let k = 0; k < 3; k++) { const e = [key(g.index.getX(i + k)), key(g.index.getX(i + ((k + 1) % 3)))]; edges.set(e.join("|"), 1); }
  for (const e of edges.keys()) assert.ok(edges.has(e.split("|").reverse().join("|")));
  const m = maker(T), out = collector(T, { a: ["steel", 0xffffff] });
  moved(out, (q) => m.toZ(q).translate(10, 0, 0)).add("a", m.rod(0, 20, 3));
  const box = boxOf(out.into(new T.Group(), "test"));
  close(box.max.z, 20, 1e-4); close(box.min.x, 7, 0.02);
});

test("soft shapes: the skin lies on the shape, faces outwards and is closed", () => {
  const solid = (x, y, z) => cut(either(box(x, y, z, 10, 8, 6, 2), box(x - 10, y, z, 6, 4, 4, 1), 2), Math.hypot(x, y) - 3, 0.5);
  const g = skin(T, solid, [-14, -12, -10, 20, 12, 10], 1), p = g.attributes.position, n = g.attributes.normal, edges = new Map();
  for (let i = 0; i < p.count; i++) {
    const at = [p.getX(i), p.getY(i), p.getZ(i)], v = [n.getX(i), n.getY(i), n.getZ(i)];
    close(solid(...at), 0, 0.35);
    assert.ok(solid(...at.map((q, k) => q + v[k])) > solid(...at.map((q, k) => q - v[k])));
  }
  let volume = 0;
  const point = (i) => new T.Vector3().fromBufferAttribute(p, i);
  for (let i = 0; i < g.index.count; i += 3) {
    const t = [0, 1, 2].map((k) => g.index.getX(i + k));
    volume += point(t[0]).dot(point(t[1]).cross(point(t[2]))) / 6;
    t.forEach((a, k) => edges.set(a + "|" + t[(k + 1) % 3], 1));
  }
  for (const e of edges.keys()) assert.ok(edges.has(e.split("|").reverse().join("|")));
  assert.ok(volume > 3500 && volume < 3850, volume + " mm3"); // 20 x 16 x 12 less the hole and the roundings, plus the arm
});

test("the router keeps its sizes, and its plastic is matte", () => {
  const housing = named(machine.head, "router · housing"), head = named(machine.head, "router · cast head");
  const b = boxOf(housing), shift = machine.head.position.z;
  close(b.min.x, dims.housingLeft, 0.6); close(b.max.y, dims.housingHalfY, 0.6); close(b.max.z - shift, dims.routerTop, 0.6);
  assert.ok(boxOf(head).min.x > b.min.x);
  assert.ok(housing.material.roughness > 0.8 && housing.material.metalness === 0);
});

test("the router is drawn in detail by ourselves, with every part at the height of the photos", () => {
  const shift = machine.head.position.z, at = (name) => { const b = boxOf(named(machine.head, "router · " + name)); return { x: [b.min.x, b.max.x], z: [b.min.z - shift, b.max.z - shift] }; };
  close(at("housing").x[1], dims.housingRight, 0.6); // the boss for the cord
  for (const [name, low, high] of [["name", 176, 188], ["dial", 185, 191], ["switch marks", 150, 163], ["material", 162, 170], ["scales", dims.bodyFrom, dims.bodyFrom + 33]]) {
    const { z } = at(name);
    assert.ok(z[0] >= low && z[1] <= high, name + " " + z);
  }
  assert.ok(at("name").x[0] > -22 && at("name").x[1] < 29, "the name fits on the raised band");
  // nothing hangs under the nut, and the plastic does not reach down on the clamp
  assert.ok(at("nut").z[0] >= -0.01); assert.ok(at("housing").z[0] > dims.mountFrom + dims.mountH);
  let corners = 0;
  named(machine.head, "router").traverse((o) => { if (o.isMesh) corners += (o.geometry.index ?? o.geometry.attributes.position).count; });
  assert.ok(corners / 3 < 130000, corners / 3 + " triangles");
});
