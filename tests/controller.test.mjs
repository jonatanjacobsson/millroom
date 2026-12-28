import test from "node:test";
import assert from "node:assert/strict";
import { suggestRemoteName } from "../web/controller.mjs";

test("suggestRemoteName prefers the original MASSO-safe basename", () => {
  assert.equal(suggestRemoteName("testup.gcode"), "testup.gcode");
  assert.equal(suggestRemoteName("FACE.NC"), "FACE.NC");
  assert.equal(suggestRemoteName("part.nc"), "part.nc");
  assert.equal(suggestRemoteName("C:\\\\jobs\\\\Face_1.tap"), "Face_1.tap");
  assert.equal(suggestRemoteName("/tmp/millroom-demo-source.nc"), "millroom-demo-source.nc");
});

test("suggestRemoteName keeps printable ASCII and allowed characters", () => {
  assert.equal(suggestRemoteName("pocket job.nc"), "pocket_job.nc");
  assert.equal(suggestRemoteName("café.nc"), "caf.nc");
  assert.equal(suggestRemoteName("file (1).cnc"), "file_1.cnc");
  assert.equal(suggestRemoteName("...nc"), "part.nc");
  assert.equal(suggestRemoteName("notes"), "notes.nc");
  assert.match(suggestRemoteName("odd name?.gcode"), /^[A-Za-z0-9._+-]+$/);
});

test("suggestRemoteName stays within the upload name length", () => {
  const long = "a".repeat(300) + ".nc";
  const remote = suggestRemoteName(long);
  assert.equal(remote.length, 254);
  assert.ok(remote.endsWith(".nc"));
});
