// Measured router and Z assembly as primitives (pure data, no three.js). Every number comes from
// setup-geometry.json (see setupgeo.mjs). "visual" values are estimated shapes read from photos for
// proportions only; the measured ones (nut, body, clamp start, plate, Z heights) are not copied here.
// head parts: origin at the collet-nut underside on the cutter axis, z up, follow Z.
// frame parts: x,y relative to the cutter, z = height above the table, follow X and Y but not Z.
// Illustrative; never authorizes machining.
import { baseGeometry } from "./setupgeo.mjs";

const cyl = (c, r, len, extra = {}) => ({ s: "cyl", axis: "z", c, r, len, ...extra });
const box = (c, size, extra = {}) => ({ s: "box", c, size, ...extra });

export function headParts(geo = baseGeometry) {
  const v = geo.visual, n = geo.nut, b = geo.body, k = geo.clamp;
  const flange0 = b.start_above_nut, flange1 = v.flange_top_above_nut;
  const clamp0 = k.start_above_nut, clamp1 = clamp0 + v.clamp.height;
  const top = v.router_total_above_nut.value;
  const capBase = top - v.housing.cap_height;
  const rodY = geo.plate.front_from_cutter_centre + v.rod.y_behind_front;
  const parts = [];
  const add = (p) => parts.push({ est: true, collide: false, ...p });
  add({ name: "collet nut", color: 0x9aa3a8, est: true, collide: true,
    prims: [{ s: "hex", c: [0, 0, v.nut_height / 2], r: n.diameter / 2, len: v.nut_height }] });
  add({ name: "collet", color: 0xb7bfc3, prims: [cyl([0, 0, (v.nut_height + flange0) / 2], v.collet_diameter / 2, flange0 - v.nut_height)] });
  add({ name: "flange", color: 0x8d979c, prims: [cyl([0, 0, (flange0 + flange1) / 2], v.flange_diameter / 2, flange1 - flange0)] });
  add({ name: "lock lever", color: 0x15191b,
    prims: [box([v.flange_diameter / 2 + v.lever.length / 2 - 6, 0, (flange0 + flange1) / 2], [v.lever.length, v.lever.width, v.lever.thickness])] });
  add({ name: "router body", color: 0xc5cfd0, est: true, collide: true, collideZ: [flange0, clamp0],
    prims: [cyl([0, 0, (flange1 + clamp0) / 2], b.diameter / 2, clamp0 - flange1)] });
  add({ name: "clamp", color: 0x1e292f, est: true, collide: true,
    prims: [box([0, 0, (clamp0 + clamp1) / 2], [v.clamp.width_x, v.clamp.depth_y, clamp1 - clamp0])] });
  add({ name: "clamp screws", color: 0xc5cfd0,
    prims: [-1, 1].map((s) => cyl([s * 22, -v.clamp.depth_y / 2 - 2, (clamp0 + clamp1) / 2], v.clamp.screw_diameter / 2, 5, { axis: "y" })) });
  add({ name: "router housing", color: 0x008896, collide: true,
    prims: [cyl([0, 0, (clamp1 + capBase) / 2], v.housing.diameter / 2, capBase - clamp1),
      cyl([0, 0, (capBase + top) / 2], v.housing.cap_diameter / 2, top - capBase)] });
  const slots = [];
  for (let i = 0; i < v.housing.slots; i++) {
    const a = (i * 2 * Math.PI) / v.housing.slots;
    slots.push(box([v.housing.diameter / 2 * Math.cos(a), v.housing.diameter / 2 * Math.sin(a), top - 32], [3, 12, 30], { rotZ: a }));
  }
  add({ name: "air slots", color: 0x0a3b42, prims: slots });
  const da = (240 * Math.PI) / 180;
  add({ name: "speed dial", color: 0xd7262b,
    prims: [box([(v.housing.diameter / 2 - 1) * Math.cos(da), (v.housing.diameter / 2 - 1) * Math.sin(da), v.dial.height_above_nut], [8, v.dial.diameter, 12], { rotZ: da + Math.PI / 2 })] });
  add({ name: "side cable", color: 0x15191b,
    prims: [cyl([v.housing.diameter / 2 + v.cable.length / 2 - 4, 18, v.cable.height_above_nut], v.cable.diameter / 2, v.cable.length, { axis: "x" })] });
  const slideBottom = clamp0, slideTop = v.slide.top_above_nut;
  const slideY = rodY - v.rod.diameter / 2 - v.slide.arm_thickness / 2;
  add({ name: "Z slide", color: 0x1e292f,
    prims: [box([0, slideY, (slideBottom + slideTop) / 2], [2 * v.rod.x + v.slide.block, v.slide.arm_thickness, slideTop - slideBottom]),
      box([0, (slideY - v.slide.arm_thickness / 2 + v.clamp.depth_y / 2) / 2, (clamp0 + clamp1) / 2],
        [v.clamp.width_x * 0.6, slideY - v.slide.arm_thickness / 2 - v.clamp.depth_y / 2, clamp1 - clamp0]),
      ...[-1, 1].map((s) => box([s * v.rod.x, rodY, (slideBottom + slideTop) / 2], [v.slide.block, v.slide.block, slideTop - slideBottom]))] });
  return parts;
}

// Z assembly that stays at its height: plate, rods, ball screw, side plates, top plate, motor.
export function frameParts(geo = baseGeometry) {
  const v = geo.visual, p = geo.plate;
  const front = p.front_from_cutter_centre, H = p.height;
  const rodY = front + v.rod.y_behind_front, mid = front + p.depth_y / 2;
  const z0 = H + v.plate.thickness, z1 = z0 + v.rod.length_above_plate;
  const parts = [];
  const add = (q) => parts.push({ est: true, collide: false, ...q });
  add({ name: "Z plate", color: 0x1e292f, est: true, collide: true,
    prims: [{ s: "plate", c: [0, mid, H + v.plate.thickness / 2], size: [p.width_x, p.depth_y, v.plate.thickness],
      cutout: { r: v.plate.cutout_radius, depth: v.plate.cutout_depth, y: -p.depth_y / 2 } }] });
  add({ name: "Z rods", color: 0xc5cfd0,
    prims: [-1, 1].map((s) => cyl([s * v.rod.x, rodY, (z0 + z1) / 2], v.rod.diameter / 2, z1 - z0)) });
  add({ name: "ball screw", color: 0x8d979c, prims: [cyl([0, rodY, (z0 + z1) / 2], v.screw.diameter / 2, z1 - z0)] });
  const sideX = p.width_x / 2 - v.side_plate.thickness / 2, holes = [];
  for (let i = 0; i < v.side_plate.holes; i++)
    holes.push([0, -v.rod.length_above_plate / 2 + 40 + i * 50, v.side_plate.hole_diameter]);
  add({ name: "side plates", color: 0x15191b,
    prims: [-1, 1].map((s) => ({ s: "side", c: [s * sideX, front + v.side_plate.depth_y / 2 + 3, (z0 + z1) / 2],
      size: [v.side_plate.thickness, v.side_plate.depth_y, v.rod.length_above_plate], holes,
      slot: { y: 0, z: v.rod.length_above_plate / 2 - 40, w: 6, l: 40 } })) });
  add({ name: "top plate", color: 0x1e292f,
    prims: [box([0, mid, z1 + v.top_plate.thickness / 2], [p.width_x, p.depth_y, v.top_plate.thickness])] });
  const zt = z1 + v.top_plate.thickness;
  add({ name: "Z motor", color: 0x25292c,
    prims: [box([0, rodY, zt + v.motor.coupler_length + v.motor.length / 2], [v.motor.frame, v.motor.frame, v.motor.length]),
      cyl([0, rodY, zt + v.motor.coupler_length / 2], v.motor.coupler_diameter / 2, v.motor.coupler_length)] });
  return parts;
}

// Collision bodies. Head bodies are relative to the cutter tip (they follow Z); `stickout` is the
// nut underside above the tip. The plate is relative to the cutter in X and Y and sits at an absolute
// height above the table. kind "cyl" is about Z, "box" is axis aligned.
export function headBodies(geo = baseGeometry, stickout = geo.mounted_cutter.stickout) {
  const out = [];
  for (const p of headParts(geo)) {
    if (!p.collide) continue;
    const q = p.prims[0];
    if (q.s === "hex" || (q.s === "cyl" && p.prims.length === 1)) {
      const z0 = p.collideZ ? p.collideZ[0] : q.c[2] - q.len / 2, z1 = p.collideZ ? p.collideZ[1] : q.c[2] + q.len / 2;
      out.push({ name: p.name, kind: "cyl", c: [q.c[0], q.c[1], stickout + (z0 + z1) / 2], r: q.r, len: z1 - z0, estimate: p.est });
    } else if (q.s === "box") {
      out.push({ name: p.name, kind: "box", c: [q.c[0], q.c[1], stickout + q.c[2]], size: q.size, estimate: p.est });
    } else {
      // housing: lower cylinder plus the cap, one cylinder of the larger radius (conservative)
      const z0 = q.c[2] - q.len / 2, z1 = p.prims[p.prims.length - 1].c[2] + p.prims[p.prims.length - 1].len / 2;
      out.push({ name: p.name, kind: "cyl", c: [0, 0, stickout + (z0 + z1) / 2], r: q.r, len: z1 - z0, estimate: p.est });
    }
  }
  return out;
}

// Plate box for a cutter at (cx, cy). tableZ is the table surface in the caller's coordinates.
export function plateBox([cx, cy], geo = baseGeometry, tableZ = 0) {
  const p = geo.plate, t = geo.visual.plate.thickness, z = tableZ + p.height;
  return {
    min: [cx - p.width_x / 2, cy + p.front_from_cutter_centre, z],
    max: [cx + p.width_x / 2, cy + p.front_from_cutter_centre + p.depth_y, z + t],
  };
}
export const plateBodyName = "Z plate";
