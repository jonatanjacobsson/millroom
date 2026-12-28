// Three.js model of the rotary unit, after photos of it (sizes: rotaryunit.mjs). The collision check uses the plain
// bodies of rotaryunit.mjs, never this. Illustrative, never authorizes machining.
import { rotaryUnit, jawSteps, dims } from "./rotaryunit.mjs";
import { preset } from "./look.mjs";
import { collector as collect, join, loft, maker, print, screw, wall } from "./shapes.mjs";

const { PI, cos, sin, hypot, asin, sqrt, max, min } = Math;

const MATERIALS = {
  chuck: ["steel", 0xa9b0b4], jaw: ["steel", 0x8b9296], hole: ["plastic", 0x0b0d0e], screw: ["paint", 0x17191b],
  cast: ["aluminium", 0xc9cdcf], turned: ["steel", 0xc4c9cc], rubber: ["rubber", 0x17191a], cap: ["aluminium", 0xb4b9bc],
  black: ["paint", 0x1c1e20], pinion: ["steel", 0x6d7478], brass: ["steel", 0xc9a24a],
  red: ["plastic", 0xc0282a], blue: ["plastic", 0x2349b8], green: ["plastic", 0x1d7a4c], yellow: ["plastic", 0xe2bd1f],
  // sand-blasted aluminium, the rim worn smooth by hands, ground steel and chrome
  blasted: ["aluminium", 0xcfd2d2, { metalness: 0.35, roughness: 0.72 }], worn: ["aluminium", 0xb9b6ae, { metalness: 0.6, roughness: 0.38 }],
  ground: ["steel", 0xc9cdd0, { metalness: 0.75, roughness: 0.24, envMapIntensity: 1.5 }], chrome: ["steel", 0xe6e2da, { metalness: 0.85, roughness: 0.18, envMapIntensity: 1.6 }],
  bolt: ["steel", 0xc9ced1], steel: ["steel", 0xb9bfc3], sleeve: ["plastic", 0x2f7fd0], pink: ["plastic", 0xe0486a], cable: ["plastic", 0xe4e4df],
};

const collector = (T) => collect(T, MATERIALS);

// ---- chuck: four stepped jaws in open slots, sockets for the key, on a flange with three screws from behind.
const KEYS = [PI / 4, (3 * PI) / 4, (5 * PI) / 4, (7 * PI) / 4];
function chuck(T, m, info, d) {
  const out = collector(T), { face, back } = info, R = d.chuckDia / 2, w = d.jawWidth / 2, deep = 15, bore = d.chuckBore / 2;
  // the face: four quarters between the jaw slots
  for (let q = 0; q < 4; q++) {
    const edge = asin((w + 0.15) / R), inner = asin((w + 0.15) / bore), at = (r, a) => [r * cos(a), r * sin(a)];
    const arc = (r, a0, a1, n) => Array.from({ length: n + 1 }, (_, i) => at(r, a0 + ((a1 - a0) * i) / n));
    const points = [...arc(R, edge, PI / 2 - edge, 20), ...(inner < PI / 4 ? arc(bore, PI / 2 - inner, inner, 6) : [[w + 0.15, w + 0.15]])];
    const quarter = m.slab(m.shapeOf(points), face - deep, face, 0.9), p = quarter.attributes.position, n = quarter.attributes.normal;
    for (let i = 0; i < p.count; i++) // the rim is round, not made of flats
      if (Math.abs(n.getX(i)) < 0.1 && hypot(p.getY(i), p.getZ(i)) > R - 0.05) n.setXYZ(i, 0, p.getY(i) / R, p.getZ(i) / R);
    out.add("chuck", quarter.rotateX((q * PI) / 2));
  }
  // the scroll at the bottom of the slots
  const rings = [];
  for (let r = bore; r < R - 4; r += 4) rings.push([face - deep, r], [face - deep, r + 2.4], [face - deep - 1.5, r + 2.4], [face - deep - 1.5, r + 4]);
  out.add("pinion", m.turned([...rings, [face - deep, R - 3], [face - deep, R - 0.05]].map(([x, r]) => [x, r])));
  const keyX = back + 14, keyR = 6.6;
  out.add("chuck", wall(T, back + 1, face - deep, R, KEYS.map((a) => [keyX, a, keyR])));
  out.add("chuck", m.turned([[back, bore], [back, R - 1], [back + 1, R]]), m.turned([[back, bore], [face - deep, bore]]));
  for (const a of KEYS) {
    // a pinion with a square socket, sunk into the wall
    const ring = m.disc(keyR - 0.4);
    ring.holes.push(m.polygon(4 * Math.SQRT2, 4, PI / 4));
    const place = (g) => g.rotateZ(PI / 2).translate(keyX, 0, 0).rotateX(a - PI / 2);
    out.add("pinion", place(m.slab(ring, R - 9, R - 2.2)));
    out.add("hole", place(m.rod(R - 13, R - 9, keyR)));
    out.add("chuck", place(m.turned([[R - 12, keyR], [R - 0.35, keyR]], 32)));
  }
  // flange on the spindle, its screws towards the headstock
  const flangeBack = back - d.flangeT, bolt = d.chuckBoltCircle / 2;
  out.add("chuck", m.turned([[flangeBack, bore], [flangeBack, d.noseRadius - 1], [flangeBack + 1, d.noseRadius], [back - 1.2, d.noseRadius], [back - 1.2, d.noseRadius - 1.5], [back, d.noseRadius - 1.5]]));
  for (let i = 0; i < 3; i++) {
    const a = PI / 6 + (i * 2 * PI) / 3, b = a + PI / 3;
    screw(m, out, flangeBack, bolt * cos(a), bolt * sin(a), 6.5, 8, -1);
    out.add("hole", m.rod(flangeBack - 0.05, flangeBack + 1, 4.2, 24).translate(0, bolt * cos(b), bolt * sin(b)));
  }
  return out;
}

function jaws(T, m, info, d) {
  const out = collector(T), { face } = info, w = d.jawWidth / 2;
  info.seats.forEach((seat, j) => {
    const steps = jawSteps(seat.tip, d), g = [];
    // the pointed end in the middle of the chuck, below the first face that holds
    const [r0, r1, h] = steps[0];
    g.push(["jaw", m.slab(m.shapeOf([[r0, -1.2], [r0 + w - 1.2, -w], [r1, -w], [r1, w], [r0 + w - 1.2, w], [r0, 1.2]]), face - d.jawRoot, face + h, 0.4)]);
    steps.slice(1).forEach(([a, b, high], i) => {
      // two grooves across the face that holds, and a slightly hollow face as ground for round bars
      const n = 10, hollow = Array.from({ length: n + 1 }, (_, k) => { const z = w - (2 * w * k) / n; return [a + 1.1 * (1 - (z / w) ** 2) - 0.0, z]; });
      g.push(["jaw", m.slab(m.shapeOf([[a, -w], [b, -w], [b, w], ...hollow]), face - d.jawRoot, face + high, 0.4)]);
      const low = steps[i][2];
      for (const t of [0.35, 0.7]) g.push(["hole", m.slab(m.rect(a - 0.05, -w + 0.6, a + 0.35, w - 0.6), face + low + (high - low) * t - 0.35, face + low + (high - low) * t + 0.35)]);
    });
    // the guide along both sides, seen in the open end of the slot
    for (const s of [-1, 1]) g.push(["hole", m.slab(m.rect(r0 + 9, min(s * w, s * (w + 0.08)), seat.outer - 0.6, max(s * w, s * (w + 0.08))), face - 7.5, face - 4.5)]);
    for (const [kind, geometry] of g) out.add(kind, geometry.rotateX((j * PI) / 2));
  });
  return out;
}

// ---- belt HTD 350-5M over 60 and 10 teeth: 6 to 1.
export function beltPath(d = dims) {
  const R = (d.pulleyTeeth * 5) / (2 * PI), r = (d.motorPulleyTeeth * 5) / (2 * PI), C = hypot(d.motorY, d.motorZ), lean = Math.atan2(d.motorZ, d.motorY);
  const open = PI / 2 - asin((R - r) / C), span = sqrt(C * C - (R - r) ** 2);
  const big = R * (2 * PI - 2 * open), small = r * 2 * open, length = big + small + 2 * span;
  // s along the pitch line, the way +A runs: round the spindle, along below, round the motor and back above
  const at = (s) => {
    s = ((s % length) + length) % length;
    let a, c, q, t = 0;
    if (s < big) { a = open + s / R; c = 0; q = R; }
    else if ((s -= big) < span) { a = -open; c = 0; q = R; t = s; }
    else if ((s -= span) < small) { a = -open + s / r; c = C; q = r; }
    else { a = open; c = C; q = r; t = s - small; }
    a += lean;
    const n = [cos(a), sin(a)], u = [-sin(a), cos(a)];
    return { p: [c * cos(lean) + q * n[0] + t * u[0], c * sin(lean) + q * n[1] + t * u[1]], n, u };
  };
  return { R, r, open, lean, big, span, small, length, at, corners: [0, big, big + span, big + span + small] };
}

function belt(T, m, info, d) {
  const path = beltPath(d), x0 = info.pulleyMid - d.beltW / 2, x1 = x0 + d.beltW, group = new T.Group();
  group.name = "belt";
  // the back of the belt stands still as a shape; its print moves
  const stops = [];
  for (const [i, c] of path.corners.entries()) {
    const end = path.corners[i + 1] ?? path.length, n = [60, 1, 16, 1][i];
    for (let k = 0; k < n; k++) stops.push(c + ((end - c) * k) / n);
  }
  stops.push(path.length);
  const position = [], normal = [], uv = [], index = [];
  const strip = (off, way) => {
    const from = position.length / 3;
    stops.forEach((s, i) => {
      const { p, n } = path.at(i === stops.length - 1 ? 0 : s);
      for (const x of [x0, x1]) {
        position.push(x, p[0] + n[0] * off, p[1] + n[1] * off); normal.push(0, way * n[0], way * n[1]);
        uv.push(s / path.length, x === x0 ? 0 : 1);
      }
      if (i) { const a = from + 2 * i - 2; index.push(a, a + 1, a + 3, a, a + 3, a + 2); }
    });
  };
  const side = (x, way) => {
    const from = position.length / 3;
    stops.forEach((s, i) => {
      const { p, n } = path.at(i === stops.length - 1 ? 0 : s);
      for (const off of [-0.57, 1.1]) { position.push(x, p[0] + n[0] * off, p[1] + n[1] * off); normal.push(way, 0, 0); uv.push(0, 0); }
      if (i) { const a = from + 2 * i - 2; index.push(a, a + 1, a + 3, a, a + 3, a + 2); }
    });
  };
  const geometry = () => {
    const g = new T.BufferGeometry();
    g.setAttribute("position", new T.Float32BufferAttribute(position.splice(0), 3));
    g.setAttribute("normal", new T.Float32BufferAttribute(normal.splice(0), 3));
    g.setAttribute("uv", new T.Float32BufferAttribute(uv.splice(0), 2));
    g.setIndex(index.splice(0));
    return join(T, [g]);
  };
  const texture = print(T, 4096, 176, (c, w, h) => {
    c.fillStyle = "#1b1d1e"; c.fillRect(0, 0, w, h);
    c.fillStyle = "#4a86b8"; c.font = "34px sans-serif"; c.textBaseline = "middle";
    for (const x of [200, 2200]) for (const y of [0.22, 0.5, 0.78]) { c.fillText("HTD  350-5M", x, y * h); c.fillText("21  24", x + 420, y * h); }
  });
  if (texture) texture.wrapS = T.RepeatWrapping;
  const look = { ...preset("rubber", texture ? 0xffffff : 0x1b1d1e), side: T.DoubleSide };
  strip(1.1, 1);
  const backSide = new T.Mesh(geometry(), new T.MeshStandardMaterial({ ...look, map: texture }));
  backSide.name = "belt · back";
  strip(-0.57, -1); side(x0, -1); side(x1, 1);
  const inside = new T.Mesh(geometry(), new T.MeshStandardMaterial({ ...preset("rubber", 0x17191a), side: T.DoubleSide }));
  inside.name = "belt · inside";
  const tooth = m.slab(m.shapeOf([[-0.4, -1.75], [-1.1, -1.5], [-1.75, -0.95], [-2.06, -0.3], [-2.06, 0.3], [-1.75, 0.95], [-1.1, 1.5], [-0.4, 1.75]]), x0, x1);
  const teeth = new T.InstancedMesh(tooth, new T.MeshStandardMaterial({ ...preset("rubber", 0x1d1f20), side: T.DoubleSide }), d.beltTeeth);
  teeth.name = "belt · teeth";
  teeth.userData.hasEdges = true; // lines cannot follow the copies
  teeth.frustumCulled = false;
  backSide.userData.hasEdges = inside.userData.hasEdges = true;
  group.add(backSide, inside, teeth);
  // a tooth lies in a groove of the spindle pulley, whose grooves are at whole steps from +Y
  const step = (2 * PI) / d.pulleyTeeth, first = path.open + path.lean, start = (Math.ceil(first / step - 1e-9) * step - first) * path.R;
  const matrix = new T.Matrix4(), X = new T.Vector3(1, 0, 0), pitch = path.length / d.beltTeeth;
  const move = (angle) => {
    // every tooth is like the next, so only the part of a tooth counts: nothing adds up over many turns
    const run = angle * path.R, part = run % 5;
    for (let i = 0; i < d.beltTeeth; i++) {
      const { p, n, u } = path.at(start + part + i * pitch);
      teeth.setMatrixAt(i, matrix.makeBasis(X, new T.Vector3(0, ...n), new T.Vector3(0, ...u)).setPosition(0, ...p));
    }
    teeth.instanceMatrix.needsUpdate = true;
    if (texture) texture.offset.x = -((run / path.length) % 1);
  };
  // where the grooves of the motor pulley have to be at A0
  const n = Math.ceil((path.big + path.span - start) / pitch), s = start + n * pitch - path.big - path.span;
  return { group, move, motorPhase: -path.open + path.lean + s / path.r };
}

function pulley(T, m, teeth, x0, x1, phase = 0) {
  const top = (teeth * 5) / (2 * PI) - 0.57, points = [], n = teeth > 20 ? 5 : 7;
  for (let i = 0; i < teeth; i++) {
    const a = phase + (2 * PI * i) / teeth, half = 1.85 / top;
    for (let k = 0; k <= n; k++) {
      const u = -1 + (2 * k) / n, r = top - 2.15 * sqrt(max(0, 1 - u ** 4));
      points.push([r * cos(a + half * u), r * sin(a + half * u)]);
    }
    points.push([top * cos(a + PI / teeth), top * sin(a + PI / teeth)]);
  }
  return m.shapeOf(points);
}

function spindle(T, m, info, d) {
  const out = collector(T), { back, pulleyMid } = info, bore = d.chuckBore / 2, left = pulleyMid - d.pulleyL / 2, right = left + d.pulleyL, R = d.pulleyRadius;
  out.add("turned", m.turned([[right, d.spindleRadius], [back - d.flangeT, d.spindleRadius]]), m.turned([[left + 1, bore], [back, bore]]));
  const rim = pulley(T, m, d.pulleyTeeth, 0, 0);
  rim.holes.push(m.circle(38));
  out.add("turned", m.slab(rim, left + 1.6, right - 1.6, 0, 1));
  // two flanges; the outer face is turned with a step, and holds the pulley with three screws
  out.add("turned", m.turned([[left + 1.6, 38], [left + 1.6, R - 1], [left + 0.9, R], [left, R], [left, 41.5], [left + 1.2, 41], [left + 1.2, 40], [left + 0.2, 39.5], [left + 0.2, bore + 1], [left + 1, bore]], 96));
  out.add("turned", m.turned([[right - 1.6, 38], [right - 1.6, R - 1], [right - 0.9, R], [right, R], [right, d.spindleRadius]], 96));
  for (let i = 0; i < 3; i++) {
    const a = PI + (i * 2 * PI) / 3;
    out.add("hole", m.rod(left + 0.1, left + 0.25, 4, 24).translate(0, 18.7 * cos(a), 18.7 * sin(a)));
    screw(m, out, left + 0.5, 18.7 * cos(a), 18.7 * sin(a), 3.4, 0.9, -1);
  }
  return out;
}

function headstock(T, m, info, d) {
  const out = collector(T), { housingFront: hf, housingBack: hb, plateBack: pt } = info, floor = -d.centerHeight, W = d.housingW / 2;
  const z0 = floor + d.housingBottom, z1 = z0 + d.housingH, my = d.motorY, mz = d.motorZ;
  const block = m.rect(-W, z0, W, z1);
  block.holes.push(m.circle(d.spindleRadius + 1.5));
  out.add("cast", m.slab(block, hb, hf, 0.7));
  out.add("black", m.turned([[hf - 1, d.spindleRadius], [hf - 1, d.spindleRadius + 1.4]]));
  // foot: open slots from both sides and a shallow channel along the middle of the underside
  out.add("cast", foot(T, m, [hb, hf], d.headBaseW, floor, d.baseT, d.notchPitch, d.notchW, d.notchLen, d.pedestalW));
  // motor plate: a long opening for the boss of the motor, four slots to tighten the belt
  const plate = m.rect(-W, d.motorPlateTop - d.motorPlateH, d.motorPlateY, d.motorPlateTop), slot = (y, z, r, reach) => {
    const p = new T.Path();
    p.absarc(y + reach, z, r, PI / 2, -PI / 2, true); p.absarc(y - reach, z, r, -PI / 2, -(3 * PI) / 2, true); p.closePath();
    return p;
  };
  plate.holes.push(m.circle(d.spindleRadius + 1.5), slot(my, mz, 20, 5.5));
  for (const a of [-1, 1]) for (const b of [-1, 1]) {
    plate.holes.push(slot(my + a * 23.57, mz + b * 23.57, 3, 6));
    screw(m, out, pt, my + a * 23.57, mz + b * 23.57, 4.4, 4.8, -1);
    screw(m, out, pt, a * 29, b * 25 + 3.5, 4.2, 2.4, -1);
  }
  out.add("cast", m.slab(plate, pt, hb, 0.5));
  return out;
}

// A foot with three open slots from each side, drawn from above and laid down.
function foot(T, m, [x0, x1], width, floor, high, pitch, w, long, channel, hollow = 2) {
  const W = width / 2, mid = (x0 + x1) / 2, r = w / 2, points = [], side = (s) => {
    const row = [[x0, s * W]];
    for (const i of [-1, 0, 1]) {
      const x = mid + i * pitch;
      row.push([x - r, s * W]);
      for (let k = 0; k <= 10; k++) row.push([x - r * cos((PI * k) / 10), s * (W - long + r - r * sin((PI * k) / 10))]);
      row.push([x + r, s * W]);
    }
    row.push([x1, s * W]);
    return row;
  };
  points.push(...side(-1), ...side(1).reverse());
  const flat = (shape, z0, z1, bevel) => new T.ExtrudeGeometry(shape, { depth: z1 - z0 - 2 * bevel, bevelEnabled: bevel > 0, bevelThickness: bevel, bevelSize: bevel, bevelOffset: -bevel, bevelSegments: 1 }).translate(0, 0, z0 + bevel);
  const upper = flat(m.shapeOf(points), floor + hollow, floor + high, 0.5);
  const parts = [upper, ...[-1, 1].map((s) => {
    const half = points.filter(([, y]) => y * s > 0), cut = [[x0, (s * channel) / 2], [x1, (s * channel) / 2]];
    return flat(m.shapeOf(s < 0 ? [...half, ...cut.reverse()] : [...half, ...cut]), floor, floor + hollow + 0.6, 0);
  })];
  return join(T, parts);
}

// ---- NEMA 23 stepper 57HS76: end caps, laminated middle, label below, wires out at the end towards the chuck.
function motor(T, m, info, d) {
  const out = collector(T), hb = info.housingBack, F = d.motorFrame / 2, end = hb + d.motorL;
  const outline = (f, notch) => {
    const points = [];
    for (const [a, b] of [[1, 1], [-1, 1], [-1, -1], [1, -1]]) {
      const arc = Array.from({ length: 7 }, (_, k) => { const t = (PI / 2) * (k / 6); return [a * (f - notch * sin(t)), b * (f - notch * cos(t))]; });
      points.push(...(a * b > 0 ? arc : arc.reverse()));
    }
    return m.shapeOf(points);
  };
  const flange = m.rect(-F, -F, F, F);
  for (const a of [-1, 1]) for (const b of [-1, 1]) flange.holes.push(m.circle(2.6, a * 23.57, b * 23.57));
  const at = (g) => g.translate(0, d.motorY, d.motorZ);
  out.add("cap", at(m.slab(flange, hb, hb + 5, 0.5)), at(m.slab(outline(F - 0.2, 9), hb + 5, hb + 10)), at(m.slab(outline(F - 0.2, 9), end - 14, end, 0.6)));
  const boss = m.disc(19);
  boss.holes.push(m.circle(6));
  out.add("cap", at(m.slab(boss, hb - 1.6, hb)));
  // the stack of sheets
  for (let x = hb + 10; x < end - 14.5; x += 2) out.add("black", at(m.slab(outline(F - 0.5, 9.5), x, x + 1.4)));
  out.add("hole", at(m.slab(outline(F - 0.9, 9.8), hb + 10, end - 14)));
  for (const a of [-1, 1]) for (const b of [-1, 1]) screw(m, out, end - 1.5, d.motorY + a * 19, d.motorZ + b * 23.5, 2, 1.7);
  out.add("hole", at(m.rod(end, end + 0.08, 5.4)));
  // the grommet of the wires
  out.add("black", m.rod(end - 9, end - 2, 3.4).translate(0, d.motorY + F - 1.5, d.motorZ - 8));
  return out;
}

function label(T, info, d) {
  const texture = print(T, 512, 256, (c, w, h) => {
    c.fillStyle = "#f1f1ec"; c.fillRect(0, 0, w, h);
    c.fillStyle = "#16181a"; c.font = "bold 50px sans-serif"; c.fillText("STEPPER MOTOR", 40, 74);
    c.font = "38px sans-serif"; c.fillText("57HS76-3004A08-D30-04", 40, 132); c.fillText("A+ red  A- green", 40, 182); c.fillText("B+ yellow  B- blue", 40, 228);
  });
  const mesh = new T.Mesh(new T.PlaneGeometry(46, 26), new T.MeshStandardMaterial({ ...preset("plastic", 0xffffff), map: texture }));
  mesh.name = "motor · label";
  mesh.rotation.x = PI;
  mesh.position.set(info.housingBack + 36, d.motorY, d.motorZ - d.motorFrame / 2 + 0.3);
  return mesh;
}

// What turns with the motor, six times as fast as A. Made about X0 axis, placed by the group.
function rotor(T, m, info, d, phase) {
  const out = collector(T), left = info.pulleyMid - d.pulleyL / 2, right = left + d.pulleyL, bore = m.circle(d.motorShaft / 2), r = d.motorPulleyRadius;
  const rim = pulley(T, m, d.motorPulleyTeeth, 0, 0, phase);
  out.add("black", m.slab(rim, left + 1.5, right - 1.5, 0, 1));
  const ring = m.disc(r);
  ring.holes.push(bore);
  out.add("black", m.slab(ring, left, left + 1.6, 0.3), m.slab(ring, right - 1.6, right + 6, 0.3));
  // shaft with its flat, and the set screw in the hub
  const f = d.motorShaft / 2, cut = Array.from({ length: 25 }, (_, i) => { const a = 0.55 + ((2 * PI - 1.1) * i) / 24; return [f * cos(a), f * sin(a)]; });
  out.add("turned", m.slab(m.shapeOf(cut), left + 0.4, info.housingBack + 4));
  out.add("hole", m.rod(r - 0.4, r + 0.1, 1.6, 16).rotateZ(PI / 2).translate(right + 2.2, 0, 0).rotateX(-PI / 2));
  // the other end of the shaft, seen in the end cap
  out.add("turned", m.slab(m.shapeOf(cut), info.housingBack + d.motorL - 1, info.housingBack + d.motorL + 0.5));
  return out;
}

// Four wires from the motor, sleeves over the joints and the white cable to the driver, along the table behind the unit.
function wiring(T, m, info, d, table) {
  const out = collector(T), F = d.motorFrame / 2, end = info.housingBack + d.motorL, y = d.motorY + F, pt = info.plateBack;
  const over = d.motorPlateTop + 12, joint = [pt - 22, y + 14, over - 4], way = [-0.8, 0.12, -0.58];
  const along = (t, a = 0, b = 0) => [joint[0] + way[0] * t, joint[1] + way[1] * t + a, joint[2] + way[2] * t + b];
  ["red", "blue", "green", "yellow"].forEach((color, i) => {
    const a = (i % 2 ? 1 : -1) * 1.9, b = (i > 1 ? 1 : -1) * 1.9, q = (i - 1.5) * 1.9;
    out.add(color, m.tube([[end - 5, y - 2, d.motorZ - 8 + q * 0.6], [end - 4, y + 7, d.motorZ - 7 + q], [end - 16, y + 11 + q * 0.4, d.motorZ + 12 + q], [end - 42, y + 9 + q * 0.7, over - 12 + q * 0.5],
      [info.housingBack + 8, y + 7 + q, over + q * 0.4], along(-6, a, b), along(4, a, b)], 0.95));
    out.add("sleeve", m.tube([along(0, a, b), along(8, a, b), along(18, a, b)], 1.85), m.tube([along(30, a, b), along(38, a, b), along(46, a, b)], 1.85));
    out.add(color, m.tube([along(44, a, b), along(54, a * 0.8, b * 0.8), along(66, a * 0.45, b * 0.45)], 0.95));
  });
  out.add("pink", m.tube([along(15), along(24), along(33)], 4.4));
  const low = table + 3.4, from = along(62), next = along(76);
  out.add("cable", m.tube([from, next, [next[0] - 14, next[1] + 5, max(low, next[2] - 10)], [next[0] - 45, next[1] + 12, low], [next[0] - 100, next[1] + 4, low], [next[0] - 170, next[1] + 14, low]], 3.3));
  return out;
}

// ---- tailstock: block on a foot, quill with a live centre, clamp lever, collar and handwheel. Drawn after two photos
// from straight above with a rule beside it (2026-12-27); sizes here that rotarydims.mjs does not have are read from them.
const TAIL = { clamp: 22.5, collarL: 10, wheelR: 41, wheelMid: 32.5 };
function tailstock(T, m, info, d) {
  const out = collector(T), tf = info.tailFront, tb = tf + d.tailBodyL, q = info.quillFront, floor = -d.centerHeight, W = d.tailBodyW / 2, R = d.quillRadius;
  // seen from the front: a neck on the foot, slanted out to the full width of the block
  const N = d.tailNeckW / 2, low = floor + d.tailBaseT - 0.2, step = floor + d.tailStepZ, wide = floor + d.tailStepTop;
  const block = m.shapeOf([[-N, low], [N, low], [N, step], [W, wide], [W, d.tailTop], [-W, d.tailTop], [-W, wide], [-N, step]]);
  block.holes.push(m.circle(R + 0.3));
  out.add("blasted", m.slab(block, tf, tb, 1), foot(T, m, [tf, tb], d.tailBaseW, floor, d.tailBaseT, d.tailSlotPitch, d.tailSlotW, d.tailSlotLen, d.tailRecessW, d.tailRecessH));
  out.add("black", m.turned([[tf + 0.7, R], [tf + 0.7, R + 0.9]]));
  out.add("ground", m.turned([[q + 0.2, R - 2.2], [q + 0.2, R - 1], [q + 1.2, R], [tb - 4, R]]));
  // collar with holes for a pin wrench, and the neck of the screw behind it
  const c1 = tb + TAIL.collarL, r = d.collarRadius;
  out.add("blasted", m.turned([[tb, r - 0.8], [tb + 0.8, r], [c1 - 0.8, r], [c1, r - 0.8], [c1, 13.4]]), m.turned([[c1 - 0.5, 13], [c1 + 5.2, 13], [c1 + 5.8, 12.4], [c1 + 5.8, 9]]));
  for (const a of [28, 152, 270]) {
    const place = (g) => g.rotateZ(PI / 2).translate(tb + 5, 0, 0).rotateX(((a - 90) * PI) / 180);
    out.add("hole", place(m.rod(r - 1, r + 0.05, 1.9, 20)));
    out.add("blasted", place(m.turned([[r - 0.3, 2.4], [r + 0.08, 2.2], [r + 0.08, 1.9]], 20)));
  }
  // clamp across the block: a brass plug on one side, on the other a nut with a lever that can be set anew
  const x = tf + TAIL.clamp, onY = (g) => g.rotateZ(PI / 2).translate(x, 0, 0), out0 = W + 1.2, nut = out0 + 7.5, end = nut + 18.2;
  out.add("brass", onY(m.turned([[-W - 1.4, 3.6], [-W - 4.8, 3.6], [-W - 4.8, 8.4], [-W - 4.2, 9], [-W + 1, 9]], 48)));
  out.add("hole", onY(m.turned([[-W - 1.4, 0], [-W - 1.4, 3.6]], 32)));
  out.add("black", onY(m.rod(W - 1, out0 + 0.2, 4)), onY(m.slab(m.shapeOf(m.polygon(6.5, 6).getPoints().slice(0, 6).reverse().map((p) => [p.x, p.y])), out0, nut + 0.3, 0.5)));
  out.add("black", onY(m.turned([[nut, 5], [nut, 8.4], [nut + 0.6, 9], [nut + 8, 9.3], [nut + 9, 9.2], [end - 1.2, 7.4], [end, 6.4], [end, 4]], 48)));
  out.add("chrome", onY(m.turned([[end - 0.5, 3.6], [end + 1, 3.6], [end + 1, 4.4], [end + 1.4, 4.8], [end + 5.2, 4.8], [end + 5.8, 4.2], [end + 5.8, 2.6]], 32)));
  out.add("hole", onY(m.slab(m.shapeOf(m.polygon(2.9, 6).getPoints().slice(0, 6).reverse().map((p) => [p.x, p.y])), end + 3, end + 5.5)));
  // the lever hangs down past the edge of the foot, flat and a little wider at its end
  const way = [[0, nut + 9, -3, 7, 6.5], [1.5, nut + 10.5, -11, 6.2, 4.6], [5, nut + 14, -21, 5.6, 3.8], [9, nut + 18.5, -31, 6, 3.7], [12, nut + 22, -39, 6.6, 3.7], [13.6, nut + 23.8, -43, 5.4, 3], [14.2, nut + 24.4, -44.6, 2.6, 1.6]];
  out.add("black", loft(T, way.map(([dx, y, z, a, b]) => Array.from({ length: 24 }, (_, i) => { const t = (2 * PI * i) / 24; return [x + dx + a * cos(t), y + b * sin(t), z - 0.5 * b * sin(t)]; }))));
  return out;
}
// What holds the tailstock in its box (out of the shopping list): two on each side. On the side of the motor they sit in the
// middle and the rear slot, since the lever that locks the quill hangs down over the front one. In each a carriage bolt
// M8 x 50 (DIN 603) from below, its square neck in the slot of the floor, a washer round the neck, and on top an M8 washer
// and a clamping lever with a female thread (GN 300-63). Sizes in mm from those standards; `wood` is what is left of the
// floor under the foot. All levers point to the handwheel: there they reach neither the wheel, the clamp nor the box.
export const HOLD = { wood: 23, washer: 2.5, bolt: 50, head: [20.65, 4.88], neck: [8, 5.6], top: 1.6, hub: 31, reach: 63, wide: [17.5, 13.5], sides: [{ s: -1, slots: [[-1, 12], [1, 14]] }, { s: 1, slots: [[0, 35], [1, 20]] }] };
function hold(T, m, info, d) {
  const out = collector(T), above = collector(T), H = HOLD, floor = -d.centerHeight, under = floor - H.wood, face = floor + d.tailBaseT, seat = face + H.top;
  const mid = info.tailFront + d.tailBodyL / 2, y0 = d.tailBaseW / 2 - 10;
  for (const { s, slots } of H.sides) for (const [e, turn] of slots) {
    const x = mid + e * d.tailSlotPitch, y = s * y0, at = (g) => g.translate(x, y, 0), low = under - H.washer;
    // m.toZ lays X along Z; a part drawn there is moved afterwards
    const add = (kind, ...list) => out.add(kind, ...list.map((g) => at(m.toZ(g)))), put = (kind, ...list) => above.add(kind, ...list.map((g) => at(m.toZ(g))));
    const R = H.head[0] / 2, h = H.head[1];
    add("bolt", m.turned([[low - h, 0], [low - h * 0.94, R * 0.42], [low - h * 0.7, R * 0.74], [low - h * 0.36, R * 0.94], [low, R], [low, 4]], 40), m.rod(low, low + H.bolt, 4, 28));
    out.add("bolt", at(m.block(-4, -4, low, 4, 4, low + H.neck[1], 0.2)));
    add("steel", m.turned([[low, 6.2], [low, 12], [under, 12], [under, 6.2], [low, 6.2]], 40));
    put("steel", m.turned([[face, 4.2], [face, 8], [seat, 8], [seat, 4.2], [face, 4.2]], 36));
    // the lever: a hub that grows thinner upwards, a set screw on top, and an arm that rises to its round end
    const top = seat + H.hub, a = (s * turn * PI) / 180, way = (g) => at(g.rotateZ(a));
    put("black", m.turned([[seat + 0.2, 4.2], [seat + 0.2, H.wide[1] / 2 - 0.5], [seat + 0.8, H.wide[1] / 2], [seat + 12, H.wide[1] / 2 + 0.5], [top - 8, H.wide[0] / 2], [top - 1, H.wide[0] / 2], [top, H.wide[0] / 2 - 1], [top, 4.6]], 40));
    put("screw", m.turned([[top - 1.2, 4.6], [top - 1.2, 2.6]], 24), m.rod(top - 5, top - 4, 2.7, 6));
    const arm = [[0, -6, 6.6, 6], [9, -5, 6.4, 5.4], [22, -0.5, 5.8, 4.6], [38, 5.5, 5.4, 4.2], [52, 9.8, 5.8, 4.4], [59.5, 11.4, 5.4, 4.2], [H.reach, 11.8, 2.4, 1.8]];
    above.add("black", way(loft(T, arm.map(([u, z, w, t]) => Array.from({ length: 24 }, (_, k) => { const q = (2 * PI * k) / 24; return [u, w * cos(q), top + z + t * sin(q)]; })))));
  }
  return { bolts: out, levers: above };
}
function handwheel(T, m, info, d) {
  const out = collector(T), tb = info.tailFront + d.tailBodyL, R = TAIL.wheelR, r = 5, mid = tb + TAIL.wheelMid, hub = tb + TAIL.collarL + 6;
  out.add("worn", new T.TorusGeometry(R - r, r, 24, 96).rotateY(PI / 2).translate(mid, 0, 0));
  out.add("blasted", m.turned([[hub, 5], [hub, 11.4], [hub + 0.6, 12], [mid - 1, 12], [mid + 3, 11], [mid + 3.6, 10.2], [mid + 3.6, 5]]));
  // three cast spokes that slope back to the rim and grow wider on their way
  for (const a of [PI / 2, (7 * PI) / 6, (11 * PI) / 6]) {
    const ring = ([x0, x1, reach, half]) => [[x0 + 1, half], [x0, half - 1.4], [x0, 1.4 - half], [x0 + 1, -half], [x1, -half], [x1, half]].map(([x, t]) => [x, reach * cos(a) - t * sin(a), reach * sin(a) + t * cos(a)]);
    out.add("blasted", flatShaded(loft(T, [[hub + 1, mid + 2.5, 8, 7.5], [hub + 5, mid + 3, 18, 7.8], [mid - 4.5, mid + 3, R - 2 * r + 1.5, 9]].map(ring))));
  }
  // the end of the screw with its nut, and the cap screw that holds the wheel, beside the upper spoke
  out.add("screw", m.slab(m.shapeOf(m.polygon(6.4, 6).getPoints().slice(0, 6).reverse().map((p) => [p.x, p.y])), mid + 3.4, mid + 7.5, 0.4));
  out.add("turned", m.turned([[mid + 7, 4], [mid + 9.4, 4], [mid + 10, 3.4], [mid + 10, 0]], 24));
  const cap = m.disc(5);
  cap.holes.push(m.polygon(2.9, 6));
  const up = (g) => g.rotateY(-PI / 2).translate(hub + 5.4, 10, 0);
  out.add("screw", up(m.slab(cap, 13, 18, 0.5)), up(m.rod(4, 13.4, 5, 28)));
  return out;
}
// Cast faces with sharp edges: every triangle keeps its own direction.
const flatShaded = (g) => { const own = g.toNonIndexed(); own.computeVertexNormals(); return own; };
function liveCentre(T, m, info, d) {
  const turning = collector(T), fixed = collector(T), tip = info.tip, a = tip + d.liveConeL, b = a + d.liveBodyL, R = d.liveBodyRadius, t = d.liveTipDia / 2;
  turning.add("ground", m.turned([[tip, 0], [tip + 0.3, 0.3], [tip + t * sqrt(3), t], [a + 0.5, t]]));
  fixed.add("ground", m.turned([[a + 0.6, t + 0.3], [a, t + 0.9], [a, 13], [a + 0.8, 14], [a + 9.8, R]]), m.turned([[a + 9.8, R], [a + 9.9, R - 0.25], [a + 10.3, R - 0.25], [a + 10.4, R], [b - 7, R]]), m.turned([[b - 7, R], [b - 1.2, 13.6], [b - 0.8, 12.8], [b - 0.8, 10]]));
  fixed.add("black", m.turned([[b - 0.9, 10.4], [b + 0.4, 10.4]]));
  return { turning, fixed };
}

// A square bar along X round Y0 Z0. With section.tenon its left end is a smaller square for the chuck.
export function squareBar(T, stock, section) {
  const t = section.tenon, at = stock[0] + (t ? Math.min(t.length, stock[3] - stock[0]) : 0);
  const boxes = [[at, stock[3], section]];
  if (t) boxes.push([stock[0], at, t]);
  const out = { position: [], normal: [], uv: [] }, index = [];
  for (const [x0, x1, s] of boxes) {
    if (x1 - x0 < 1e-6) continue;
    const g = new T.BoxGeometry(x1 - x0, s.width, s.height);
    g.translate((x0 + x1) / 2, 0, 0);
    const from = out.position.length / 3;
    for (const k in out) for (const v of g.getAttribute(k).array) out[k].push(v);
    for (const i of g.index.array) index.push(i + from);
    g.dispose();
  }
  const g = new T.BufferGeometry();
  for (const k in out) g.setAttribute(k, new T.Float32BufferAttribute(out[k], k === "uv" ? 2 : 3));
  g.setIndex(index);
  return g;
}

// `table` is the height of the table's surface from the axis, for the cable. turn(degrees) sets the motor and the belt
// for an angle of A; with `hold` the bolts and levers that keep the tailstock in its box are drawn too; the rotating group is turned by whoever holds it.
export function buildRotaryUnit(T, stock, opts = {}) {
  const { info } = rotaryUnit(stock, opts), d = { ...dims, ...(opts.dims || {}) }, m = maker(T);
  const rotating = new T.Group(), fixed = new T.Group(), motorTurns = new T.Group();
  rotating.name = "rotary unit · rotating with A";
  fixed.name = "rotary unit · fixed";
  motorTurns.name = "rotary unit · motor shaft";
  motorTurns.position.set(0, d.motorY, d.motorZ);
  const live = liveCentre(T, m, info, d), drive = belt(T, m, info, d);
  chuck(T, m, info, d).into(rotating, "chuck body");
  jaws(T, m, info, d).into(rotating, "jaws");
  spindle(T, m, info, d).into(rotating, "spindle pulley");
  live.turning.into(rotating, "live center cone");
  live.fixed.into(fixed, "live center body");
  headstock(T, m, info, d).into(fixed, "headstock");
  motor(T, m, info, d).into(fixed, "motor");
  rotor(T, m, info, d, drive.motorPhase).into(motorTurns, "motor pulley");
  tailstock(T, m, info, d).into(fixed, "tailstock");
  if (opts.hold) {
    const { bolts, levers } = hold(T, m, info, d);
    bolts.into(fixed, "tailstock bolts");
    levers.into(fixed, "tailstock levers");
  }
  handwheel(T, m, info, d).into(fixed, "handwheel");
  fixed.add(label(T, info, d), drive.group, motorTurns);
  const wires = wiring(T, m, info, d, opts.table ?? -d.centerHeight).into(new T.Group(), "wires");
  wires.name = "wires";
  wires.traverse((o) => { o.userData.hasEdges = true; });
  fixed.add(wires);
  const turn = (degrees) => {
    const a = (degrees * PI) / 180;
    motorTurns.rotation.x = (a * d.pulleyTeeth) / d.motorPulleyTeeth;
    drive.move(a);
  };
  turn(0);
  return { rotating, fixed, motorTurns, motorPhase: drive.motorPhase, turn, info };
}
