import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { checklist, KNOWN } from "../frontend/src/lib/checklist.js";

const read = (path) => readFileSync(new URL("../" + path, import.meta.url), "utf8");

test("every check the server can send has plain words", () => {
  const source = read("rust/crates/playbook/src/lib.rs");
  const used = [...source.match(/JOB_GUIDE_SECTIONS: \[&str; \d+\] = \[([\s\S]*?)\n\]/)[1].matchAll(/"(.+)"/g)].map((m) => m[1]);
  const guide = read("research/onefinity/guide.md").split("\n## ").filter((s) => used.includes(s.split("\n")[0].split(" | ")[1]));
  assert.equal(guide.length, used.length);
  const actions = guide.flatMap((s) => [...s.matchAll(/^- \[ \] (.+)$/gm)].map((m) => m[1].trim()));
  assert.ok(actions.length > 20);
  assert.deepEqual(actions.filter((a) => !KNOWN.has(a)), []);
  const steps = source.slice(source.indexOf("controller = "));
  const fixed = [...steps.matchAll(/check\(\s*"([^"]+)"/g)].map((m) => m[1]);
  assert.ok(fixed.length >= 9);
  assert.deepEqual(fixed.filter((a) => !KNOWN.has(a)), []);
});

test("nothing the server sends is dropped", () => {
  const c = (action) => ({ id: action + Math.random(), action, detail: "d" });
  const sections = [
    { id: "identity", title: "Job identity", facts: [{ label: "x" }] },
    { id: "field", title: "f", checks: [c("Inspect the first part"), c("Describe how the work is held"), c("Match drawing, stock and program"), c("A new check")] },
    { id: "blockers", title: "b", checks: [c("Record missing setup")] },
    { id: "after", title: "a", checks: [c("Inspect the first part")] },
  ];
  const { phases, rest } = checklist(sections, { job: { stock: [0, 0, -18, 300, 180, 0], material: "Pine" }, cutters: [] });
  const ids = [...phases, ...rest].flatMap((p) => p.checks ?? []).map((x) => x.id).sort();
  assert.deepEqual(ids, sections.flatMap((s) => s.checks ?? []).map((x) => x.id).sort());
  assert.deepEqual(phases.map((p) => [p.id, p.checks.map((x) => x.title)]), [
    ["ready", ["The board is the right one", "The board cannot move"]],
    ["after", ["Measure the first part before you make another"]],
    ["other", ["A new check"]],
  ]);
  assert.match(phases[0].checks[0].help, /300 × 180 × 18 mm, Pine/);
  assert.deepEqual(rest.map((r) => r.id), ["identity", "field-again", "blockers"]);
});
