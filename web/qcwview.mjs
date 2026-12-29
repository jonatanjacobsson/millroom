// The QCW frame with its boards and the fixed stand under it, drawn after the manuals and the owner's photos. Where every part lies comes from
// frameParts() in frameunit.mjs, whose plain boxes are what the collision check uses. Drawing only.
import { collector, maker } from "./shapes.mjs";
import { bolt } from "./machineparts.mjs";
import { frameParts } from "./frameunit.mjs";

const { PI } = Math;

export function buildFrameDrawing(T, d, materials, sunk = false) {
  const m = maker(T), out = collector(T, materials), group = new T.Group(), parts = frameParts(sunk);
  group.name = "QCW frame drawing";
  const named = (name) => parts.filter((p) => p.name === name).map((p) => p.box);
  const tubes = ["front tube", "back tube"].map((name, k) => [...named(name)[0], k ? 1 : -1]);
  const bearers = named("bearer"), ledges = named("bearer ledge"), ribs = named("T-track");
  for (const [x0, y0, z0, x1, y1, z1, way] of tubes) {
    const y = (y0 + y1) / 2, z = z0 + d.qcwTubeR;
    out.add("anodised", m.rod(x0, x1, d.qcwTubeR, 44).translate(0, y, z));
    // through bolts into the end of every bearer
    for (const b of bearers) for (const s of [-1, 1]) {
      const x = (b[0] + b[3]) / 2 + s * 13, set = (g) => (way < 0 ? m.toY(g.rotateZ(PI)) : m.toY(g)).translate(x, y + way * (d.qcwTubeR - 0.6), z);
      out.add("steel", set(m.rod(0, 1.6, 7.4, 20)));
      bolt(m, out, (g) => set(g.translate(1.4, 0, 0)), 5, 5, "bolt");
    }
    // blocks that clamp the tubes, under the feet of the machine
    for (const x of [d.railLeft, d.railRight]) {
      const W = d.qcwBlockW / 2, end = x < (x0 + x1) / 2 ? -1 : 1, top = d.lift, mid = z;
      const face = m.shapeOf([[-W, z0], [W, z0], [W, top - 13], [W - 6, top - 7], [28, top], [-28, top], [-W + 6, top - 7], [-W, top - 13]]);
      out.add("anodised", m.slabY(face, y - d.qcwBlockD / 2, y + d.qcwBlockD / 2, 0.9).translate(x, 0, 0));
      out.add("black", m.rod(x + end * W, x + end * (W + 4), d.qcwTubeR - 1, 40).translate(0, y, mid));
      for (const s of [-1, 1]) bolt(m, out, (g) => (way < 0 ? m.toY(g.rotateZ(PI)) : m.toY(g)).translate(x + s * 38, y + way * (d.qcwBlockD / 2 + d.standPlateT), z0 + 11), 5.5, 6);
    }
  }
  buildStand(m, out, d, tubes.map(([, y0, , , y1]) => (y0 + y1) / 2));
  // bearers: a hollow bar with waisted sides, a wide ledge that the boards rest on and the T-slot between two ribs
  bearers.forEach(([x0, y0, z0, x1, y1, z1], i) => {
    const x = (x0 + x1) / 2, W = (x1 - x0) / 2, [lx0, , l0, lx1, , l1] = ledges[i], L = (lx1 - lx0) / 2, [near] = ribs.filter((r) => Math.abs((r[0] + r[3]) / 2 - x) < 20 && r[3] > x);
    const outer = near[3] - x, inner = near[0] - x, high = near[5], a = near[1], b = near[4];
    const half = [[inner, high], [outer, high], [outer, l1], [L, l1], [L, l0], [W, l0 - 2], [W - 5, l0 - 12], [W - 5, z0 + 12], [W, z0 + 6], [W, z0]];
    const slot = [[-inner, high], [-inner, l1 - 2], [-10, l1 - 2], [-10, l1 - 9], [10, l1 - 9], [10, l1 - 2], [inner, l1 - 2]];
    const whole = m.shapeOf([...half, ...half.map(([p, q]) => [-p, q]).reverse(), ...slot.slice(1, -1)]);
    const over = m.shapeOf([...half.slice(0, 4), [L, l0], [-L, l0], ...half.slice(0, 4).map(([p, q]) => [-p, q]).reverse(), [-inner, l1 + 0.2], [inner, l1 + 0.2]]);
    out.add("profile", m.slabY(whole, y0, y1).translate(x, 0, 0), m.slabY(over, a, y0).translate(x, 0, 0), m.slabY(over, y1, b).translate(x, 0, 0));
    out.add("hole", m.slabY(m.rect(-9.9, l1 - 9, 9.9, l1 - 8.9), y0, y1).translate(x, 0, 0));
  });
  for (const { kind, box: [x0, y0, z0, x1, y1, z1] } of parts) if (kind === "board" || kind === "plywood") out.add(kind, m.block(x0, y0, z0, x1, y1, z1, kind === "board" ? 0.7 : 0.4));
  return out.into(group, "QCW frame");
}

// The fixed stand: a square leg between two plates at each end block, leaning outwards in X, and a brace between the
// front and back leg on each side. Depths `u` are below the top of the end blocks, `p` is outwards from the rail.
function buildStand(m, out, d, [front, back]) {
  const lean = (d.standFootOut - d.standBoltLowOut) / (d.standFloor - d.standBoltLow), at = (u) => d.standBoltLowOut + lean * (u - d.standBoltLow);
  const turn = Math.atan(lean), h = d.standLeg / 2, wide = h / Math.cos(turn), blockY = d.qcwBlockD / 2, plateY = blockY + d.standPlateT, W = d.qcwBlockW / 2;
  const hex = m.shapeOf(Array.from({ length: 6 }, (_, i) => [8 * Math.cos((i * PI) / 3), 8 * Math.sin((i * PI) / 3)])), sole = d.standFloor - 22, high = 50, tip = d.standPlateLow;
  for (const [x, s] of [[d.railLeft, -1], [d.railRight, 1]]) {
    const drawn = (points) => m.shapeOf(points.map(([p, u]) => [x + s * p, d.lift - u]));
    const leg = drawn([[at(high) - wide, high], [at(high) + wide, high], [at(sole) + wide, sole], [at(sole) - wide, sole]]);
    const foot = drawn([[at(sole) - wide - 1.5, sole], [at(sole) + wide + 1.5, sole], [at(sole) + wide + 3, d.standFloor - 7], [at(d.standFloor) + wide - 6, d.standFloor], [at(d.standFloor) - wide + 6, d.standFloor], [at(sole) - wide + 1, d.standFloor - 7]]);
    const plate = drawn([[-W, 14], [W, 14], [W, 46], [at(tip) + 20, tip - 8], [at(tip) + 12, tip], [at(tip) - 12, tip], [at(tip) - 20, tip - 8], [-W, 30]]);
    for (const [y, way] of [[front, -1], [back, 1]]) {
      out.add("anodised", m.slabY(leg, y - h, y + h, 1.2));
      out.add("rubber", m.slabY(foot, y - h - 1.5, y + h + 1.5, 1.5));
      for (const e of [-1, 1]) {
        const a = y + e * blockY, b = y + e * plateY, out1 = (g, p, u) => (e < 0 ? m.toY(g.rotateZ(PI)) : m.toY(g)).translate(x + s * p, b, d.lift - u);
        out.add("anodised", m.slabY(plate, Math.min(a, b), Math.max(a, b), 0.5));
        // two through bolts, with a spacer between plate and leg
        for (const [p, u] of [[at(d.standBoltHigh), d.standBoltHigh], [d.standBoltLowOut, d.standBoltLow]]) {
          out.add("steel", out1(m.turned([[h - plateY, 9], [1.6, 9], [1.6, 0]], 12), p, u));
          out.add("bolt", out1(m.slab(hex, 1.6, 7.5), p, u));
        }
      }
      // the screws that hold the brace, through the leg from outside
      for (const k of [-14, 14]) out.add("screw", (way < 0 ? m.toY(m.turned([[0, 5], [4, 5], [4, 0]], 12).rotateZ(PI)) : m.toY(m.turned([[0, 5], [4, 5], [4, 0]], 12))).translate(x + s * at(d.standBrace + k), y + way * h, d.lift - d.standBrace - k));
    }
    const b = d.standBraceW / 2;
    out.add("anodised", m.slabY(m.rect(-b, -b, b, b), front + h, back - h, 1).rotateY(s * -turn).translate(x + s * at(d.standBrace), 0, d.lift - d.standBrace));
  }
}
