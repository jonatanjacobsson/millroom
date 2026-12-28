import test from "node:test";
import assert from "node:assert/strict";
import { formatInsight } from "../web/insight.mjs";
import { segments } from "../web/toolpath.mjs";

test("insight keeps unknown rapids unknown", () => {
  const lines = formatInsight({
    extents_mm: { X: [0, 10], Y: null, Z: [5, 5] },
    extents_note: "Commanded XYZ words only.",
    tools: [1],
    feeds_mm_min: [200],
    spindle_s: [],
    unsupported: [{ code: "G94", class: "documented but locally unmodeled", line: 2 }],
    rapid_note: "Unknown rapids stay unknown. No rapid feed is programmed or inferred.",
    rapid_blocks: 1,
    unparsed: [],
  });
  assert.match(lines.join("\n"), /Unknown rapids stay unknown/);
  assert.match(lines.join("\n"), /G94/);
  assert.match(lines.join("\n"), /Y unknown/);
});

test("arc path tessellates instead of a single chord", () => {
  const report = {
    moves: [
      { line: 1, rapid: true, end: { X: 0, Y: 0, Z: 5 } },
      {
        line: 2,
        rapid: false,
        feed: 300,
        end: { X: 10, Y: 0, Z: 0 },
        path: [
          { X: 5, Y: 5, Z: 0 },
          { X: 10, Y: 0, Z: 0 },
        ],
      },
    ],
  };
  const path = segments(report);
  assert.equal(path.length, 2);
  assert.deepEqual(path[0].to, [5, 5, 0]);
  assert.deepEqual(path[1].to, [10, 0, 0]);
});
