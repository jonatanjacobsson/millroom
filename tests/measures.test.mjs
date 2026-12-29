import assert from "node:assert/strict";
import test from "node:test";
import { MEASURE_ART } from "../web/measureart.mjs";
import { holds, MACHINE_STEPS, missingOf, PROGRAM_STEPS, readFields, stepsFor } from "../web/measures.mjs";

const by = (steps, id) => steps.find((s) => s.id === id);
const answered = (s, texts, a = {}, tool) => s.put(a, readFields(s, texts).v, tool);

test("every measuring step has a drawing and short text in both languages", () => {
  for (const low of [false, true]) for (const s of [...stepsFor("machine"), ...stepsFor("program", { low })]) {
    for (const lang of ["sv", "en"]) {
      assert.equal(s[lang].length, 4, s.id);
      assert.ok(s[lang].every(Boolean), s.id);
      assert.ok(s[lang][0].length <= 42 && s[lang][1].length <= 175, `${s.id} ${lang} ${s[lang][1].length}`);
    }
    for (const v of [undefined, ["", ""], ["-160", "0"]]) assert.doesNotMatch(MEASURE_ART[s.art]((sv) => sv, v), /undefined|NaN|(width|height|r)="-/, s.art);
  }
});

test("no number is suggested, and what was given comes back in the fields", () => {
  for (const s of [...MACHINE_STEPS, ...PROGRAM_STEPS]) {
    assert.ok([undefined, null, {}].every((a) => s.get(a).every((v) => v === "")), s.id);
    assert.equal(s.has({}), false, s.id);
    const a = answered(s, s.fields.map((_, i) => String(i + 1)), {}, "6 mm");
    assert.ok(s.has(a), s.id);
    if (s.id !== "height") assert.deepEqual(s.get(a), s.fields.map((_, i) => String(i + 1)), s.id);
    assert.equal(s.has(s.drop(a)), false, s.id);
  }
});

test("the answers are what the server keeps", () => {
  let a = answered(by(MACHINE_STEPS, "endsX"), ["0", "1250"]);
  a = answered(by(MACHINE_STEPS, "endsZ"), ["−160", "0"], a);
  assert.deepEqual(a, { ends_mm: { X: [0, 1250], Z: [-160, 0] } });
  assert.deepEqual(by(MACHINE_STEPS, "endsX").drop(a), { ends_mm: { Z: [-160, 0] } });
  // Z shows 12.5 above the zero while the machine says -80: the zero is at -92.5
  let p = answered(by(PROGRAM_STEPS, "height"), ["12,5", "-80"], { zero_mm: { X: 100, Y: 50 } });
  assert.deepEqual(p.zero_mm, { X: 100, Y: 50, Z: -92.5 });
  assert.deepEqual(by(PROGRAM_STEPS, "height").get(p), ["0", "-92.5"]);
  p = answered(by(PROGRAM_STEPS, "deep"), ["19"], p);
  assert.equal(p.lowest_tip_z_mm, -19);
  assert.ok(Object.is(answered(by(PROGRAM_STEPS, "deep"), ["0"]).lowest_tip_z_mm, 0));
  assert.deepEqual(missingOf(PROGRAM_STEPS, p).map((s) => s.id), ["cutter", "high"]);
});

test("wrong numbers are asked for again", () => {
  for (const [id, texts] of [["endsX", ["0", ""]], ["endsX", ["5", "5"]], ["rpm", ["30000", "10000"]], ["feed", ["0"]], ["feed", ["fast"]], ["nut", [" "]]]) assert.ok(readFields(by(MACHINE_STEPS, id), texts).problem?.length === 2, id);
  for (const [id, texts] of [["deep", ["-3"]], ["high", ["0"]], ["place", ["1", ""]]]) assert.ok(readFields(by(PROGRAM_STEPS, id), texts).problem, id);
});

test("measures of another program, or of yesterday, do not hold", () => {
  const p = { sha256: "a", at: 1000 };
  assert.equal(holds(p, "a", 2000), true);
  assert.equal(holds(p, "b", 2000), false);
  assert.equal(holds(p, "a", 1000 + 12 * 3600), false);
  assert.equal(holds(null, "a", 1), false);
});

test("what the workshop has measured already is not asked for", () => {
  assert.deepEqual(stepsFor("machine", { reach: false }).map((s) => s.id), ["feed", "plunge", "turn", "rpm"]);
  // the rotary axis may be left out without being missed
  assert.deepEqual(missingOf(stepsFor("machine", { reach: false }), {}).map((s) => s.id), ["feed", "plunge", "rpm"]);
});
