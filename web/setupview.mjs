// Three.js meshes for the measured router and Z assembly (see setupunit.mjs). Illustrative.
import { headParts, frameParts } from "./setupunit.mjs";
import { preset } from "./look.mjs";

// Material kind per part: metal reads as metal, the Makita as painted plastic and aluminium.
const KIND = {
  "collet nut": "steel", collet: "steel", flange: "aluminium", "lock lever": "rubber",
  "router body": "aluminium", clamp: "paint", "clamp screws": "steel", "router housing": "plastic",
  "air slots": "rubber", "speed dial": "plastic", "side cable": "rubber", "Z slide": "paint",
  "Z plate": "paint", "Z rods": "steel", "ball screw": "steel", "side plates": "paint",
  "top plate": "paint", "Z motor": "paint",
};

function plateShape(T, [w, d], cut) {
  const s = new T.Shape();
  const x = w / 2, y = d / 2;
  s.moveTo(-x, -y);
  if (cut) {
    const cy = cut.y - (cut.r - cut.depth), dx = Math.sqrt(cut.r * cut.r - (cut.r - cut.depth) ** 2);
    s.lineTo(-dx, cut.y);
    s.absarc(0, cy, cut.r, Math.atan2(cut.y - cy, -dx), Math.atan2(cut.y - cy, dx), true);
  }
  s.lineTo(x, -y); s.lineTo(x, y); s.lineTo(-x, y); s.closePath();
  return s;
}

function sideShape(T, q) {
  const [, d, h] = q.size, s = new T.Shape();
  s.moveTo(-d / 2, -h / 2); s.lineTo(d / 2, -h / 2); s.lineTo(d / 2, h / 2); s.lineTo(-d / 2, h / 2); s.closePath();
  for (const [y, z, dia] of q.holes) {
    const hole = new T.Path();
    hole.absarc(y, z, dia / 2, 0, Math.PI * 2, true);
    s.holes.push(hole);
  }
  const { y, z, w, l } = q.slot, r = w / 2, a = l / 2 - r, slot = new T.Path();
  slot.moveTo(y - r, z - a); slot.lineTo(y + r, z - a);
  slot.absarc(y, z - a, r, Math.PI, 0, true); // lower cap
  slot.lineTo(y + r, z + a);
  slot.absarc(y, z + a, r, 0, Math.PI, true);
  slot.lineTo(y - r, z - a);
  s.holes.push(slot);
  return s;
}

export function primGeometry(T, q) {
  if (q.s === "box") return new T.BoxGeometry(...q.size);
  if (q.s === "hex" || q.s === "cyl") {
    const g = new T.CylinderGeometry(q.r, q.r, q.len, q.s === "hex" ? 6 : 36);
    if (q.s === "hex" || q.axis === "z") g.rotateX(Math.PI / 2);
    else if (q.axis === "x") g.rotateZ(-Math.PI / 2);
    return g;
  }
  if (q.s === "plate") {
    const g = new T.ExtrudeGeometry(plateShape(T, q.size, q.cutout), { depth: q.size[2], bevelEnabled: false, curveSegments: 16 });
    g.translate(0, 0, -q.size[2] / 2);
    return g;
  }
  // side: shape in (y, z), extruded along x
  const g = new T.ExtrudeGeometry(sideShape(T, q), { depth: q.size[0], bevelEnabled: false, curveSegments: 8 });
  g.translate(0, 0, -q.size[0] / 2);
  g.applyMatrix4(new T.Matrix4().makeBasis(new T.Vector3(0, 1, 0), new T.Vector3(0, 0, 1), new T.Vector3(1, 0, 0)));
  return g;
}

function build(T, parts) {
  const group = new T.Group();
  const meshes = [];
  for (const p of parts) {
    const material = new T.MeshStandardMaterial({ ...preset(KIND[p.name] || "paint", p.color), side: T.DoubleSide });
    for (const q of p.prims) {
      const mesh = new T.Mesh(primGeometry(T, q), material);
      mesh.name = p.name;
      mesh.userData.est = p.est;
      mesh.position.set(...q.c);
      if (q.rotZ) mesh.rotation.z = q.rotZ;
      group.add(mesh);
      meshes.push(mesh);
    }
  }
  return { group, meshes };
}

// head: origin at the nut underside (follows Z). frame: x, y relative to the cutter, z above the table
// (follows X and Y, not Z). Position each group where the scene needs it.
export function buildHead(T, geo) {
  const { group, meshes } = build(T, headParts(geo));
  group.name = "router head · follows Z";
  return { group, meshes };
}
export function buildFrame(T, geo) {
  const { group, meshes } = build(T, frameParts(geo));
  group.name = "Z assembly · follows X and Y, not Z";
  return { group, meshes };
}
