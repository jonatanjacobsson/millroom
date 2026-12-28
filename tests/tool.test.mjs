import test from "node:test";
import assert from "node:assert/strict";
import { cutterProfile, describeTool, formTool, knownMm } from "../web/tool.mjs";
import { setupTool } from "../web/sim.mjs";

test("knownMm rejects missing and non-positive sizes", () => {
  assert.equal(knownMm(6), 6);
  assert.equal(knownMm(null), null);
  assert.equal(knownMm(undefined), null);
  assert.equal(knownMm(0), null);
  assert.equal(knownMm(NaN), null);
});

test("complete demo tool draws cutter, shank and holder ring without inventing holder length", () => {
  const desc = describeTool({
    name: "Demo 6 mm flat end mill",
    diameter: 6,
    flute: 12,
    stickout: 22,
    holder: 32,
  });
  assert.deepEqual(
    desc.parts.map((p) => p.name),
    ["cutter", "shank", "holder ring"],
  );
  assert.equal(desc.parts[0].radius, 3);
  assert.equal(desc.parts[0].z1, 12);
  assert.equal(desc.parts[1].z0, 12);
  assert.equal(desc.parts[1].z1, 22);
  assert.equal(desc.parts[2].z, 22);
  assert.equal(desc.parts[2].radius, 16);
  assert.ok(desc.missing.includes("holder length"));
  assert.ok(desc.missing.includes("collet"));
  assert.equal(desc.holderLength, null);
});

test("catalog tool keeps stickout and holder unknown", () => {
  const desc = describeTool({
    name: "CMT 191.635.11 · Spiralfräs HM Ø3.5 Z2",
    shape: "straight",
    diameter: 3.5,
    flute: 12,
    length: 60,
    shank: 6,
    stickout: null,
    holder: null,
  });
  assert.equal(desc.stickout, null);
  assert.equal(desc.holder, null);
  assert.ok(desc.parts.some((p) => p.name === "cutter"));
  assert.ok(desc.parts.some((p) => p.name === "catalog shank"));
  assert.equal(
    desc.parts.find((p) => p.name === "catalog shank").z1,
    60,
  );
  assert.ok(!desc.parts.some((p) => p.name === "holder" || p.name === "holder ring"));
  assert.ok(desc.missing.includes("stickout"));
  assert.ok(desc.missing.includes("holder Ø"));
});

test("holder cylinder appears only when holder length is recorded", () => {
  const desc = describeTool({
    diameter: 6,
    flute: 12,
    stickout: 22,
    holder: 32,
    holderLength: 40,
    shank: 6,
  });
  const holder = desc.parts.find((p) => p.name === "holder");
  assert.equal(holder.z0, 22);
  assert.equal(holder.z1, 62);
  assert.ok(!desc.missing.includes("holder length"));
});

test("form merge treats empty fields as unknown", () => {
  const tool = formTool(
    { name: "Saved", diameter: 6, flute: 12, shank: 6, stickout: 22 },
    { diameter: 8, flute: 12, stickout: NaN, holder: "" },
  );
  assert.equal(tool.diameter, 8);
  assert.equal(tool.stickout, null);
  assert.equal(tool.holder, null);
  assert.equal(tool.shank, 6);
});

test("visualizer stack matches collision radii when sizes are known", () => {
  const raw = { diameter: 6, flute: 12, stickout: 22, holder: 32, shank: 6 };
  const desc = describeTool(raw);
  const sim = setupTool(raw);
  assert.equal(desc.parts[0].radius, sim.radius);
  assert.equal(desc.parts[1].radius, sim.shankRadius);
  assert.equal(desc.parts[0].z1, sim.flute);
  assert.equal(desc.parts[1].z1, sim.stickout);
});

test("a tapered ball is drawn with its own outline, not as a cylinder", () => {
  const job = { shape: "tapered_ball", diameter: 5.5, tip_radius: 0.8, angle_deg: 4.5, flute: 25, shank: 6, stickout: 35 };
  const p = cutterProfile(job), at = (z) => { const k = p.findIndex((q) => q[1] >= z); return p[k - 1][0] + ((p[k][0] - p[k - 1][0]) * (z - p[k - 1][1])) / (p[k][1] - p[k - 1][1]); };
  assert.deepEqual(p[0], [0, 0]);
  assert.ok(Math.abs(at(0.75) - 0.8) < 0.02 && at(10) > 1.4 && at(10) < 1.7);
  assert.ok(Math.abs(p.at(-1)[0] - 2.7) < 0.1 && p.at(-1)[1] === 25);
  assert.equal(describeTool(job).parts[0].profile.length, p.length);
  // the catalog lists the tip as the diameter and the angle under another name
  const catalog = cutterProfile({ shape: "tapered_ball", diameter: 1.6, tip_radius: 0.8, catalog_angle_deg: 4.5, flute: 25, shank: 6 });
  assert.ok(Math.abs(catalog.at(-1)[0] - p.at(-1)[0]) < 0.1);
  assert.equal(cutterProfile({ shape: "straight", diameter: 6, flute: 22 }), null);
  assert.equal(cutterProfile({ shape: "tapered_ball", diameter: 1.6, flute: 25 }), null);
  assert.equal(cutterProfile({ shape: "ball", diameter: 6, flute: 12 }).at(-1)[0], 3);
});
