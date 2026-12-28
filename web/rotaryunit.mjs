// CNCTOPBAOS K12-100 rotary unit (A axis along X). Pure data, no three.js.
// Dimensions come from research/rotary/dimensions.json via rotarydims.mjs: photos of the unit
// with a square in them, drawings and listings. The view and the collision bodies never authorize machining.
import DIMS from "./rotarydims.mjs";
import { baseGeometry } from "./setupgeo.mjs";

export const dims = Object.fromEntries(Object.entries(DIMS).map(([k, d]) => [k, d.v]));
export const status = Object.fromEntries(Object.entries(DIMS).map(([k, d]) => [k, d.status]));

export const NOTICE =
  "Rotary unit: dimensions from photos of it, drawings and listings, most of them not measured. Rotation direction not verified on the machine.";
export const TO_MEASURE = [
  "center height (table to A axis)",
  "chuck face to base edge",
  "jaw projection beyond the chuck face",
  "tailstock height (center to base)",
  "base length (headstock and tailstock)",
];

// The Z plate (owner-measured, setup-geometry.json) follows the cutter in X and Y and never Z. "Behind" is +Y.
// Its height above the table, size and front distance come from the geometry for the job (plate_height_mm
// shifts it); only the thickness is an estimate. The rotary dimensions it is compared with are listings.
export const LOWEST_FIXED_PART_MM = baseGeometry.plate.height;

// Plate box for a cutter at (cx, cy) in job coordinates (axis at y=z=0, table at -centerHeight). Z does not enter.
export function zPlateBox([cx, cy], d = dims, geo = baseGeometry) {
  const p = geo.plate, t = geo.visual.plate.thickness, z0 = p.height - d.centerHeight;
  return {
    min: [cx - p.width_x / 2, cy + p.front_from_cutter_centre, z0],
    max: [cx + p.width_x / 2, cy + p.front_from_cutter_centre + p.depth_y, z0 + t],
  };
}

// Clearance in Y from the plate front edge to a body of radius r about the axis, cutter over the axis.
export const plateClearance = (r, geo = baseGeometry) => geo.plate.front_from_cutter_centre - r;

export function heightConflict(d = dims, stockRadius = 36, geo = baseGeometry, jawOuter = jawSeat(stockRadius, d).outer) {
  const chuck = d.chuckDia / 2;
  const turned = Math.max(chuck, jawOuter);
  const f = (v) => (Math.round(v * 100) / 100).toString();
  const p = geo.plate, z0 = p.height - d.centerHeight, t = geo.visual.plate.thickness;
  if (z0 >= turned || z0 + t <= -turned) return null;
  return "Not verified: the Z plate (underside " + p.height + " mm above the table, " + p.width_x + " × " + p.depth_y +
    " mm, front edge " + p.front_from_cutter_centre + " mm behind the cutter centre, follows X and Y, not Z) sits about level with the A axis (" +
    d.centerHeight + " mm, drawing). With the cutter over the axis it clears the chuck (R" + chuck + ") by " + f(plateClearance(chuck, geo)) +
    " mm, the jaws (R" + f(jawOuter) + ") by " + f(plateClearance(jawOuter, geo)) + " mm and the stock (R" + f(stockRadius) + ") by " +
    f(plateClearance(stockRadius, geo)) + " mm, and touches once the cutter moves that far to the front of the axis. " +
    "Rotary dimensions are from listings; plate thickness " + t + " mm and plate centred in X are assumed.";
}

const rad = (d) => (d * Math.PI) / 180;

// Same sign as work.rotation.x in machine.mjs and material() in toolpath.mjs / geom/src/lib.rs.
// material() maps a machine point into stock coordinates by -A about +X, so a body fixed in the
// stock sits at the machine position given here (+A about +X, y toward z).
export function rotateAboutX([x, y, z], degrees) {
  const a = rad(degrees), c = Math.cos(a), s = Math.sin(a);
  return [x, y * c - z * s, y * s + z * c];
}
export const unitAngle = rad;

export function jawOpening(stockRadius) {
  const d = 2 * stockRadius;
  return {
    diameter: d,
    radius: stockRadius,
    inRange: d >= dims.jawMinDia - 1e-9 && d <= dims.jawMaxDia + 1e-9,
  };
}

// The jaws have three steps and stand with the high end outwards. They close on the wood with the first step that
// still lets their outer ends stay inside jawReach. `shift` is from the tip of the jaw to the face that holds,
// `room` how much of the jaw is left above the step below it, for the end of the bar.
export function jawSeat(radius, d = dims) {
  const high = d.chuckTotalLen - d.chuckBodyLen;
  let k = 0;
  while (k < 2 && radius - k * d.jawStep + d.jawLength > d.jawReach + 1e-9) k++;
  const tip = radius - k * d.jawStep;
  return { step: k, tip, outer: tip + d.jawLength, room: (high * (3 - k)) / 3 };
}
// The steps of one jaw as [from, to, height] from the axis outwards.
export const jawSteps = (tip, d = dims) => [0, 1, 2].map((k) =>
  [tip + k * d.jawStep, k < 2 ? tip + (k + 1) * d.jawStep : tip + d.jawLength, ((d.chuckTotalLen - d.chuckBodyLen) * (k + 1)) / 3]);

const box = (c, size, extra = {}) => ({ s: "box", c, size, ...extra });
const cyl = (axis, c, r, len, extra = {}) => ({ s: "cyl", axis, c, r, len, ...extra });

// stock = [x0,y0,z0,x1,y1,z1] in job coordinates with the A axis at y=z=0.
export function rotaryUnit(stock, opts = {}) {
  const d = { ...dims, ...(opts.dims || {}) };
  // jaws on the flats of a tenon, and else as far out as the corners of the bar
  const radius = stock[4], grip = opts.tenon;
  const open = jawOpening(grip ? Math.max(grip.width, grip.height) / 2 : radius);
  const jawProj = d.chuckTotalLen - d.chuckBodyLen;
  const seats = [0, 1, 2, 3].map((j) => jawSeat(grip ? (j % 2 ? grip.height : grip.width) / 2 : radius, d));
  const gripLength = Math.min(d.gripLength, ...seats.map((q) => q.room));
  const front = stock[0] + gripLength; // jaw tip plane
  const face = front - jawProj; // chuck face
  const back = face - d.chuckBodyLen;
  const noseBack = back - d.noseLen;
  const hf = noseBack; // housing front
  const hb = hf - d.housingL; // housing back
  const pt = hb - d.motorPlateT; // motor plate back
  const pulleyMid = pt - d.pulleyGap - d.pulleyL / 2;
  const floor = -d.centerHeight;
  const blockZ0 = floor + d.housingBottom, blockZ1 = blockZ0 + d.housingH;
  const bx = (hf + hb) / 2;
  const parts = [];
  const add = (p) => parts.push({ est: false, collide: true, ...p });

  // Rotating with A.
  add({
    name: "chuck body", group: "rotating", color: 0x3b4044, est: false,
    prims: [
      cyl("x", [face - d.chuckBodyLen / 2, 0, 0], d.chuckDia / 2, d.chuckBodyLen),
      cyl("x", [back - d.chuckRegDepth / 2, 0, 0], d.chuckRegDia / 2, d.chuckRegDepth),
    ],
  });
  for (let j = 0; j < 4; j++) {
    const a = (j * Math.PI) / 2;
    add({
      name: "jaw " + (j + 1), group: "rotating", color: 0xaec1ca, est: true, one: true,
      // the three steps, and the root in the slot, which sticks out past the chuck
      prims: [...jawSteps(seats[j].tip, d).map((q) => [...q, 0]), [seats[j].tip, seats[j].outer, d.jawRoot, -d.jawRoot]].map(([r0, r1, h, from]) => {
        const rc = (r0 + r1) / 2;
        return box([face + from + h / 2, rc * Math.cos(a), rc * Math.sin(a)], [h, r1 - r0, d.jawWidth], { rotationX: a });
      }),
    });
  }
  add({
    name: "chuck flange", group: "rotating", color: 0x6d7479, est: true,
    prims: [cyl("x", [back - d.flangeT / 2, 0, 0], d.noseRadius, d.flangeT)],
  });
  add({
    name: "spindle", group: "rotating", color: 0x6d7479, est: true, collide: false,
    prims: [cyl("x", [(back - d.flangeT + pt - d.pulleyGap) / 2, 0, 0], d.spindleRadius, back - d.flangeT - pt + d.pulleyGap)],
  });
  add({
    name: "pulley", group: "rotating", color: 0xb8bec2, est: true,
    prims: [cyl("x", [pulleyMid, 0, 0], d.pulleyRadius, d.pulleyL)],
  });

  // Fixed headstock: a block on a foot 109.5 mm wide, with open slots (photos; width from drawing D1).
  const toeY = d.headBaseW / 2 - d.notchLen / 2 - 3;
  add({
    name: "headstock base", group: "fixed", color: 0x7e8a90, est: true,
    prims: [{ s: "plate", c: [bx, 0, floor + d.baseT / 2], size: [d.housingL, d.headBaseW, d.baseT],
      slots: [-1, 0, 1].flatMap((i) => [-1, 1].map((k) =>
        [i * d.notchPitch, k * toeY, d.notchLen, d.notchW, "y"])) }],
  });
  add({
    name: "headstock housing", group: "fixed", color: 0xaab3b8, est: true,
    prims: [box([bx, 0, (blockZ0 + blockZ1) / 2], [d.housingL, d.housingW, d.housingH])],
  });
  const plateY0 = -d.housingW / 2, plateMid = d.motorPlateTop - d.motorPlateH / 2;
  add({
    name: "motor plate", group: "fixed", color: 0x8d979c, est: true,
    prims: [box([hb - d.motorPlateT / 2, (plateY0 + d.motorPlateY) / 2, plateMid],
      [d.motorPlateT, d.motorPlateY - plateY0, d.motorPlateH])],
  });
  add({
    name: "motor", group: "fixed", color: 0x25292c, est: false,
    prims: [box([hb + d.motorL / 2, d.motorY, d.motorZ], [d.motorL, d.motorFrame, d.motorFrame])],
  });
  add({
    name: "motor pulley", group: "fixed", color: 0xb8bec2, est: true, collide: false,
    prims: [cyl("x", [pulleyMid, d.motorY, d.motorZ], d.motorPulleyRadius, d.pulleyL),
      cyl("x", [(hb + pt - d.pulleyGap - d.pulleyL) / 2, d.motorY, d.motorZ], d.motorShaft / 2, hb - pt + d.pulleyGap + d.pulleyL)],
  });
  {
    // Exposed belt: two tangent strips between the spindle pulley and the motor pulley.
    const dy = d.motorY, dz = d.motorZ, len = Math.hypot(dy, dz), ang = Math.atan2(dz, dy);
    const rr = (d.pulleyRadius + d.motorPulleyRadius) / 2;
    add({
      name: "belt", group: "fixed", color: 0x15191b, est: true, collide: false,
      prims: [1, -1].map((k) => {
        const off = k * rr, c = [pulleyMid, dy / 2 - Math.sin(ang) * off, dz / 2 + Math.cos(ang) * off];
        return box(c, [d.beltW, len, 2], { rotationX: ang });
      }),
    });
  }

  // Tailstock (drawing T2). Quill reach is set by sliding the base.
  const tip = stock[3] - d.centerDepth;
  const qFront = tip + d.liveConeL + d.liveBodyL; // quill front face
  const tf = qFront + d.quillExt; // tailstock housing front
  const tb = tf + d.tailBodyL;
  const tBase0 = tf, tBase1 = tb, tmid = (tf + tb) / 2;
  const tBodyBottom = floor + d.tailBaseT;
  add({
    name: "live center cone", group: "rotating", color: 0xcfd6da, est: true,
    prims: [cyl("x", [tip + d.liveConeL / 2, 0, 0], d.liveTipDia / 2, d.liveConeL, { r1: 0.5 })],
  });
  add({
    name: "live center body", group: "fixed", color: 0x8d979c, est: true,
    prims: [cyl("x", [tip + d.liveConeL + d.liveBodyL / 2, 0, 0], d.liveBodyRadius, d.liveBodyL)],
  });
  add({
    name: "tailstock base", group: "fixed", color: 0xc3ccd0, est: false,
    prims: [{ s: "plate", c: [tmid, 0, floor + d.tailBaseT / 2], size: [d.tailBodyL, d.tailBaseW, d.tailBaseT],
      slots: [-1, 0, 1].flatMap((i) => [-1, 1].map((k) =>
        [i * d.tailSlotPitch, k * (d.tailBaseW / 2 - d.tailSlotLen / 2 - 3), d.tailSlotLen, d.tailSlotW, "y"])) }],
  });
  add({
    name: "tailstock body", group: "fixed", color: 0xc3ccd0, est: false,
    prims: [box([tmid, 0, (tBodyBottom + d.tailTop) / 2], [d.tailBodyL, d.tailBodyW, d.tailTop - tBodyBottom])],
  });
  add({
    name: "quill", group: "fixed", color: 0xb0b8bc, est: true,
    prims: [cyl("x", [(qFront + tf) / 2, 0, 0], d.quillRadius, tf - qFront + 10)],
  });
  add({
    name: "handwheel", group: "fixed", color: 0xc3ccd0, est: false,
    prims: [cyl("x", [tb + 10, 0, 0], d.collarRadius, 20),
      cyl("x", [tb + 20 + d.wheelT / 2, 0, 0], d.wheelRadius, d.wheelT)],
  });
  add({
    name: "quill lock", group: "fixed", color: 0x15191b, est: true,
    prims: [cyl("y", [tf + 18, d.tailBodyW / 2 + d.lockLen / 2, 0], d.lockRadius, d.lockLen)],
  });

  const quillOk = d.quillExt <= d.quillStroke;
  return {
    parts,
    info: {
      face, front, back, tip, seats, housingFront: hf, housingBack: hb, plateBack: pt, pulleyMid, quillFront: qFront, tailFront: tf,
      headBase: [pt - d.pulleyGap - d.pulleyL, hf], tailBase: [tBase0, tBase1 + 28],
      opening: open, jawProjection: jawProj, gripLength,
      quillExtension: d.quillExt, quillOk,
      heightConflict: heightConflict(d, radius, opts.geo, Math.max(...seats.map((q) => q.outer))),
      warnings: [
        ...(open.inRange ? [] : ["Stock Ø" + open.diameter.toFixed(1) + " mm is outside the listed external jaw range " + d.jawMinDia + "–" + d.jawMaxDia + " mm"]),
        ...(quillOk ? [] : ["Quill extension exceeds the listed stroke"]),
      ],
    },
  };
}

// Simple collision bodies in the shape sim.mjs / collide.mjs use. rotating[] turn with A (they are
// static in stock coordinates, like the old illustrative chuck); fixed[] stay in machine coordinates.
// Cylinders about X are exact; the cone is its full-radius cylinder, off-axis cylinders are boxes.
// `estimate` marks bodies whose size is not from a drawing or listing.
export function rotaryUnitBodies(stock, opts = {}) {
  const { parts, info } = rotaryUnit(stock, opts);
  const d = { ...dims, ...(opts.dims || {}) };
  const geo = opts.geo || baseGeometry, pl = geo.plate, z0 = pl.height - d.centerHeight, t = geo.visual.plate.thickness;
  // Follows the cutter in X and Y (center is relative to the cutter), fixed in Z.
  const out = { rotating: [], fixed: [], info, follower: [{
    name: "Z plate", kind: "oriented-box", size: [pl.width_x, pl.depth_y, t],
    center: [0, pl.front_from_cutter_centre + pl.depth_y / 2, z0 + t / 2], rotationX: 0, estimate: true, group: "follower" }] };
  for (const p of parts) {
    if (!p.collide) continue;
    for (const [i, q] of p.prims.entries()) {
      if (q.visibleOnly) continue;
      const name = p.prims.length > 1 && !p.one ? p.name + " " + (i + 1) : p.name;
      let body;
      if (q.s === "cyl" && q.axis === "x")
        body = { name, kind: "cylinder-x", radius: q.r, x0: q.c[0] - q.len / 2, x1: q.c[0] + q.len / 2 };
      else if (q.s === "cyl") {
        const size = q.axis === "z" ? [2 * q.r, 2 * q.r, q.len] : [2 * q.r, q.len, 2 * q.r];
        body = { name, kind: "oriented-box", size, center: q.c, rotationX: 0 };
      } else
        body = { name, kind: "oriented-box", size: q.size, center: q.c, rotationX: q.rotationX || 0 };
      body.estimate = p.est;
      body.group = p.group;
      out[p.group].push(body);
    }
  }
  return out;
}
