import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { scanCollisions } from "../web/collide.mjs";
import { csgSlot, simulateStock, meshAt } from "../web/stock.mjs";
import { segments } from "../web/toolpath.mjs";
import { rotaryFixtures, toolFrame } from "../web/sim.mjs";

const tool = { diameter: 6, flute: 12, stickout: 22, holder: 32 };

test("three-mesh-bvh reports a clamp crossed between endpoints", async () => {
  const result = await scanCollisions({
    job: {
      stock: [0, 0, -12, 80, 55, 0],
      fixtures: [[38, 8, -12, 42, 16, 4]],
      tool,
    },
    moves: [
      {
        line: 8,
        rapid: true,
        from: [10, 12, 2],
        to: [70, 12, 2],
        a0: 0,
        a1: 0,
      },
    ],
  });
  assert.ok(result.findings.some((f) => f.includes("L8") && f.includes("fixture 1")));
});

test("holder can hit a tall fixture while the tip stays clear", async () => {
  const result = await scanCollisions({
    job: {
      stock: [0, 0, -12, 80, 55, 0],
      fixtures: [[20, 8, 25, 30, 16, 45]],
      tool,
    },
    moves: [
      {
        line: 4,
        rapid: false,
        from: [25, 12, 5],
        to: [25, 12, 5.1],
        a0: 0,
        a1: 0,
      },
    ],
  });
  assert.ok(result.findings.some((f) => f.includes("Holder intersects fixture 1")));
  assert.equal(
    result.findings.some((f) => f.includes("Cutter intersects fixture 1")),
    false,
  );
});

test("rotary jaws sit outside the stock cylinder and A reverses", async () => {
  const stock = [0, -20, -20, 40, 20, 20];
  const jaws = rotaryFixtures(stock).filter((f) => f.kind === "oriented-box");
  assert.equal(jaws.length, 4);
  assert.ok(jaws.every((j) => Math.hypot(j.center[1], j.center[2]) > stock[4]));
  const turned = toolFrame([10, 0, 18], 90, true);
  assert.ok(Math.abs(turned.tip[1] - 18) < 1e-9);
  const reverse = await scanCollisions({
    job: { stock, fixtures: [], tool },
    rotary: true,
    moves: [
      {
        line: 9,
        rapid: false,
        from: [28, 0, 12],
        to: [28, 0, 12],
        a0: 90,
        a1: -90,
      },
    ],
  });
  assert.equal(
    reverse.findings.some((f) => f.includes("jaw")),
    false,
  );
});

test("G53 gaps are omitted from swept segments", () => {
  const paths = segments({
    moves: [
      { line: 1, rapid: true, end: { X: 0, Y: 0, Z: 5 } },
      { line: 2, rapid: true, end: {} },
      { line: 3, rapid: true, end: { X: 40, Y: 0, Z: 5 } },
    ],
  });
  assert.equal(paths.length, 0);
});

test("Manifold slot residual matches a cylindrical sweep", async () => {
  const slot = await csgSlot();
  const expected =
    Math.PI * 9 * 2 + 20 * 6 * 2;
  assert.ok(slot.removed > 250);
  assert.ok(Math.abs(slot.removed - expected) / expected < 0.12);
  const stock = await simulateStock({
    job: { stock: [0, 0, -12, 40, 30, 0], tool: { diameter: 6, flute: 12, stickout: 22 } },
    moves: [
      {
        line: 1,
        rapid: false,
        from: [10, 15, -2],
        to: [30, 15, -2],
        a0: 0,
        a1: 0,
      },
    ],
  });
  assert.equal(stock.kernel, "manifold");
  assert.ok(stock.removedVolume > 200);
  assert.ok(Math.abs(stock.removedVolume - slot.removed) / slot.removed < 0.08);
  assert.ok(stock.remainingVolume < stock.initialVolume);
  const rewind = meshAt(stock, 0);
  assert.ok(rewind.mesh.indices.length > 0);
  const finished = meshAt(stock, 1);
  assert.equal(finished.volume, stock.remainingVolume);
  let minZ = Infinity;
  let floor = 0;
  for (let i = 0; i < stock.mesh.positions.length; i += 3) {
    const z = stock.mesh.positions[i + 2];
    minZ = Math.min(minZ, z);
    if (z > -2.15 && z < -1.85) floor++;
  }
  assert.ok(minZ <= -1.9);
  assert.ok(floor > 8, "slot floor should sit near the programmed depth");
});

test("through cuts open the Manifold stock solid", async () => {
  const stock = await simulateStock({
    job: { stock: [0, 0, -12, 40, 30, 0], tool: { diameter: 6, flute: 14, stickout: 22 } },
    moves: [
      {
        line: 1,
        rapid: false,
        from: [10, 15, -12],
        to: [30, 15, -12],
        a0: 0,
        a1: 0,
      },
    ],
  });
  assert.equal(stock.kernel, "manifold");
  assert.ok(stock.mesh.indices.length > 0);
  assert.ok(stock.removedVolume > 1000);
  let bottom = 0;
  for (let i = 0; i < stock.mesh.positions.length; i += 3) {
    if (stock.mesh.positions[i + 2] <= -11.9) bottom++;
  }
  assert.ok(bottom > 8, "through slot should reach the stock bottom");
});

test("finished pocket remaining solid matches the CSG kernel", async () => {
  const dump = spawnSync(
    "python3",
    [
      "-c",
      `import json
from tests.core import analyze, example, read
out=analyze(example("pocket"), read("machine.json"))
print(json.dumps({"job":out["job"],"moves":out["report"]["moves"],"status":out["report"]["status"]}))
`,
    ],
    { encoding: "utf8" },
  );
  assert.equal(dump.status, 0, dump.stderr);
  const row = JSON.parse(dump.stdout);
  const moves = segments({ moves: row.moves });
  const stock = await simulateStock({ job: row.job, moves, rotary: false });
  const finished = meshAt(stock, moves.length);
  assert.equal(stock.kernel, "manifold");
  assert.equal(row.status, "BLOCKED");
  assert.ok(stock.removedVolume > 800);
  assert.equal(finished.volume, stock.remainingVolume);
  assert.ok(finished.mesh.indices.length > 36);
  let floor = 0;
  for (let i = 0; i < finished.mesh.positions.length; i += 3) {
    const z = finished.mesh.positions[i + 2];
    if (z > -2.15 && z < -1.85) floor++;
  }
  assert.ok(floor > 12, "pocket floor should remain visible at depth");
});

test("rotary Manifold stock loses material on an A sweep", async () => {
  const stock = await simulateStock({
    job: {
      stock: [0, -20, -20, 40, 20, 20],
      tool: { diameter: 6, flute: 20, stickout: 30 },
    },
    rotary: true,
    moves: [
      {
        line: 1,
        rapid: false,
        from: [20, 0, 18],
        to: [20, 0, 18],
        a0: 0,
        a1: 180,
      },
    ],
  });
  assert.equal(stock.fieldKind, "manifold");
  assert.ok(stock.removedVolume > 50);
  assert.ok(stock.mesh.indices.length > 0);
});

const archive = "private/masso-20261220/manifest.json";
test("all 11 archived programs run collision simulation", { skip: !existsSync(archive) }, async () => {
  const dump = spawnSync(
    "python3",
    [
      "-c",
      `import json
from tests.core import ROOT, Server, project
root=project()
(root/"private").symlink_to(ROOT/"private")
api=Server(root).api
rows=[]
for i,row in enumerate(api("/api/archive")):
    data=api(f"/api/archive/{i}")
    rows.append({"file":row["file"],"job":data["job"],"rotary":data["report"]["rotary"],"moves":data["report"]["moves"],"status":data["report"]["status"]})
print(json.dumps(rows))
`,
    ],
    { encoding: "utf8", maxBuffer: 256 * 1024 * 1024 },
  );
  assert.equal(dump.status, 0, dump.stderr);
  const rows = JSON.parse(dump.stdout);
  assert.equal(rows.length, 11);
  for (const row of rows) {
    const moves = segments({ moves: row.moves });
    assert.ok(moves.length > 0, row.file);
    assert.equal(row.status, "BLOCKED");
    const collision = await scanCollisions({
      job: row.job,
      moves,
      rotary: row.rotary,
    });
    assert.ok(Array.isArray(collision.findings), row.file);
    console.log(
      row.file,
      "moves",
      moves.length,
      "collisions",
      collision.findings.length,
      "first",
      collision.first,
    );
  }
});
