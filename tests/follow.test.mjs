import test from "node:test";
import assert from "node:assert/strict";
import { makePlan, timeOfLine, indexAt, timeOfPercent, placeOf, createTracker, STEER, AXES, READ_AHEAD, RATE, clockText, overtime } from "../web/follow.mjs";

// 2000 lines of 10 mm at 600 mm/min: one second each.
const moves = Array.from({ length: 2000 }, (_, i) => ({ from: [i * 10, 0, 0], to: [i * 10 + 10, 0, 0], line: i + 1, feed: 600, rapid: false }));
const plan = makePlan(moves, 2000);
const status = (sec, over = {}) => ({
  active: 2, prompt: 1, clock_s: Math.floor(sec) % 256,
  progress: Math.min(100, Math.floor((100 * (sec * RATE + READ_AHEAD)) / 2000)), ...over,
});

test("plan times and move numbers agree", () => {
  assert.ok(Math.abs(plan.total - 2000) < 0.1);
  assert.equal(Math.round(timeOfLine(plan, 501)), 500);
  assert.ok(Math.abs(indexAt(plan, 500.5) - 500.5) < 0.02);
  assert.equal(indexAt(plan, 1e9), 2000);
  assert.equal(timeOfPercent(plan, 5), null);
  assert.equal(timeOfPercent(plan, 100), null);
});

test("a whole run is followed from start to end, across clock wraps and after 100 percent", () => {
  const k = createTracker(plan);
  k.update(status(0, { active: 0, progress: 0 }), 0);
  assert.equal(k.read(0).state, "waiting");
  let worst = 0, before = 0;
  for (let s = 0; s * RATE < 2000; s++) {
    k.update(status(s), 1000 * (s + 1));
    const r = k.read(1000 * (s + 1));
    worst = Math.max(worst, Math.abs(r.time - s * RATE));
    assert.ok(r.time >= before - 12, "jumps back at " + s);
    before = r.time;
  }
  assert.ok(worst < 25, "worst " + worst);
  k.update(status(0, { active: 0, progress: 100 }), 3e6);
  assert.deepEqual([k.read(3e6).state, Math.round(k.read(3e6).time)], ["finished", 2000]);
});

test("a page opened in the middle or woken after sleep finds the place", () => {
  const k = createTracker(plan);
  k.update(status(1000), 0);
  assert.ok(Math.abs(k.read(0).time - 1000 * RATE) < 25);
  k.update(status(1700), 700000);
  assert.ok(Math.abs(k.read(700000).time - 1700 * RATE) < 45);
});

test("standing still, waiting, stopping and a new start are told apart", () => {
  const k = createTracker(plan);
  k.update(status(500), 0);
  for (let i = 1; i < 8; i++) k.update(status(500), i * 1000);
  assert.equal(k.read(7000).state, "held");
  const held = k.read(9000).time;
  assert.equal(held, k.read(20000).time);
  k.update(status(500, { prompt: 0 }), 8000);
  assert.equal(k.read(8000).state, "operator");
  k.update(status(500, { active: 0 }), 9000);
  assert.equal(k.read(9000).state, "stopped");
  k.update(status(0, { progress: 1 }), 10000);
  assert.equal(k.read(10000).time, 0);
  assert.equal(clockText(3900), "1 h 5 min");
});

test("the motion plan starts, brakes and turns with the machine's acceleration", () => {
  const line = (from, to, n, rapid = false) => ({ from, to, line: n, feed: 2500, rapid });
  const p = makePlan([line([0, 0, 0], [50, 0, 0], 1), line([50, 0, 0], [50, 50, 0], 2), line([50, 50, 0], [150, 50, 0], 3, true)], 3);
  const at = (t) => { const i = Math.min(2, Math.floor(indexAt(p, t))), u = indexAt(p, t) - i, m = p.moves[i]; return m.from.map((v, k) => v + u * (m.to[k] - v)); };
  let was = at(0), speed = 0;
  const h = 0.004;
  for (let t = h; t < p.total + h; t += h) {
    const q = at(t), d = Math.hypot(...q.map((v, k) => v - was[k])) / h;
    assert.ok(d <= AXES.feed[0] / 60 + 1, "too fast " + d);
    assert.ok(Math.abs(d - speed) <= AXES.accel * h * 1.5 + 6, "speed jumps from " + speed + " to " + d + " at " + t);
    was = q;
    speed = d;
  }
  assert.ok(p.total > 2.4 && p.total < 4, String(p.total));
});

test("the picture never jumps while in contact, and catches up with a changing machine", () => {
  const k = createTracker(plan);
  k.update(status(100), 0);
  let was = k.read(0).time, wasSpeed = k.read(0).speed, real = 100 * RATE;
  for (let f = 1; f < 60 * 600; f++) {
    const now = (f * 1000) / 60, sec = now / 1000;
    real += (RATE * (sec > 200 && sec < 400 ? 0.93 : 1.02)) / 60;
    if (f % 60 === 0) k.update({ ...status(100 + sec), progress: Math.floor((100 * (real + READ_AHEAD)) / 2000) }, now + 300 * Math.sin(f));
    const r = k.read(now);
    assert.ok(r.time >= was && r.time - was <= (STEER.fast * RATE) / 60 + 1e-6, "step " + (r.time - was));
    assert.ok(Math.abs(r.speed - wasSpeed) <= STEER.change / 60 + 1e-6, "speed step");
    if (f > 3000) assert.ok(Math.abs(r.time - real) < 25, "off by " + (r.time - real));
    was = r.time;
    wasSpeed = r.speed;
  }
});

test("after a long loss of contact it goes straight to the right place", () => {
  const k = createTracker(plan);
  k.update(status(100), 0);
  k.read(0);
  k.update(status(900), 800000);
  assert.ok(Math.abs(k.read(800000).time - 900 * RATE) < 45);
});

test("a run that takes too long is told, one that waited is not", () => {
  const run = (cut_s, more = {}) => ({ state: "running", cut_s, waited_s: 0, joined: false, ...more });
  assert.equal(overtime(run(2300), plan), 0);
  assert.ok(overtime(run(2600), plan) > 500);
  assert.equal(overtime(run(2300, { waited_s: 4000 }), plan), 0);
  assert.equal(overtime(run(9000, { joined: true }), plan), 0);
  // the last run of the same program says it better than the estimate
  assert.equal(Math.round(overtime(run(2300), plan, 2100)), 200);
  assert.equal(overtime(run(2600), plan, 2550), 0);
  assert.equal(overtime(null, plan), 0);
});

test("a reading of the machine's screen gives the place, and the percent does not pull it away", () => {
  const k = createTracker(plan);
  k.update(status(100), 0);
  k.fix({ line: 700, work: { x: 6995, y: 0, z: 0 } }, 1, 0); // the middle of the move of line 700, one second ago
  const r = k.read(0);
  assert.ok(Math.abs(r.time - 700.5) < 0.1, String(r.time));
  assert.deepEqual([r.line, r.real.kind, r.real.age_s], [701, "position", 1]);
  for (let i = 1; i < 10; i++) k.update(status(100 + i), i * 1000);
  assert.ok(Math.abs(k.read(9000).time - 709.5) < 1.5);
  assert.equal(k.read(9000).real.age_s, 10);
});

test("the position tells how far behind a line that was read ahead the cutter is", () => {
  const near = 480;
  assert.ok(Math.abs(placeOf(plan, { line: 700, work: { x: 5005, y: 0, z: 0 } }, near).time - 500.5) < 0.1);
  assert.equal(placeOf(plan, { line: 700, work: { x: 5005, y: 40, z: 0 } }, near).kind, "line"); // not on the path
  assert.equal(placeOf(plan, { line: 700, work: null }, near).kind, "line");
  assert.equal(placeOf(plan, { line: null, work: { x: 5005, y: 40, z: 0 } }, near), null);
  assert.equal(placeOf(plan, { line: null, work: { x: 5005, y: null, z: 0 } }, near), null); // an axis is not known
  assert.equal(placeOf(plan, { line: null, work: { x: 15005, y: 0, z: 0 } }, near), null); // far from where it can be
  assert.ok(Math.abs(placeOf(plan, { line: null, work: { x: 5005, y: 0, z: 0 } }, near).time - 500.5) < 0.1);
});

test("a place that is cut many times is told apart by the depth, the line or the time", () => {
  const laps = Array.from({ length: 40 }, (_, i) => ({ from: [i % 2 ? 100 : 0, 0, -1 - (i >> 2)], to: [i % 2 ? 0 : 100, 0, -1 - (i >> 2)], line: i + 1, feed: 600, rapid: false }));
  const p = makePlan(laps, 40), at = (line) => (timeOfLine(p, line) + timeOfLine(p, line + 1)) / 2;
  const mid = (over) => ({ line: null, work: { x: 50, y: 0, z: -3 }, ...over });
  assert.ok(Math.abs(placeOf(p, mid({ line: 11 }), 0).time - at(11)) < 0.5);
  assert.ok(Math.abs(placeOf(p, mid(), at(10)).time - at(10)) < 0.5);
  assert.equal(placeOf(p, mid({ work: { x: 50, y: 0, z: -30 } }), at(10)), null);
});

test("a turned part needs A, and the speed set at the machine is followed", () => {
  const turn = Array.from({ length: 100 }, (_, i) => ({ from: [0, 0, 5], to: [0, 0, 5], a0: i * 10, a1: i * 10 + 10, line: i + 1, feed: 600, rapid: false }));
  const p = makePlan(turn, 100);
  assert.ok(Math.abs(placeOf(p, { line: null, work: { x: 0, y: 0, z: 5, a: 505 } }, 40).time - 50.5) < 0.1);
  assert.equal(placeOf(p, { line: null, work: { x: 0, y: 0, z: 5 } }, 40), null);
  const k = createTracker(plan);
  k.update(status(100), 0);
  k.fix({ line: 700, work: { x: 6995, y: 0, z: 0 }, feed_percent: 50 }, 0, 0);
  k.read(0);
  for (let i = 1; i < 10; i++) { k.update(status(100 + i), i * 1000); k.read(i * 1000); }
  assert.ok(Math.abs(k.read(9000).time - 699.5 - 4.5) < 1, String(k.read(9000).time));
});

// Seen on 2026-12-29: MASSO V6 says running at 100 % for some seconds before the start, with the clock standing still.
test("a hundred percent before the start is not a finished run", () => {
  const k = createTracker(plan), idle = { active: 0, prompt: 1, progress: 100, clock_s: 0 };
  k.update({ ...idle, progress: 0, clock_s: 12 }, 0);
  for (let s = 1; s <= 10; s++) k.update({ ...idle, active: 2 }, 1000 * s);
  k.update(idle, 11000);
  assert.equal(k.read(11000).state, "waiting");
  for (let s = 0; s < 50; s++) k.update(status(s), 1000 * (12 + s));
  assert.ok(Math.abs(k.read(61000).time - 49 * RATE) < 5);
  k.update({ ...idle, clock_s: 50 }, 62000);
  assert.equal(k.read(62000).state, "finished");
});
