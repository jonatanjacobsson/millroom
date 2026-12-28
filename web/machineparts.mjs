// Materials and small parts that the drawn models of the machine share. Drawing only.
import dimensions from "./machinedims.mjs";
import { threadMaterial } from "./shapes.mjs";

const { PI } = Math;

export const dims = Object.fromEntries(Object.entries(dimensions).map(([k, { v }]) => [k, v]));

// Hard chrome and polished aluminium mirror more than the rest.
// moulded plastic with a fine grain: it takes the light evenly and mirrors nothing
const MATTE = { roughness: 0.84, envMapIntensity: 0.35 };
const SHINY = { metalness: 0.82, roughness: 0.24, envMapIntensity: 1.7 };
export const machineMaterials = (T) => ({
  anodised: ["paint", 0x2d3134], black: ["plastic", 0x1f2224, MATTE], hole: ["plastic", 0x0a0c0d], rubber: ["rubber", 0x1c1f21], seam: ["plastic", 0x0d1112],
  tube: ["steel", 0xd9dee1, SHINY], rod: ["steel", 0xdfe3e5, SHINY], steel: ["steel", 0xb7bdc0], bolt: ["steel", 0xd6dadc], screw: ["paint", 0x17191b], nut: ["steel", 0x4a4e50],
  bright: ["aluminium", 0xeef0f0, { metalness: 0.6, roughness: 0.3, envMapIntensity: 2.2 }], cast: ["aluminium", 0xc6c9c8, { metalness: 0.45, roughness: 0.52 }], teal: ["plastic", 0x1c6878, MATTE], switch: ["plastic", 0x17191a, MATTE], cap: ["aluminium", 0xb4b9bc],
  print: ["plastic", 0xe9ebe8, MATTE], red: ["plastic", 0xc0282a, MATTE], yellow: ["plastic", 0xf0c414], green: ["plastic", 0x2ba356], blue: ["plastic", 0x2349b8], orange: ["plastic", 0xf07a1a],
  led: ["plastic", 0xff3b30, { emissive: 0xff2a20, emissiveIntensity: 1.5 }], brass: ["steel", 0xc9a24a],
  profile: ["aluminium", 0x3b4044], board: ["wood", 0xa98d66], plywood: ["wood", 0xd9ab6c], thread: threadMaterial(T),
});

// A socket head screw, its bearing face at X0 and its head towards +X, set in place by `move`.
export function bolt(m, out, move, r, h, kind = "screw") {
  const head = m.disc(r);
  head.holes.push(m.polygon(r * 0.55, 6, 0.3));
  out.add(kind, move(m.slab(head, h * 0.4, h, 0, 8)), move(m.rod(0, h * 0.4, r, 20)));
  out.add("hole", move(m.slab(m.disc(r * 0.6), h * 0.38, h * 0.42, 0, 6)));
}

// A black stepper motor from its face at X0 to X = long, with a silver end cap at each end.
export function stepper(m, out, long, d) {
  const F = d.motorSq / 2, cut = (f, n) => m.shapeOf([[f, -f + n], [f, f - n], [f - n, f], [-f + n, f], [-f, f - n], [-f, -f + n], [-f + n, -f], [f - n, -f]]);
  out.add("black", m.slab(cut(F, 3), 0, 8, 0.6), m.slab(cut(F, 5), long - 13, long, 0.8), m.slab(cut(F - 1.6, 8), 8, long - 13));
  for (let x = 11; x < long - 15; x += 4) out.add("black", m.slab(cut(F - 0.4, 7), x, x + 2));
  for (const a of [-1, 1]) for (const b of [-1, 1]) bolt(m, out, (g) => g.translate(long - 0.5, a * 22, b * 22), 2.8, 2.2, "bolt");
  out.add("hole", m.rod(long, long + 0.08, 6, 24));
}

// A jaw coupling along X: two silver halves with claws and a red star between them.
export function coupling(m, out, x0, x1, r = 12.5) {
  const mid = (x0 + x1) / 2, g = 2.6;
  out.add("steel", m.turned([[x0, 3], [x0, r - 0.8], [x0 + 0.8, r], [mid - g, r], [mid - g, 3]], 32), m.turned([[mid + g, 3], [mid + g, r], [x1 - 0.8, r], [x1, r - 0.8], [x1, 3]], 32));
  for (let i = 0; i < 6; i++) {
    const claw = m.shapeOf([[5, -2.6], [r - 0.5, -4], [r - 0.5, 4], [5, 2.6]]);
    out.add("steel", m.slab(claw, mid - g, mid + g).rotateX((i * PI) / 3));
    out.add("red", m.slab(m.shapeOf([[4, -1], [r - 0.2, -1.6], [r - 0.2, 1.6], [4, 1]]), mid - g, mid + g).rotateX((i * PI) / 3 + PI / 6));
  }
  for (const x of [x0 + 4, x1 - 4]) out.add("hole", m.toY(m.rod(-r - 0.05, -r + 1, 1.8, 14)).translate(x, 0, 0));
}
