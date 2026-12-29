// Drawings for the measuring steps. Same rules as stepart.mjs: the inside of a 400 x 240 SVG.
import { H } from "./stepart.mjs";
const { C, text, rect, circle, path, arrow, good, measure, table, bit, nut, router, cutter, screen, plan, clamp, board } = H;
const CYAN = "#20e2ed";
// A page of settings with two lines to read.
const settings = (title, rows) => screen(40, 14, 320, 206, rect(56, 30, 288, 28, "#0f4c52", 3) + text(68, 49, title, 15, CYAN, "start") +
  rows.map(([name, v], i) => text(68, 96 + i * 54, name, 15, C.line, "start") + rect(228, 74 + i * 54, 116, 34, "#0b262a", 4, `stroke="${C.warn}" stroke-width="3" class="stepBlink"`) + text(286, 97 + i * 54, v, 17, C.warn)).join(""));
const ends = (axis) => (tr, v) => settings("F1 · " + tr("Axel ", "Axis ") + axis, [[tr("Lägsta läge", "Lowest place"), v?.[0] || "?"], [tr("Högsta läge", "Highest place"), v?.[1] || "?"]]);
const speed = (axis, unit = "mm/min") => (tr, v) => settings("F1 · " + tr("Axel ", "Axis ") + axis, [[tr("Högsta fart", "Highest speed"), v?.[0] || "?"]]) + arrow(80, 176, 300, 176, C.ok, 6) + text(190, 160, unit, 15, C.dim);
// The screen at the machine: big digits for the place in the work, small ones for the place in the machine.
const places = (big, small, lit) => screen(150, 20, 236, 190, rect(162, 32, 212, 24, "#0f4c52", 3) + text(172, 49, "G54", 14, CYAN, "start") +
  big.map(([a, n], i) => text(172, 90 + i * 34, a, 22, C.dim, "start") + text(364, 90 + i * 34, n, 24, lit === "both" ? C.warn : C.line, "end")).join("") +
  rect(162, 150, 212, 48, "#0b262a", 4, `stroke="${C.warn}" stroke-width="3" class="stepBlink"`) + text(172, 167, "Machine", 12, C.dim, "start") +
  small.map(([a, n], i) => text(172 + i * 104, 189, `${a} ${n}`, 15, C.warn, "start")).join(""));

export const MEASURE_ART = {
  endsX: ends("X"), endsY: ends("Y"), endsZ: ends("Z"), speedXY: speed("X, Y"), speedZ: speed("Z"), speedA: speed("A", "°/min"),
  dialEnds: (tr, v) => circle(200, 124, 62, C.dark, `stroke="${C.steelDark}" stroke-width="9"`) + path("M200 124L160 164", C.warn, 7) + path("M200 124L240 164", C.warn, 7, 'opacity=".45"') +
    text(116, 196, tr("Lägst", "Lowest"), 15, C.dim) + text(116, 220, v?.[0] || "?", 20, C.warn) + text(284, 196, tr("Högst", "Highest"), 15, C.dim) + text(284, 220, v?.[1] || "?", 20, C.warn) + text(200, 34, tr("Varv per minut", "Turns per minute"), 15),
  nutHeight: (tr, v) => table(206) + router(150, 96, 30) + measure(206, 96, 206, 206, v?.[0] ? `${v[0]} mm` : tr("mät här", "measure here")) + path("M168 96h44", C.warn, 2, 'stroke-dasharray="5 5"') +
    text(330, 60, tr("Z högst upp", "Z at the top"), 15, C.ok) + arrow(76, 90, 76, 34, C.ok, 5) + text(310, 230, tr("Bordet", "The table"), 14, C.dim),
  rightCutter: (tr) => router(130, 120, 60) + bit(130, 186, 66, 14) + good(230, 110, 26) + text(300, 176, tr("Samma fräs", "The same cutter"), 16),
  atZero: (tr, v) => `<path d="M46 196L74 156H142L118 196z" fill="${C.woodTop}"/><path d="M46 196h72v20h-72z" fill="${C.wood}"/><path d="M118 196l24 -40v20l-24 40z" fill="${C.woodDark}"/>` + path("M46 146V192", C.warn, 2, 'stroke-dasharray="5 5"') + cutter(46, 142, 40, 40) + circle(46, 196, 7, C.warn, 'class="stepBlink"') +
    places([["X", "0.000"], ["Y", "0.000"]], [["X", v?.[0] || "?"], ["Y", v?.[1] || "?"]]),
  twoHeights: (tr, v) => board(14, 196, 100, 24) + cutter(60, 150, 40, 40) + measure(116, 150, 116, 194, "") + places([["Z", v?.[0] || "?"]], [["Z", v?.[1] || "?"]], "both"),
  highest: (tr, v) => table(210) + board(40, 180, 220, 30) + clamp(180, 180) + path("M20 144H380", C.ok, 3, 'stroke-dasharray="9 7"') + measure(300, 144, 300, 180, v?.[0] ? `${v[0]} mm` : tr("mät", "measure"), C.warn) + path("M262 180h40", C.warn, 2) + cutter(90, 138, 34, 50) + arrow(118, 128, 180, 128, C.ok, 5) + text(330, 202, tr("Nollan", "Zero"), 14, C.dim),
  highestLow: (tr, v) => table(210) + board(40, 180, 220, 30) + clamp(180, 180) + path("M20 144H380", C.ok, 3, 'stroke-dasharray="9 7"') + measure(300, 144, 300, 210, v?.[0] ? `${v[0]} mm` : tr("mät", "measure"), C.warn) + path("M278 210h24", C.warn, 2) + cutter(90, 138, 34, 50) + arrow(118, 128, 180, 128, C.ok, 5) + text(330, 230, tr("Nollan", "Zero"), 14, C.dim),
  deepest: (tr, v) => table(200) + board(60, 140, 200, 60) + rect(143, 124, 14, 82, "#10262b") + cutter(150, 206, 104, 40) + measure(300, 140, 300, 206, v?.[0] ? `${v[0]} mm` : tr("mät", "measure"), C.warn) + path("M262 140h36M160 206h138", C.warn, 2, 'stroke-dasharray="5 5"') + text(330, 134, tr("Nollan", "Zero"), 14, C.dim),
  deepestLow: (tr, v) => table(200) + board(60, 140, 200, 60) + rect(143, 124, 14, 84, "#10262b") + cutter(150, 210, 108, 40) + measure(300, 200, 300, 212, v?.[0] ? `${v[0]} mm` : "0 mm", C.warn) + path("M278 200h20M160 212h138", C.warn, 2, 'stroke-dasharray="5 5"') + text(330, 190, tr("Nollan", "Zero"), 14, C.dim),
};
