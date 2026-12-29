// The QCW frame that the machine stands on, and the box that sinks the rotary unit into its bay to the right.
// Sizes from table-frame.json and rotary-box.json, which the review and the collision check read too. Pure data in
// the coordinates of the 3D scene; `buildTable` makes the meshes. Illustrative, never authorizes machining.
import { bed } from "./placement.mjs";
import { preset } from "./look.mjs";
import dims from "./machinedims.mjs";

async function load(name) {
  if (typeof process !== "undefined" && process.versions?.node) {
    const { readFile } = await import("node:fs/promises");
    return JSON.parse(await readFile(new URL("./" + name, import.meta.url), "utf8"));
  }
  const response = await fetch("/" + name);
  if (!response.ok) throw Error(name + " " + response.status);
  return response.json();
}
export const [FRAME, BOX] = await Promise.all([load("table-frame.json"), load("rotary-box.json")]);
export const SUNK = "qcw_box";

const pitch = FRAME.bay_pitch.least, half = (FRAME.bays - 1) / 2;
const wood = FRAME.wood_width.value, free = FRAME.free_width.value, thick = FRAME.wood_thickness.value;
const wall = FRAME.track_below_table.value, bay = FRAME.bay_width.value, long = FRAME.length_y.value, tube = FRAME.tube_y.value;
const total = FRAME.outside_x.value, bottom = FRAME.below_table.value, end = FRAME.end_wood.value;
// The Y rails of the machine have their middle here in the scene; the frame has it in the same place.
export const front = 541 - long / 2;
const top = bed.z, middle = (k) => bed.cx + k * pitch;

// Where program zero of a flat board is when the job says how the board lies on the frame.
export const boardOrigin = (frame) => [bed.cx - frame.middle_x, front - frame.front_y];

// The bar in the box: the scene place of X0 Y0 Z0 of a bar that starts at `x0` along itself.
export const sunkOrigin = (x0 = 0) => [middle(BOX.bay) + BOX.axis.x, front + BOX.front_y + BOX.bar_end_y + x0, top + BOX.axis.z];

// Boxes [x0, y0, z0, x1, y1, z1] with a kind.
export function frameParts(sunk = false) {
  const out = [], add = (kind, name, ...box) => out.push({ kind, name, box });
  const y0 = front, y1 = front + long, inner = [y0 + tube, y1 - tube], ledge = (bay - free) / 2 + (pitch - bay) / 2;
  for (const [a, b, name] of [[y0, inner[0], "front tube"], [inner[1], y1, "back tube"]]) {
    add("dark", name, bed.cx - total / 2 + 25, a, top - bottom, bed.cx + total / 2 - 25, b, top - thick - 3);
    for (const s of [-1, 1]) {
      const x = bed.cx + s * (total / 2 - 12.5);
      add("aluminium", "tube end", x - 12.5, a - 2, top - bottom, x + 12.5, b + 2, top - thick - 3);
    }
  }
  const moved = (track) => (sunk && track === BOX.bay - 0.5 ? -BOX.moved_bearer_mm : 0);
  for (let t = -half - 0.5; t <= half + 0.5; t++) {
    const x = middle(t) + moved(t);
    add("dark", "bearer", x - 24, inner[0], top - bottom, x + 24, inner[1], top - thick - 3);
    add("dark", "bearer ledge", x - ledge, inner[0], top - thick - 3, x + ledge, inner[1], top - thick);
    const w = (pitch - bay) / 2;
    add("dark", "T-track", x - w, y0, top - thick, x - w + 4, y1, top - wall);
    add("dark", "T-track", x + w - 4, y0, top - thick, x + w, y1, top - wall);
  }
  for (let k = -half; k <= half; k++) {
    if (sunk && k === BOX.bay) continue;
    const less = sunk && k === BOX.bay - 1 ? BOX.moved_bearer_mm : 0;
    add("board", "table", middle(k) - wood / 2, y0, top - thick, middle(k) + wood / 2 - less, y1, top);
  }
  for (const s of [-1, 1]) {
    const a = middle(s * (half + 0.5)) + s * (pitch - wood) / 2, b = a + s * end;
    add("board", "table edge", Math.min(a, b), y0, top - thick, Math.max(a, b), y1, top);
  }
  if (sunk) {
    const x = middle(BOX.bay), y = front + BOX.front_y;
    for (const p of BOX.bodies) {
      const [a, b, c, d, e, f] = p.box;
      add("plywood", p.name, x + a, y + b, top + c, x + d, y + e, top + f);
    }
  }
  return out;
}

// For a machine that is not said to stand on the QCW frame: a table top under its feet with a board on it. A picture
// only, as big as the drawn machine; nothing is checked against it.
export function plainParts() {
  const under = dims.lift.v, out = (pitch - wood) / 2 + end, a = middle(-half - 0.5) - out, b = middle(half + 0.5) + out;
  return [
    { kind: "bench", name: "table top", box: [dims.railLeft.v - 110, front - 25, under - 40, dims.railRight.v + 110, front + long + 145, under] },
    { kind: "board", name: "table", box: [a, front, under, b, front + long, top] },
  ];
}

const LOOK = { bench: ["wood", 0x9b8468], dark: ["paint", 0x55616a], aluminium: ["aluminium", 0xb9c2c9], board: ["wood", 0x8a8478], plywood: ["wood", 0xd9ab6c] };

// `framed` false: the plain table. A job with the bar in the box says itself that the frame is there.
export function buildTable(T, sunk = false, framed = true) {
  const group = new T.Group(), made = {};
  const plain = !framed && !sunk;
  group.name = plain ? "plain table" : "QCW frame";
  for (const { kind, name, box: [a, b, c, d, e, f] } of plain ? plainParts() : frameParts(sunk)) {
    made[kind] ??= new T.MeshStandardMaterial(preset(...LOOK[kind]));
    const mesh = new T.Mesh(new T.BoxGeometry(d - a, e - b, f - c), made[kind]);
    mesh.name = name;
    mesh.position.set((a + d) / 2, (b + e) / 2, (c + f) / 2);
    mesh.receiveShadow = true;
    group.add(mesh);
  }
  return group;
}

// A wood screw from above, its head on the board at z = 0.
export function buildScrew(T, { x, y, length }) {
  const group = new T.Group(), steel = new T.MeshStandardMaterial(preset("steel", 0xd8392a));
  const head = new T.Mesh(new T.CylinderGeometry(4.5, 4.5, 2.5, 20), steel);
  const shaft = new T.Mesh(new T.CylinderGeometry(2, 1, length, 12), steel);
  for (const [m, z] of [[head, 1.25], [shaft, -length / 2]]) {
    m.rotation.x = Math.PI / 2;
    m.position.z = z;
    m.name = "screw";
    group.add(m);
  }
  group.position.set(x, y, 0);
  group.name = "screw";
  return group;
}
