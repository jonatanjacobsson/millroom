import assert from "node:assert/strict";
import test from "node:test";
import { alarmHelp, boardSize, cutterGaps, healthLines, plain, plainCollision, plainGap, problems, readBar, readBoard, sortFindings, turnsBar, verdict, writeBar, writeBoard, zeroPlace, holdsNow, noPicture, loadRows, loadTips } from "../frontend/src/lib/words.js";
import { GEOMETRY_LABELS } from "../web/draft.mjs";

const report = {
  status: "BLOCKED",
  findings: [
    { message: "M06 tool change to T1; length offset and installed tool unverified", count: 1, lines: "L4" },
    { message: "Selected tool not confirmed against machine profile", count: 1, lines: "" },
    { message: "Rapid intersects stock", count: 2, lines: "L10-13, L41" },
    { message: "something new", count: 1, lines: "L7" },
  ],
  missing: ["installed_tool", "rpm_range", "brand_new_key"],
};

test("findings are sorted by who can act, and none is lost", () => {
  const found = sortFindings(report);
  assert.deepEqual(found.fix.map((f) => [f.title, f.line]), [["The cutter moves at full speed through the wood", 10], ["something new", 7]]);
  assert.match(found.look[0].title, /cutter number 1$/);
  assert.deepEqual(found.machine.map((m) => m.title), ["Which cutter is fitted right now", "The lowest and highest speed of the router", "brand_new_key"]);
  assert.equal(sortFindings({ errors: ["L12 Tip at or below stock bottom · set x"], missing: [] }).fix[0].line, 12);
});

test("text that says nothing after a line was checked is never a small matter", () => {
  assert.equal(plain("unsupported G68, trace stops").group, "fix");
});

test("the status is always there and nothing reads as an approval", () => {
  const none = { fix: [], look: [], machine: [] };
  for (const status of ["BLOCKED", "MANUAL REVIEW"])
    for (const check of [{ tone: "clean", groupCount: 0 }, { tone: "busy", busy: true }, { tone: "idle" }, { retry: true }]) {
      const v = verdict(status, none, check);
      assert.ok(v.short.startsWith(status));
      assert.doesNotMatch(v.title + v.text + v.short, /\bsafe\b|ready to run|(?<!not an |not )approv/i);
    }
  assert.equal(verdict("BLOCKED", none, { tone: "busy", busy: true }).title, "Not fully checked yet");
  const sections = [{ groups: [{ severity: "collision", title: "Collet nut · stock", lines: [[4, 4]] }] }];
  assert.equal(verdict("BLOCKED", none, { sections }).title, "1 thing to fix");
});

test("collisions in words", () => {
  assert.equal(plainCollision({ severity: "collision", title: "Collet nut · stock (estimated size)" }).title, "The router's nut hits the wood (its size is estimated)");
  assert.equal(plainCollision({ severity: "margin", title: "Cutter flutes · fixture 2" }).title, "The cutter comes very close to clamp 2");
  assert.deepEqual(plainCollision({ severity: "limit", title: "a span", fix: "Do this" }), { title: "a span", help: "Do this" });
});

test("one problem seen by both checks is told once, with every line kept", () => {
  const { fix } = sortFindings({ findings: [
    { message: "Rapid intersects stock", count: 1, lines: "L11" },
    { message: "Rapid intersects stock", count: 1, lines: "L40" },
    { message: "Tool RPM limit exceeded (tool.rpm_limit)", count: 1, lines: "L6" },
  ], missing: [] }, ["L12 Illustrative machine mesh · cutter intersects bed", "L13 Illustrative machine mesh · cutter intersects bed"]);
  assert.equal(fix.length, 4);
  const group = (title, lines) => ({ severity: "collision", title, lines });
  const out = problems(fix, [{ groups: [group("Cutter flutes · stock", [[11, 11]]), group("Cutter flutes · table", [[12, 14]])] }]);
  assert.deepEqual(out.map((o) => [o.group?.title, o.items.map((i) => i.lines)]), [
    ["Cutter flutes · stock", ["L11"]], ["Cutter flutes · table", ["L12, L13"]], [undefined, ["L40"]], [undefined, ["L6"]],
  ]);
});

test("a board goes to six numbers and back", () => {
  for (const zero of ["fl", "fr", "bl", "br", "c"])
    for (const top of ["board", "table"]) {
      const board = { w: "300.5", d: "180", t: "18", zero, top };
      assert.deepEqual(readBoard(writeBoard(board)), { ...board, odd: false });
    }
  assert.equal(writeBoard({ w: "300", d: "180", t: "18", zero: "fl", top: "board" }), "0,0,-18,300,180,0");
  assert.equal(writeBoard({ w: "300", d: "180", t: "18", zero: "", top: "board" }), "", "zero is asked, never assumed");
  assert.equal(readBoard("5,5,-18,300,180,0").odd, true);
  assert.equal(readBoard("").odd, false);
});

test("where zero is", () => {
  assert.equal(zeroPlace([0, 0, -18, 300, 180, 0]), "Front left corner, on top of the board");
  assert.equal(zeroPlace([-150, -90, 0, 150, 90, 18]), "Middle of the board, on the table under the board");
  assert.match(zeroPlace([-10, -20, -18, 290, 160, 0]), /^X 10 and Y 20 mm from the front left corner/);
});

test("a round bar on the rotary axis goes to six numbers and back", () => {
  for (const end of ["left", "right"]) {
    const bar = { length: "180", across: "50.5", end };
    assert.deepEqual(readBar(writeBar(bar)), bar);
  }
  assert.equal(writeBar({ length: "180", across: "50", end: "left" }), "0,-25,-25,180,25,25");
  assert.equal(writeBar({ length: "180", across: "50", end: "" }), "", "zero is asked, never assumed");
  assert.equal(readBar("0,0,-18,300,180,0"), null);
  assert.equal(zeroPlace([0, -25, -25, 180, 25, 25]), "Middle of the bar, at the end in the chuck");
  assert.equal(turnsBar("G1 X1 A20 F4"), true);
  assert.equal(turnsBar("(BAR A20)\nG1 X1 ; A20"), false);
});

test("what is missing, in the words of the form", () => {
  assert.equal(plainGap("operation 2: Start X, Stepdown", GEOMETRY_LABELS), "cut 2: start x, depth of each pass");
  assert.equal(plainGap("stock box (six numbers)", GEOMETRY_LABELS), "size of the board and zero");
  assert.deepEqual(cutterGaps({ stickout: 20, holder: 30, rpm_limit: null, center_cut: true }), ["highest speed"]);
});

test("a straight plunge seen by both checks is one problem", () => {
  const { fix } = sortFindings({ findings: [{ message: "Descending cut with non-center-cutting tool", count: 2, lines: "L40, L44" }], missing: [] });
  const out = problems(fix, [{ groups: [{ severity: "error", title: "plunge too deep", lines: [[40, 40], [44, 44]] }] }]);
  assert.deepEqual(out.map((o) => o.items.length), [1]);
});

test("a message no rule knows is shown as it is", () => {
  assert.ok(Object.values(plain("words nobody has seen")).includes("words nobody has seen"));
});

test("a square pipe is told by its sides and walls, not by its corners", () => {
  const box = [0, -35.356, -35.356, 220, 35.356, 35.356];
  assert.equal(boardSize(box, { width: 50, height: 50, wall: 4 }), "220 mm long, 50 × 50 mm, 4 mm thick walls");
  assert.equal(boardSize([0, -30, -30, 220, 30, 30]), "220 mm long, 60 mm across");
  assert.equal(boardSize([0, 0, -12, 300, 200, 0]), "300 × 200 × 12 mm");
});

test("alarms say what to do, and an unknown one points at the screen", () => {
  assert.match(alarmHelp("Tool setter alarm"), /length of the cutter/);
  assert.match(alarmHelp("E-STOP Input"), /everything stands still/);
  assert.match(alarmHelp("X axis soft limit"), /Do not change the limits/);
  assert.match(alarmHelp("Something new"), /MASSO screen/);
});

test("the machine's signal and hours are told as far as they are known", () => {
  const all = { wifi: { quality: "weak", dbm: -77 }, spindle_hours: 12.4, lubrication: { hours: 30, remind_hours: 50, due: false } };
  assert.deepEqual(healthLines(all), [["Wi-Fi", "weak. The machine may lose contact (-77 dBm)", true], ["Spindle has run", "12 h", false], ["Since it was lubricated", "30 h of 50 h", false]]);
  assert.deepEqual(healthLines({ wifi: null, spindle_hours: null, lubrication: null }), []);
});

test("a program without its board and cutter asks for them and never looks checked", () => {
  const found = sortFindings({ status: "BLOCKED", findings: [
    { message: "Board not stated · nothing is checked against the wood or the table", count: 1, lines: "" },
    { message: "Cutter not stated · nothing is checked for its size, its shaft and the router", count: 1, lines: "" },
  ] });
  assert.deepEqual([found.setup.length, found.fix.length], [2, 0]);
  const said = verdict("BLOCKED", found, { tone: "ok" });
  assert.match(said.title, /Tell Millroom about the board and the cutter/);
  assert.match(said.short, /^BLOCKED .*not checked$/);
});

test("the plate and the Z travel that the user stated get plain words", () => {
  assert.match(plain("Z plate may reach fixture 1 · it stays 80 mm above the table, and this goes up to 102 mm").title, /may hit clamp 1/);
  assert.match(plainCollision({ severity: "limit", title: "z span" }).title, /Z travel/);
});

test("what is measured for one program is told apart from what is measured once", () => {
  const { machine } = sortFindings({ findings: [], missing: ["rpm_range", "installed_tool", "clearance_z_mm", "firmware"] });
  assert.deepEqual(machine.map(holdsNow), [false, true, true, false]);
  for (const text of ["RPM outside setup", "max_feed_mm_min exceeded", "max_plunge_mm_min exceeded", "max_a_feed_deg_min exceeded", "X outside tool-center bounds (g54_tool_center_bounds_mm)", "too deep (lowest_tip_z_mm)"]) {
    const p = plain(text);
    assert.ok(p.group === "fix" && p.help && !/_mm|setup/.test(p.title), text);
  }
});

test("a computer without 3D graphics is told so, and that the checks still work", () => {
  assert.match(noPicture(Error("Error creating WebGL context.")), /no 3D graphics.*virtual.*The checks/);
  assert.equal(noPicture(Error("bad stock")), "No 3D view: bad stock");
});

test("the load of the cutter is told in plain words, and what is said about it is kept", () => {
  assert.deepEqual(loadRows(undefined), []);
  const load = { assumed_edges: 2, chip_mm: 0.0625, chip_rule_mm: 0.15, depth_mm: 3, width_mm: 2.4, removed_cm3_min: 14.4, first_pass: { width_mm: 6, removed_cm3_min: 36 }, depth_rule_mm: 3, removed_rule_cm3_min: 45 };
  const [a, b, c] = loadRows({ cuts: [
    { at: ["operations[0]", "operations[2]"], name: "seat", kind: "area", load, says: ["If two (tool.teeth is not stated), each"] },
    { at: ["shape"], kind: "sheet", load: { chip_mm: 0.1 } },
    { at: ["rectangle"], kind: "rectangle", load: { chip_mm: 0.1, depth_mm: 18, width_mm: 6, removed_cm3_min: 20, finish: { depth_mm: 18, width_mm: 0.3 } } },
  ] });
  assert.equal(a.title, "seat, and 1 more like it");
  assert.equal(a.numbers, "0.0625 mm for each cutting edge (start rule 0.15), if it has 2, 3 mm deep (start rule 3), 6 mm wide at first, then 2.4, 36 cm³ of wood a minute (start rule 45)");
  assert.doesNotMatch(a.says[0], /tool\./);
  assert.deepEqual([b.title, b.says, b.numbers], ["Cut out several parts", [], "0.1 mm for each cutting edge"]);
  assert.deepEqual(loadTips([a, b, { ...a, title: "part" }]), [{ says: a.says, title: "seat, and 1 more like it; part" }]);
  assert.match(c.numbers, /last lap 0.3 mm wide and 18 deep$/);
});
