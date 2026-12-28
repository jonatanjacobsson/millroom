// The QCW frame with its boards, drawn after the manual and the owner's photos. Where every part lies comes from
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
      for (const s of [-1, 1]) bolt(m, out, (g) => (way < 0 ? m.toY(g.rotateZ(PI)) : m.toY(g)).translate(x + s * 38, y + way * d.qcwBlockD / 2, z0 + 11), 5.5, 6);
    }
  }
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
