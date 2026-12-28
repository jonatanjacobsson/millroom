// Feet, rails, ball screws, gantry, carriage and cable chains of the Onefinity, drawn after sections of the maker's
// CAD, the manual and the owner's photos (research/onefinity/machine-dimensions.json). Drawing only: never the
// collision check, never travel limits. Heights are above the underside of the feet.
import { ballScrew, collector, maker, moved } from "./shapes.mjs";
import { bolt, coupling, stepper } from "./machineparts.mjs";

const { PI, cos, sin, min, max } = Math;
const mirrored = (half) => [...half, ...half.map(([a, b]) => [-a, b]).reverse()];

// An axis along X from x0: bearing, coupling in an open house and motor. `turning` gets what goes round.
function drive(m, out, turning, d, x0, shaftFrom) {
  const S = d.motorSq / 2, house = d.motorOut - d.motorL, x1 = x0 + house;
  for (const s of [-1, 1]) out.add("anodised", m.slab(m.rect(min(s * (S - 7), s * S), -S, max(s * (S - 7), s * S), S), x0 - 0.5, x1, 0.8));
  out.add("anodised", m.slab(m.rect(-S, -S, S, S), x1 - 6, x1, 0.8), m.slab(m.rect(-S, -S, S, S), x0 - 0.5, x0 + 4, 0.8));
  stepper(m, moved(out, (g) => g.translate(x1, 0, 0)), d.motorL, d);
  // plug and cable
  out.add("black", m.block(x1 + d.motorL - 34, -11, S - 1, x1 + d.motorL - 12, 11, S + 14, 1));
  coupling(m, turning, x0 + 5, x1 - 7, 11.5);
  turning.add("steel", m.rod(shaftFrom, x1, 5, 20));
}
function turningAxis(T, out, at, name, way) {
  const axis = new T.Group(), screw = new T.Group();
  axis.position.set(...at);
  if (way === "y") axis.rotation.z = PI / 2;
  screw.name = name;
  out.into(screw, name);
  screw.children.forEach((o) => { o.userData.hasEdges = true; });
  axis.add(screw);
  return { axis, screw };
}

// ---- what stands on the table: four feet, the tubes, screws and motors of Y.
function rails(T, m, d, materials) {
  const out = collector(T, materials), group = new T.Group(), screws = [];
  group.name = "Y rails";
  const foot = m.shapeOf(mirrored([[19.5, 6.3], [25.4, 0], [50.8, 0], [50.8, 17], [48.5, 21.5], [28.5, 41.5], [28.1, 43], [28.1, 51.8], [23.5, 51.8], [23.5, 55], [27, 55], [21, 62], [21, 91.5], [28.1, 98.8], [23.5, 99], [23.5, 102.3], [28.1, 102.5], [18.5, 139.5], [13.5, 143.5]]));
  const front = d.footFront, back = d.footBack, a = front + d.footD, b = back - d.footD;
  for (const x of [d.railLeft, d.railRight]) {
    const put = moved(out, (g) => g.translate(x, 0, 0));
    for (const [y0, y1, out0, way] of [[front, a, front, -1], [b, back, back, 1]]) {
      put.add("anodised", m.slabY(foot, y0, y1, 0.9, 1));
      const inside = way < 0 ? y1 : y0;
      for (const z of [d.yTubeLow, d.yTubeHigh]) {
        const face = (g) => (way < 0 ? m.toY(g.rotateZ(PI)) : m.toY(g)).translate(0, out0, z);
        bolt(m, put, (g) => face(g.translate(-2, 0, 0)), 6.5, 4);
        // a slit of light round the tube where it goes into the foot
        put.add("hole", m.toY(m.turned([[inside, d.yTubeR], [inside - way * 0.08, d.yTubeR + 0.9]], 36)).translate(0, 0, z));
      }
      // seat of the screw, with the bearing in it
      put.add("steel", m.toY(m.turned(way < 0 ? [[y1, 15.9], [y1 + 0.4, 15.9], [y1 + 0.4, 9]] : [[y0, 15.9], [y0 - 0.4, 15.9], [y0 - 0.4, 9]], 32)).translate(0, 0, d.yScrewZ));
      // screws that hold the foot on the frame
      for (const s of [-1, 1]) bolt(m, put, (g) => m.toZ(g).translate(s * 41, (y0 + y1) / 2 + way * 14, 17 + 9.5), 5.5, 6);
    }
    for (const z of [d.yTubeLow, d.yTubeHigh]) put.add("tube", m.toY(m.rod(a - 1, b + 1, d.yTubeR, 48)).translate(0, 0, z));
    put.add("black", m.toY(m.turned([[front - 1.2, 0], [front - 1.2, 13], [front - 0.2, 14], [front, 14]], 32)).translate(0, 0, d.yScrewZ));
    // the axis is drawn along X and laid along Y
    const turning = collector(T, materials);
    turning.add("thread", ballScrew(T, a - 1, b + 1, d.screwR, d.leadY, d.startsY));
    drive(m, moved(out, (g) => m.toY(g).translate(x, 0, d.yScrewZ)), turning, d, back, b + 30);
    const made = turningAxis(T, turning, [x, 0, d.yScrewZ], "Y screw", "y");
    group.add(made.axis);
    screws.push(made.screw);
    // cable from the motor down to the floor of the table
    put.add("rubber", m.tube([[-S(d) - 12, back + d.motorOut - 23, d.yScrewZ], [-S(d) - 34, back + d.motorOut - 24, d.yScrewZ - 16], [-S(d) - 40, back + d.motorOut - 40, 30], [-S(d) - 44, back + 20, 6]], 3.6));
  }
  // tray of the Y chain along the left rail
  tray(m, out, d, "y", d.yChainX, d.yChainZ - d.chainH / 2 - 1.8, a, back - 20);
  for (const y of [a + 40, (a + b) / 2, b - 40]) out.add("anodised", m.block(d.yChainX + 6, y - 12, 44, d.railLeft - 10, y + 12, 47, 0), m.block(d.yChainX + 6, y - 12, 44, d.yChainX + 9, y + 12, d.yChainZ - d.chainH / 2 - 1.8, 0));
  out.into(group, "Y rails");
  return { group, screws };
}
const S = (d) => d.motorSq / 2;

// Two L profiles with their backs apart, for a chain between them.
function tray(m, out, d, way, middle, z, from, to) {
  const W = d.chainW / 2 + 1, t = d.trayT, L = d.trayL;
  for (const s of [-1, 1]) {
    const shape = m.shapeOf([[s * W, z], [s * (W + t), z], [s * (W + t), z + L], [s * W, z + L], [s * W, z + t], [s * (W - L + t), z + t], [s * (W - L + t), z]].map(([a, b]) => [middle + a, b]));
    out.add("anodised", way === "y" ? m.slabY(shape, from, to) : m.slab(shape, from, to));
  }
}

// ---- cable chain. The path lies in (s, z): a lower run from `fixed`, a half turn and an upper run back to the
// moving end. `far` is where the turn stands when the moving end is as far out as it goes; way -1 turns it round.
function chain(T, m, d, materials, { name, fixed, far, z, place, way = 1 }) {
  const w = d.chainW / 2, h = d.chainH / 2, p = d.chainPitch, r = d.chainR, out = collector(T, materials), link = new T.Group();
  // one link along X: two cheeks that overlap the next, a floor and a lid with a gap
  const cheek = [];
  for (let i = 0; i <= 6; i++) cheek.push([-p / 2 - 3 - h * 0.45 * sin((PI * i) / 6) + 3, -h + (2 * h * i) / 6]);
  cheek.push([p / 2 + 1.5, h], [p / 2 + 1.5, -h]);
  for (const s of [-1, 1]) {
    const y = s * (w - 1.6);
    out.add("black", m.slabY(m.shapeOf(cheek), y - 1.5, y + 1.5));
    out.add("hole", m.toY(m.rod(s > 0 ? w - 0.2 : -w - 0.05, s > 0 ? w + 0.05 : -w + 0.2, 3, 10)).translate(-p / 2 + 1, 0, 0));
  }
  out.add("black", m.block(-p / 2 + 2.5, -w + 1, h - 2.2, p / 2 - 3.5, w - 1, h - 0.2), m.block(-p / 2 + 2.5, -w + 1, -h + 0.2, p / 2 - 3.5, w - 1, -h + 2.2));
  out.into(link, name);
  const straight = (far - fixed) * way, total = straight + PI * r, count = Math.round(total / p), group = new T.Group(), matrix = new T.Matrix4();
  group.name = name;
  const meshes = link.children.map((one) => {
    const mesh = new T.InstancedMesh(one.geometry, one.material, count);
    mesh.name = one.name; mesh.frustumCulled = false; mesh.userData.hasEdges = true; mesh.receiveShadow = true;
    group.add(mesh);
    return mesh;
  });
  const up = new T.Vector3(), along = new T.Vector3(), side = new T.Vector3(), at = new T.Vector3();
  let last = null;
  const move = (end) => {
    if (end === last) return;
    last = end;
    // the turn goes half as far as the end; it stays on the chain when a program lies outside the table
    const low = min(straight, max(0, ((end - fixed) * way + straight) / 2)), turn = fixed + way * low;
    for (let i = 0; i < count; i++) {
      const s = ((i + 0.5) * total) / count;
      let q, height, a;
      if (s < low) { q = fixed + way * s; height = z; a = 0; }
      else if (s < low + PI * r) { a = (s - low) / r; q = turn + way * r * sin(a); height = z + r - r * cos(a); }
      else { a = PI; q = turn - way * (s - low - PI * r); height = z + 2 * r; }
      place(along.set(0, 0, 0), way * cos(a), sin(a));
      place(up.set(0, 0, 0), -way * sin(a), cos(a));
      place(at.set(0, 0, 0), q, height, true);
      side.crossVectors(up, along);
      matrix.makeBasis(along, side, up).setPosition(at);
      for (const mesh of meshes) mesh.setMatrixAt(i, matrix);
    }
    for (const mesh of meshes) mesh.instanceMatrix.needsUpdate = true;
  };
  return { group, move, count, total };
}

// ---- gantry: a block on each Y rail, the ends of the X rail on them, its tubes, screw and motor. Made where the
// cutter is at y = home; follows Y.
function gantry(T, m, d, materials, Y) {
  const out = collector(T, materials), group = new T.Group();
  group.name = "gantry · follows Y";
  const H = d.endW / 2, block = m.shapeOf(mirrored([[H - 3, 2.4], [H, 5.4], [H, 48], [23.5, 55], [23.5, 98], [H, 105], [H, 149.3]]));
  const end = m.shapeOf(mirrored([[50.8, 149.3], [50.8, 176], [49, 179], [28.5, 198], [28.5, 223.5], [24, 223.5], [24, 226.8], [28, 226.8], [21, 234.5], [21, 263], [28, 270.3], [24, 270.3], [24, 274], [28.5, 274], [28.5, 314.5], [16, 333], [11, 336]]));
  const L = d.blockL / 2;
  for (const x of [d.railLeft, d.railRight]) {
    const put = moved(out, (g) => g.translate(x, Y, 0)), inner = x === d.railLeft ? 1 : -1;
    put.add("anodised", m.slabY(block, -L, L, 0.8), m.slab(end, -H, H, 0.9, 1));
    for (const z of [d.yTubeLow, d.yTubeHigh]) for (const s of [-1, 1]) {
      const e = d.bearingL / 2;
      put.add("steel", m.toY(m.turned([[L, d.yBearingR], [e - 1, d.yBearingR], [e, d.yBearingR - 1], [e, d.yBearingR - 4]].map(([q, r]) => [s * q, r]), 44)).translate(0, 0, z));
      put.add("rubber", m.toY(m.turned([[s * (e - 0.1), d.yBearingR - 4], [s * (e - 0.5), d.yTubeR + 0.2]], 40)).translate(0, 0, z));
    }
    // ball nut with its flange in front of the block
    put.add("steel", m.toY(m.turned([[-L - 9, 8.4], [-L - 9, 20], [-L, 20], [-L, 8.4]], 36)).translate(0, 0, d.yScrewZ));
    for (let i = 0; i < 4; i++) bolt(m, put, (g) => m.toY(g.rotateZ(PI)).translate(15 * cos(PI / 4 + (i * PI) / 2), -L - 9, d.yScrewZ + 15 * sin(PI / 4 + (i * PI) / 2)), 2.6, 2.6);
    // the X end is screwed to the block from above, and its tubes from outside
    for (const s of [-1, 1]) for (const t of [-1, 1]) bolt(m, put, (g) => m.toZ(g).translate(t * 18, s * 42, 183), 5.5, 6);
    for (const z of [d.xTubeLow, d.xTubeHigh]) bolt(m, put, (g) => (inner > 0 ? g.rotateZ(PI) : g).translate(-inner * (H - 2), 0, z), 8, 5);
    if (inner > 0) put.add("black", m.turned([[-H - 1.2, 0], [-H - 1.2, 13], [-H - 0.2, 14], [-H, 14]], 32).translate(0, 0, d.xScrewZ));
  }
  const x0 = d.railLeft + H, x1 = d.railRight - H;
  for (const z of [d.xTubeLow, d.xTubeHigh]) {
    out.add("tube", m.rod(x0 - 1, x1 + 1, d.xTubeR, 56).translate(0, Y, z));
    for (const [x, w] of [[x0, 1], [x1, -1]]) out.add("hole", m.turned([[x, d.xTubeR], [x + w * 0.08, d.xTubeR + 1]], 44).translate(0, Y, z));
  }
  const turning = collector(T, materials);
  turning.add("thread", ballScrew(T, x0 - 1, x1 + 1, d.screwR, d.leadX, d.startsX));
  drive(m, moved(out, (g) => g.translate(0, Y, d.xScrewZ)), turning, d, d.railRight + H, d.railRight);
  const made = turningAxis(T, turning, [0, Y, d.xScrewZ], "X screw", "x");
  const behind = Y + d.xChainBehind;
  tray(m, out, d, "x", behind, d.xChainZ - d.chainH / 2 - 1.8, d.railLeft - H, d.railRight + H);
  for (const x of [d.railLeft, d.railRight]) out.add("anodised", m.block(x - 14, Y + 20, d.xChainZ - d.chainH / 2 - 5, x + 14, behind + 22, d.xChainZ - d.chainH / 2 - 1.8, 0.4));
  // arm that pulls the Y chain, and the cables from it up to the X tray
  const top = d.yChainZ + 2 * d.chainR + d.chainH / 2;
  out.add("anodised", m.block(d.yChainX - 19, Y - 16, top + 0.4, d.railLeft - H + 2, Y + 16, top + 4, 0.5));
  for (let i = -1; i <= 1; i++) out.add("rubber", m.tube([[d.yChainX + i * 9, Y + 10, top - 12], [d.yChainX + i * 9, Y + 34, top + 2], [d.yChainX + i * 8, Y + 52, top + 34], [d.yChainX + 18 + i * 3, behind + i * 9, d.xChainZ + 12], [d.railLeft, behind + i * 9, d.xChainZ]], 3.6));
  // cable of the X motor, along its tray
  const xm = d.railRight + H + d.motorOut - 23;
  out.add("rubber", m.tube([[xm, Y, d.xScrewZ + S(d) + 12], [xm - 4, Y + 24, d.xScrewZ + S(d) + 26], [xm - 30, Y + 50, d.xScrewZ + 24], [d.railRight + 40, behind, d.xChainZ + 4], [d.railRight, behind + 4, d.xChainZ - 6]], 3.6));
  out.into(group, "gantry");
  group.add(made.axis);
  return { group, screw: made.screw };
}

// ---- carriage on the X tubes. Made where the cutter is at x = X, y = home; follows X and Y.
function carriage(T, m, d, materials, X, Y) {
  const out = collector(T, materials), group = new T.Group(), L = d.carriageW / 2, put = moved(out, (g) => g.translate(X, Y, 0));
  group.name = "carriage · follows X";
  const profile = m.shapeOf(mirrored([[41, 146], [44, 149], [44, 210.5], [28, 229.5], [28, 263], [44, 282.3], [44, 323], [29, 344.5], [29, 352]]));
  put.add("anodised", m.slab(profile, -L, L, 0.9, 1));
  for (const z of [d.xTubeLow, d.xTubeHigh]) for (const s of [-1, 1]) {
    const e = d.bearingL / 2, R = d.xBearingR;
    put.add("steel", m.turned([[L, R], [e - 1, R], [e, R - 1], [e, R - 5]].map(([q, r]) => [s * q, r]), 52).translate(0, 0, z));
    put.add("rubber", m.turned([[s * (e - 0.1), R - 5], [s * (e - 0.5), d.xTubeR + 0.2]], 48).translate(0, 0, z));
  }
  put.add("steel", m.turned([[L, 8.4], [L, 20], [L + 10, 20], [L + 10, 8.4]], 36).translate(0, 0, d.xScrewZ));
  for (let i = 0; i < 4; i++) bolt(m, put, (g) => g.translate(L + 10, 15 * cos(PI / 4 + (i * PI) / 2), d.xScrewZ + 15 * sin(PI / 4 + (i * PI) / 2)), 2.6, 2.6);
  // set screws of the bearings, in the back
  for (const z of [d.xTubeLow, d.xTubeHigh]) for (const s of [-1, 1]) put.add("hole", m.toY(m.rod(43, 44.06, 2.6, 16)).translate(s * 34, 0, z));
  // arm over the back to the end of the X chain, and the cables from there to the slider
  const top = d.xChainZ + 2 * d.chainR + d.chainH / 2, behind = d.xChainBehind;
  put.add("anodised", m.block(-20, 27, 352, 20, 33, top + 34, 0.4), m.block(-20, 27, top + 30, 20, behind + 20, top + 34, 0.4), m.block(-20, behind + 16, top + 0.4, 20, behind + 20, top + 34, 0.4), m.block(-20, behind - 20, top + 0.4, 20, behind + 20, top + 4, 0.4));
  for (let i = -1; i <= 1; i++) put.add("rubber", m.tube([[-14, behind + i * 9, top - 12], [12, behind + i * 9, top - 10], [32, behind - 8 + i * 5, top + 10], [30 - i * 4, 34, top + 44], [18 - i * 6, 0, 372], [6 - i * 8, -26, 356]], 3.6));
  out.into(group, "carriage");
  return group;
}

// `home` is where the cutter stands in the drawing, [x, y] in the scene. Each group goes with its axis; the chains lie
// in the scene (Y) and on the gantry (X). move(dx, dy) turns the screws and lays the chains for a cutter that is dx,
// dy from home.
export function buildGantryDrawing(T, d, materials, [X, Y]) {
  const m = maker(T), tubeY = Y + d.xTubeBehind;
  const fixed = rails(T, m, d, materials), onY = gantry(T, m, d, materials, tubeY), onX = carriage(T, m, d, materials, X, tubeY);
  const yChain = chain(T, m, d, materials, { name: "Y chain", fixed: (d.footFront + d.footBack) / 2, far: d.footBack - 30, z: d.yChainZ, place: (v, q, h, at) => v.set(at ? d.yChainX : 0, q, h) });
  const xChain = chain(T, m, d, materials, { name: "X chain", fixed: (d.railLeft + d.railRight) / 2, far: d.railRight - 40, z: d.xChainZ, place: (v, q, h, at) => v.set(q, at ? tubeY + d.xChainBehind : 0, h) });
  fixed.group.add(yChain.group);
  onY.group.add(xChain.group);
  const lift = (g) => { g.position.z = d.lift; return g; };
  const angle = (way, lead) => (-2 * PI * (way % lead)) / lead; // the screw turns, the nut goes along it
  const move = (dx, dy) => {
    for (const s of fixed.screws) s.rotation.x = angle(dy, d.leadY);
    onY.screw.rotation.x = angle(dx, d.leadX);
    yChain.move(tubeY + dy);
    xChain.move(X + dx - 20);
  };
  move(0, 0);
  return { fixed: lift(fixed.group), gantry: lift(onY.group), carriage: lift(onX), screws: { x: onY.screw, y: fixed.screws }, chains: { x: xChain, y: yChain }, move };
}
