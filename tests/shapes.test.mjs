import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dimensions, ICONS } from "../frontend/src/lib/cutterart.js";
import test from "node:test";
import { materialOf, readSize, SHAPES, shapedTool, SIZES, sizesOf } from "../frontend/src/lib/shapes.js";
import { ABOUT, FIELDS, KINDS, PICKS, PLACE } from "../frontend/src/lib/words.js";
import { fieldsOf, LABELS, MORE_TYPES } from "../web/draft.mjs";
import { cutterProfile } from "../web/tool.mjs";

test("every kind of cut and every field has plain words", () => {
  for (const [type, { outline = [""] }] of Object.entries(MORE_TYPES)) {
    assert.ok(KINDS[type] && ABOUT[type], type);
    for (const how of outline) {
      if (how) assert.ok(PICKS.outline.some(([v]) => v === how), how);
      for (const key of fieldsOf({ type, values: { outline: how } })) assert.ok(FIELDS[key] && LABELS[key], key);
    }
  }
  for (const key of PLACE) assert.ok(FIELDS[key], key);
  for (const { fields = [] } of Object.values(SHAPES)) for (const key of fields) assert.ok(SIZES[key], key);
});

test("another shape leaves nothing of the old one behind", () => {
  const vee = { name: "V", shape: "vee", diameter: 12, flute: 12, included_angle_deg: 60, tip: "vee", tip_radius: 0.1, angle_deg: 30, profile: [[0, 0], [1, 1]] };
  assert.deepEqual(shapedTool(vee, "straight", {}), { name: "V", shape: "straight", diameter: 12, flute: 12 });
  assert.equal(shapedTool(vee, "bull", { corner_radius: 1 }).corner_radius, 1);
  assert.equal(readSize({ catalog_angle_deg: 35 }, "included_angle_deg"), 35);
  assert.equal(readSize(vee, "tip_diameter"), 0.2);
  assert.deepEqual(sizesOf("ball"), []);
});

test("the wood is read from what the user calls it", () => {
  const cases = { Pine: "softwood", Furu: "softwood", "Birch plywood": "plywood", björkplywood: "plywood", Ek: "hardwood", MDF: "mdf", Stone: "", "": "" };
  for (const [name, material] of Object.entries(cases)) assert.equal(materialOf(name), material, name);
});

test("a worked out outline is what is drawn", () => {
  const tool = { diameter: 16, flute: 20, shape: "tslot", tip: "profile", profile: [[8, 0], [8, 8], [4, 8], [4, 20]] };
  assert.deepEqual(cutterProfile(tool), [[0, 0], ...tool.profile]);
  const bull = cutterProfile({ diameter: 6, flute: 20, tip: "bull", corner_radius: 1 });
  assert.ok(Math.abs(Math.max(...bull.map((p) => p[0])) - 3) < 1e-9);
});

const standard = JSON.parse(readFileSync(new URL("../rust/crates/cutters/src/standard.json", import.meta.url)));
const { cutters } = JSON.parse(readFileSync(new URL("../rust/crates/cutters/src/library.json", import.meta.url)));

test("the app and the standard list agree on shapes and sizes, and every shape has its own picture", () => {
  assert.deepEqual(standard.shapes.map((s) => s.shape).sort(), Object.keys(SHAPES).sort());
  for (const { shape, sizes } of standard.shapes) {
    assert.deepEqual(sizes, sizesOf(shape), shape);
    for (const key of sizes) assert.ok(standard.terms.some((t) => t.key === key), key);
    assert.ok(ICONS[shape], shape);
  }
  const pictures = Object.values(ICONS).map((i) => JSON.stringify(i));
  assert.equal(new Set(pictures).size, pictures.length);
});

test("every size of a shape has its place in the drawing, inside the picture", () => {
  for (const { shape } of standard.shapes) {
    const { tool } = cutters.find((c) => c.tool.shape === shape);
    const half = cutterProfile(tool) ?? [[0, 0], [tool.diameter / 2, 0], [tool.diameter / 2, tool.flute]];
    const { marks } = dimensions(shape, half, { ...tool, stickout: 40, holder: 25 });
    const drawn = marks.map((m) => m.key);
    assert.equal(new Set(drawn).size, drawn.length, shape);
    for (const key of ["diameter", "flute", "shank", "stickout", ...sizesOf(shape)]) if (key !== "pilot_diameter" || !tool.bearing_diameter) assert.ok(drawn.includes(key) || (key.startsWith("bearing") && !tool.bearing_diameter), shape + " " + key);
    for (const m of marks) for (const [k, v] of Object.entries(m)) if (typeof v === "number") assert.ok(v >= -1 && v <= 440, `${shape} ${m.key} ${k} ${v}`);
  }
});
