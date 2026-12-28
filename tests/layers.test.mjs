import test from "node:test";
import assert from "node:assert/strict";
import { pathOverlayOn, remainingViewDefaults } from "../web/layers.mjs";

test("remaining view hides the path overlay by default", () => {
  const view = remainingViewDefaults();
  assert.equal(view.showRemaining, true);
  assert.equal(view.showPath, false);
  assert.equal(pathOverlayOn({ showPath: view.showPath }), false);
});

test("Path can be turned on over remaining stock", () => {
  assert.equal(pathOverlayOn({ showPath: true }), true);
  assert.equal(pathOverlayOn({ showPath: false }), false);
});
