// The mount of the router (routerview.mjs) and the Z slider, drawn after the owner's photos and the Z-20 manual (sizes and where they are
// from: research/onefinity/machine-dimensions.json). The collision check uses the bodies of setupunit.mjs, never this.
// Illustrative, never authorizes machining.
import { ballScrew, collector, maker, moved, surface } from "./shapes.mjs";
import { buildRouter } from "./routerview.mjs";
import { bolt, coupling, stepper } from "./machineparts.mjs";

const { PI, cos, sin, abs, min, max } = Math;

// ---- mount: a black clamp round the body, on two bearing houses that run on the rods.
function mount(T, m, out, d) {
  const z0 = d.mountFrom, z1 = z0 + d.mountH, W = d.mountW / 2, F = d.mountD / 2 + 2, r = d.bodyR + 0.15, split = 4;
  const arc = (from, to, y) => Array.from({ length: 25 }, (_, i) => { const a = from + ((to - from) * i) / 24; return [r * cos(a), y(r * sin(a))]; });
  const gap = Math.asin((split + 0.8) / r), back = Math.asin((split - 0.8) / r);
  // the loose half in front, flat with slanted corners, and ears for its screws
  const cap = [[-W - 11, -split - 0.8], [-W - 11, -split - 12], [-W, -split - 12], [-W, -F + 14], [-W + 15, -F], [W - 15, -F], [W, -F + 14], [W, -split - 12], [W + 11, -split - 12], [W + 11, -split - 0.8]];
  out.add("anodised", m.slabZ(m.shapeOf([...cap, ...arc(-gap, -PI + gap, (y) => y)]), z0, z1, 0.8));
  const Y = d.rodBehind, R = d.slideBearingR + 5, bx = d.rodX;
  const rear = m.shapeOf([[W + 11, -split + 0.8], [W + 11, 12], [W, 14], [W, 40], [bx + R, Y - 22], [bx + R, Y + 14], [bx + 9, Y + 23], [-bx - 9, Y + 23], [-bx - R, Y + 14], [-bx - R, Y - 22], [-W, 40], [-W, 14], [-W - 11, 12], [-W - 11, -split + 0.8],
    ...arc(PI + back, -back, (y) => y)]);
  for (const s of [-1, 1]) rear.holes.push(m.circle(d.slideBearingR, s * bx, Y));
  rear.holes.push(m.circle(d.screwR + 1.5, 0, d.zScrewBehind));
  out.add("anodised", m.slabZ(rear, z0, z1, 0.8));
  for (const s of [-1, 1]) {
    for (const z of [z0 + 10, z1 - 9]) {
      bolt(m, out, (g) => m.toY(g.rotateZ(PI)).translate(s * (W + 5.5), -split - 12, z), 4.8, 5.5, "bolt");
      out.add("hole", m.toY(m.rod(-F - 0.08, -F + 2, 2.6, 18)).translate(s * 18.6, 0, z));
    }
    // linear bearing with its two ring grooves
    const R1 = d.slideBearingR, top = z0 + d.slideBearingL;
    out.add("steel", m.toZ(m.turned([[z0 - 1, d.rodR + 0.3], [z0 - 1, R1], [top - 9, R1], [top - 9, R1 - 1], [top - 7.6, R1 - 1], [top - 7.6, R1], [top - 0.6, R1], [top, R1 - 0.6], [top, R1 - 3]], 40)).translate(s * bx, Y, 0));
    out.add("rubber", m.toZ(m.turned([[top - 0.1, R1 - 3], [top - 0.4, d.rodR + 0.2]], 40)).translate(s * bx, Y, 0));
  }
  // ball nut from above: a flange with its screws
  out.add("steel", m.toZ(m.turned([[z1, d.screwR + 0.6], [z1 + 10, d.screwR + 0.6], [z1 + 10, 14], [z1, 14]], 36)).translate(0, d.zScrewBehind, 0));
}

// Origin at the underside of the nut, as in setupview.mjs. Follows Z.
export function buildHeadDrawing(T, d, materials) {
  const m = maker(T), group = new T.Group(), out = { router: collector(T, materials), mount: collector(T, materials) };
  group.name = "router and mount · follows Z";
  const router = new T.Group();
  router.name = "router";
  router.add(...buildRouter(T, m, out.router, d, materials));
  mount(T, m, out.mount, d);
  out.router.into(router, "router");
  group.add(router);
  out.mount.into(group, "mount");
  return group;
}

// ---- the part of the Z slider that stays at its height. X and Y from the cutter, Z above the table.
export function buildSliderDrawing(T, d, materials) {
  const m = maker(T), out = collector(T, materials), turning = collector(T, materials), group = new T.Group(), screw = new T.Group();
  group.name = "Z slider · follows X and Y, not Z";
  screw.name = "Z screw";
  const z0 = d.plateZ, floor = z0 + d.plateT, top = floor + d.flangeH, front = d.plateFront, back = front + d.plateD, wall = back - d.flangeT, W = d.plateW / 2;
  // bottom and top plate: round about the rods, with a dip in front of the screw
  const plate = () => {
    const r = d.rodBehind - front, points = [[-W, back], [-W, d.rodBehind]], round = (x, from, to) => { for (let i = 1; i <= 10; i++) { const q = from + ((to - from) * i) / 10; points.push([x + r * cos(q), d.rodBehind + r * sin(q)]); } };
    round(-W + r, PI, 1.72 * PI);
    const [x, y] = points.at(-1);
    for (let i = 1; i < 12; i++) { const u = -1 + i / 6; points.push([-x * u, y + 7 * (1 - u * u) ** 1.5]); }
    points.push([-x, y]);
    round(W - r, 1.28 * PI, 2 * PI);
    points.push([W, back]);
    return m.shapeOf(points);
  };
  out.add("anodised", m.slabZ(plate(), z0, floor, 0.8), m.slabZ(plate(), top, top + d.plateT, 0.8));
  // flange: the wall that is bolted to the carriage, with two rows of holes and two long slots
  const F = d.flangeW / 2, side = m.rect(-F, 0, F, d.flangeH);
  const rows = [...Array.from({ length: 5 }, (_, i) => d.holeLow + i * d.holeStep), ...Array.from({ length: 4 }, (_, i) => d.holeHigh + i * d.holeStep)];
  const used = [rows[2], rows[7]]; // photo: the lower screws sit in the third hole
  for (const s of [-1, 1]) {
    for (const z of rows) if (!used.includes(z)) side.holes.push(m.circle(4.4, s * d.holeX, z));
    side.holes.push(m.slot(s * d.slotX, (d.slotLow + d.slotHigh) / 2, d.slotW / 2, d.slotHigh - d.slotLow - d.slotW));
  }
  side.holes.push(m.slot(0, d.flangeH / 2, 20, d.flangeH - 100)); // the middle is open behind the screw
  out.add("anodised", m.slabY(side, wall, back, 0.7).translate(0, 0, floor));
  for (const s of [-1, 1]) for (const z of used) bolt(m, out, (g) => m.toY(g.rotateZ(PI)).translate(s * d.holeX, wall, floor + z), 6.5, 8, "bolt");
  // rods, held by a set screw from the front of each plate
  for (const s of [-1, 1]) {
    out.add("rod", m.toZ(m.rod(floor, top, d.rodR, 40)).translate(s * d.rodX, d.rodBehind, 0));
    for (const [a, b] of [[z0 - 0.06, z0 + 1], [top + d.plateT - 1, top + d.plateT + 0.06]]) out.add("rod", m.toZ(m.rod(a, b, d.rodR, 36)).translate(s * d.rodX, d.rodBehind, 0));
    for (const z of [z0, top]) out.add("hole", m.toY(m.rod(front - 0.06, front + 2, 2.4, 16)).translate(s * (d.rodX - 6), 0, z + d.plateT / 2));
  }
  // motor on an open channel, so that the coupling shows
  const c = top + d.plateT, e = c + d.zChannelH, S = d.motorSq / 2, y = d.zScrewBehind;
  for (const s of [-1, 1]) out.add("anodised", m.block(min(s * 13, s * 28), y - 22, c, max(s * 13, s * 28), y + 24, e, 0.6));
  out.add("anodised", m.block(-28, y + 18, c, 28, y + 28, e, 0.6), m.block(-S - 1, y - S, e, S + 1, y + S, e + d.zMotorFlange, 0.8));
  for (const a of [-1, 1]) out.add("hole", m.toY(m.rod(y - S - 0.06, y - S + 1, 2.6, 16)).translate(a * 20, 0, e + d.zMotorFlange / 2));
  const m0 = e + d.zMotorFlange;
  stepper(m, moved(out, (g) => m.toZ(g).translate(0, y, m0)), d.zMotorL, d);
  // the box with the plug, on the left of the motor
  const X = -S;
  out.add("black", m.slabY(m.shapeOf([[X + 1, m0 + 6], [X - d.zBoxW + 14, m0 + 6], [X - d.zBoxW, m0 + 20], [X - d.zBoxW, m0 + 6 + d.zBoxH], [X + 1, m0 + 6 + d.zBoxH]]), y - 21, y + 21, 1.2));
  for (const a of [-1, 1]) out.add("hole", m.toY(m.rod(y - 21.06, y - 20, 2, 14)).translate(X - d.zBoxW + 6, 0, m0 + 6 + d.zBoxH - (a > 0 ? 7 : 40)));
  ["red", "orange", "yellow", "green", "blue", "black"].forEach((color, i) => { // from the encoder into the box
    const q = -7.5 + i * 3, high = m0 + d.zMotorL;
    out.add(color, m.tube([[X + 16, y + q, high - 2], [X + 12, y + q, high + 13], [X + 1, y + q * 0.8, high + 20 - abs(q)], [X - 11, y + q * 0.6, high + 8], [X - 13, y + q * 0.6, m0 + d.zBoxH - 2]], 1.15));
  });
  out.add("steel", m.toZ(m.rod(m0 - 6, m0 + 7, 7.5, 24)).translate(X - 13, y, 0));
  out.add("rubber", m.tube([[X - 13, y, m0 - 4], [X - 14, y, m0 - 40], [X - 22, y + 14, m0 - 90], [X - 24, back + 6, m0 - 118], [X - 18, back + 30, m0 - 128]], 4));
  // home sensor with a red sleeve on its cable, at the top left of the flange
  out.add("black", m.block(-F - 1, wall - 13, top - 31, -F + 13, wall, top - 9, 0.8));
  bolt(m, out, (g) => m.toY(g.rotateZ(PI)).translate(-F + 6, wall - 13, top - 26), 3, 2.4, "bolt");
  out.add("led", m.toY(m.rod(wall - 13.4, wall - 12, 1.1, 12)).translate(-F + 9, 0, top - 20));
  out.add("red", m.toZ(m.turned([[top - 10, 4.2], [top - 3, 4.2], [top - 3, 3.6], [top + 1, 3.6], [top + 1, 4.1], [top + 5, 4.1], [top + 5, 3.4], [top + 9, 3.4], [top + 9, 3.8], [top + 14, 3.6], [top + 14, 2]], 20)).translate(-F + 6, wall - 6, 0));
  out.add("rubber", m.tube([[-F + 6, wall - 6, top + 12], [-F + 6, wall - 5, top + 34], [-F - 2, wall + 6, top + 48], [-F - 6, back + 12, top + 30], [-F - 2, back + 30, top - 10]], 2));
  // bracket for the cord of the router at the right side
  out.add("anodised", m.block(F, wall, top - 60, F + 9, back, top - 30, 0.8));
  out.add("rubber", m.toZ(m.turned([[top - 56, 0], [top - 56, 7.5], [top - 34, 7.5], [top - 34, 0]], 24)).translate(F + 16, wall + 4, 0));
  // screw with its shaft and coupling: turns
  turning.add("thread", ballScrew(T, floor, top, d.screwR, d.leadZ, d.startsZ));
  turning.add("steel", m.rod(z0 - 0.05, z0 + 6, 5, 20), m.rod(top, m0 + 2, 4, 20));
  coupling(m, turning, c + 3, e - 3);
  turning.into(screw, "Z screw");
  screw.children.forEach((o) => { o.userData.hasEdges = true; });
  const axis = new T.Group(); // drawn along X, stood on end
  axis.rotation.y = -PI / 2;
  axis.position.set(0, y, 0);
  axis.add(screw);
  out.into(group, "Z slider");
  group.add(axis);
  // the cord between the loop at the router and the bracket: as long as the way between them
  const cord = new T.Mesh(m.toZ(m.rod(0, 1, d.cordR, 12)), surface(T, materials.rubber));
  cord.name = "router cord"; cord.userData.hasEdges = true;
  cord.position.set(d.housingRight + 81, 62, 0);
  const high = top - 45;
  const hold = [cord.position.x, 62, high];
  const over = new T.Mesh(m.tube([[...hold], [hold[0] - 1, 66, high + 18], [hold[0] - 22, 90, high + 30], [F + 18, wall + 2, high + 14], [F + 16, wall + 4, high - 2]], d.cordR), cord.material);
  over.name = "router cord"; over.userData.hasEdges = true;
  group.add(cord, over);
  // nut: height of the underside of the nut above the table
  const move = (nut) => {
    screw.rotation.x = (-2 * PI * (nut % d.leadZ)) / d.leadZ;
    const low = nut + d.headTop - 22;
    cord.position.z = min(low, high);
    cord.scale.z = max(1, abs(high - low));
  };
  move(164);
  return { group, screw, move };
}
