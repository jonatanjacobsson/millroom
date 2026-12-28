// Shapes for the drawn models of the machine and its units: rotaryview.mjs, headview.mjs, gantryview.mjs, qcwview.mjs,
// consoleview.mjs. A model collects geometry by material, so that each material is one mesh.
import { preset } from "./look.mjs";

const { PI, cos, sin, max, min } = Math;

// ---- shapes. Everything is made along X: a drawing in (y, z) with its depth towards +X.
export function maker(T) {
  const facing = new T.Matrix4().makeBasis(new T.Vector3(0, 1, 0), new T.Vector3(0, 0, 1), new T.Vector3(1, 0, 0));
  const circle = (r, y = 0, z = 0) => new T.Path().absarc(y, z, r, 0, 2 * PI, true);
  const shapeOf = (points) => new T.Shape(points.map(([a, b]) => new T.Vector2(a, b)));
  const disc = (r) => new T.Shape().absarc(0, 0, r, 0, 2 * PI, false);
  const rect = (y0, z0, y1, z1) => shapeOf([[y0, z0], [y1, z0], [y1, z1], [y0, z1]]);
  const polygon = (r, n, turn = 0) => new T.Path(Array.from({ length: n }, (_, i) => new T.Vector2(r * cos(turn - (2 * PI * i) / n), r * sin(turn - (2 * PI * i) / n))));
  // depth from x0 to x1, with a small bevel inside those limits
  const slab = (shape, x0, x1, bevel = 0, curveSegments = 24) => {
    const g = new T.ExtrudeGeometry(shape, { depth: x1 - x0 - 2 * bevel, bevelEnabled: bevel > 0, bevelThickness: bevel, bevelSize: bevel, bevelOffset: -bevel, bevelSegments: 1, curveSegments });
    return g.translate(0, 0, x0 + bevel).applyMatrix4(facing);
  };
  // turned about X: [x, r] from left to right on the outside
  // Every stretch of the profile is a face of its own, so that its edges stay sharp.
  const turned = (points, segments = 64) => join(T, points.slice(1).map((p, i) =>
    new T.LatheGeometry([points[i], p].map(([x, r]) => new T.Vector2(max(r, 1e-4), x)), segments).rotateZ(-PI / 2)));
  const rod = (x0, x1, r, segments = 32) => turned([[x0, 0], [x0, r], [x1, r], [x1, 0]], segments);
  const tube = (points, r) => new T.TubeGeometry(new T.CatmullRomCurve3(points.map((p) => new T.Vector3(...p)), false, "centripetal"), points.length * 10, r, 10, false);
  // the same drawn in (x, z) with its depth towards +Y, and drawn in (x, y) standing on Z
  const flat = new T.Matrix4().makeBasis(new T.Vector3(1, 0, 0), new T.Vector3(0, 0, 1), new T.Vector3(0, 1, 0));
  const slabZ = (shape, z0, z1, bevel = 0, curveSegments = 12) =>
    new T.ExtrudeGeometry(shape, { depth: z1 - z0 - 2 * bevel, bevelEnabled: bevel > 0, bevelThickness: bevel, bevelSize: bevel, bevelOffset: -bevel, bevelSegments: 1, curveSegments }).translate(0, 0, z0 + bevel);
  const slabY = (shape, y0, y1, bevel, curveSegments) => slabZ(shape, y0, y1, bevel, curveSegments).applyMatrix4(flat);
  const block = (x0, y0, z0, x1, y1, z1, bevel = 0) => slabZ(rect(x0, y0, x1, y1), z0, z1, bevel);
  // what is made along X, along Y or Z instead
  const toY = (g) => g.rotateZ(PI / 2), toZ = (g) => g.rotateY(-PI / 2);
  // an opening with round ends, `long` between their middles, along the second axis of the drawing
  const slot = (a, b, r, long) => {
    const p = new T.Path(), h = long / 2;
    p.absarc(a, b + h, r, PI, 0, true); p.absarc(a, b - h, r, 0, -PI, true); p.closePath();
    return p;
  };
  return { circle, shapeOf, disc, rect, polygon, slab, slabY, slabZ, block, toY, toZ, slot, turned, rod, tube };
}

// Several geometries as one, without an index. Triangles are turned to face the way their normals do.
export function join(T, list) {
  const g = new T.BufferGeometry(), flat = list.map((q) => (q.index ? q.toNonIndexed() : q));
  for (const [k, n] of [["position", 3], ["normal", 3], ["uv", 2]]) {
    const out = new Float32Array(flat.reduce((sum, q) => sum + q.attributes[k].array.length, 0));
    let at = 0;
    for (const q of flat) { out.set(q.attributes[k].array, at); at += q.attributes[k].array.length; }
    g.setAttribute(k, new T.BufferAttribute(out, n));
  }
  const p = g.attributes.position.array, m = g.attributes.normal.array;
  for (let i = 0; i < p.length; i += 9) {
    const a = [p[i + 3] - p[i], p[i + 4] - p[i + 1], p[i + 5] - p[i + 2]], b = [p[i + 6] - p[i], p[i + 7] - p[i + 1], p[i + 8] - p[i + 2]];
    const c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    if (c[0] * (m[i] + m[i + 3] + m[i + 6]) + c[1] * (m[i + 1] + m[i + 4] + m[i + 7]) + c[2] * (m[i + 2] + m[i + 5] + m[i + 8]) >= 0) continue;
    for (const [k, n] of [["position", 3], ["normal", 3], ["uv", 2]]) {
      const q = g.attributes[k].array, t = (i / 3) * n;
      for (let e = n; e < 2 * n; e++) [q[t + e], q[t + e + n]] = [q[t + e + n], q[t + e]];
    }
  }
  for (const q of new Set([...list, ...flat])) q.dispose();
  return g;
}

// Geometries of one material become one mesh.
export function collector(T, materials) {
  const lots = new Map();
  return {
    add(kind, ...geometries) {
      if (!lots.has(kind)) lots.set(kind, []);
      lots.get(kind).push(...geometries);
    },
    into(group, name) {
      for (const [kind, list] of lots) {
        const mesh = new T.Mesh(join(T, list), surface(T, materials[kind]));
        mesh.name = name + " · " + kind;
        group.add(mesh);
      }
      return group;
    },
  };
}
// The same collector, with everything moved on its way in: a part drawn once and set in several places.
export const moved = (out, move) => ({ add: (kind, ...geometries) => out.add(kind, ...geometries.map(move)) });

// Ground and turned metal is lighter than polished: it does not mirror the dark room.
export const surface = (T, [how, color, more]) => {
  const metal = how === "steel" || how === "aluminium";
  return new T.MeshStandardMaterial({ ...preset(how, color), ...(metal ? { metalness: 0.55, roughness: how === "steel" ? 0.36 : 0.5 } : {}), side: T.DoubleSide, ...more });
};

// A socket head screw with its head towards `way` along X, its bearing face at x.
export function screw(m, out, x, y, z, r, h, way = 1, key = r * 0.55) {
  const head = m.disc(r), low = x + way * h * 0.45, high = x + way * h;
  head.holes.push(m.polygon(key, 6, 0.3));
  out.add("screw", m.slab(head, min(low, high), max(low, high), 0, 12).translate(0, y, z), m.rod(min(x, low), max(x, low), r, 24).translate(0, y, z));
}

// Rings of points [x, y, z], as many in each, joined into a smooth skin with a lid at both ends.
export function loft(T, rings) {
  const n = rings[0].length, position = rings.flat(2), index = [], g = new T.BufferGeometry();
  for (let k = 0; k + 1 < rings.length; k++) for (let i = 0; i < n; i++) {
    const a = k * n + i, b = k * n + ((i + 1) % n);
    index.push(a, b, b + n, a, b + n, a + n);
  }
  for (const [ring, way] of [[rings[0], -1], [rings.at(-1), 1]]) {
    const from = position.length / 3, mid = [0, 1, 2].map((k) => ring.reduce((sum, p) => sum + p[k], 0) / n);
    position.push(...ring.flat(), ...mid);
    for (let i = 0; i < n; i++) index.push(from + n, ...(way > 0 ? [from + i, from + ((i + 1) % n)] : [from + ((i + 1) % n), from + i]));
  }
  g.setAttribute("position", new T.Float32BufferAttribute(position, 3));
  g.setAttribute("uv", new T.Float32BufferAttribute(new Float32Array((position.length / 3) * 2), 2));
  g.setIndex(index);
  g.computeVertexNormals();
  return g;
}

// A ball screw along X from x0 to x1: a cylinder whose thread is a picture, since a cut one would take some hundred
// thousand triangles. Right-handed, `lead` mm forward for a turn, with `starts` threads side by side.
export function ballScrew(T, x0, x1, r, lead, starts) {
  const g = new T.CylinderGeometry(r, r, x1 - x0, 28, 1, true).rotateZ(-PI / 2).translate((x0 + x1) / 2, 0, 0), uv = g.attributes.uv, p = g.attributes.position;
  for (let i = 0; i < uv.count; i++) uv.setXY(i, uv.getX(i) * starts, (p.getX(i) / lead) * starts);
  return g;
}
export function threadMaterial(T) {
  const n = 64, color = new Uint8Array(n * n * 4), high = new Uint8Array(n * n * 4);
  for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) {
    const u = ((j - i + n) % n) / n, land = min(1, max(0, (Math.abs(u - 0.5) - 0.2) * 9)), k = 4 * (j * n + i);
    for (let c = 0; c < 3; c++) { color[k + c] = 96 + 130 * land + (u > 0.42 && u < 0.52 ? 45 : 0); high[k + c] = 255 * land; }
    color[k + 3] = high[k + 3] = 255;
  }
  const picture = (data, space) => {
    const t = new T.DataTexture(data, n, n);
    t.wrapS = t.wrapT = T.RepeatWrapping;
    t.magFilter = T.LinearFilter; t.minFilter = T.LinearMipmapLinearFilter;
    t.generateMipmaps = true; t.anisotropy = 4; t.colorSpace = space; t.needsUpdate = true;
    return t;
  };
  return ["steel", 0xd6dadc, { map: picture(color, T.SRGBColorSpace), bumpMap: picture(high, T.NoColorSpace), bumpScale: 1.5 }];
}

// A cylinder wall round X with round holes in it: `holes` are [x, angle, radius].
export function wall(T, x0, x1, R, holes) {
  const position = [], normal = [], uv = [], index = [];
  const vertex = (x, a) => {
    position.push(x, R * cos(a), R * sin(a)); normal.push(0, cos(a), sin(a)); uv.push(x, a);
    return position.length / 3 - 1;
  };
  const grid = (nu, nv, at) => {
    const from = position.length / 3;
    for (let i = 0; i <= nu; i++) for (let j = 0; j <= nv; j++) vertex(...at(i / nu, j / nv));
    for (let i = 0; i < nu; i++) for (let j = 0; j < nv; j++) {
      const a = from + i * (nv + 1) + j, b = a + nv + 1;
      index.push(a, b, b + 1, a, b + 1, a + 1);
    }
  };
  const order = [...holes].sort((p, q) => p[1] - q[1]);
  order.forEach(([hx, ha, r], i) => {
    const s = r * 1.25, half = s / R, next = order[(i + 1) % order.length], end = next[1] + (i + 1 === order.length ? 2 * PI : 0) - (next[2] * 1.25) / R;
    // the square round the hole, then the wall in front of, behind and after it
    grid(48, 3, (u, v) => {
      const a = 2 * PI * u, k = 1 / max(Math.abs(cos(a)), Math.abs(sin(a))), q = r + (s * k - r) * v;
      return [hx + q * cos(a), ha + (q * sin(a)) / R];
    });
    grid(1, 6, (u, v) => [x0 + (hx - s - x0) * u, ha - half + 2 * half * v]);
    grid(1, 6, (u, v) => [hx + s + (x1 - hx - s) * u, ha - half + 2 * half * v]);
    grid(1, 18, (u, v) => [x0 + (x1 - x0) * u, ha + half + (end - ha - half) * v]);
  });
  const g = new T.BufferGeometry();
  g.setAttribute("position", new T.Float32BufferAttribute(position, 3));
  g.setAttribute("normal", new T.Float32BufferAttribute(normal, 3));
  g.setAttribute("uv", new T.Float32BufferAttribute(uv, 2));
  g.setIndex(index);
  return g;
}

// Text on a canvas; without a page (tests) there is none.
export function print(T, width, height, draw) {
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = width; canvas.height = height;
  draw(canvas.getContext("2d"), width, height);
  const texture = new T.CanvasTexture(canvas);
  texture.colorSpace = T.SRGBColorSpace;
  texture.anisotropy = 4;
  return texture;
}
