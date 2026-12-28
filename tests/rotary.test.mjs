import test from "node:test";
import assert from "node:assert/strict";
import { rotaryPlayback } from "../web/rotary.mjs";

const encode = a => Buffer.from(a.buffer).toString("base64");
test("rotary stock reuses topology and restores the blank when scrubbing backwards", () => {
  const view = rotaryPlayback({
    positions: encode(new Float32Array([0,0,10,1,0,10])),
    indices: encode(new Uint32Array([0,1])),
    frames: [8,6].map((r,i) => ({
      t: (i+1)*5, ids: encode(new Uint32Array([0])), yz: encode(new Float32Array([0,r])),
    })),
  });
  const p = view.mesh.positions;
  assert.equal(view.seek(4),false);
  assert.equal(view.seek(10),true);
  assert.equal(p[2],6);
  assert.equal(view.seek(7),true);
  assert.equal(p[2],8);
  assert.equal(view.seek(5),false);
  assert.equal(view.seek(0),true);
  assert.deepEqual([...p],[0,0,10,1,0,10]);
});
