// Drawings for the F7 steps. Each entry returns the inside of a 400 x 240 SVG.
// tr picks the language, v is the value the user has set on the step (dial, lamp, choice).
const C = {
  wood: "#dcae6b", woodTop: "#efc98c", woodDark: "#a97a3e", steel: "#a9b9be", steelDark: "#5f7277",
  body: "#138a94", bodyDark: "#0b5a61", dark: "#1b2a2e", ok: "#35d07f", bad: "#ff5a4d", warn: "#ffb347", line: "#e9f6f7", dim: "#7f979c",
};
const text = (x, y, s, size = 14, fill = C.line, anchor = "middle") =>
  `<text x="${x}" y="${y}" font-size="${size}" fill="${fill}" text-anchor="${anchor}" font-weight="700" font-family="Arial,sans-serif">${s}</text>`;
const rect = (x, y, w, h, fill, r = 0, more = "") => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" fill="${fill}" ${more}/>`;
const circle = (x, y, r, fill, more = "") => `<circle cx="${x}" cy="${y}" r="${r}" fill="${fill}" ${more}/>`;
const path = (d, stroke, w = 3, more = "") => `<path d="${d}" fill="none" stroke="${stroke}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" ${more}/>`;
function arrow(x1, y1, x2, y2, color = C.ok, w = 5, cls = "") {
  const a = Math.atan2(y2 - y1, x2 - x1), k = 6 + w * 1.6;
  const p = (d) => `${(x2 - k * Math.cos(a + d)).toFixed(1)} ${(y2 - k * Math.sin(a + d)).toFixed(1)}`;
  return `<g class="${cls}">${path(`M${x1} ${y1}L${x2} ${y2}M${p(0.6)}L${x2} ${y2}L${p(-0.6)}`, color, w)}</g>`;
}
const good = (x, y, r = 16) => circle(x, y, r, C.ok) + path(`M${x - r * 0.45} ${y}l${r * 0.32} ${r * 0.36}l${r * 0.6} ${-r * 0.7}`, "#04210f", r * 0.24);
const wrong = (x, y, r = 16) => circle(x, y, r, C.bad) + path(`M${x - r * 0.4} ${y - r * 0.4}l${r * 0.8} ${r * 0.8}m0 ${-r * 0.8}l${-r * 0.8} ${r * 0.8}`, "#2b0501", r * 0.24);
// A measure with end marks, vertical or horizontal.
function measure(x1, y1, x2, y2, label, color = C.warn) {
  const v = x1 === x2;
  const ends = v ? `M${x1 - 7} ${y1}h14M${x2 - 7} ${y2}h14` : `M${x1} ${y1 - 7}v14M${x2} ${y2 - 7}v14`;
  return path(`M${x1} ${y1}L${x2} ${y2}${ends}`, color, 3) + (v ? text(x1 + 14, (y1 + y2) / 2 + 6, label, 17, color, "start") : text((x1 + x2) / 2, y1 - 10, label, 17, color));
}
// Board seen from the front with a strip of its top.
const board = (x, y, w, h = 34) =>
  `<path d="M${x} ${y}l16 -16h${w}l-16 16z" fill="${C.woodTop}"/><path d="M${x + w} ${y}l16 -16v${h}l-16 16z" fill="${C.woodDark}"/>` +
  rect(x, y, w, h, C.wood) + path(`M${x + 8} ${y + h * 0.4}h${w * 0.5}M${x + w * 0.4} ${y + h * 0.72}h${w * 0.5}`, C.woodDark, 1.5, 'opacity=".6"');
const table = (y = 206) => rect(0, y, 400, 240 - y, "#22343a") + rect(0, y, 400, 3, "#3b555c");
// Cutter with its tip at x, y.
const bit = (x, y, h = 44, w = 10) =>
  rect(x - w / 2, y - h, w, h, C.steel, 1) + path(`M${x - w / 2} ${y - 4}l${w} -8M${x - w / 2} ${y - 15}l${w} -8M${x - w / 2} ${y - 26}l${w} -8`, C.steelDark, 2);
// Router with the collet nut bottom at x, y.
const nut = (x, y) => rect(x - 17, y - 18, 34, 18, C.steelDark, 3) + path(`M${x - 6} ${y - 17}v16M${x + 6} ${y - 17}v16`, "#2f4247", 2);
const router = (x, y, top = 110) =>
  nut(x, y) + rect(x - 11, y - 28, 22, 11, C.steel) + rect(x - 33, y - 28 - top, 66, top, C.body, 9) + rect(x - 33, y - 44 - top, 66, 28, C.dark, 9) +
  rect(x - 27, y - 14 - top, 10, Math.max(4, top - 26), "#ffffff22", 5) + rect(x - 40, y - 68, 80, 13, C.steelDark, 3);
const cutter = (x, y, h = 44, top = 90) => router(x, y - h, top) + bit(x, y, h);
const plug = (x, y) => rect(x, y - 13, 34, 26, C.dark, 6, `stroke="${C.steel}" stroke-width="2"`) + rect(x + 34, y - 9, 14, 4, C.steel) + rect(x + 34, y + 5, 14, 4, C.steel);
const socket = (x, y) => rect(x, y - 30, 52, 60, "#e8eeef", 8) + circle(x + 26, y, 19, "#c3d0d3") + circle(x + 19, y, 3.4, C.dark) + circle(x + 33, y, 3.4, C.dark);
const estop = (x, y, out = true) =>
  rect(x - 52, y, 104, 54, "#f2c230", 8) + rect(x - 22, y - (out ? 26 : 8), 44, out ? 28 : 10, "#7d1a13") +
  `<ellipse cx="${x}" cy="${y - (out ? 34 : 12)}" rx="42" ry="15" fill="#e0382b"/><ellipse cx="${x}" cy="${y - (out ? 39 : 17)}" rx="34" ry="10" fill="#ff6659"/>`;
const screen = (x, y, w, h, inner) => rect(x, y, w, h, "#2a3b40", 10) + rect(x + 8, y + 8, w - 16, h - 16, "#041316", 5) + inner;
const clamp = (x, y) => rect(x, y - 14, 44, 12, C.steel, 3) + rect(x + 15, y - 30, 8, 34, C.steelDark, 2) + rect(x + 9, y - 36, 20, 9, C.steelDark, 3);
// Machine from above, front edge at the bottom. gx, gy place the router.
function plan(gx, gy, extra = "", cls = "") {
  return rect(50, 24, 300, 186, "#1c2c31", 6) + rect(66, 40, 268, 154, "#7d6243", 3) + rect(52, 28, 12, 178, C.steel, 4) + rect(336, 28, 12, 178, C.steel, 4) +
    `<g class="${cls}">${rect(46, gy - 11, 308, 22, C.steelDark, 5)}<g class="${cls && cls + "X"}">${rect(gx - 20, gy - 19, 40, 38, C.dark, 6)}${circle(gx, gy, 14, C.body)}${circle(gx, gy, 5, C.steel)}</g></g>` + extra;
}
const touchPlate = (x, y, w, h) => rect(x, y, w, h, "#c9d3d6", 3, `stroke="${C.steelDark}" stroke-width="2"`);
const magnet = (x, y) => rect(x, y, 28, 18, C.bad, 5) + rect(x, y, 8, 18, C.steel, 2);
const lamp = (x, y, color, cls = "") => circle(x, y, 20, color, `class="${cls}" stroke="#fff" stroke-opacity=".25" stroke-width="4"`);
const DIAL = [10000, 12000, 17000, 22000, 27000, 30000];
/** Dial position for a speed, 1 to 6, linear between the maker's no-load steps. */
export function dialFor(rpm) {
  if (!(rpm >= DIAL[0] && rpm <= DIAL[5])) return null;
  const i = Math.min(4, Math.max(0, DIAL.findIndex((r) => r >= rpm) - 1));
  return Math.round((i + 1 + (rpm - DIAL[i]) / (DIAL[i + 1] - DIAL[i])) * 10) / 10;
}
/** Sideways error in mm over the height, from the two diagonals of a cut rectangle. */
export const skew = (a, b, width) => (a * a - b * b) / (4 * width);

export const ART = {
  // Power on
  estopOut: (tr) => estop(120, 130, false) + wrong(120, 206) + arrow(180, 110, 230, 110, C.line) + estop(290, 130) + good(290, 206) + arrow(350, 122, 350, 72, C.ok) + text(120, 60, tr("Intryckt", "Pressed"), 16, C.dim) + text(280, 60, tr("Utdragen", "Released"), 16),
  clearTable: (tr) => plan(200, 60, `<g class="stepBlink">${rect(110, 128, 60, 12, C.warn, 4)}${circle(108, 134, 11, C.warn)}${rect(236, 110, 46, 30, C.warn, 5)}</g>` + path("M140 118q10 -70 -78 -86M260 100q10 -60 88 -70", C.ok, 4, 'stroke-dasharray="8 8"')) + text(200, 232, tr("Bort med verktyg och lösa saker", "Take away tools and loose things"), 14),
  lampGreen: (tr) => rect(70, 60, 110, 110, C.dark, 10, `stroke="${C.steel}" stroke-width="3"`) + rect(180, 92, 26, 46, C.steel, 4) + rect(206, 107, 40, 16, C.steelDark) + lamp(125, 98, C.ok) + text(125, 148, "MOTOR", 14, C.dim) + good(300, 100, 24) + text(300, 156, tr("Grönt på alla fyra", "Green on all four"), 14) + text(125, 200, "X · Y · B · Z", 16),
  home: () => plan(250, 90, "", "stepHome") + text(28, 200, "Y", 20, C.ok) + arrow(28, 110, 28, 176, C.ok, 5) + text(196, 18, "X", 20, C.ok) + arrow(180, 13, 90, 13, C.ok, 5) + rect(362, 60, 30, 120, "#0d1d21", 6) + text(377, 200, "Z", 20, C.ok) + arrow(377, 160, 377, 80, C.ok, 5),
  // Change cutter
  unplug: () => socket(300, 120) + plug(150, 120) + path("M150 120q-40 0 -50 40t-60 50", C.dark, 9) + path("M150 120q-40 0 -50 40t-60 50", C.steelDark, 5) + arrow(210, 78, 140, 78, C.warn) + rect(20, 30, 60, 110, C.body, 9) + rect(39, 140, 22, 16, C.steelDark, 3),
  nutOff: (tr) => router(110, 170, 80) + path("M66 176a46 16 0 0 0 88 4", C.warn, 5) + arrow(150, 186, 156, 172, C.warn, 5) + bit(110, 232, 40) + rect(226, 60, 1.5, 130, C.dim) + router(310, 150, 60) + wrong(310, 190, 18) + text(310, 230, tr("Dra aldrig åt utan fräs", "Never tighten it empty"), 13, C.bad),
  shank: (tr) => rect(90, 14, 90, 60, C.steelDark, 6) + rect(100, 74, 70, 46, C.steel, 6) + rect(122, 20, 26, 100, "#0c191c") + rect(125, 34, 20, 130, "#d8e2e5") + bit(135, 214, 52, 20) + measure(200, 34, 200, 120, tr("minst 19 mm", "at least 19 mm"), C.ok) + good(330, 170, 20) + arrow(60, 170, 60, 110, C.ok),
  stickout: (tr, v) => router(150, 84, 40) + bit(150, 190, 106, 14) + measure(196, 84, 196, 190, v ? `${v} mm` : tr("mät här", "measure here")) + board(70, 190, 150, 26) + text(300, 60, tr("Mutter", "Nut"), 14, C.dim) + path("M272 56L176 74", C.dim, 1.5) + text(300, 176, tr("Spets", "Tip"), 14, C.dim) + path("M278 172L162 186", C.dim, 1.5),
  tighten: () => router(200, 150, 80) + bit(200, 206, 56, 12) + rect(212, 134, 130, 15, C.steel, 7) + circle(212, 141, 15, C.steel) + rect(60, 106, 130, 13, C.steelDark, 6) + `<g class="stepNudge">${arrow(330, 176, 290, 176, C.ok)}</g>` + good(360, 60, 20),
  againZ: (tr) => cutter(110, 178, 40, 60) + cutter(290, 178, 66, 40) + board(40, 178, 310, 28) + measure(160, 138, 160, 178, "") + measure(340, 112, 340, 178, "") + text(200, 230, tr("Ny längd: nollställ Z igen", "New length: zero Z again"), 16, C.warn),
  // Zero
  hold: (tr) => table(200) + board(20, 170, 150) + good(90, 100, 18) + `<path d="M226 184q70 -34 146 0v16h-146z" fill="${C.wood}"/>` + path("M226 184q70 -34 146 0", C.woodTop, 4) + wrong(300, 100, 18) + text(90, 64, tr("Ligger platt", "Lies flat"), 15) + text(300, 64, tr("Gungar", "Rocks"), 15) + arrow(300, 146, 300, 126, C.bad, 4),
  corner: (tr) => `<path d="M90 190L150 70H350L290 190z" fill="${C.woodTop}"/><path d="M90 190h200v22h-200z" fill="${C.wood}"/><path d="M290 190l60 -120v22l-60 120z" fill="${C.woodDark}"/>` + cutter(90, 190, 40, 60) + arrow(120, 176, 190, 176, C.bad, 5) + text(204, 182, "X", 20, C.bad) + arrow(142, 160, 178, 88, C.ok, 5) + text(196, 100, "Y", 20, C.ok) + circle(90, 190, 9, C.warn, 'class="stepBlink"') + text(300, 40, tr("Främre vänstra hörnet", "Front left corner"), 15),
  plateThick: (tr, v) => board(50, 170, 200, 40) + touchPlate(110, 140, 110, 30) + measure(286, 140, 286, 170, v ? `${v} mm` : tr("mät här", "measure here"), C.ok) + path("M110 154q-50 0 -60 -40t-30 -60", C.bad, 4) + text(165, 120, tr("Plattan", "The plate"), 15),
  magnetOn: (tr) => cutter(150, 196, 46, 70) + magnet(168, 132) + path("M196 141q70 0 80 50t70 30", C.bad, 4) + `<g class="stepNudge">${arrow(268, 100, 214, 128, C.ok)}</g>` + text(300, 84, tr("Magneten på muttern", "Magnet on the nut"), 15) + good(60, 150, 18),
  plateTest: (tr) => cutter(110, 150, 40, 50) + magnet(128, 92) + path("M156 101q40 10 30 60t-36 6", C.bad, 4) + `<g class="stepNudge">${touchPlate(60, 152, 90, 20)}</g>` + screen(236, 40, 146, 104, rect(246, 50, 126, 24, "#0f4c52", 3) + text(262, 67, "PROBE", 13, "#20e2ed", "start") + circle(350, 62, 9, C.ok, 'class="stepBlink"') + text(309, 116, "F3", 24, "#20e2ed")) + text(200, 216, tr("Nuddar: grön. Fri: släckt.", "Touching: green. Free: off."), 16),
  plateUnder: (tr) => board(50, 186, 300, 34) + touchPlate(140, 162, 100, 24) + cutter(190, 140, 42, 50) + magnet(208, 80) + path("M236 89q50 10 44 50t-38 36", C.bad, 4) + arrow(70, 120, 70, 156, C.warn, 4) + text(70, 106, tr("Platt", "Flat"), 15) + text(346, 146, tr("Lite luft", "A small gap"), 14, C.ok) + path("M302 142L198 150", C.ok, 2),
  plateUnderLow: (tr) => table(200) + board(30, 166, 130) + touchPlate(220, 176, 100, 24) + cutter(270, 154, 42, 50) + magnet(288, 94) + path("M316 103q50 10 40 50t-36 34", C.bad, 4) + arrow(190, 130, 226, 168, C.warn, 4) + text(118, 116, tr("På bordet, inte på träet", "On the table, not on the wood"), 15, C.warn),
  probeFill: (tr, v) => screen(40, 14, 320, 206, rect(56, 30, 288, 26, "#0f4c52", 3) + text(68, 48, "F3 · Probing", 15, "#20e2ed", "start") + text(332, 48, "G54", 15, "#20e2ed", "end") + [["Z Offset", v ? `${v} mm` : tr("plattans tjocklek", "plate thickness"), C.ok], ["Z Position", "0", C.line]].map(([name, value, c], k) => text(68, 90 + k * 38, name, 15, C.dim, "start") + rect(168, 70 + k * 38, 176, 28, "#0b262a", 3, `stroke="${c}" stroke-width="2"`) + text(256, 89 + k * 38, value, 14, c)).join("") + rect(130, 160, 140, 36, "#20e2ed", 5, 'class="stepBlink"') + text(200, 183, "Save Settings", 15, "#03282b")),
  plateProbe: (tr) => board(30, 186, 220, 34) + touchPlate(90, 162, 100, 24) + `<g class="stepDescend">${cutter(140, 162, 42, 40)}${magnet(158, 102)}</g>` + arrow(60, 90, 60, 150, C.ok) + screen(262, 30, 124, 116, [0, 1, 2].map((r) => [0, 1, 2].map((c) => rect(278 + c * 32, 44 + r * 30, 26, 24, r === 1 && c === 1 ? "#20e2ed" : "#0b262a", 3, r === 1 && c === 1 ? 'class="stepBlink"' : "")).join("")).join("")) + rect(276, 164, 96, 36, "#b3331d", 6) + text(324, 187, "FEED HOLD", 13) + text(324, 222, tr("Handen här", "Hand here"), 14, C.warn),
  plateProbeLow: (tr) => table(186) + board(-40, 152, 100) + touchPlate(90, 162, 100, 24) + `<g class="stepDescend">${cutter(140, 162, 42, 40)}${magnet(158, 102)}</g>` + arrow(76, 60, 76, 120, C.ok) + screen(262, 30, 124, 116, [0, 1, 2].map((r) => [0, 1, 2].map((c) => rect(278 + c * 32, 44 + r * 30, 26, 24, r === 1 && c === 1 ? "#20e2ed" : "#0b262a", 3, r === 1 && c === 1 ? 'class="stepBlink"' : "")).join("")).join("")) + rect(276, 164, 96, 36, "#b3331d", 6) + text(324, 187, "FEED HOLD", 13) + text(324, 222, tr("Handen här", "Hand here"), 14, C.warn),
  lift15: () => board(50, 190, 240, 30) + cutter(150, 128, 40, 50) + measure(220, 128, 220, 190, "15.0 mm", C.ok) + screen(306, 40, 88, 64, text(350, 80, "Z 15.0", 18, "#20e2ed")) + good(350, 134, 18),
  lift15Low: () => table(200) + board(20, 166, 130) + cutter(230, 128, 40, 50) + measure(290, 128, 290, 200, "= Z", C.ok) + good(350, 90, 18),
  plateOff: (tr) => cutter(110, 150, 40, 50) + board(40, 186, 170, 34) + touchPlate(250, 176, 100, 24) + magnet(258, 120) + path("M286 129q60 6 50 46", C.bad, 4) + `<g class="stepNudge">${arrow(150, 150, 226, 150, C.warn)}</g>` + text(290, 84, tr("Platta, sladd, magnet", "Plate, lead, magnet"), 15),
  // Cut a job
  file: (tr, v) => screen(60, 20, 280, 170, rect(76, 40, 248, 26, "#0f4c52", 3) + text(200, 59, "F6", 15, "#20e2ed") + [0, 1, 2].map((i) => rect(76, 76 + i * 32, 248, 26, i === 1 ? "#20e2ed" : "#0b262a", 3)).join("") + text(200, 126, v || tr("ditt-jobb.nc", "your-job.nc"), v?.length > 24 ? 12 : 15, "#03282b")) + rect(170, 190, 60, 14, "#2a3b40") + rect(130, 204, 140, 10, "#2a3b40", 5),
  dial: (tr, v) => {
    const pos = dialFor(Number(v)) ?? 1, at = (n) => ((n - 1) / 5) * 250 - 215, pt = (n, r) => [200 + r * Math.cos((at(n) * Math.PI) / 180), 134 + r * Math.sin((at(n) * Math.PI) / 180)];
    const needle = pt(pos, 42);
    return circle(200, 134, 56, C.dark, `stroke="${C.steelDark}" stroke-width="8"`) + DIAL.map((r, i) => { const [x, y] = pt(i + 1, 76), [a, b] = pt(i + 1, 112); return text(x, y + 6, i + 1, 19) + text(a, b + 5, r / 1000 + " 000", 12, C.dim); }).join("") + path(`M200 134L${needle[0].toFixed(1)} ${needle[1].toFixed(1)}`, C.ok, 8) + circle(200, 134, 10, C.steel) + text(200, 178, String(pos), 26, C.ok);
  },
  pathView: (tr) => rect(60, 30, 280, 170, C.wood, 4) + path("M110 66h180v98h-180z", "#0b7dff", 5, 'class="stepDraw" pathLength="100"') + [[78, 48], [322, 48], [322, 182]].map(([x, y]) => circle(x, y, 9, C.steel) + path(`M${x - 5} ${y}h10M${x} ${y - 5}v10`, C.dark, 2) + good(x + (x < 200 ? 0 : 0), y + (y < 100 ? 22 : -22), 9)).join("") + circle(200, 66, 11, C.steel, `stroke="${C.bad}" stroke-width="4"`) + wrong(200, 96, 13) + text(200, 226, tr("Skruven får inte sitta på den blå banan", "No screw on the blue path"), 14),
  boot: (tr) => board(50, 186, 300, 30) + router(200, 130, 60) + bit(200, 184, 54) + rect(140, 128, 120, 18, "#39555c", 6) + path([...Array(13)].map((_, i) => `M${146 + i * 9} 146v38`).join(""), "#c7d6d9", 3) + path("M260 137q60 0 70 -60t60 -50", C.steelDark, 16) + path("M260 137q60 0 70 -60t60 -50", "#39555c", 10) + good(78, 110, 18) + text(78, 78, tr("Borsten nuddar", "Brush touches"), 14),
  protect: () => path("M70 120q0 -34 50 -34t50 34q0 34 -34 34q-16 0 -16 -18q0 18 -16 18q-34 0 -34 -34z", "#20e2ed", 6, 'style="fill:#20e2ed33"') + path("M70 116l-26 -14M170 116l26 -14", C.steel, 7) + path("M250 130v-20a50 50 0 0 1 100 0v20", C.steel, 9) + rect(236, 118, 28, 52, C.warn, 12) + rect(336, 118, 28, 52, C.warn, 12) + good(120, 196) + good(300, 200),
  holdStop: (tr) => rect(40, 60, 110, 46, "#b3331d", 8) + text(95, 89, "FEED HOLD", 14) + arrow(160, 83, 196, 83, C.line, 4) + router(262, 150, 70) + bit(262, 200, 50) + path("M230 206a34 10 0 0 0 64 0", C.bad, 4, 'class="stepBlink"') + text(262, 236, tr("Routern snurrar fortfarande!", "The router still spins!"), 14, C.bad) + estop(95, 170) + text(350, 100, tr("Av här", "Off here"), 13, C.warn) + path("M340 90L296 34", C.warn, 3),
  watch: (tr, v) => board(60, 186, 250, 30) + `<g class="stepDescend">${cutter(150, 160, 44, 60)}</g>` + arrow(210, 90, 210, 160, C.warn) + estop(350, 120) + text(340, 234, tr("Handen nära", "Hand close"), 14) + (v ? text(120, 26, v, 15, C.ok) : ""),
  measurePart: () => rect(110, 110, 170, 80, C.wood, 3) + rect(96, 60, 14, 100, C.steel, 2) + rect(280, 60, 14, 100, C.steel, 2) + rect(80, 48, 290, 16, C.steel, 3) + rect(272, 42, 60, 28, C.steelDark, 5) + text(302, 62, "170.0", 15, "#20e2ed") + good(195, 212),
  // After the job
  vacuum: () => table(200) + board(150, 180, 200, 20) + [[170, 172], [196, 168], [230, 173], [262, 169], [300, 172], [330, 168]].map(([x, y]) => circle(x, y, 5, C.woodTop, 'class="stepBlink"')).join("") + `<g class="stepSweep"><path d="M120 158l30 -8 16 18 -40 12z" fill="${C.dark}" stroke="${C.steel}" stroke-width="3"/>${path("M130 158L60 40", C.steel, 14)}</g>`,
  air: (tr) => rect(30, 150, 340, 16, C.steel, 7) + path([...Array(22)].map((_, i) => `M${40 + i * 15} 188l10 18`).join(""), C.steel, 5) + rect(30, 184, 340, 26, "none", 4, `stroke="${C.steelDark}" stroke-width="3"`) + rect(60, 40, 40, 70, C.warn, 8) + rect(98, 50, 40, 10, C.steel, 3) + path("M142 56l60 84M146 52l100 88M142 62l24 78", C.line, 3, 'stroke-dasharray="6 9" class="stepBlink"') + text(300, 136, tr("Skena", "Rail"), 14, C.dim) + text(300, 232, tr("Kulskruv", "Ball screw"), 14, C.dim),
  oil: (tr) => path([...Array(22)].map((_, i) => `M${40 + i * 15} 150l10 26`).join(""), C.steel, 6) + rect(30, 146, 340, 34, "none", 4, `stroke="${C.steelDark}" stroke-width="3"`) + rect(166, 128, 80, 70, C.woodDark, 6) + rect(166, 128, 80, 70, "#c69b35", 6) + circle(206, 134, 6, C.dark) + `<path d="M206 104q-9 14 0 18q9 -4 0 -18z" fill="${C.warn}" class="stepBlink"/>` + rect(196, 20, 20, 50, C.bad, 4) + path("M206 70v22", C.steel, 5) + text(206, 222, tr("Oljehål i muttern", "Oil port in the nut"), 14) + arrow(120, 116, 60, 116, C.ok, 4) + arrow(290, 116, 350, 116, C.ok, 4),
  // Faults
  hitStop: (tr) => `<g class="stepPress">${arrow(200, 20, 200, 78, C.warn, 9)}</g>` + estop(200, 130) + text(200, 214, tr("Tryck. Ta bort händerna. Vänta.", "Press. Hands off. Wait."), 16),
  lamp: (tr, v) => {
    const now = { green: [C.ok, ""], red: [C.bad, ""], both: [C.bad, "stepBlink"], flash: [C.bad, "stepFlash"] }[v] ?? ["#324b51", ""];
    return rect(60, 50, 120, 130, C.dark, 10, `stroke="${C.steel}" stroke-width="3"`) + rect(180, 90, 28, 50, C.steel, 4) + rect(208, 107, 44, 16, C.steelDark) + (v === "both" ? lamp(120, 96, C.ok) : "") + lamp(120, 96, now[0], now[1]) + text(120, 156, "MOTOR", 14, C.dim) + path("M300 96L150 96", C.warn, 3) + text(330, 90, tr("Titta här", "Look here"), 15, C.warn);
  },
  sensor: (tr) => rect(40, 120, 320, 18, C.steel, 6) + rect(120, 82, 34, 40, C.dark, 5) + circle(137, 100, 7, C.bad, 'class="stepBlink"') + rect(226, 92, 60, 30, C.steelDark, 4) + rect(214, 98, 14, 12, C.warn, 2) + [[126, 76], [146, 72], [112, 114], [160, 116]].map(([x, y]) => circle(x, y, 6, C.woodTop)).join("") + text(137, 60, tr("Spån på givaren?", "Chips on the sensor?"), 14, C.warn) + text(262, 160, tr("Flaggan rak?", "Flag straight?"), 14, C.warn) + path("M50 190q40 -30 80 0t80 0t80 0t60 -8", C.steelDark, 7) + text(200, 228, tr("Kabeln hel?", "Cable whole?"), 14, C.warn),
  powerCycle: (tr) => [[tr("Av", "Off"), 70, C.bad], ["30 s", 200, C.warn], [tr("På", "On"), 330, C.ok]].map(([s, x, c]) => circle(x, 96, 42, "#0d2024", `stroke="${c}" stroke-width="6"`) + text(x, 104, s, 22, c)).join("") + arrow(122, 96, 146, 96, C.line, 4) + arrow(252, 96, 276, 96, C.line, 4) + text(200, 190, tr("Nödstoppet utdraget innan du slår på", "E-stop released before power on"), 15),
  moved: (tr) => rect(60, 60, 200, 120, "none", 3, `stroke="${C.ok}" stroke-width="3" stroke-dasharray="8 6"`) + `<g transform="rotate(7 160 120) translate(26 8)" class="stepBlink">${rect(60, 60, 200, 120, C.wood, 3)}</g>` + wrong(340, 90, 22) + text(200, 224, tr("Har skivan flyttat sig?", "Has the board moved?"), 16),
  boundary: (tr) => rect(50, 40, 300, 130, C.wood, 4) + path("M80 70h90v70h-90z", C.dim, 5) + path("M220 70h100v70h-100z", "#0b7dff", 5) + good(125, 105, 14) + arrow(270, 200, 270, 150, C.ok, 6) + text(270, 224, tr("Börja här", "Start here"), 15, C.ok) + text(125, 196, tr("Klart", "Done"), 15, C.dim),
  // One-time checks
  rod: (tr, v) => circle(200, 120, 50, C.steel) + circle(190, 110, 34, "#c8d5d9") + rect(134, 40, 16, 110, C.steelDark, 2) + rect(250, 40, 16, 110, C.steelDark, 2) + rect(110, 28, 240, 18, C.steelDark, 3) + rect(270, 20, 76, 34, C.dark, 5) + text(308, 43, (v || "?") + " mm", 17, "#20e2ed") + text(200, 206, tr("Den blanka stången på Z", "The bright rod on Z"), 15),
  slider: (tr, v) => {
    const p = Number(v) || 0;
    return rect(150, 24, 100, 190, C.steelDark, 8) + [0, 1, 2, 3].map((i) => circle(200, 54 + i * 40, 12, p === i + 1 ? C.ok : "#0c191c", `stroke="${C.steel}" stroke-width="3"`) + text(200, 60 + i * 40, i + 1, 14, p === i + 1 ? "#04210f" : C.dim)).join("") + rect(60, 44, 74, 40, C.dark, 5) + text(97, 70, tr("Överst", "Top"), 13) + text(310, 58, tr("Makita: hänger lägst", "Makita: hangs lowest"), 12, C.ok) + text(310, 178, tr("Hänger högst", "Hangs highest"), 12, C.dim) + path("M136 64h40", C.steel, 3);
  },
  armHit: (tr) => plan(92, 176, rect(56, 168, 24, 40, C.bad, 4, 'class="stepBlink"')) + path("M92 176L64 188", C.warn, 8) + text(236, 110, tr("Slår armen i här?", "Does the arm hit here?"), 15) + arrow(170, 124, 84, 178, C.warn, 3),
  outlets: (tr, v) => [["ROUTER", 110, v === "router" || v === "both"], ["VAC", 290, v === "vac" || v === "both"]].map(([s, x, off]) => socket(x - 26, 104) + circle(x, 54, 9, v ? (off ? "#4b5d61" : C.ok) : C.warn) + text(x, 160, s, 16) + (v ? text(x, 184, off ? tr("stannar", "stops") : tr("fortsätter", "keeps on"), 14, off ? C.dim : C.warn) : "")).join("") + rect(160, 200, 80, 30, "#b3331d", 6) + text(200, 220, "HOLD", 14),
  estopTest: (tr) => plug(40, 90) + wrong(110, 126, 12) + socket(150, 90) + text(130, 164, tr("Routern urdragen", "Router unplugged"), 14) + estop(310, 100) + `<g class="stepPress">${arrow(310, 4, 310, 46, C.warn, 7)}</g>` + text(310, 186, tr("Slocknar lamporna?", "Do the lamps go out?"), 14),
  diagonals: () => rect(70, 50, 260, 140, C.wood, 3) + path("M74 186L326 54", C.bad, 4) + path("M74 54L326 186", "#0b7dff", 4) + circle(140, 90, 14, "#041316") + text(140, 96, "B", 15, "#6bb4ff") + circle(140, 150, 14, "#041316") + text(140, 156, "A", 15, C.bad),
  tram: (tr) => table(190) + router(200, 120, 60) + rect(112, 116, 176, 10, C.steel, 4) + rect(114, 126, 8, 62, C.steel, 2) + path("M160 150a40 12 0 0 0 80 0", C.warn, 4) + arrow(236, 156, 242, 146, C.warn, 4) + text(118, 222, tr("Lika avstånd runt om", "Same gap all the way round"), 14, C.line, "start") + good(330, 150, 18),
  fwReset: (tr) => screen(30, 40, 150, 130, text(105, 92, "v5", 30, "#20e2ed") + text(105, 128, tr("inställt", "all set"), 14)) + arrow(190, 105, 220, 105, C.warn) + screen(230, 40, 150, 130, text(305, 92, "V6 beta", 24, "#20e2ed") + text(305, 128, tr("allt nollställt", "all reset"), 14, C.warn)) + text(200, 208, tr("Allt skrivs in igen för hand", "Everything is entered again by hand"), 15, C.warn),
  fwAbout: (tr) => screen(60, 26, 280, 180, text(200, 62, "F1 · About", 18, "#20e2ed") + ["Serial No", "Software", "Kernel / Core"].map((s, i) => text(90, 100 + i * 32, s, 15, C.line, "start") + rect(220, 86 + i * 32, 90, 20, "#0f4c52", 3)).join("")),
  fwPhotos: (tr) => screen(24, 40, 210, 140, text(129, 72, "F1", 20, "#20e2ed") + [0, 1, 2].map((i) => rect(46, 86 + i * 24, 164, 14, "#0f4c52", 3)).join("")) + rect(280, 40, 80, 150, C.dark, 10, `stroke="${C.steel}" stroke-width="3"`) + rect(288, 56, 64, 108, "#0f4c52", 3) + [0, 1, 2].map((i) => rect(294, 74 + i * 24, 52, 10, "#20e2ed", 2)).join("") + arrow(240, 110, 274, 110, C.ok) + text(200, 224, tr("Varje sida, läsbara siffror", "Every page, readable numbers"), 15),
  fwCopy: (tr) => rect(40, 84, 66, 44, C.steel, 4) + rect(106, 94, 26, 24, "#e8eeef", 2) + text(73, 152, "USB", 15) + arrow(146, 106, 196, 106, C.ok) + screen(210, 40, 160, 110, text(290, 88, ".HTG", 22, "#20e2ed") + text(290, 116, ".txt", 18)) + rect(190, 156, 200, 14, C.steelDark, 5) + good(370, 40),
  fwStick: (tr) => rect(20, 90, 90, 56, C.steel, 5) + rect(110, 103, 30, 30, "#e8eeef", 2) + text(65, 124, "FAT32", 16, C.dark) + arrow(150, 118, 178, 118, C.line) + rect(190, 40, 190, 164, "#0d2024", 8, `stroke="${C.warn}" stroke-width="3"`) + text(285, 66, "MASSO", 18, C.warn) + ["kernel", "V6", "v5"].map((s, i) => rect(210, 80 + i * 38, 150, 28, "#0f4c52", 4) + text(285, 100 + i * 38, s, 16, "#20e2ed")).join(""),
  fwPower: (tr) => rect(30, 80, 90, 90, C.dark, 8, `stroke="${C.ok}" stroke-width="3"`) + text(75, 132, "UPS", 24, C.ok) + path("M120 125h50", C.steel, 6) + screen(170, 60, 130, 110, text(235, 120, "MASSO", 18, "#20e2ed")) + rect(316, 90, 70, 30, C.steelDark, 4) + rect(336, 136, 28, 40, C.steel, 13) + text(200, 214, tr("Strömmen får inte brytas", "The power must not fail"), 15, C.warn),
  fwLoader: (tr) => [[tr("1. Slå på", "1. Power on"), 70], [tr("2. Knacka", "2. Tap"), 200], [tr("3. Sätt i USB", "3. Plug in USB"), 330]].map(([s, x]) => text(x, 204, s, 15)).join("") + circle(70, 110, 38, "#0d2024", `stroke="${C.ok}" stroke-width="5"`) + path("M70 84v26", C.ok, 6) + screen(142, 60, 116, 100, circle(200, 110, 14, C.warn, 'class="stepBlink"') + circle(200, 110, 26, "none", `stroke="${C.warn}" stroke-width="3"`)) + rect(292, 88, 50, 40, C.steel, 4) + rect(342, 97, 24, 22, "#e8eeef", 2) + arrow(110, 110, 134, 110, C.line, 3) + arrow(262, 110, 284, 110, C.line, 3),
  fwKernel: (tr) => screen(50, 20, 300, 116, text(200, 58, "Kernel update", 18, "#20e2ed") + rect(80, 80, 240, 22, "#0d2024", 4, `stroke="${C.steel}" stroke-width="2"`) + rect(82, 82, 150, 18, C.warn, 3, 'class="stepBlink"')) + [[tr("Ström", "Power"), 90], [tr("Nödstopp", "E-stop"), 200], ["USB", 310]].map(([s, x]) => wrong(x, 168) + text(x, 212, s, 15)).join(""),
  fwGantry: (tr) => rect(60, 40, 22, 160, C.steelDark, 5) + rect(318, 40, 22, 160, C.steelDark, 5) + rect(52, 104, 296, 32, C.steel, 6) + text(200, 126, tr("Portal", "Gantry"), 16, C.dark) + arrow(36, 150, 36, 90, C.ok) + arrow(364, 150, 364, 90, C.ok) + text(36, 180, "Y", 22, C.ok) + text(364, 180, "B", 22, C.ok) + text(200, 224, tr("Samma håll, samtidigt", "Same way, together"), 15),
  usb: () => screen(30, 40, 200, 130, text(130, 100, "F1", 30, "#20e2ed") + text(130, 130, "SAVE", 14)) + arrow(240, 105, 280, 105, C.ok) + rect(296, 76, 66, 58, C.dark, 7, `stroke="${C.steel}" stroke-width="3"`) + rect(312, 134, 34, 26, C.steel, 2) + text(329, 111, "USB", 16) + text(200, 214, "MASSO_Settings.htg · MASSO_Tools.htg", 14, C.dim),
  // Rotary
  jaws: (tr) => table(206) + rect(30, 70, 70, 120, C.steelDark, 8) + rect(100, 80, 24, 24, C.steel, 3) + rect(100, 156, 24, 24, C.steel, 3) + rect(112, 104, 190, 52, C.wood, 3) + `<path d="M302 130l26 -14v28z" fill="${C.steel}"/>` + rect(328, 100, 44, 90, C.steelDark, 6) + good(64, 40) + good(350, 60) + text(200, 60, tr("Fast i båda ändar", "Held at both ends"), 15),
  turn: () => rect(30, 70, 60, 120, C.steelDark, 8) + rect(90, 104, 220, 52, C.wood, 3) + rect(320, 100, 50, 90, C.steelDark, 6) + path("M180 90a24 44 0 0 1 0 80", C.ok, 5, 'transform="translate(10 0)"') + arrow(200, 164, 184, 176, C.ok, 5) + text(212, 60, "360°", 24, C.ok),
  mark: (tr) => rect(30, 74, 60, 110, C.steelDark, 8) + rect(90, 104, 260, 52, C.wood, 3) + path("M110 122h220", C.dark, 4) + screen(140, 12, 120, 56, text(200, 48, "A 360", 20, "#20e2ed")) + text(210, 200, tr("Strecket tillbaka på samma ställe", "The line is back in the same place"), 14) + good(368, 130, 16),
  axisZero: (tr) => circle(130, 130, 62, C.wood) + circle(130, 130, 5, C.bad) + cutter(130, 68, 34, 10) + measure(214, 68, 214, 130, tr("halva diametern", "half the diameter")) + path("M60 130h140", C.bad, 2, 'stroke-dasharray="7 6"') + text(130, 218, tr("Mitten eller ytan? Se programmet", "Centre or surface? See the program"), 14),
  airRun: (tr) => table(206) + board(70, 180, 240, 26) + cutter(180, 110, 40, 30) + path("M80 126h210", C.ok, 3, 'stroke-dasharray="9 8" class="stepBlink"') + measure(330, 120, 330, 178, tr("luft", "air"), C.ok),
};
/** The drawing pieces, for other sets of drawings. */
export const H = { C, text, rect, circle, path, arrow, good, wrong, measure, table, bit, nut, router, cutter, plug, socket, estop, screen, plan, clamp, board, ART };
