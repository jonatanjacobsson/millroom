// The MASSO screen on its arm and the control box beside the machine. The front of the screen is drawn after the
// manual; its depth, both places and the back are guesses until they are measured (status unknown in
// research/onefinity/machine-dimensions.json). Drawing only.
import { collector, maker, moved, print, surface } from "./shapes.mjs";
import { bolt } from "./machineparts.mjs";

const { PI } = Math;

// The screen stands in (x, z) with its glass towards -Y, its middle at the origin.
function screen(T, m, d, materials) {
  const out = collector(T, materials), group = new T.Group(), W = d.screenW / 2, H = d.screenH / 2, D = d.screenD, c = 17.4;
  group.name = "touch screen";
  const front = [[-W + c, -H], [W - c, -H], [W, -H + c], [W, H - c], [W - c, H], [-W + c, H], [-W, H - c], [-W, -H + c]];
  const lcdW = d.lcdW / 2, lcdLow = H - 24 - d.lcdH, glass = (g) => {
    const p = new T.Path(), r = 8, a = lcdW + 9, z0 = lcdLow - 9, z1 = H - 15;
    p.moveTo(-a + r, z0); p.lineTo(a - r, z0); p.absarc(a - r, z0 + r, r, -PI / 2, 0); p.lineTo(a, z1 - r); p.absarc(a - r, z1 - r, r, 0, PI / 2); p.lineTo(-a + r, z1); p.absarc(-a + r, z1 - r, r, PI / 2, PI); p.lineTo(-a, z0 + r); p.absarc(-a + r, z0 + r, r, PI, 1.5 * PI);
    return p;
  };
  const face = m.shapeOf(front);
  face.holes.push(glass());
  out.add("black", m.slabY(face, -4, 0, 0.8), m.slabY(m.shapeOf(front), 0, 14, 0.8));
  // the back is a smaller box
  out.add("black", m.block(-W + 28, 14, -H + 46, W - 28, D - 4, H - 30, 2));
  out.add("glass", m.slabY(new T.Shape(glass().getPoints(8)), -2.4, -0.5));
  // emergency stop on its yellow ring, start and stop
  const y = (g) => m.toY(g.rotateZ(PI)), bz = -H + 46;
  out.add("yellow", y(m.turned([[4, 0], [4, 29], [5.6, 29], [6, 28.4], [6, 0]], 48)).translate(-W + 50, 0, bz));
  out.add("red", y(m.turned([[6, 11], [16, 11], [18, 19], [25, 19], [29, 16], [30.5, 9], [31, 0]], 48)).translate(-W + 50, 0, bz));
  for (const [kind, x] of [["green", 22], ["red", 72]]) {
    out.add("steel", y(m.turned([[4, 13], [6.4, 12.4], [6.4, 9]], 36)).translate(x, 0, bz));
    out.add(kind, y(m.turned([[4, 8.5], [7.6, 8.5], [8.2, 7.6], [8.2, 0]], 32)).translate(x, 0, bz));
  }
  // rear: VESA bracket and a row of round plugs with cables
  out.add("anodised", m.slabY(m.rect(-50, -20, 50, 80), D - 4, D, 0.5));
  for (const a of [-1, 1]) for (const b of [-1, 1]) bolt(m, out, (g) => m.toY(g).translate(a * 37.5, D, 30 + b * 37.5), 4, 3);
  for (let i = 0; i < 8; i++) {
    const x = -84 + i * 24;
    out.add("steel", m.toY(m.turned([[D - 5, 8.4], [D + 3, 8.4], [D + 3, 7.6], [D + 15, 7.6], [D + 17, 5], [D + 17, 0]], 20)).translate(x, 0, -H + 74));
    if (i < 6) out.add("rubber", m.tube([[x, D + 14, -H + 74], [x * 0.9, D + 40, -H + 66], [x * 0.5, D + 52, -H + 20], [x * 0.25, D + 50, -H - 60]], 3.4));
  }
  out.into(group, "screen");
  const picture = print(T, 768, 1024, paintScreen), lcd = new T.Mesh(new T.PlaneGeometry(d.lcdW, d.lcdH), surface(T, ["plastic", picture ? 0x000000 : 0x18242b, picture ? { emissiveMap: picture, emissive: 0xffffff, emissiveIntensity: 0.75, roughness: 0.25 } : {}]));
  lcd.name = "screen · picture"; lcd.userData.hasEdges = true;
  lcd.rotation.x = PI / 2;
  lcd.position.set(0, -2.6, lcdLow + d.lcdH / 2);
  const words = print(T, 512, 64, (c2, w, h) => { c2.clearRect(0, 0, w, h); c2.fillStyle = "#e8ebec"; c2.font = "600 38px Arial, sans-serif"; c2.textBaseline = "middle"; c2.fillText("ONEFINITY", 6, h / 2); c2.fillStyle = "#f07a1a"; c2.fillText("MASSO", 330, h / 2); });
  const label = new T.Mesh(new T.PlaneGeometry(112, 14), surface(T, ["plastic", 0xffffff, { map: words, transparent: true }]));
  label.name = "screen · name"; label.userData.hasEdges = true; label.visible = !!words;
  label.rotation.x = PI / 2;
  label.position.set(48, -4.15, -H + 17);
  group.add(lcd, label);
  return group;
}

// A plain likeness of the run screen. No real values, so that it cannot be taken for the state of the machine.
function paintScreen(c, w, h) {
  const box = (x, y, a, b, color) => { c.fillStyle = color; c.fillRect(x, y, a, b); };
  box(0, 0, w, h, "#101a20"); box(0, 0, w, 62, "#1d2c34");
  c.textBaseline = "middle"; c.fillStyle = "#e8eef0"; c.font = "600 32px Arial, sans-serif"; c.fillText("MASSO", 24, 32);
  ["X", "Y", "Z", "A"].forEach((axis, i) => {
    box(24, 84 + i * 92, 420, 78, "#1a2830"); c.fillStyle = "#f5a742"; c.font = "700 54px Arial, sans-serif"; c.fillText(axis, 46, 125 + i * 92);
    c.fillStyle = "#cfe9ee"; c.fillText("– – –", 220, 125 + i * 92);
  });
  box(466, 84, 278, 354, "#162229");
  for (let i = 0; i < 4; i++) box(486, 108 + i * 80, 238, 58, "#22343d");
  box(24, 466, 720, 390, "#0c1317"); c.strokeStyle = "#1f3038"; c.lineWidth = 2;
  for (let i = 1; i < 12; i++) { c.beginPath(); c.moveTo(24 + i * 60, 466); c.lineTo(24 + i * 60, 856); c.stroke(); }
  for (let i = 1; i < 7; i++) { c.beginPath(); c.moveTo(24, 466 + i * 56); c.lineTo(744, 466 + i * 56); c.stroke(); }
  for (let i = 0; i < 6; i++) box(24 + i * 122, 884, 110, 116, i === 0 ? "#f07a1a" : "#22343d");
}

// Arm from the left front of the frame up to the screen: a clamp, a post and two joints.
function arm(T, m, d, materials) {
  const out = collector(T, materials), group = new T.Group(), foot = [d.railLeft - 74, d.footFront + 30, -4], x = d.screenX, y = d.screenY + 96, z = d.screenZ + 30;
  group.name = "screen arm";
  out.add("anodised", m.block(foot[0] - 22, foot[1] - 24, foot[2] - 34, foot[0] + 26, foot[1] + 24, foot[2] + 14, 1));
  out.add("tube", m.toZ(m.rod(foot[2] + 10, z - 20, 12, 28)).translate(foot[0], foot[1], 0));
  const joint = (px, py, z0, z1) => out.add("anodised", m.toZ(m.turned([[z0, 0], [z0, 17], [z0 + 1, 18], [z1 - 1, 18], [z1, 17], [z1, 0]], 32)).translate(px, py, 0));
  joint(foot[0], foot[1], z - 26, z + 22);
  const long = Math.hypot(x - foot[0], y - foot[1]), a = Math.atan2(y - foot[1], x - foot[0]);
  out.add("anodised", m.block(0, -9, -9, long, 9, 9, 1).rotateZ(a).translate(foot[0], foot[1], z));
  joint(x, y, z - 20, z + 20);
  out.into(group, "screen arm");
  return group;
}

// Control box on the floor of the bench: folded lid, plugs in front, power at the back.
function controlBox(T, m, d, materials) {
  const out = collector(T, materials), group = new T.Group(), W = d.boxW / 2, D = d.boxD / 2, F = d.boxFlange / 2, H = d.boxH;
  group.name = "control box";
  out.add("black", m.block(-W, -D, 2, W, D, H, 1.5));
  const flange = m.rect(-F, -D, F, D);
  for (const a of [-1, 1]) for (const b of [-1, 1]) flange.holes.push(m.slot(a * (F - 9), b * (D - 28), 3, 8));
  out.add("anodised", m.slabZ(flange, 0, 2.4, 0.4));
  // vents in the sides, screws of the lid
  for (const s of [-1, 1]) {
    for (let i = 0; i < 12; i++) out.add("hole", m.slab(new T.Shape(m.slot(-60 + i * 11, H / 2 + 8, 1.7, 34).getPoints(5)), s > 0 ? W - 0.02 : -W - 0.06, s > 0 ? W + 0.06 : -W + 0.02));
    for (const y of [-D + 16, 0, D - 16]) bolt(m, out, (g) => (s > 0 ? g : g.rotateZ(PI)).translate(s * W, y, 12), 3, 2, "bolt");
  }
  const f = moved(out, (g) => m.toY(g.rotateZ(PI)).translate(0, -D, 0)), b = moved(out, (g) => m.toY(g).translate(0, D, 0));
  // Made along X, across in Y. Front: five motors, six fuses, the plug to the screen and the power button.
  for (let i = 0; i < 5; i++) {
    const y = -60 + i * 30;
    f.add("steel", m.turned([[0, 10], [2, 10], [2, 8.4], [8, 8.4], [8, 6.6], [2.6, 6.6], [2.6, 0]], 28).translate(0, y, 66));
    f.add("steel", m.turned([[8, 7.8], [24, 7.8], [27, 5], [27, 0]], 24).translate(0, y, 66));
    out.add("rubber", m.tube([[-y, -D - 24, 66], [-y, -D - 48, 62], [-y * 0.9 - 6, -D - 62, 34], [-y * 0.7 - 30, -D - 60, 6], [-y * 0.4 - 86, -D - 30, 4]], 3.4));
  }
  for (let i = 0; i < 6; i++) f.add("black", m.turned([[0, 7], [3, 7], [3, 5.4], [11, 5.4], [12, 4.4], [12, 0]], 20).translate(0, -62 + i * 20, 32));
  f.add("steel", m.turned([[0, 10], [2.4, 10], [2.4, 8]], 28).translate(0, 66, 32));
  f.add("green", m.turned([[0, 8], [3.6, 8], [4, 7], [4, 0]], 28).translate(0, 66, 32));
  // Back: two inlets, two outlets for router and vacuum, three fuses.
  for (const y of [-52, -10]) { b.add("hole", m.slab(m.rect(y - 14, 22, y + 14, 44), -0.02, 0.6)); for (const k of [-7, 0, 7]) b.add("steel", m.slab(m.rect(y + k - 1, 30, y + k + 1, 36), 0, 3)); }
  for (const y of [-46, 6]) b.add("anodised", m.slab(m.rect(y - 21, 54, y + 21, 86), 0, 2.4, 0.5));
  for (let i = 0; i < 3; i++) b.add("black", m.turned([[0, 7], [3, 7], [3, 5.4], [11, 5.4], [12, 4.4], [12, 0]], 20).translate(0, 36 + i * 15, 33));
  out.add("rubber", m.tube([[10, D, 33], [10, D + 40, 32], [4, D + 74, 14], [-20, D + 120, 4], [-60, D + 190, 4]], 4.4));
  out.into(group, "control box");
  return group;
}

export function buildConsoleDrawing(T, d, materials) {
  const m = maker(T), group = new T.Group(), panel = screen(T, m, d, { ...materials, glass: ["plastic", 0x0b0f11, { roughness: 0.18 }] }), box = controlBox(T, m, d, materials);
  group.name = "screen and control box";
  panel.position.set(d.screenX, d.screenY, d.screenZ);
  panel.rotation.set(-0.2, 0, 0);
  box.position.set(d.boxX, d.boxY, -36);
  group.add(panel, arm(T, m, d, materials), box);
  return group;
}
