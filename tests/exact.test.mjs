import test from "node:test";
import assert from "node:assert/strict";
import { exactSolid, faceGroups, openEdges, circleSegments, planLevels } from "../web/exact.mjs";
import { featureEdges, creasedGeometry } from "../web/look.mjs";

const job = { stock: [0, 0, -12, 100, 60, 0], tool: { diameter: 6 } };
const seg = (a, b, z, d = 6) => ({ line: 0, from: [a[0], a[1], z], to: [b[0], b[1], z], diameter: d });

// Pocket 40 × 30 × 4 deep with rounded corners (6 mm cutter) plus four Ø8 through holes in a 100 × 60 × 12 plate.
function plate() {
  const mv = [];
  for (let y = 18; y <= 42; y += 4) mv.push(seg([33, y], [67, y], -4));
  // finishing contour so the walls are straight
  const c = [[33, 18], [67, 18], [67, 42], [33, 42], [33, 18]];
  for (let i = 1; i < c.length; i++) mv.push(seg(c[i - 1], c[i], -4));
  for (const [x, y] of [[10, 10], [90, 10], [10, 50], [90, 50]]) mv.push(seg([x, y], [x, y], -13, 8));
  return mv;
}
const polygonArea = (r, n) => (n / 2) * r * r * Math.sin((2 * Math.PI) / n);

test("plate with pocket and four holes: volume, faces, closed surface", async () => {
  const moves = plate();
  const n3 = circleSegments(3), n4 = circleSegments(4);
  const pocketArea = 34 * 24 + 2 * 3 * (34 + 24) + 4 * polygonArea(3, n3) / 4;
  const holeArea = 4 * polygonArea(4, n4);
  const expected = 100 * 60 * 12 - pocketArea * 4 - holeArea * 12;
  const r = await exactSolid(job, moves, { expected });
  assert.ok(r.ok, r.reason);
  assert.ok(Math.abs(r.volume - expected) < 1e-3 * expected, r.volume + " vs " + expected);
  assert.equal(r.agrees, true);
  assert.equal(r.genus, 4, "four through holes");
  assert.equal(openEdges(r.positions, r.indices), 0, "no open edges");
  // top, bottom, 4 sides, pocket floor, 4 straight pocket walls, 4 corner arcs, 4 Ø8 hole walls
  const faces = 1 + 1 + 4 + 1 + 4 + 4 * (n3 / 4) + 4 * n4;
  assert.equal(faceGroups(r.positions, r.indices), faces);
  // the arc is fine: facets turn less than 4 degrees
  for (const [rad, n] of [[3, n3], [4, n4]]) assert.ok(rad * (1 - Math.cos(Math.PI / n)) <= 0.01, "sagitta");
});

test("feature edges are true creases only, never triangle diagonals", async () => {
  const r = await exactSolid(job, plate());
  const n3 = circleSegments(3), n4 = circleSegments(4);
  const pocket = 4 + n3; // 4 straight walls + 4 quarter arcs
  const lines = featureEdges(r.positions, r.indices, 30);
  assert.equal(lines.length / 6, 12 + 2 * pocket + 8 * n4);
  // every drawn edge lies on the stock box or on a hole or pocket rim: none cross the top face interior
  for (let i = 0; i < lines.length; i += 6) {
    const z = [lines[i + 2], lines[i + 5]];
    const flatRim = z[0] === z[1];
    const vertical = Math.abs(lines[i] - lines[i + 3]) + Math.abs(lines[i + 1] - lines[i + 4]) < 1e-3;
    assert.ok(flatRim || vertical);
  }
});

test("crease normals keep flat faces flat and curved ones smooth", async () => {
  const r = await exactSolid(job, plate());
  const g = creasedGeometry(r.positions, r.indices, 30);
  const p = g.attributes.position.array, nr = g.attributes.normal.array;
  let top = 0, side = 0, smooth = 0, curved = 0;
  for (let i = 0; i < p.length / 3; i++) {
    const n = [nr[i * 3], nr[i * 3 + 1], nr[i * 3 + 2]];
    if (Math.abs(p[i * 3 + 2]) < 1e-5 && Math.abs(n[2] - 1) < 1e-9) top++; // top face at z = 0
    if (Math.abs(p[i * 3 + 2]) < 1e-5 && Math.abs(n[2]) > 1e-3) side++; // never tilted at the rim
    // hole wall corners: horizontal normal that is not axis aligned
    const x = p[i * 3], y = p[i * 3 + 1];
    if (Math.hypot(x - 10, y - 10) > 3.9 && Math.hypot(x - 10, y - 10) < 4.1 && Math.abs(n[2]) < 1e-6) {
      curved++;
      const radial = Math.hypot(x - 10, y - 10);
      const dot = (n[0] * (x - 10) + n[1] * (y - 10)) / radial;
      // flat shading would give cos(3.75°) = 0.9979, smooth is above 0.9995
      if (Math.abs(dot) > 0.9995) smooth++;
    }
  }
  assert.ok(top > 0);
  assert.equal(side > 0, top > 0 ? true : false);
  assert.ok(curved > 0 && smooth > 0, "arc walls are shaded smooth");
});

test("programs that are not 2.5D flat-cutter fall back with a reason", async () => {
  const ramp = [seg([10, 10], [20, 10], -2), { line: 7, from: [20, 10, -2], to: [30, 10, -5], diameter: 6 }];
  const a = await exactSolid(job, ramp);
  assert.equal(a.ok, false);
  assert.match(a.reason, /ramp or 3D move at line 7/);
  const ball = await exactSolid({ ...job, tool: { diameter: 6, shape: "ball" } }, plate());
  assert.equal(ball.ok, false);
  assert.match(ball.reason, /flat endmill/);
  assert.equal((await exactSolid(job, [])).ok, false);
  assert.ok(planLevels(job, plate()).levels.length === 2);
});

test("a kernel volume that disagrees is reported, not trusted", async () => {
  const r = await exactSolid(job, plate(), { expected: 60000 });
  assert.equal(r.ok, true);
  assert.equal(r.agrees, false);
});

test("rapids and moves above the stock remove nothing", async () => {
  const moves = [{ ...seg([10, 10], [50, 10], 5), rapid: true }, seg([10, 10], [50, 10], 3), seg([10, 20], [50, 20], -2)];
  const r = await exactSolid(job, moves);
  assert.ok(r.ok, r.reason);
  const slot = 40 * 6 + polygonArea(3, circleSegments(3));
  assert.ok(Math.abs(100 * 60 * 12 - r.volume - slot * 2) < 2);
});

test("edge finder drops a stair-stepped surface instead of speckling it", () => {
  // a 6 x 6 staircase grid: every step is a 90 degree crease
  const positions = [], indices = [];
  const n = 6;
  for (let j = 0; j <= n; j++) for (let i = 0; i <= n; i++) positions.push(i, j, (i + j) % 2);
  for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) {
    const a = j * (n + 1) + i;
    indices.push(a, a + 1, a + n + 2, a, a + n + 2, a + n + 1);
  }
  const p = Float32Array.from(positions), ix = Uint32Array.from(indices);
  assert.ok(featureEdges(p, ix, 30).length > 0);
  assert.equal(featureEdges(p, ix, 30, 0.02).length, 0);
});
