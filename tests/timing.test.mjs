import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import {
  advanceTiming,
  clockAt,
  planTiming,
  segmentTiming,
  timingLabel,
} from "../web/timing.mjs";
import { segments } from "../web/toolpath.mjs";

const plunge = {
  line: 10,
  rapid: false,
  feed: 203.2,
  from: [15.443, 38.058, 0.25],
  to: [15.443, 38.058, -15],
  a0: 0,
  a1: 0,
};
const cut = {
  line: 11,
  rapid: false,
  feed: 500,
  from: [0, 0, -15],
  to: [10, 0, -15],
  a0: 0,
  a1: 0,
};
const rapid = {
  line: 9,
  rapid: true,
  feed: 500,
  from: [0, 0, 5],
  to: [0, 0, 0.25],
  a0: 0,
  a1: 0,
};

test("programmed feed and plunge set duration from distance", () => {
  const p = segmentTiming(plunge);
  assert.equal(p.known, true);
  assert.ok(Math.abs(p.dist - 15.25) < 1e-12);
  assert.ok(Math.abs(p.seconds - (15.25 / 203.2) * 60) < 1e-12);
  const c = segmentTiming(cut);
  assert.equal(c.known, true);
  assert.ok(Math.abs(c.seconds - 1.2) < 1e-12);
});

test("rapids do not inherit a cutting feed", () => {
  const r = segmentTiming(rapid);
  assert.equal(r.known, false);
  assert.equal(r.seconds, null);
  assert.equal(r.reason, "rapid rate unverified");
});

test("missing feed stays explicit", () => {
  const missing = segmentTiming({ ...cut, feed: null });
  assert.equal(missing.known, false);
  assert.equal(missing.reason, "feed missing");
  const zero = segmentTiming({ ...cut, feed: 0 });
  assert.equal(zero.reason, "feed missing");
});

test("an archive replay on the rotary axis has no known time", () => {
  const timed = segmentTiming(cut, { rotary: true });
  assert.equal(timed.known, false);
  assert.equal(timed.reason, "rotary feed units unverified");
});

test("moves that turn A take the time that was measured at the machine", () => {
  const move = { rapid: false, from: [60, 8, 30], to: [0, 0, 20], a0: 120, a1: 0, feed: 300 };
  assert.ok(Math.abs(segmentTiming(move).seconds - 27) < 0.1);
  assert.equal(segmentTiming({ ...move, feed: 4, inverse: true }).seconds, 15);
  // A never turns faster than its limit.
  assert.equal(segmentTiming({ ...move, a0: 1000, feed: 1e6 }).seconds, 10);
});

test("advance follows machine time rather than equal segment steps", () => {
  const moves = [plunge, cut];
  const plan = planTiming(moves);
  assert.equal(plan.unknownCount, 0);
  assert.ok(Math.abs(plan.knownSeconds - ((15.25 / 203.2) * 60 + 1.2)) < 1e-12);
  const afterPlunge = advanceTiming(plan, moves, 0, (15.25 / 203.2) * 60000);
  assert.ok(Math.abs(afterPlunge - 1) < 1e-9);
  const halfwayCut = advanceTiming(plan, moves, 1, 600);
  assert.ok(Math.abs(halfwayCut - 1.5) < 1e-9);
  const clock = clockAt(plan, 1.5);
  assert.ok(Math.abs(clock.knownSeconds - ((15.25 / 203.2) * 60 + 0.6)) < 1e-9);
});

test("unknown rapid uses preview interval and is excluded from programmed time", () => {
  const moves = [rapid, cut];
  const plan = planTiming(moves);
  assert.equal(plan.unknownCount, 1);
  assert.equal(plan.previewOnly, false);
  assert.ok(Math.abs(plan.knownSeconds - 1.2) < 1e-12);
  assert.match(timingLabel(plan), /1 duration unknown/);
  const afterRapid = advanceTiming(plan, moves, 0, 250);
  assert.ok(Math.abs(afterRapid - 1) < 1e-9);
  assert.equal(clockAt(plan, 1).knownSeconds, 0);
  assert.equal(clockAt(plan, 1).unknown, true);
});

test("cricket programmed duration is about 427 s, not a 60 s compressed preview", () => {
  const report = {
    moves: [
      { line: 8, rapid: true, feed: null, end: { X: 15.443, Y: 38.058 } },
      {
        line: 9,
        rapid: true,
        feed: null,
        end: { X: 15.443, Y: 38.058, Z: 0.25 },
      },
      {
        line: 10,
        rapid: false,
        feed: 203.2,
        end: { X: 15.443, Y: 38.058, Z: -15 },
      },
      {
        line: 11,
        rapid: false,
        feed: 500,
        end: { X: 15.867, Y: 37.983, Z: -15 },
      },
    ],
  };
  const moves = segments(report);
  assert.equal(moves.length, 2);
  const plan = planTiming(moves);
  const plungeSeconds = (15.25 / 203.2) * 60;
  assert.ok(plan.knownSeconds > plungeSeconds);
  const threeSeconds = advanceTiming(plan, moves, 0, 3000);
  assert.ok(threeSeconds < 1);
  assert.equal(clockAt(plan, threeSeconds).unknown, false);
});

test("archive cricket.nc programmed duration is feed time, not 60 s", {
  skip: !existsSync("private/masso-20261220/manifest.json"),
}, () => {
  const dumped = spawnSync(
    "python3",
    [
      "-c",
      `import json
from tests.core import ROOT, Server, project
root=project()
(root/"private").symlink_to(ROOT/"private")
api=Server(root).api
i=next(n for n,r in enumerate(api("/api/archive")) if r["file"]=="cricket.nc")
print(json.dumps(api(f"/api/archive/{i}")["report"]))
`,
    ],
    { encoding: "utf8" },
  );
  assert.equal(dumped.status, 0, dumped.stderr);
  const report = JSON.parse(dumped.stdout);
  assert.equal(report.status, "BLOCKED");
  const moves = segments(report);
  const plan = planTiming(moves);
  assert.equal(plan.unknownCount, 0);
  assert.ok(plan.knownSeconds > 420 && plan.knownSeconds < 430);
  const afterThree = advanceTiming(plan, moves, 0, 3000);
  assert.ok(afterThree < 1);
  assert.ok(clockAt(plan, afterThree).knownSeconds > 2.9);
  const oldCompressed = moves.length * Math.min(800, 60000 / moves.length);
  assert.equal(oldCompressed, 60000);
  assert.ok(plan.knownSeconds * 1000 > oldCompressed * 6);
});
