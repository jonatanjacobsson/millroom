import test from "node:test";
import assert from "node:assert/strict";
import {
  parseEvents, buildMarks, mergeMarks, neighbour, currentStop, readout, findGaps, stageMarks, describe, sections,
} from "../web/marks.mjs";

const seg = (line, from, to, extra = {}) => ({ line, from, to, a0: 0, a1: 0, ...extra });
// A straight chain of one-segment moves, one per listed line.
function chain(lines) {
  let p = [0, 0, 0];
  return lines.map((line, i) => {
    const to = [i + 1, 0, 0];
    const s = seg(line, p, to, { rapid: i === 0 });
    p = to;
    return s;
  });
}
const kinds = (src) => parseEvents(src).events.map((e) => e.kind + "@" + e.line);

test("codes inside comments are ignored", () => {
  assert.deepEqual(kinds("(T1 M6 change)\n; M0 stop\nG1 X1 (M5 later) ; M30\nM5"), ["spindleOff@4"]);
});

test("T1 M6 and M6 T1 both give tool 1, T before M6 on an earlier line too", () => {
  const e = parseEvents("T1 M6\nM6 T2\nT3\nG43 H3\nM6\n").events.filter((x) => x.kind === "tool");
  assert.deepEqual(e.map((x) => x.tool), [1, 2, 3]);
});

test("tool name comes from the line's own comment and stays unknown otherwise", () => {
  const e = parseEvents("T1 M6 (6 mm flat)\nT2 M6\n").events;
  assert.equal(e[0].name, "6 mm flat");
  assert.equal(e[0].diameter, 6);
  assert.equal(e[1].name, null);
  assert.equal(e[1].diameter, null);
  assert.match(describe({ ...e[1], pos: 0 }), /name unknown/);
  const m = describe({ ...e[0], pos: 0 });
  assert.match(m, /T1/);
  assert.match(m, /L1/);
});

test("N words do not hide codes and M60-like numbers are not M6", () => {
  const e = parseEvents("N10 T1 M6\nN20 M0\nN30 M60\nN40 M16\n").events;
  assert.deepEqual(e.map((x) => x.kind), ["tool", "stop"]);
});

test("G4 reads P and S; only S is a documented time", () => {
  const e = parseEvents("G4 P2.5\nG04 S3\nG40 X1\nG4\n").events;
  assert.equal(e.length, 3);
  assert.equal(e[0].p, 2.5);
  assert.equal(e[0].seconds, null);
  assert.equal(e[1].seconds, 3);
  assert.match(describe({ ...e[1], line: 2 }), /3 s/);
  assert.match(describe({ ...e[0], line: 1 }), /P2\.5/);
  assert.match(describe({ ...e[2], line: 4 }), /time not given/);
});

test("spindle start and stop, M1 and program end", () => {
  assert.deepEqual(kinds("M3 S12000\nM1\nM5\nM30"), ["spindleOn@1", "optional@2", "spindleOff@3", "end@4"]);
  assert.equal(parseEvents("S9000 M4").events[0].dir, "M4");
});

test("a program without a tool change has no sections", () => {
  const { marks, sections } = buildMarks({ source: "M3 S1\nG1 X1\nM30", paths: chain([2]) });
  assert.deepEqual(sections, []);
  assert.ok(!marks.some((m) => m.kind === "tool"));
});

test("positions follow the path: marks sit before the first segment after them", () => {
  const src = "M3 S1\nG0 X1\nG1 X2\nT2 M6\nG1 X3\nM0\nG1 X4\nM30";
  const { marks, sections, total } = buildMarks({ source: src, paths: chain([2, 3, 5, 7]) });
  const at = (k) => marks.find((m) => m.kind === k).pos;
  assert.equal(at("spindleOn"), 0);
  assert.equal(at("tool"), 2);
  assert.equal(at("stop"), 3);
  assert.equal(at("end"), total);
  assert.deepEqual(sections.map((s) => [s.from, s.to, s.label]), [[0, 2, null], [2, 4, "T2"]]);
});

test("rapids and a gap in the trace are mapped; gap compares end and start points", () => {
  const paths = [
    seg(2, [0, 0, 0], [1, 0, 0], { rapid: true }),
    seg(3, [1, 0, 0], [2, 0, 0]),
    seg(9, [5, 5, 0], [6, 5, 0]),
  ];
  assert.deepEqual(findGaps(paths).map((g) => [g.pos, g.line, g.prevLine]), [[2, 9, 3]]);
  const { marks } = buildMarks({ source: "", paths, trace: { stopped: true, stopped_at: 11 } });
  assert.deepEqual(marks.map((m) => m.kind), ["gap", "halt"]);
  assert.equal(marks[1].pos, 3);
  assert.match(marks[1].text, /L11/);
});

test("M98 subprogram marks repeat for every call and the body does not fire in the main flow", () => {
  const src = [
    "M3 S1", // 1
    "M98 P100", // 2
    "G1 X5", // 3
    "M98 P100", // 4
    "M30", // 5
    "O100", // 6
    "G1 X1", // 7
    "G4 S1", // 8
    "G1 X2", // 9
    "M99", // 10
  ].join("\n");
  const paths = chain([7, 9, 3, 7, 9]);
  const { marks } = buildMarks({ source: src, paths });
  assert.deepEqual(
    marks.map((m) => m.kind + ":" + m.pos),
    ["spindleOn:0", "dwell:1", "dwell:4", "end:5"],
  );
});

test("dense marks merge into counted clusters and stay bounded", () => {
  const src = Array.from({ length: 2000 }, (_, i) => (i % 2 ? "G4 S1" : "M0")).join("\n");
  const paths = chain(Array.from({ length: 2000 }, (_, i) => i + 1));
  const { marks, total } = buildMarks({ source: src, paths });
  assert.equal(marks.length, 2000);
  const merged = mergeMarks(marks, total, 600);
  assert.ok(merged.length <= 50);
  assert.equal(merged.reduce((n, c) => n + c.count, 0), 2000);
  assert.equal(merged[0].kind, "stop");
  assert.match(merged[0].text, /stops/);
  // Wide track keeps single marks apart.
  assert.equal(mergeMarks(marks.slice(0, 3), total, 60000).length, 3);
  assert.equal(mergeMarks(marks.slice(0, 1), total, 600)[0].text, marks[0].text);
});

test("a million lines parse and map quickly", () => {
  const lines = new Array(1_000_000);
  for (let i = 0; i < lines.length; i++) lines[i] = i % 100000 === 0 ? "T" + (i / 100000) + " M6" : "G1 X" + (i % 90);
  const paths = chain(lines.map((_, i) => i + 1));
  const t0 = performance.now();
  const { marks } = buildMarks({ source: lines.join("\n"), paths });
  assert.equal(marks.filter((m) => m.kind === "tool").length, 10);
  assert.ok(performance.now() - t0 < 12000);
});

test("previous/next and current stop", () => {
  const { marks } = buildMarks({ source: "M0\nG1 X1\nM0\nG1 X2\nM0\nG1 X3", paths: chain([2, 4, 6]) });
  assert.equal(neighbour(marks, 0, 1).pos, 1);
  assert.equal(neighbour(marks, 1, 1).pos, 2);
  assert.equal(neighbour(marks, 2, 1), null);
  assert.equal(neighbour(marks, 1, -1).pos, 0);
  assert.equal(neighbour(marks, 0, -1), null);
  assert.equal(currentStop(marks, 1.5).pos, 1);
  assert.equal(currentStop(marks, -1), null);
});

test("bench stages map to their starts", () => {
  const stages = [{ label: "T1 · Ø6 rough", line: 13, start: 0 }, { label: "T2 · R0.8", line: 700, start: 70 }];
  const r = stageMarks(stages, { replay: true, total: 200 });
  assert.deepEqual(r.marks.map((m) => m.pos), [0, 70]);
  assert.deepEqual(r.sections.map((s) => [s.from, s.to, s.label]), [[0, 70, "T1"], [70, 200, "T2"]]);
  const d = stageMarks(stages);
  assert.deepEqual(d.marks.map((m) => m.pos), [0, 1]);
});

test("readout joins everything at the last passed stop position", () => {
  const { marks } = buildMarks({ source: "T2 M6 (3 mm ball)\nS1 M3\nG4 S2\nG1 X1\nM30", paths: chain([4]) });
  assert.equal(readout(marks, 0), "Tool change T2 (3 mm ball), Spindle start M3, Dwell G4 2 s · L1");
  assert.equal(readout([], 0), null);
});

test("a T word without M6 is a tool select; T then M6 on the next line is one change", () => {
  const e = parseEvents("T1\nM6\nG1 X1\nN5 T4\nG1 X2\nT5\n").events.filter((x) => x.kind === "tool");
  assert.deepEqual(e.map((x) => [x.tool, x.m6, x.line]), [[1, true, 2], [4, false, 4], [5, false, 6]]);
  assert.match(describe({ ...e[1], pos: 1 }), /Tool select · T4 · name unknown · no M6 in program · L4/);
});

test("the next cutter can be fetched while the first one still cuts", () => {
  const { events } = parseEvents("T1 M6\nG1 X1\nT2\nG1 X2\nM6\nG1 X3");
  const marks = events.map((e) => ({ ...e, pos: e.line }));
  assert.deepEqual(marks.filter((m) => m.m6).map((m) => m.tool), [1, 2]);
  assert.deepEqual(sections(marks, 6).map((s) => [s.label, s.from]).slice(-2), [["T1", 1], ["T2", 5]]);
});
