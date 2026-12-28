import assert from "node:assert/strict";
import test from "node:test";
import { dialFor, skew } from "../web/stepart.mjs";
import { cardVolt, sideTouch, sinkBy } from "../web/rotarysteps.mjs";
import { DRAW, fresh, TASKS } from "../web/steps.mjs";

test("every step has a drawing and short text in both languages", () => {
  const ids = TASKS.map((t) => t.id);
  assert.equal(new Set(ids).size, ids.length);
  for (const t of TASKS.map((t) => ({ ...t, steps: t.steps.flatMap((s) => (s.low ? [s, { ...s, ...s.low, id: s.id + "Low" }] : [s])) }))) {
    assert.equal(new Set(t.steps.map((s) => s.id)).size, t.steps.length);
    for (const s of t.steps) {
      for (const lang of ["sv", "en"]) {
        assert.equal(s[lang].length, 4, `${t.id}.${s.id}`);
        assert.ok(s[lang].every(Boolean), `${t.id}.${s.id}`);
        assert.ok(s[lang][0].length <= 42 && s[lang][1].length <= 170, `${t.id}.${s.id} ${lang}`);
      }
      for (const v of ["", ...(s.ask?.options?.map(([key]) => key) ?? [])]) {
        const svg = DRAW[s.art]((sv) => sv, v);
        assert.doesNotMatch(svg, /undefined|NaN|(width|height|r)="-/, s.art);
      }
      for (const link of [s.fix, s.next]) if (link) assert.ok(ids.includes(link));
    }
  }
});

test("the router dial follows the maker's steps and stays inside them", () => {
  assert.deepEqual([10000, 19500, 22000, 30000].map(dialFor), [1, 3.5, 4, 6]);
  assert.equal(dialFor(9000), null);
  assert.equal(dialFor(31000), null);
  assert.equal(dialFor(NaN), null);
});

test("two diagonals give the sideways error", () => {
  const lean = 0.3, a = Math.hypot(400 + lean, 150), b = Math.hypot(400 - lean, 150);
  assert.ok(Math.abs(skew(a, b, 400) - lean) < 1e-9);
});

test("yesterday's ticks are dropped but one-time checks stay", () => {
  const now = 1e12, old = { at: now - 13 * 3600e3, marks: { file: "ok" } };
  const kept = fresh({ cut: old, once: old, zero: { at: now - 1000, marks: { z: "ok" } }, gone: old }, TASKS, now);
  assert.deepEqual(Object.keys(kept).sort(), ["once", "zero"]);
});

test("Z is set with the touch plate, and nothing measures before the contact is tested", () => {
  const ids = TASKS.find((t) => t.id === "zero").steps.map((s) => s.id);
  const order = ["thick", "magnet", "contact", "under", "fill", "z", "away", "proof"].map((id) => ids.indexOf(id));
  assert.ok(order.every((n, i) => n >= 0 && (!i || n > order[i - 1])));
  const thick = TASKS.find((t) => t.id === "zero").steps[ids.indexOf("thick")];
  assert.equal(thick.ask.start, undefined); // the plate is not known, so no number is suggested
  assert.ok(thick.ask.check("") && thick.ask.check("0"));
  assert.equal(thick.ask.check("12,5"), null);
});

test("the rotary guide works out height, centre and supply", () => {
  assert.match(sinkBy(64, 115)[0], /minst 56 mm/);
  assert.match(sinkBy(130, 115)[1], /Clear by 15 mm/);
  assert.equal(sinkBy(0, 115), null);
  assert.equal(sideTouch(12, 6), 9);
  assert.equal(sideTouch(12, NaN), null);
  assert.match(cardVolt(36)[1], /Good/);
  assert.match(cardVolt(60)[1], /Too high/);
  assert.match(cardVolt(12)[1], /Too low/);
});

test("the rotary guide agrees with the card's table and the saved settings", () => {
  const all = JSON.stringify(TASKS.filter((t) => t.group === "rotary"));
  for (const s of ["SW1 på, SW2 på, SW3 av, SW4 på", "SW5 av, SW6 av, SW7 på, SW8 på", "9600", "-1000000", "Röd till A+, grön till A-, gul till B+, blå till B-"]) assert.ok(all.includes(s), s);
});

test("the V6 guide backs up before the kernel, and checks the gantry and inputs before anything moves", () => {
  const steps = (id) => TASKS.find((t) => t.id === id).steps.map((s) => s.id);
  const inOrder = (ids, order) => order.map((id) => ids.indexOf(id)).every((n, i, all) => n >= 0 && (!i || n > all[i - 1]));
  assert.ok(inOrder(steps("fwprep"), ["save", "photos", "computer", "stick", "power"]));
  assert.ok(inOrder(steps("fwinstall"), ["ready", "kernel", "load", "enter", "gantry", "inputs", "home", "measure", "air"]));
  assert.ok(inOrder(steps("fwback"), ["load", "restore", "compare"]));
});
