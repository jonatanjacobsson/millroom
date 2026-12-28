// The Makita RT0700, our own drawing: every shape below is made here from numbers, none is taken from a CAD model.
// Heights and shapes follow the owner's photos (2026-12-22) with a rule in the picture; the width towards the cord and the
// parts that the photos hide were checked against other pictures. Origin at the underside of the collet nut, Z up, X to
// the side of the cord, Y away from the operator. Sizes: research/onefinity/machine-dimensions.json.
// The collision check uses the plain bodies of setupunit.mjs, never this. Illustrative, never authorizes machining.
import { join, moved, print, surface } from "./shapes.mjs";
import { both, box, cut, either, plate, skin } from "./soft.mjs";

const { PI, cos, sin, abs, min, max, sqrt } = Math, hypot = (a, b, c = 0) => sqrt(a * a + b * b + c * c); // Math.hypot is slow
const step = (a, b, v) => { const t = min(1, max(0, (v - a) / (b - a))); return t * t * (3 - 2 * t); };
const BRUSH = [8, 156]; // [x, z] of the brushes
const DIAL = { x: -20, z: 190.4, r: 13 }; // the red wheel lies flat, and half of it shows in its hollow
const SLOT = { from: -22, pitch: 5.6, n: 9, blind: 3 }; // the air slots, along X; the first ones on the lid are closed
const CORD = { x: 63, z: 157, tilt: 0.085 }; // where the cord guard leaves the boss
const SCREWS = [[-35.5, -29.5], [-35.5, 29.5], [46, -22], [46, 22]]; // the hollows for the four screws, in the slanted corners
const edgeOf = (px, pz, qx, qz) => { const l = hypot(qx - px, qz - pz), a = -(qz - pz) / l, b = (qx - px) / l; return (x, z) => (x - px) * a + (z - pz) * b; }; // above the line from p to q

// ---- the solids, as functions of a point
function solids(d) {
  const b = d.housingHalfY, L = d.housingLeft, H = d.routerTop, R = d.housingRight;
  // seen from above: the block with its slanted corners, the narrower shoulder to the cord, and the raised band round the grille
  const main = plate([[L, -22], [-30, -b + 1], [30, -b + 1], [38, -b + 5], [38, b - 5], [30, b - 1], [-30, b - 1], [L, 22]], 3.5);
  const shoulder = plate([[10, -b + 5.2], [39, -b + 5.2], [55, -14], [55, 14], [39, b - 5.2], [10, b - 5.2]], 3);
  const band = (x, y) => both(abs(y) - b, abs(x - 0.5) - 28, 1.6);
  const foot = (x, y) => either(either(main(x, y), band(x, y), 1.4), shoulder(x, y), 2);
  const front = edgeOf(L - 1, 180.5, -25, H - 1), back = edgeOf(28, H - 1, 38.5, 183), low = edgeOf(36, 184.5, 56, 175.5);
  const hull = (x, y, z) => {
    let v = both(main(x, y), z - H + 0.9, 8);
    v = both(v, front(x, z), 5);
    v = both(v, back(x, z), 3);
    v = either(v, both(both(band(x, y), z - H, 8.5), front(x, z) - 0.9, 4), 0.8);
    v = either(v, both(shoulder(x, y), low(x, z), 4), 1.6);
    return either(v, box(x - R + 8, y, z - CORD.z, 8, 13.6, 14.6, 5), 2.5);
  };
  // the lower edge of the plastic runs in steps: down round the switch, the brushes and the cord
  const edge = d.headTop + 11, brush = (x, z) => hypot(x - BRUSH[0], z - BRUSH[1]);
  const lower = (x, y, z) => {
    let v = edge - z - 5.5 * step(18, 44, x);
    v = min(v, both(d.headTop - 3 - z, abs(y) - 16.5 + 0.35 * max(0, z - 150), 1.5) + 40 * step(-30, -24, x));
    v = min(v, both(d.headTop - 8.5 - z, max(47.5 - x, abs(y) - 14.5), 1.5));
    return min(v, both(brush(x, z) - 12.2, 26 - abs(y)));
  };
  const housing = (x, y, z) => {
    const whole = hull(x, y, z);
    let v = both(whole, lower(x, y, z), 0.7);
    v = cut(v, both(brush(x, z) - 9.7, b - 6 - abs(y)), 0.6);
    if (x < -10) {
      // the hollow with the dial: a flat floor, slanted walls and a steep one behind
      const w = hypot((x - DIAL.x) / 1.02, y / 1.12);
      v = cut(v, both(both(w - DIAL.r - 0.4 - 0.55 * max(0, z - DIAL.z), DIAL.z - 2.6 - z), x - DIAL.x - 0.25 * (z - DIAL.z), 0.8), 1.3);
      // a brow over the switch
      v = cut(v, box(x - L + 4.3, y, z - 159, 6.2 - 0.2 * max(0, z - 160), 14.6 - 0.25 * max(0, z - 162), 11, 3), 1.4);
    }
    // air slots: two rows on the lid, and one over each edge
    if (z > 180) {
      const i = min(SLOT.n - 1, max(0, Math.round((x - SLOT.from) / SLOT.pitch))), q = abs(x - SLOT.from - SLOT.pitch * i);
      const row = (y0, y1) => hypot(q, max(0, y0 - abs(y), abs(y) - y1)) - 1.55;
      const over = hypot(q, max(0, 25.5 - abs(y), 189 - z)) - 1.55, blind = i < SLOT.blind;
      v = cut(v, both(row(3.4, 20), -whole - (blind ? 0.9 : 3.8)), 0.7);
      v = cut(v, both(over, -whole - 3.8), 0.7);
    }
    return v;
  };
  const head = (x, y, z) => {
    const t = min(1, max(0, (z - 122.5) / 20)), k = sin((t * PI) / 2), round = hypot(x, y) - d.bodyR;
    let v = both((round + 0.2) * (1 - k) + (foot(x, y) + 0.8) * k, z - edge - 6);
    v = cut(v, both(brush(x, z) - 10.6, b - 9 - abs(y)));
    v = cut(v, box(x - L, y, z - 158, 7, 17.6, 11.6, 1));
    for (const [cx, cy] of SCREWS) v = cut(v, both(hypot(x - cx * 1.05, y - cy * 1.05) - 1.6 - 0.34 * (z - 125.5), z - d.headTop - 0.5, 0.4), 1);
    return v;
  };
  return { hull, foot, housing, head, front, edge };
}

// The way of the outside at the heights z(x): points [x, y, z] all round, where `solid` is zero.
const round = (solid, z, n = 160) => Array.from({ length: n }, (_, i) => {
  const a = (2 * PI * i) / n;
  let lo = 0, hi = 90;
  for (let k = 0; k < 18; k++) { const r = (lo + hi) / 2; if (solid(r * cos(a), r * sin(a), z(r * cos(a))) < 0) lo = r; else hi = r; }
  return [lo * cos(a), lo * sin(a), z(lo * cos(a))];
});

const drawn = (T, name, geometry, material) => {
  const mesh = new T.Mesh(geometry, material);
  mesh.name = "router · " + name;
  mesh.userData.hasEdges = true; // soft shapes have no edges to draw
  return mesh;
};

export function buildRouter(T, m, out, d, materials) {
  const up = moved(out, m.toZ), S = solids(d), b = d.housingHalfY, L = d.housingLeft, low = d.bodyFrom;
  const hexagon = (across) => m.shapeOf(m.polygon(across / 2 / cos(PI / 6), 6).getPoints().slice(0, 6).reverse().map((p) => [p.x, p.y]));
  // ---- collet nut with turned ends, the collet in it, and the shaft with two flats for the wrench and the hole for the pin
  const nut = hexagon(d.nutAcross);
  nut.holes.push(m.circle(5.5));
  out.add("nut", m.slabZ(nut, 0.9, d.nutH - 1.4, 0.9));
  up.add("nut", m.turned([[1.4, 5.5], [0.4, 6], [0, 6.6], [0, 9.6], [0.95, 10.9]], 48), m.turned([[d.nutH - 1.5, 10.9], [d.nutH - 0.5, 9.9], [d.nutH, 9.4], [d.nutH, 7]], 48));
  up.add("steel", m.turned([[4, 3.05], [0.7, 3.05], [0.3, 3.4], [0.3, 5], [0.9, 5.45], [3, 5.45]], 40));
  for (let i = 0; i < 4; i++) out.add("hole", m.block(3, -0.3, 0.26, 5.35, 0.3, 1.2).rotateZ((i * PI) / 2 + PI / 4));
  up.add("steel", m.turned([[d.nutH - 1, 6.6], [16.4, 6.6], [16.4, 7.4], [17, d.colletR - 0.4], [17.4, d.colletR]], 40));
  const flats = m.shapeOf(Array.from({ length: 48 }, (_, i) => { const a = (2 * PI * i) / 48; return [d.colletR * cos(a), min(6.6, max(-6.6, d.colletR * sin(a)))]; }));
  out.add("steel", m.slabZ(flats, 17.4, 23, 0));
  up.add("steel", m.turned([[23, 6], [23, d.colletR], [d.colletTop + 3, d.colletR]], 40));
  for (const a of [0, PI / 2]) out.add("hole", m.rod(-d.colletR - 0.06, d.colletR + 0.06, 2.6, 24).translate(0, 0, 26).rotateZ(a + 0.5));
  // ---- the nose under the body: bearing cap with a groove, a rim, and three small lugs
  up.add("cast", m.turned([[d.colletTop + 1.6, d.colletR + 0.7], [d.colletTop + 1.6, 12.5], [d.colletTop + 2, 13], [d.colletTop + 2, 20.6], [d.colletTop + 3, 21.6], [low - 3, 22.4], [low - 2.4, 23], [low - 2.4, 28.4], [low - 1.4, 29.6], [low, 29.8], [low, d.bodyR - 0.8]], 80));
  up.add("hole", m.turned([[d.colletTop + 1.9, d.colletR + 0.1], [d.colletTop + 1.9, 10.6]], 40));
  for (const a of [0.35, 0.35 + (2 * PI) / 3, 0.35 + (4 * PI) / 3]) out.add("cast", m.block(20, -4, low - 3.2, 29.4, 4, low - 1, 0.6).rotateZ(a));
  // ---- the lever that locks the shaft: an arm on a pivot, a pin that points at the shaft, and a red button
  const arm = m.shapeOf([[23.6, -23], [36, -23], [36, -14], [32.6, -9.5], [26.4, -9.5], [22.6, -13]]); // [z, x]
  const lever = (g) => g.applyMatrix4(new T.Matrix4().makeBasis(new T.Vector3(0, 0, 1), new T.Vector3(1, 0, 0), new T.Vector3(0, 1, 0)));
  out.add("cast", lever(m.slabZ(arm, 13.5, 24, 1.2)));
  out.add("cast", m.toY(m.rod(12.6, 25, 3, 24)).translate(-17, 0, 33.4));
  up.add("red", m.turned([[-0.2, 0], [-0.2, 1.6], [-0.7, 2.2], [-0.7, 4.6], [0, 5.3], [3.6, 5.3], [4, 4.6]], 40).rotateY(PI / 2).translate(29, 18.8, 27));
  out.add("black", m.rod(-10.5, -d.colletR + 1, 2.2, 20).translate(0, 0, 0).applyMatrix4(new T.Matrix4().makeTranslation(-1.6, 0, 27)).rotateZ(-0.62));
  // ---- body: bright turned aluminium, with a groove under the head
  up.add("bright", m.turned([[low, d.bodyR - 0.8], [low + 0.8, d.bodyR], [119.4, d.bodyR]], 112), m.turned([[121, d.bodyR], [125, d.bodyR]], 112));
  up.add("bright", m.turned([[119.4, d.bodyR], [119.8, d.bodyR - 0.6], [120.6, d.bodyR - 0.6], [121, d.bodyR]], 112));
  // the rack for the fine adjustment of the base: dark gaps in a strip up the left side, between two fine lines
  const rack = (g) => g.rotateZ(PI);
  for (let z = low + 1.2; z < low + 62; z += 2.05) out.add("hole", rack(m.block(d.bodyR - 1, -2.3, z, d.bodyR + 0.07, 2.3, z + 0.95)));
  for (const y of [-2.7, 2.7]) out.add("seam", rack(m.block(d.bodyR - 1, y - 0.12, low + 0.8, d.bodyR - 0.04, y + 0.12, low + 63)));

  // ---- cast head and plastic housing
  const plastic = materials.teal, tone = new T.Color(plastic[1]);
  const look = (x, y, z) => {
    const under = -S.hull(x, y, z), dial = x < DIAL.x + 3 && z > DIAL.z - 4;
    if (under > 6.5 && !dial && !(x < -28 && z < 172)) return null;
    const k = 1 - (dial || (x < -30 && z < 176) ? 0.2 : 0.96) * step(0.9, 3.6, under);
    return [tone.r * k, tone.g * k, tone.b * k];
  };
  const housing = drawn(T, "housing", skin(T, S.housing, [L - 3.13, -b - 3.21, 138.87, d.housingRight + 3, b + 3, 203], 1.21, look, true), surface(T, [plastic[0], 0xffffff, { ...plastic[2], vertexColors: true }]));
  const head = drawn(T, "cast head", skin(T, S.head, [L - 3.17, -b - 3.11, 121.43, 58, b + 3, 169], 1.57, (x, y, z) => z < S.edge + 3 && hypot(x, y) > d.bodyR - 6), surface(T, materials.cast));
  // the screws in the corners: a round head up under the roof of the hollow, its cross to the outside
  for (const [cx, cy] of SCREWS) {
    const l = hypot(cx, cy), x = cx - (cx / l) * 5.4, y = cy - (cy / l) * 5.4, z = d.headTop + 0.6;
    up.add("screw", m.turned([[z - 4.2, 0], [z - 4.2, 2.2], [z - 3.5, 3.4], [z - 2.4, 4], [z, 4]], 28).translate(0, y, -x));
    for (const a of [0, PI / 2]) out.add("hole", m.block(-2.3, -0.45, z - 4.3, 2.3, 0.45, z - 3.6).rotateZ(a + 0.6).translate(x, y, 0));
  }
  // the joint between lid and housing: level round the block, then down along the shoulder to the middle of the cord
  const way = (x) => 176.5 - 2.5 * step(28, 38, x) - 13 * step(37, 57, x) - 2 * step(-30, -42, x);
  const joint = round(S.hull, way), line = [];
  joint.forEach(([x, y, z], i) => { const [u, v, w] = joint[(i + 1) % joint.length], k = 1 + 0.22 / hypot(x, y), h = 0.55; line.push(x * k, y * k, z, u * k, v * k, w, u * k, v * k, w + h, x * k, y * k, z, u * k, v * k, w + h, x * k, y * k, z + h); });
  const seam = new T.BufferGeometry();
  seam.setAttribute("position", new T.Float32BufferAttribute(line, 3));
  seam.computeVertexNormals();

  // ---- speed dial: lies flat in its hollow; ribs on its slanted rim, the figures inside them
  const dial = new T.Group();
  dial.name = "router · dial";
  dial.position.set(DIAL.x, 0, DIAL.z);
  const face = print(T, 512, 512, (c, w) => {
    c.fillStyle = "#b3231f"; c.fillRect(0, 0, w, w); c.translate(w / 2, w / 2);
    c.fillStyle = "#f3e9e4"; c.font = "bold 118px Arial, sans-serif"; c.textAlign = "center"; c.textBaseline = "middle";
    for (let i = 0; i < 6; i++) { c.save(); c.rotate((2.5 - i) * 1.05); c.translate(-196, 0); c.rotate(PI / 2); c.fillText(String(i + 1), 0, 0); c.restore(); }
  });
  const r = DIAL.r - 0.5, red = surface(T, materials.red), top = drawn(T, "dial face", new T.CircleGeometry(r - 2.8, 40), surface(T, [materials.red[0], face ? 0xffffff : materials.red[1], { ...materials.red[2], map: face }]));
  top.position.z = 0.02;
  // [r, z] of the slanted ring outside the figures, with ribs that keep the height of the middle
  const ribs = [m.toZ(m.turned([[-4, r], [-2.6, r], [-2.2, r - 0.4], [0, r - 2.8]], 60))], rib = m.shapeOf([[r - 3, -0.3], [r - 0.7, -1.7], [r + 0.1, -2.4], [r + 0.1, -4], [r - 3, -4]]);
  for (let i = 0; i < 28; i++) ribs.push(m.slabY(rib, -0.45, 0.45, 0.2).rotateZ((2 * PI * i) / 28));
  dial.add(top, drawn(T, "dial rim", join(T, ribs), red));

  // ---- switch on the left end: a black frame with a rocker that is pressed in at O
  const sz = 157;
  out.add("black", m.slab(m.rect(-13, sz - 7.5, 13, sz + 7.5), L - 0.4, L + 6, 0.7));
  out.add("hole", m.slab(m.rect(-11.2, sz - 5.8, 11.2, sz + 5.8), L - 0.46, L));
  for (const s of [-1, 1]) out.add("switch", m.slab(m.rect(-10.6, sz - 5.3, 0, sz + 5.3), -1.8, 1, 0.4).rotateZ(-0.05).translate(L - 0.2, 0, 0).applyMatrix4(new T.Matrix4().makeScale(1, s, 1)));

  // ---- brush caps in front and behind: a rim, a face set back in it, and the slot for a screwdriver
  for (const s of [-1, 1]) {
    const cap = (g) => (s < 0 ? g.rotateZ(-PI / 2) : g.rotateZ(PI / 2)).translate(BRUSH[0], 0, BRUSH[1]);
    out.add("black", cap(m.turned([[b - 5, 9.5], [b - 1.2, 9.3], [b - 0.7, 8.7], [b - 0.7, 7.6], [b - 1.9, 7.1], [b - 1.9, 6.4], [b - 1.3, 6.1], [b - 1.3, 0]], 48)));
    out.add("hole", cap(m.block(b - 2.2, -5.2, -0.85, b - 1.24, 5.2, 0.85).rotateX(0.85)));
  }

  // ---- cord: a guard that grows thinner to a rim at its end, then the loop under it back to the bracket on the carriage
  const X = CORD.x, guard = (g) => g.translate(-X, 0, 0).rotateY(CORD.tilt).translate(X, 0, CORD.z);
  out.add("rubber", guard(m.turned([[X - 6, 9.4], [X + 0.8, 9.4], [X + 1.2, 8.7], [X + 60, 6.9], [X + 61, 7], [X + 62, 8.2], [X + 65.4, 8.2], [X + 66.2, 7.4], [X + 66.2, 4.6], [X + 64, 4]], 40)));
  const z = CORD.z - 66 * CORD.tilt;
  out.add("rubber", m.tube([[X + 58, 0, z + 0.6], [X + 68, 0, z - 0.5], [X + 78, 3, z - 7], [X + 84, 14, z - 26], [X + 84, 32, z - 42], [X + 82, 50, z - 42], [X + 81, 62, d.headTop - 22]], d.cordR));
  return [housing, head, dial, drawn(T, "joint", seam, surface(T, materials.seam)), ...marks(T, m, d, materials)];
}

// A pen of a given breadth along [x, y] points, as flat pieces with mitred corners; the letters are raised from them.
function stroke(points, w) {
  const h = w / 2, left = [], right = [], n = points.length, turn = (i) => { const [a, b] = [points[max(0, i)], points[min(n - 1, i + 1)]], l = hypot(b[0] - a[0], b[1] - a[1]); return [-(b[1] - a[1]) / l, (b[0] - a[0]) / l]; };
  points.forEach(([x, y], i) => {
    const p = turn(max(0, i - 1)), q = turn(min(n - 2, i)), k = h / max(0.45, (1 + p[0] * q[0] + p[1] * q[1]) / 2), u = [(p[0] + q[0]) / 2 * k, (p[1] + q[1]) / 2 * k];
    left.push([x + u[0], y + u[1]]); right.push([x - u[0], y - u[1]]);
  });
  return [...right, ...left.reverse()];
}

// ---- raised letters, and print: the marks of the switch, the scales and the small texts
function marks(T, m, d, materials) {
  const sheet = (name, w, h, draw, across, down, material = ["plastic", 0xffffff]) => {
    const texture = print(T, w, h, draw), mesh = drawn(T, name, new T.PlaneGeometry(across, down), surface(T, [material[0], material[1], { roughness: 0.75, ...material[2], map: texture, transparent: true, alphaTest: 0.05 }]));
    mesh.visible = !!texture;
    return mesh;
  };
  const b = d.housingHalfY, W = 1.7;
  // the name: broad, leaning strokes, 6 mm high, the bar of the first letter reaching out to the left
  const bowl = (x) => [[x, 5.9], [x - 3.4, 5.9], [x - 4.5, 4.9], [x - 4.5, 1.6], [x - 3.6, 0.6], [x - 2, 0.6], [x, 2.3]];
  const pens = [
    [[-2.6, 6.3], [2, 6.3], [2.6, 5.7], [2.6, 0]], [[2.6, 4.2], [4.2, 5.9], [6, 5.9], [6.7, 5.2], [6.7, 0]], [[6.7, 4.2], [8.3, 5.9], [10.1, 5.9], [10.8, 5.2], [10.8, 0]],
    bowl(17), [[17, 6.6], [17, 0]],
    [[19.8, 8.6], [19.8, 0]], [[24.2, 6.4], [20.4, 3], [24.7, 0]],
    [[27, 6.4], [27, 0]], [[27, 8.9], [27, 7.5]],
    [[30.2, 8.3], [30.2, 1.2], [30.9, 0.6], [32.8, 0.6]], [[28.5, 5.9], [32.8, 5.9]],
    bowl(38.2), [[38.2, 6.6], [38.2, 1.2], [38.9, 0.6], [41.4, 0.6]],
  ];
  const lean = ([x, y]) => [(x + 0.2 * y) * 1.04 - 15.6, y * 1.06 + 177.4], letters = pens.map((p, i) => m.slabY(m.shapeOf(stroke(p, W).map(lean)), -b - 0.75 - (i % 2) * 0.012, -b + 0.8, 0.18));
  const name = drawn(T, "name", join(T, letters), surface(T, materials.print));
  const mould = (label, lines, x, z, across, down) => { // a text raised in the plastic: light above, dark below
    const o = sheet(label, 512, Math.round((512 * down) / across), (c, w, h) => {
      const size = h / lines.length; c.font = "bold " + size * 0.82 + "px Arial, sans-serif"; c.textAlign = "center"; c.textBaseline = "middle";
      for (const [shift, tone] of [[-0.03, "#4f9aa9"], [0.03, "#0c3a45"]]) { c.fillStyle = tone; lines.forEach((t, i) => c.fillText(t, w / 2, size * (i + 0.5 + shift), w)); }
    }, across, down);
    o.rotation.x = PI / 2;
    o.position.set(x, -b - 0.1, z);
    return o;
  };
  const made = mould("material", [">PA6-", "GF30<"], 23, 166.5, 8, 5.6), registered = mould("registered", ["\u00ae"], 24.6, 186.4, 3, 3);
  const mark = sheet("switch marks", 256, 128, (c) => {
    c.strokeStyle = "#eef0ee"; c.lineWidth = 11;
    c.beginPath(); c.arc(66, 64, 23, 0, 7); c.stroke(); c.beginPath(); c.moveTo(186, 36); c.lineTo(186, 92); c.stroke();
  }, 21, 10.5);
  mark.quaternion.setFromRotationMatrix(new T.Matrix4().makeBasis(new T.Vector3(0, -1, 0), new T.Vector3(0, 0, 1), new T.Vector3(-1, 0, 0)));
  mark.position.set(d.housingLeft - 2.6, 0, 157);
  // the scales of the depth on both sides of the rack: millimetres towards the operator, inches behind
  const turn = new T.Group(), tall = 32, z0 = d.bodyFrom, wide = 0.62; // mm of height, and radians of a strip
  const strip = (label, middle, draw) => {
    const band = print(T, 640, 1024, (c, w, h) => { c.strokeStyle = c.fillStyle = "#2a2f31"; c.lineWidth = 5; c.font = "62px Arial, sans-serif"; c.textBaseline = "middle"; draw(c, w, (mm) => h - (mm * h) / tall); });
    const o = drawn(T, label, new T.CylinderGeometry(d.bodyR + 0.06, d.bodyR + 0.06, tall, 20, 1, true, -wide / 2, wide).rotateX(PI / 2), surface(T, ["aluminium", 0xffffff, { map: band, transparent: true, alphaTest: 0.05 }]));
    o.visible = !!band;
    // the middle of the strip starts at -Y; `middle` is counted from there towards -X
    o.rotation.z = -middle;
    o.position.z = z0 + tall / 2;
    turn.add(o);
  };
  const line = (c, x, y, l) => { c.beginPath(); c.moveTo(x, y); c.lineTo(x + l, y); c.stroke(); };
  strip("scale mm", PI / 2 - 0.44, (c, w, at) => {
    for (let i = 0; i <= 25; i++) { const y = at(1.6 + i); line(c, 70, y, i % 10 === 0 ? 250 : i % 5 === 0 ? 210 : 130); if (i % 10 === 0) c.fillText(String(i), 340, y); }
    c.fillText("mm", 440, at(3.4));
  });
  strip("scale inch", PI / 2 + 0.44, (c, w, at) => {
    for (let i = 0; i <= 16; i++) { const y = at(1.6 + i * 1.5875), l = i % 8 === 0 ? 250 : i % 4 === 0 ? 210 : 130; line(c, w - 70 - l, y, l); }
    c.textAlign = "right";
    ["0", "1/2", "1"].forEach((t, i) => c.fillText(t, w - 340, at(1.6 + i * 12.7)));
  });
  turn.name = "router · scales";
  // the text on the cord guard
  const pvc = sheet("cord text", 256, 64, (c, w, h) => { c.fillStyle = "#4b5154"; c.font = "bold 50px Arial, sans-serif"; c.textAlign = "center"; c.textBaseline = "middle"; c.fillText(">PVC<", w / 2, h / 2); }, 10, 2.5);
  pvc.rotation.x = PI / 2; pvc.rotation.y = 0; pvc.rotateZ(-CORD.tilt);
  pvc.position.set(CORD.x + 28, -8.15, CORD.z - 28 * CORD.tilt + 1.2);
  return [name, made, registered, mark, turn, pvc];
}
