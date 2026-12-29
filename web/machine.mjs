import * as T from "./vendor/three.module.js";
import { OrbitControls } from "./vendor/OrbitControls.js";
import { bed, placement, pointAt } from "./placement.mjs";
import { segments, rotaryPath } from "./toolpath.mjs";
import { scanCollisions, machineObstacles } from "./collide.mjs";
import { rotaryPlayback } from "./rotary.mjs";
import { meshAt } from "./stock.mjs";
import { createLook, nearPlane, shadowPace, preset, setClassic, woodMaterial, creasedGeometry, edgeLines, featureEdges, stairSteps, linesFrom, geometryEdges } from "./look.mjs";
import { exactSolid } from "./exact.mjs";
import { createCutting } from "./cutting.mjs";
import { packProgram } from "./finish.mjs";
import { silhouette, linkSilhouette, setEdgesVisible } from "./edges.mjs";
import { buildRotaryUnit, squareBar } from "./rotaryview.mjs";
import { baseGeometry, geometryFor } from "./setupgeo.mjs";
import { buildHead, buildFrame } from "./setupview.mjs";
import { buildMachine } from "./machineview.mjs";
import { BOX, SUNK, boardOrigin, buildScrew, buildTable, sunkOrigin } from "./frameunit.mjs";
import { NOTICE as ROTARY_NOTICE, TO_MEASURE as ROTARY_MEASURE, dims as rotaryDims } from "./rotaryunit.mjs";
import { describeTool, knownMm } from "./tool.mjs";
import { addDescribedParts, clearToolGroup } from "./toolview.mjs";
import {
  advanceTiming,
  clockAt,
  lineEnd,
  planTiming,
  timingLabel,
} from "./timing.mjs";
import { host, LAYERS } from "./viewhost.mjs";
const emit = (name, value) => host.emit(name, value);
const status = (text) => emit("status", text);
const shown = { ...LAYERS, ...host.layers };
let rate = 1;
function setLayers(values) {
  Object.assign(shown, values);
  emit("layers", { ...shown });
}
const scene = new T.Scene(),
  camera = new T.PerspectiveCamera(38, 1, 0.5, 12000);
camera.up.set(0, 0, 1);
scene.background = new T.Color(0x060d10);
const renderer = new T.WebGLRenderer({
  canvas: host.canvas,
  antialias: true,
  stencil: true,
  preserveDrawingBuffer: true,
});
// ?look=classic shows the earlier flat look for comparison and for very slow devices.
const CLASSIC = /[?&]look=classic/.test(location.search);
setClassic(CLASSIC);
// Part edges: dark wood, so that they help the shape and do not cover it, constant on screen. Machine and
// fixtures use thinner, fainter ones.
const EDGE = { color: 0x4a2f14, opacity: 0.6, width: 1.2 };
let creaseWorker = null, creaseJobs = new Map(), creaseId = 0;
const look = createLook({ renderer, scene, groundZ: bed.z + 0.1, classic: CLASSIC });
renderer.setPixelRatio(look.quality.pixelRatio);
const controls = new OrbitControls(camera, renderer.domElement);
if (!CLASSIC) scene.add(new T.HemisphereLight(0xdfe9ee, 0x4b5a60, 0.3));
const base = new T.Group(),
  y = new T.Group(),
  x = new T.Group(),
  z = new T.Group(),
  reference = new T.Group(),
  work = new T.Group();
const rotaryFixed = new T.Group();
let rotaryInfo = null,
  turnUnit = null;
// The job in the machine. A bar in the box lies along Y with its chuck at the back; the job itself has it along X.
const seat = new T.Group();
seat.add(work, rotaryFixed);
let sunk = false;
const SUNK_CABLE_Z = 8 - BOX.axis.z; // over the ears of the box
scene.add(base, reference, seat);
base.add(y);
y.add(x);
x.add(z);
reference.visible = false;
// Colour to material kind: steel and aluminium read as metal, painted parts as satin paint.
const KIND = { 0xb8c9cd: "steel", 0xc5cfd0: "aluminium", 0x9aa3a8: "steel", 0x546776: "paint", 0x25363d: "paint", 0x008896: "plastic", 0x1e292f: "paint", 0x15191b: "rubber" };
function part(parent, geometry, color, a, b, c) {
  const m = new T.Mesh(
    geometry,
    new T.MeshStandardMaterial({
      ...preset(KIND[color] || "paint", color),
      side: T.DoubleSide,
    }),
  );
  m.receiveShadow = true;
  m.position.set(a, b, c);
  parent.add(m);
  return m;
}
const box = (p, w, d, h, color, ...pos) =>
  part(p, new T.BoxGeometry(w, d, h), color, ...pos);
function cyl(p, r, h, color, a, b, c) {
  const m = part(p, new T.CylinderGeometry(r, r, h, 56), color, a, b, c);
  m.rotation.x = Math.PI / 2;
  return m;
}
function reachOf(raw, desc) {
  return knownMm(raw?.stickout) ?? (desc?.height || knownMm(raw?.flute) || 0);
}
function addSpinCue(group, desc, teeth) {
  const flute = desc.parts.find((part) => part.name === "cutter");
  if (!flute) return;
  const count =
    Number.isInteger(teeth) && teeth >= 2 && teeth <= 8 ? teeth : 2;
  // Thin cutting edges winding up the real outline, so a small ball nose looks small.
  const height = flute.z1 - flute.z0, outline = flute.profile || [[flute.radius, 0], [flute.radius, height]];
  const radiusAt = (h) => {
    const k = Math.max(1, outline.findIndex((p) => p[1] >= h - 1e-9)), [r0, h0] = outline[k - 1], [r1, h1] = outline[k];
    return h1 > h0 ? r0 + ((r1 - r0) * (h - h0)) / (h1 - h0) : r1;
  };
  const lead = Math.PI * 2 * flute.radius * 1.75; // about 30 degrees of helix at the widest part
  for (let i = 0; i < count; i++) {
    const points = Array.from({ length: 41 }, (_, k) => {
      const h = height * (0.004 + 0.976 * (k / 40)), r = radiusAt(h), a = (i * Math.PI * 2) / count + (h / lead) * Math.PI * 2;
      return new T.Vector3(Math.cos(a) * r, Math.sin(a) * r, flute.z0 + h);
    });
    const edge = new T.Mesh(
      new T.TubeGeometry(new T.CatmullRomCurve3(points), 60, Math.max(0.05, radiusAt(height * 0.1) * 0.13), 6),
      new T.MeshStandardMaterial({ color: i === 0 ? 0xf4f0d8 : 0x3d270c, roughness: 0.45, metalness: 0.2 }),
    );
    edge.userData.part = "spin cue";
    group.add(edge);
  }
}
function mountCutter(raw, diameter) {
  const drawn = { ...raw };
  if (knownMm(diameter)) drawn.diameter = diameter;
  toolDesc = describeTool(drawn);
  toolReach = reachOf(raw, toolDesc);
  shownDiameter = knownMm(drawn.diameter);
  clearToolGroup(cutter);
  addDescribedParts(cutter, toolDesc);
  addSpinCue(cutter, toolDesc, raw?.teeth);
  // The head origin is the collet-nut underside; the cutter tip hangs one stickout below it.
  seatCutter();
}
// In the views without the machine the cutter stands alone at its place on the path.
function seatCutter() {
  const alone = !base.visible;
  (alone ? marker : unit).add(cutter);
  cutter.position.z = alone ? 0 : -toolReach;
}
// A program can change cutter: the one that makes this move is drawn.
function syncCutter(diameter, number) {
  if (!tool) return;
  const raw = tools[number] ?? tool;
  if (shownTool === raw && shownDiameter === knownMm(diameter) && cutter.children.length) return;
  shownTool = raw;
  mountCutter(raw, diameter);
}
// Faint thin edges on machine and fixture parts so the part itself stands out.
const MACHINE_EDGE = { color: 0x081014, opacity: 0.5, width: 1 };
function machineEdges(mesh) {
  if (CLASSIC || mesh.userData.hasEdges) return;
  mesh.userData.hasEdges = true;
  const g = mesh.geometry, pos = g.attributes.position.array;
  const idx = g.index ? g.index.array : Uint32Array.from({ length: pos.length / 3 }, (_, i) => i);
  if (idx.length / 3 < 6000) mesh.add(edgeLines(pos, idx, { angle: 40, ...MACHINE_EDGE, maxRatio: 0.15 }));
  else edgesAsync(pos, idx, 40, 0.15).then((lines) => { if (lines.length) { mesh.add(linesFrom(lines, MACHINE_EDGE)); look.touch(); render(); } }).catch(() => {});
}
function machineEdgesOf(root) {
  root.traverse((o) => { if (o.isMesh && !o.userData.edges && o.name !== "silhouette") machineEdges(o); });
}
async function model(name, groups) {
  const [meta, data] = await Promise.all([
    fetch("/" + name + ".json").then((r) => r.json()),
    fetch("/" + name + ".bin").then((r) => r.arrayBuffer()),
  ]);
  let offset = 0;
  for (const [g, col, n, f] of meta) {
    const geo = new T.BufferGeometry();
    geo.setAttribute(
      "position",
      new T.BufferAttribute(new Float32Array(data, offset, n * 3), 3),
    );
    offset += n * 12;
    geo.setIndex(
      new T.BufferAttribute(new Uint32Array(data, offset, f * 3), 1),
    );
    offset += f * 12;
    geo.computeVertexNormals();
    const built = part(
      groups[g],
      geo,
      { body: 0x546776, steel: 0xb8c9cd, dark: 0x25363d }[col],
      0,
      0,
      0,
    );
    if (g !== "z") machineEdges(built);
  }
}
// Where the cutter stands in the drawing of the machine; the groups are moved from there.
const HOME = [586.75, 447.05];
// The drawn machine. The collision check never uses it: that has its plain bodies in `bodies`, which are not shown.
// ?look=classic shows the earlier model instead, whose Z block is replaced by setup-geometry.json.
const drawing = CLASSIC ? null : buildMachine(T, HOME);
const bodies = new T.Group();
bodies.visible = CLASSIC;
base.add(bodies);
let railBodies = null;
const loadRailBodies = () => railBodies ??= model("elite", { base: bodies, x: CLASSIC ? x : new T.Group(), y: CLASSIC ? y : new T.Group(), z: new T.Group() }).catch((error) => { railBodies = null; throw error; });
if (CLASSIC) await loadRailBodies();
const unit = new T.Group();
unit.position.set(...HOME, 0);
z.add(unit);
unit.add(drawing ? drawing.head : buildHead(T, baseGeometry).group);
const casts = (o) => o.traverse((m) => { if (m.isMesh) { m.castShadow = true; m.receiveShadow = true; } });
casts(unit);
machineEdgesOf(unit);
// Plate, rods, screw, side plates and motor follow X and Y (child of x) and never Z.
const zFrame = new T.Group();
zFrame.position.set(...HOME, bed.z);
x.add(zFrame);
if (drawing) {
  base.add(drawing.fixed);
  y.add(drawing.gantry);
  x.add(drawing.carriage);
  zFrame.add(drawing.slider);
  for (const group of [drawing.fixed, drawing.gantry, drawing.carriage, drawing.slider]) {
    group.traverse((m) => { if (m.isMesh) m.receiveShadow = true; });
    machineEdgesOf(group);
  }
}
let frameGeo = baseGeometry;
function setFrame(geo) {
  frameGeo = geo;
  if (drawing) return drawing.setPlate(geo.plate.height);
  for (const child of [...zFrame.children]) {
    child.traverse((o) => { o.geometry?.dispose(); o.material?.dispose(); });
    zFrame.remove(child);
  }
  zFrame.add(buildFrame(T, geo).group);
  zFrame.traverse((m) => { if (m.isMesh) m.receiveShadow = true; }); // too tall to cast into a fitted shadow camera
  machineEdgesOf(zFrame);
}
setFrame(baseGeometry);
const cutter = new T.Group();
unit.add(cutter);
const origin = new T.Vector3();
// A point of the job in the scene, and as the machine shows it.
const inScene = (p) => new T.Vector3(p[0], p[1], p[2]).applyQuaternion(seat.quaternion).add(origin);
const onMachine = ([a, b, c]) => (sunk ? [b, -a, c] : [a, b, c]);
let table = [], tableSunk = null;
// False when the machine is not said to stand on the QCW frame (rust/crates/model/src/machine.rs, drawing).
const framed = baseGeometry.frame !== false;
// The QCW frame under the machine, or a plain table. With the rotary unit in its box the bay to the right is open.
function setTable(sunk) {
  if (sunk === tableSunk) return;
  tableSunk = sunk;
  for (const old of table) {
    old.traverse((o) => { o.geometry?.dispose(); o.material?.dispose(); });
    old.removeFromParent();
  }
  table = [buildTable(T, sunk, framed)];
  bodies.add(table[0]);
  if (drawing) base.add(table[1] = drawing.frame(sunk, framed));
  const shownTable = table.at(-1);
  shownTable.traverse((m) => { if (m.isMesh) m.receiveShadow = true; });
  machineEdgesOf(shownTable);
  grid.visible = !sunk;
}
const gridPoints = [];
for (let i = 0; i <= 48; i += 2) {
  const a = bed.cx - bed.width / 2 + i * 25.4;
  gridPoints.push(
    a,
    bed.cy - bed.depth / 2,
    28.25,
    a,
    bed.cy + bed.depth / 2,
    28.25,
  );
  if (i <= 32) {
    const b = bed.cy - bed.depth / 2 + i * 25.4;
    gridPoints.push(
      bed.cx - bed.width / 2,
      b,
      28.25,
      bed.cx + bed.width / 2,
      b,
      28.25,
    );
  }
}
const gridGeo = new T.BufferGeometry();
gridGeo.setAttribute("position", new T.Float32BufferAttribute(gridPoints, 3));
const grid = new T.LineSegments(
    gridGeo,
    new T.LineBasicMaterial({
      color: 0x967f57,
      transparent: true,
      opacity: 0.5,
    }),
  );
base.add(grid);
for (const sign of [-1, 1]) {
  box(
    base,
    bed.width,
    3,
    1,
    0x12665c,
    bed.cx,
    bed.cy + (sign * bed.depth) / 2,
    28.5,
  );
  box(
    base,
    3,
    bed.depth,
    1,
    0x12665c,
    bed.cx + (sign * bed.width) / 2,
    bed.cy,
    28.5,
  );
}
setTable(false);
const marker = new T.Object3D();
scene.add(marker);
const traces = [],
  fixtures = [];
let stock,
  remainingMesh = null,
  stockSim = null,
  stockToken = 0,
  shownCheckpoint = -1,
  liveJob = null,
  cadRequest = null,
  mode = "overview",
  center = new T.Vector3(),
  span = 100,
  jobSize = new T.Vector3();

const front = new T.Vector3(0, 1, 0);
function rod(obj, a, b, width) {
  const vec = b.clone().sub(a);
  const rotation = new T.Quaternion().setFromUnitVectors(
    front,
    vec.clone().normalize(),
  );
  obj.compose(
    a.clone().lerp(b, 0.5),
    rotation,
    new T.Vector3(width, vec.length(), width),
  );
}
// The path just cut glows: red at the cutter, then orange and yellow, green once it has cooled.
const HOT_S = 45, HOT_MAX = 1600;
const HOT = [[0, 0xff1a1a], [0.18, 0xff4d00], [0.42, 0xff9500], [0.7, 0xffe000], [1, 0x1fd655]].map(([at, c]) => [at, new T.Color(c)]);
let hot = null;
function hotColor(u, out) {
  const k = Math.max(1, HOT.findIndex((q) => q[0] >= u)), [a, ca] = HOT[k - 1], [b, cb] = HOT[k];
  return out.copy(ca).lerp(cb, Math.min(1, Math.max(0, (u - a) / (b - a))));
}
function heat(i, point) {
  if (!hot) {
    hot = new T.InstancedMesh(new T.CylinderGeometry(1, 1, 1, 8), new T.MeshBasicMaterial({ transparent: true, depthTest: false, depthWrite: false, toneMapped: false }), HOT_MAX);
    hot.renderOrder = 7;
    hot.frustumCulled = false;
    hot.name = "hot path";
    hot.userData.path = hot.userData.noEdges = true;
  }
  if (hot.parent !== work) work.add(hot);
  hot.visible = !rotary && t > 0 && shown.showPath;
  hot.count = 0;
  if (!hot.visible) return;
  // Bold only at the cutter: about 3 pixels across at red, down to an ordinary line at yellow.
  const pixel = (2 * camera.position.distanceTo(marker.position) * Math.tan((camera.fov * Math.PI) / 360)) / (renderer.domElement.clientHeight || 600);
  const thin = traces[0]?.offsets ? 0.5 * pixel : (traces[0]?.width ?? 0.5 * pixel), bold = Math.max(1.6 * pixel, 1.35 * thin);
  const width = (u) => thin + (bold - thin) * Math.min(1, Math.max(0, (0.62 - u) / 0.52)) ** 1.5;
  const matrix = new T.Matrix4(), color = new T.Color(), a = new T.Vector3(), b = new T.Vector3();
  for (let k = i, age = 0; k >= 0 && age < HOT_S && hot.count < HOT_MAX; k--) {
    const m = moves[k], to = k === i ? point : m.to;
    a.set(...m.from);
    b.set(...to);
    const length = a.distanceTo(b);
    if (length > 1e-6 && !m.rapid) {
      // long moves are split so that the colour can change along them
      const seconds = (length / (m.feed > 0 ? m.feed : 1000)) * 60, parts = Math.min(24, Math.max(1, Math.ceil(seconds / 1.5)));
      for (let q = parts; q > 0 && age < HOT_S && hot.count < HOT_MAX; q--) {
        const from = a.clone().lerp(b, (q - 1) / parts), end = a.clone().lerp(b, q / parts);
        const u = (age + seconds / parts / 2) / HOT_S;
        rod(matrix, from, end, width(u));
        hot.setMatrixAt(hot.count, matrix);
        hot.setColorAt(hot.count++, hotColor(u, color));
        age += seconds / parts;
      }
    } else if (m.rapid) age += length / 130;
  }
  hot.instanceMatrix.needsUpdate = true;
  if (hot.instanceColor) hot.instanceColor.needsUpdate = true;
}
let rotary = false;
// One colour for each cutter of the program, in the order they come. Away from orange, green and red, which say
// fast moves, what is done and what is wrong.
export const CUTTER_COLORS = [0x3f7dff, 0xd65cff, 0x18c7d6, 0xffd23f, 0xff7eb6, 0x9aa8ff];
export const cutterColor = (numbers, n) => CUTTER_COLORS[Math.max(0, numbers.indexOf(n)) % CUTTER_COLORS.length];
const cutterNumbers = () => [...new Set(moves.map((m) => m.tool))].filter(Boolean);
function buildTrace(rapid) {
  const numbers = rapid ? [] : cutterNumbers(), many = numbers.length > 1;
  const tint = new T.Color();
  if (rotary || moves.length > 3000) {
    const vertices = [],
      colors = [],
      offsets = [0],
      indices = [];
    moves.forEach((m, i) => {
      if (m.rapid !== rapid) return;
      const path = rotary ? rotaryPath(m) : [m.from, m.to];
      for (let k = 1; k < path.length; k++)
        vertices.push(...path[k - 1], ...path[k]);
      if (many) {
        tint.set(cutterColor(numbers, m.tool));
        for (let k = 1; k < path.length; k++) colors.push(tint.r, tint.g, tint.b, tint.r, tint.g, tint.b);
      }
      indices.push(i);
      offsets.push(vertices.length / 3);
    });
    if (!indices.length) return;
    const attr = new T.Float32BufferAttribute(vertices, 3);
    function lines(color, order, own = false) {
      const g = new T.BufferGeometry();
      g.setAttribute("position", attr);
      if (own) g.setAttribute("color", new T.Float32BufferAttribute(colors, 3));
      const obj = new T.LineSegments(
        g,
        new T.LineBasicMaterial({
          color: own ? 0xffffff : color,
          vertexColors: own,
          transparent: true,
          depthTest: false,
          depthWrite: false,
        }),
      );
      obj.renderOrder = order;
      obj.userData.path = true;
      work.add(obj);
      return obj;
    }
    traces.push({
      rapid,
      indices,
      offsets,
      planned: lines(rapid ? 0xff963a : 0x3f7dff, 4, many),
      done: lines(rapid ? 0xff5722 : 0x1fd655, 5),
    });
    return;
  }

  const subset = moves
    .map((m, i) => ({ ...m, i }))
    .filter((m) => m.rapid === rapid);
  if (!subset.length) return;
  const geo = new T.CylinderGeometry(1, 1, 1, 10);
  const make = (color, opacity) => {
    const mesh = new T.InstancedMesh(
      geo,
      new T.MeshBasicMaterial({
        color,
        transparent: true,
        opacity,
        depthWrite: false,
        depthTest: false,
      }),
      subset.length,
    );
    mesh.frustumCulled = false;
    work.add(mesh);
    return mesh;
  };
  const planned = make(rapid ? 0xe46720 : 0x265aff, 0.84),
    done = make(rapid ? 0xcb4905 : 0x12a53f, 1);
  if (many) {
    planned.material.color.set(0xffffff);
    subset.forEach((m, k) => planned.setColorAt(k, tint.set(cutterColor(numbers, m.tool))));
  }
  planned.renderOrder = 4;
  planned.userData.path = done.userData.path = true;
  done.renderOrder = 5;
  const indices = subset.map((m) => m.i);
  const active = part(
    work,
    new T.CylinderGeometry(1, 1, 1, 14),
    rapid ? 0xf5762d : 0x009b70,
    0,
    0,
    0,
  );
  active.material.transparent = true;
  active.material.depthTest = false;
  active.renderOrder = 6;
  active.userData.path = true;
  active.matrixAutoUpdate = false;
  traces.push({ rapid, planned, done, active, indices, subset });
}
function thickness() {
  const w =
    mode === "overview"
      ? 2.4
      : mode === "detail"
        ? 0.65
        : Math.max(0.06, Math.min(span / 340, bare ? Infinity : tool.diameter * 0.16));
  for (const trace of traces) {
    if (trace.offsets) continue;
    const mat = new T.Matrix4();
    trace.width = w;
    trace.subset.forEach((m, k) => {
      rod(mat, new T.Vector3(...m.from), new T.Vector3(...m.to), w);
      trace.planned.setMatrixAt(k, mat);
      trace.done.setMatrixAt(k, mat);
    });
    trace.planned.instanceMatrix.needsUpdate =
      trace.done.instanceMatrix.needsUpdate = true;
  }
}
let moves = [],
  bare = false, // only the path is known: no board, no cutter and no machine is drawn
  tool,
  tools = {}, // by number, for a program that changes cutter
  shownTool = null,
  toolDesc = null,
  shownDiameter = null,
  toolReach = 0,
  playing = false,
  t = 0,
  last = 0,
  spinAt = 0,
  frame,
  timing = null,
  referenceReady = false;
const SPIN_RAD_PER_MS = (Math.PI * 2 * 8) / 1000;
// The path is drawn over the board but never over the machine: every pixel that shows the moving machine
// is marked, and the path skips the marked ones. A solid board or bed in front clears the mark again.
const MACHINE = 1;
function layerOf(o, moving) {
  const path = o.userData.path;
  for (const m of [o.material].flat()) {
    if (!m) continue;
    const solid = !m.transparent || m.opacity >= 1;
    m.stencilWrite = path || moving || (solid && m.depthWrite);
    m.stencilRef = moving || path ? MACHINE : 0;
    m.stencilFunc = path ? T.NotEqualStencilFunc : T.AlwaysStencilFunc;
    m.stencilZPass = path ? T.KeepStencilOp : T.ReplaceStencilOp;
  }
}
function layers(o, moving = false) {
  moving ||= o === y || o === marker;
  if (o.material && !o.userData.edges) layerOf(o, moving);
  for (const child of o.children) layers(child, moving);
}
// A thin ring of the same size on screen at any zoom, so it points out the cutter without covering it.
let followPin = null;
function sizePin() {
  if (!followPin?.visible) return;
  const pixel = (2 * camera.position.distanceTo(followPin.position) * Math.tan((camera.fov * Math.PI) / 360)) / (renderer.domElement.clientHeight || 600);
  followPin.quaternion.copy(camera.quaternion);
  followPin.scale.setScalar(15 * pixel);
}
function render() {
  sizePin();
  const near = nearPlane(camera.position.distanceTo(controls.target), camera.fov < 10);
  if (Math.abs(near - camera.near) > near * 0.01) { camera.near = near; camera.updateProjectionMatrix(); }
  layers(scene);
  look.prepare();
  renderer.render(scene, camera);
}
controls.addEventListener("change", render);
function resize() {
  const w = host.canvas.clientWidth,
    h = host.canvas.clientHeight;
  if (!w || !h) return;
  renderer.setSize(w, h, false);
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
  render();
}
new ResizeObserver(resize).observe(host.canvas);
function view(id) {
  mode = id;
  const flat = id === "sideView" || id === "topView";
  camera.fov = flat ? 1.5 : 38;
  camera.far = flat ? 1000000 : 12000;
  camera.updateProjectionMatrix();
  const ref = id === "compare",
    full = id === "overview" || ref,
    detail = id === "detail";
  reference.visible = ref;
  // While following, the machine can be switched on in every view.
  base.visible = !bare && machineShown() && ((full && !ref) || detail || (!!beforeFollow && !ref));
  work.visible = !ref;
  rotaryFixed.visible = !ref;
  cutter.visible = !ref && !bare;
  seatCutter();
  controls.enablePan = !detail;
  controls.zoomToCursor = false;
  controls.minDistance = detail ? 8 : 0;
  controls.maxDistance = detail ? 900 : Infinity;
  emit("view", id);
  controls.target.copy(full ? new T.Vector3(710, 490, 65) : center);
  if (detail) controls.target.copy(marker.position);
  const dir = full
    ? new T.Vector3(950, -1640, 1150)
    : detail
      ? new T.Vector3(295, -515, 245)
      : id === "topView"
        ? new T.Vector3(0, -0.00001, 1)
        : id === "sideView"
          ? new T.Vector3(0, -1, 0)
          : new T.Vector3(0.83, -1.45, 0.85);
  if (!full && !detail) {
    const fit =
      id === "sideView"
        ? Math.max(jobSize.x / camera.aspect, jobSize.z)
        : id === "topView"
          ? Math.max(jobSize.x / camera.aspect, jobSize.y)
          : Math.max(span * 0.76, span / camera.aspect);
    dir.setLength(Math.max(8, fit * 1.82) * (flat ? 26.3 : 1));
  } else dir.multiplyScalar(Math.max(1.13, 1.52 / camera.aspect));
  camera.position.copy(controls.target).add(dir);
  stock.material.transparent = true;
  stock.material.opacity = full || detail ? 1 : 0.19;
  stock.material.depthWrite = full || detail;
  paintRemaining();
  thickness();
  place();
  controls.update();
  render();
}
let beforeFollow = null;
const pace = shadowPace();
// The parts that move with the cutter take shadows, unless a slow device follows the machine.
function movingShadows() {
  const on = !(beforeFollow && pace.slow);
  if (unit.userData.shadows === on) return;
  unit.userData.shadows = on;
  for (const group of drawing ? [unit, drawing.gantry, drawing.carriage, drawing.slider] : [unit, zFrame]) group.traverse((m) => { if (m.isMesh) m.receiveShadow = on; });
}
let jogPoint = null,
  single = false;
const minutes = (s) => Math.floor(s / 60) + ":" + String(Math.floor(s % 60)).padStart(2, "0");
function place() {
  if (!moves.length) return;
  t = Math.max(0, Math.min(moves.length, t));
  const { index: i, point: pathPoint } = pointAt(moves, t),
    m = moves[i],
    point = jogPoint || pathPoint,
    [a, b, c] = point;
  const angle = m.a0 + (m.a1 - m.a0) * (t - i);
  work.rotation.x = (angle * Math.PI) / 180;
  turnUnit?.(angle);
  if (!bare) syncCutter(m.diameter ?? tool.diameter, m.tool);
  emit("tool", rotary ? "A " + angle.toFixed(2) + "°" + (bare ? "" : " · Ø" + (m.diameter ?? tool.diameter) + " mm") : "");
  marker.position.copy(inScene(point));
  y.position.y = marker.position.y - HOME[1];
  x.position.x = marker.position.x - HOME[0];
  // z = collet-nut underside; plate, rods and motor are in zFrame and stay put.
  z.position.z = marker.position.z + toolReach;
  drawing?.move(x.position.x, y.position.y, z.position.z - bed.z);
  movingShadows();
  if (!beforeFollow || pace.due(performance.now())) look.touch();
  const remainingOn = shown.showRemaining && (remainingMesh || cutting);
  if (bare) showPin();
  stock.visible = !bare && shown.showStock && !remainingOn;
  // The finished part is another mesh: the finer one of finishHere, or the server's. Until it is there, and on
  // the way, the board that follows the slider is shown.
  const onTheWay = cutting && !(remainingMesh && t >= moves.length - 1e-9);
  if (cutting) {
    cuttingMesh.visible = remainingOn && onTheWay;
    if (cuttingMesh.visible) cutTo(t);
  }
  if (remainingMesh) {
    remainingMesh.visible = remainingOn && !onTheWay;
    if (stockSim && !onTheWay) updateRemaining(t);
  }
  syncExact(remainingOn);
  followTool();
  fixtures.forEach((o) => (o.visible = shown.showFixtures));
  const pathOn = shown.showPath;
  for (const q of traces) {
    const show = pathOn && (!q.rapid || shown.showRapids);
    q.planned.visible = show && shown.showFuture;
    q.done.visible = show;
    let lo = 0,
      hi = q.indices.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (q.indices[mid] < i) lo = mid + 1;
      else hi = mid;
    }
    if (q.offsets) {
      const count =
        q.offsets[lo] +
        (m.rapid === q.rapid
          ? 2 * Math.floor(((q.offsets[lo + 1] - q.offsets[lo]) * (t - i)) / 2)
          : 0);
      q.done.geometry.setDrawRange(0, count);
      continue;
    }
    q.done.count = lo;
    q.active.visible = show && m.rapid === q.rapid && t > i;
    if (q.active.visible) {
      rod(
        q.active.matrix,
        new T.Vector3(...m.from),
        new T.Vector3(...point),
        q.width * 1.25,
      );
      q.active.matrixWorldNeedsUpdate = true;
    }
  }
  heat(i, point);
  emit("time", t);
  emit("motion", { point, m, t, playing, jog: !!jogPoint });
  const clock = clockAt(timing, t);
  const clockText = !timing
    ? ""
    : clock.previewOnly
      ? " · preview timing"
      : " · " +
        minutes(clock.knownSeconds) +
        " / " +
        (clock.unknown ? "at least " : "") +
        minutes(clock.totalKnownSeconds);
  const [px, py, pz] = onMachine([a, b, c]);
  emit("pose",
    (jogPoint
      ? "Virtual jog"
      : "L" + m.line) +
    " · X " +
    px.toFixed(2) +
    "   Y " +
    py.toFixed(2) +
    "   Z " +
    pz.toFixed(2) +
    " mm" +
    clockText);
  render();
}
function spinCutter(now) {
  if (!playing) {
    spinAt = 0;
    return;
  }
  if (spinAt) cutter.rotation.z += (now - spinAt) * SPIN_RAD_PER_MS;
  spinAt = now;
}
export function stop() {
  playing = false;
  spinAt = 0;
  cancelAnimationFrame(frame);
  emit("playing", false);
  if (moves.length) place();
}
function tick(now) {
  if (!playing) return;
  const next = single ? lineEnd(moves, t) : moves.length;
  t = advanceTiming(
    timing,
    moves,
    t,
    Math.max(0, Math.min(1000, now - last)) * rate,
    { single },
  );
  last = now;
  spinCutter(now);
  place();
  if (t >= moves.length || (single && t >= next)) stop();
  else frame = requestAnimationFrame(tick);
}
export function play() {
  if (playing || !moves.length || mode === "compare") return;
  if (t >= moves.length) t = 0;
  last = performance.now();
  spinAt = last;
  playing = true;
  emit("playing", true);
  frame = requestAnimationFrame(tick);
}
export function setRate(value) {
  if (value > 0) rate = value;
}
export function scrub(target) {
  stop();
  t = target;
  place();
}
export function finishedPart() {
  if (!moves.length) return;
  stop();
  t = moves.length;
  setLayers({ showRemaining: true, showPath: false, showFuture: false });
  if (mode === "overview" || mode === "detail") view("pathView");
  else view(mode);
  place();
  if (stockSim)
    status(
      "Finished cut · " +
        (stockSim.kernel || "CAD") +
        (stockSim.drawn ? " · " : " remaining solid · ") +
        stockSim.remainingVolume.toFixed(0) +
        " mm³ left",
    );
}
// A view chosen by the user. While following, the views with the machine switch it on.
export function setView(id) {
  if (!moves.length) return;
  if (beforeFollow && (id === "overview" || id === "detail")) setLayers({ showMachine: true });
  view(id);
}
export function setLayer(id, on) {
  if (shown[id] === on) return;
  shown[id] = on;
  if (id === "showEdges") {
    setEdgesVisible(scene, on);
    render();
    return;
  }
  if (!moves.length) return;
  if (id === "showRemaining" && !beforeFollow) setLayers({ showPath: !on });
  if (id === "showMachine" && beforeFollow) {
    base.visible = machineShown(); // the camera stays where the user put it
    seatCutter();
    place();
  } else if (id === "showMachine") view(mode);
  else place();
}
export async function compare() {
  stop();
  if (!referenceReady) {
    await model("reference", { base: reference });
    referenceReady = true;
  }
  view("compare");
}
let probeCloud = null,
  probePoints = [];
export function plotProbe(points) {
  probePoints = points || [];
  if (probeCloud) {
    probeCloud.geometry.dispose();
    probeCloud.material.dispose();
    work.remove(probeCloud);
    probeCloud = null;
  }
  if (!probePoints.length) {
    place();
    return;
  }
  points = probePoints;
  const positions = new Float32Array(points.length * 3);
  points.forEach((p, i) => {
    positions[i * 3] = p.x;
    positions[i * 3 + 1] = p.y;
    positions[i * 3 + 2] = p.z;
  });
  const geometry = new T.BufferGeometry();
  geometry.setAttribute("position", new T.BufferAttribute(positions, 3));
  probeCloud = new T.Points(
    geometry,
    new T.PointsMaterial({ color: 0xff66cc, size: 4, sizeAttenuation: false }),
  );
  work.add(probeCloud);
  place();
}

// Around the moves, for the camera and the place in the scene. It is no board and is never drawn.
function around(moves) {
  const low = [0, 0, 0], high = [0, 0, 0]; // with zero in it, which is marked
  for (const m of moves) for (const p of [m.from, m.to]) p.forEach((v, k) => {
    low[k] = Math.min(low[k], v);
    high[k] = Math.max(high[k], v);
  });
  return [...low, ...high.map((v, k) => Math.max(v, low[k] + 0.1))];
}
export function preview(result, path = null) {
  const { report } = result;
  let { job } = result;
  stop();
  stockToken++;
  jogPoint = null;
  moves = path ?? segments(report);
  rotary = !!report.rotary;
  bare = !!result.bare;
  if (bare && moves.length) job = { ...job, stock: around(moves), fixtures: [] };
  if (followPin) followPin.visible = false;
  cadRequest = {
    archive: Number.isInteger(result.archive) ? result.archive : null,
    job,
    source: result.source || job.source || "",
    rotary,
  };
  work.rotation.x = 0;
  rotaryInfo = turnUnit = null;
  for (const child of [...rotaryFixed.children]) {
    child.traverse((obj) => {
      obj.geometry?.dispose();
      obj.material?.dispose();
    });
    rotaryFixed.remove(child);
  }
  tool = bare ? null : job.tool;
  shownTool = null;
  tools = job.tools && !Array.isArray(job.tools) ? job.tools : {};
  // Optional plate_height_mm moves the whole Z assembly; absent means the measured 64 mm.
  setFrame(geometryFor(job));
  if (!moves.length) {
    throw Error("No complete motion segment to display");
  }
  for (const child of [...work.children]) {
    child.traverse(obj => {
      obj.geometry?.dispose();
      obj.material?.dispose();
    });
    child.dispose?.();
    work.remove(child);
  }
  hot = null;
  fixtures.length = traces.length = 0;
  probeCloud = null;
  const layout = placement(job.stock, moves, bare ? 0 : tool.diameter / 2);
  origin.fromArray(layout.origin);
  if (rotary) origin.z = bed.z + rotaryDims.centerHeight;
  sunk = rotary && job.mount === SUNK;
  if (sunk) {
    origin.fromArray(sunkOrigin(job.stock[0]));
    // the cutter over the machine area, in the scene
    const past = (p) => [["cx", "width", 0], ["cy", "depth", 1]].some(([at, size, k]) => Math.abs(p.getComponent(k) - bed[at]) + tool.diameter / 2 > bed[size] / 2);
    seat.rotation.z = -Math.PI / 2;
    layout.outside = moves.find((m) => past(inScene(m.from)) || past(inScene(m.to)))?.line;
    layout.oversized = false;
  } else {
    seat.rotation.z = 0;
    if (!rotary && job.frame && framed) {
      [origin.x, origin.y] = boardOrigin(job.frame);
      layout.outside = undefined; // where the machine reaches on the frame has not been measured
    }
  }
  setTable(sunk);
  seat.position.copy(origin);
  seat.updateMatrixWorld(true);
  exactDrop();
  const bounds = new T.Box3();
  for (const [i, b] of [job.stock, ...job.fixtures].entries()) {
    if (rotary && !bare) {
      const left = b[0],
        r = b[4];
      const square = !!job.section?.width;
      stock = part(
        work,
        square ? squareBar(T, b, job.section) : new T.CylinderGeometry(r, r, b[3] - left, 64),
        0xb98243,
        square ? 0 : (left + b[3]) / 2,
        0,
        0,
      );
      if (!square) stock.rotation.z = Math.PI / 2; // its length along X
      if (!i) {
        const built = buildRotaryUnit(T, b, { geo: frameGeo, tenon: job.section?.tenon, table: sunk ? SUNK_CABLE_Z : undefined, hold: sunk });
        work.add(built.rotating);
        rotaryFixed.add(built.fixed);
        fixtures.push(built.rotating, built.fixed);
        rotaryInfo = built.info;
        turnUnit = built.turn;
      }
      bounds.expandByPoint(new T.Vector3(...b));
      bounds.expandByPoint(new T.Vector3(...b.slice(3)));
      continue;
    }
    const o = box(
      work,
      b[3] - b[0],
      b[4] - b[1],
      b[5] - b[2],
      i ? 0xe78137 : 0xb98243,
      (b[0] + b[3]) / 2,
      (b[1] + b[4]) / 2,
      (b[2] + b[5]) / 2,
    );
    if (i) {
      fixtures.push(o);
      if (!CLASSIC) o.add(geometryEdges(o.geometry, { angle: 30, color: 0x4a2208, opacity: 0.8, width: 1.3 }));
    } else stock = o;
    {
      bounds.expandByPoint(new T.Vector3(...b));
      bounds.expandByPoint(new T.Vector3(...b.slice(3)));
    }
  }
  if (!rotary) {
    for (const s of job.screws || []) {
      const screw = buildScrew(T, s);
      work.add(screw);
      fixtures.push(screw);
    }
  }
  if (rotaryInfo) {
    // Frame the whole unit: base plates and chuck envelope.
    bounds.expandByPoint(new T.Vector3(rotaryInfo.headBase[0], -85, -65));
    bounds.expandByPoint(new T.Vector3(rotaryInfo.tailBase[1], 85, 60));
  }
  for (const m of moves)
    for (const p of [m.from, m.to]) bounds.expandByPoint(new T.Vector3(...p));
  casts(work);
  casts(rotaryFixed);
  machineEdgesOf(rotaryFixed);
  for (const f of fixtures) if (f.isGroup) machineEdgesOf(f);
  const placed = bounds.clone().applyMatrix4(seat.matrixWorld);
  placed.getCenter(center);
  placed.getSize(jobSize);
  {
    // Shadow camera fitted to the job and the head above it, not the whole machine.
    const fitBox = placed.clone();
    fitBox.expandByVector(new T.Vector3(40, 40, 0));
    fitBox.max.z += 230;
    look.fit(fitBox);
  }
  span = jobSize.length();
  const edges = CLASSIC
    ? new T.LineSegments(new T.EdgesGeometry(stock.geometry), new T.LineBasicMaterial({ color: 0x926b3d, transparent: true, opacity: 0.5 }))
    : geometryEdges(stock.geometry, { angle: 30, color: 0x5a3d1c, opacity: 0.9, width: 1.5 });
  // The blank outline belongs to the blank, never to the machined surface.
  stock.add(edges);
  buildTrace(false);
  buildTrace(true);
  if (probePoints.length) plotProbe(probePoints);
  if (bare) {
    // Zero of the program: red to the right, green away from you, blue up.
    const zero = new T.AxesHelper(Math.max(8, span / 7));
    zero.material.depthTest = false;
    zero.renderOrder = 8;
    zero.userData.path = zero.userData.noEdges = true;
    work.add(zero);
  } else mountCutter(tool);
  timing = planTiming(moves, { rotary });
  emit("rotaryNote", rotary && rotaryInfo ? {
    conflict: (!sunk && rotaryInfo.heightConflict) || "", // in the box the server's check has the plate at its real height
    notice: ROTARY_NOTICE,
    jaws: rotaryInfo.opening.diameter,
    inRange: rotaryInfo.opening.inRange,
    grip: rotaryInfo.gripLength,
    measure: ROTARY_MEASURE,
  } : null);
  status(report.status +
    " · " +
    moves.length +
    " segments · " +
    timingLabel(timing) +
    " · known trace only");
  emit("footprint", bare ? "" : [
    layout.oversized ? "Stock is larger than the machine area" : "",
    layout.outside ? "Cutter leaves the machine area at L" + layout.outside : "",
  ].filter(Boolean).join(" · "));
  emit("length", moves.length);
  t = 0;
  setLayers(bare ? { showRemaining: false, showPath: true, showRapids: true, showFuture: true } : { showRemaining: true, showPath: false });
  remainingMesh = null;
  cuttingDrop();
  stockSim = null;
  shownCheckpoint = -1;
  liveJob = job;
  // A later step of a series starts from the board the earlier ones left, which takes a moment: see finishHere.
  if (!bare && !(job.series?.step > 1)) startCutting(job);
  resize();
  place();
  view(report.rotary !== undefined ? "pathView" : "overview");
  if (!bare) analyze(report, job);
}

function typedMesh(mesh) {
  return {
    positions:
      mesh.positions instanceof Float32Array
        ? mesh.positions
        : Float32Array.from(mesh.positions),
    indices:
      mesh.indices instanceof Uint32Array
        ? mesh.indices
        : Uint32Array.from(mesh.indices),
  };
}

// The board while it is cut (cutting.mjs). Turned work and cutters it cannot draw keep the server's stages.
// `start` is a mesh from the server, or the heights from finish.worker.mjs.
let cutting = null, cuttingMesh = null;
function cuttingDrop() {
  if (cuttingMesh) {
    cuttingMesh.geometry.dispose();
    cuttingMesh.material.dispose();
    cuttingMesh.parent?.remove(cuttingMesh);
  }
  if (cutting) emit("carving", false);
  cutting = cuttingMesh = null;
}
function startCutting(job, start = null) {
  cuttingDrop();
  if (rotary || CLASSIC || !job.stock || !moves.length) return;
  const mine = createCutting({ stock: job.stock, moves, cutterOf: (m) => tools[m.tool] ?? tool, start: start?.positions ? typedMesh(start) : start });
  if (!mine) return;
  const geometry = new T.BufferGeometry();
  geometry.setAttribute("position", new T.BufferAttribute(mine.positions, 3).setUsage(T.DynamicDrawUsage));
  geometry.setIndex(new T.BufferAttribute(mine.indices, 1).setUsage(T.DynamicDrawUsage));
  const [x0, y0, z0, x1, y1, z1] = job.stock;
  geometry.boundingBox = new T.Box3(new T.Vector3(x0, y0, z0), new T.Vector3(x1, y1, z1));
  geometry.boundingSphere = geometry.boundingBox.getBoundingSphere(new T.Sphere());
  const material = woodFor();
  material.flatShading = true;
  material.side = T.DoubleSide;
  cutting = mine;
  cuttingMesh = new T.Mesh(geometry, material);
  cuttingMesh.name = "board while it is cut";
  cuttingMesh.castShadow = cuttingMesh.receiveShadow = true;
  work.add(cuttingMesh);
  emit("carving", true);
  const ahead = () => { if (cutting === mine && mine.warm(8)) setTimeout(ahead, 12); };
  setTimeout(ahead, 300);
}
function cutTo(now) {
  const changed = cutting.seek(now);
  if (!changed) return;
  const { position } = cuttingMesh.geometry.attributes, { index } = cuttingMesh.geometry, where = cutting.ranges(changed);
  position.addUpdateRange(...where.positions);
  position.needsUpdate = true;
  if (!changed.holes) return;
  for (const range of where.indices) index.addUpdateRange(...range);
  index.needsUpdate = true;
}

// The finished part, cut here in a worker (finish.mjs) instead of fetched from the server as a large model.
// Gives the same fields as the server's answer. Null when it cannot be done here, and the server is asked then:
// turned work, a cutter that cuts under the wood or whose shape is not known, also in an earlier step.
let finishWorker = null;
function finishStop() {
  finishWorker?.terminate();
  finishWorker = null;
}
async function finishHere(job, token) {
  if (rotary || CLASSIC || !job.stock || !moves.length || typeof Worker === "undefined") return null;
  const program = packProgram(moves, (m) => tools[m.tool] ?? tool);
  if (!program) return null;
  let earlier = { before: [], cuts: [], limitations: [] };
  if (job.series?.step > 1) {
    const response = await fetch("/api/stock", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ earlier: true, job: { stock: job.stock, series: job.series, synthetic: job.synthetic } }),
    });
    if (!response.ok) return null;
    earlier = await response.json();
    if (token !== stockToken || !earlier.cuts) return null;
    if (!earlier.cuts.length) startCutting(job);
  }
  const worker = (finishWorker = host.finishWorker());
  const part = await new Promise((resolve, reject) => {
    worker.onmessage = ({ data }) => {
      if (data.error) reject(Error(data.error));
      else if (data.before) {
        if (token !== stockToken) return;
        startCutting(job, data.before);
        place();
        look.touch();
        render();
      } else resolve(data.part);
    };
    worker.onerror = (e) => reject(Error(e.message || "The worker for the finished part did not start"));
    worker.postMessage({ stock: job.stock, program, earlier: earlier.cuts }, [program.xyz.buffer, program.which.buffer]);
  }).finally(() => { if (finishWorker === worker) finishStop(); });
  if (!part) return null;
  return {
    drawn: true,
    kernel: "Cut in the browser",
    method: "browser grid",
    approximate: true,
    resolution: part.cell,
    before: earlier.before,
    initialVolume: part.initialVolume,
    remainingVolume: part.remainingVolume,
    removedVolume: Math.max(0, part.initialVolume - part.remainingVolume),
    mesh: { positions: part.positions, normals: part.normals, indices: part.indices },
    limitations: [
      "APPROXIMATE remaining stock, cut in the browser on a " + part.cell.toFixed(3) +
        " mm grid. Do not judge features smaller than a few cells from it.",
      "Estimated stock and tooling. Remaining material is not a setup certificate.",
      ...earlier.limitations,
    ],
  };
}
// Looks like the board that follows the slider, only finer, so that nothing jumps when it takes its place.
function applyFinished(mesh) {
  const geometry = new T.BufferGeometry();
  geometry.setAttribute("position", new T.BufferAttribute(mesh.positions, 3));
  geometry.setAttribute("normal", new T.BufferAttribute(mesh.normals, 3));
  geometry.setIndex(new T.BufferAttribute(mesh.indices, 1));
  const material = woodFor();
  keepNormals(material);
  material.side = T.DoubleSide;
  remainingMesh = new T.Mesh(geometry, material);
  remainingMesh.name = "finished part";
  remainingMesh.castShadow = remainingMesh.receiveShadow = true;
  work.add(remainingMesh);
}

let exactMesh = null, exactNote = "";
function exactDrop() {
  if (exactMesh) {
    exactMesh.traverse((o) => { o.geometry?.dispose(); if (o.isMesh) o.material?.dispose(); });
    exactMesh.parent?.remove(exactMesh);
  }
  exactMesh = null;
  exactNote = "";
}
// The exact solid replaces the grid mesh only for the finished cut; both show the same shape.
function syncExact(remainingOn) {
  if (!exactMesh || !remainingMesh) return;
  const done = t >= moves.length - 1e-9;
  const useExact = !!remainingOn && done && !jogPoint;
  exactMesh.visible = useExact;
  if (useExact) remainingMesh.visible = false;
}
function uncrease(live) {
  remainingMesh.geometry = live; // the finished copy stays cached on userData.shape
  remainingMesh.material.flatShading = false;
  remainingMesh.material.needsUpdate = true;
  for (const c of [...remainingMesh.children]) if (c.name === "feature edges") remainingMesh.remove(c);
  remainingMesh.userData.creased = false;
}
function setEdges(mesh, positions, indices) {
  for (const child of [...mesh.children]) {
    if (child.name !== "feature edges") continue;
    child.geometry.dispose();
    child.material.dispose();
    mesh.remove(child);
  }
  if (positions) mesh.add(edgeLines(positions, indices, { angle: 30, color: 0x24180c, opacity: 0.7 }));
}
function woodFor() {
  if (CLASSIC) return new T.MeshStandardMaterial({ color: 0xc4924a, roughness: 0.55, metalness: 0.18, flatShading: !rotary, side: T.DoubleSide });
  const sb = liveJob?.stock;
  const box = !rotary && sb ? new T.Box3(new T.Vector3(sb[0], sb[1], sb[2]), new T.Vector3(sb[3], sb[4], sb[5])) : null;
  const round = box ? 0 : rotary && sb && !liveJob.section?.width ? sb[4] : -1;
  return woodMaterial({ box, fresh: rotary ? 0.06 : 0.3, closed: true, round });
}
async function buildExact(job, stock, token) {
  exactDrop();
  if (rotary || CLASSIC) return;
  const expected = Number.isFinite(stock.remainingVolume)
    ? stock.remainingVolume
    : Number.isFinite(stock.initialVolume) && Number.isFinite(stock.removedVolume)
      ? stock.initialVolume - stock.removedVolume
      : null;
  const exact = await exactSolid(job, moves, { expected });
  if (token !== stockToken) return;
  if (!exact.ok) {
    exactNote = " · grid mesh (exact solid not used: " + exact.reason + ")";
    return;
  }
  if (expected !== null && !exact.agrees) {
    exactNote = " · grid mesh (exact solid " + exact.volume.toFixed(0) + " mm³ disagrees with the kernel " + expected.toFixed(0) + " mm³)";
    return;
  }
  const geometry = creasedGeometry(exact.positions, exact.indices, 30);
  exactMesh = new T.Mesh(geometry, woodFor());
  exactMesh.name = "exact finished part";
  exactMesh.castShadow = exactMesh.receiveShadow = true;
  exactMesh.add(edgeLines(exact.positions, exact.indices, { angle: 30, ...EDGE }));
  exactMesh.visible = false;
  work.add(exactMesh);
  exactNote = " · exact solid " + exact.volume.toFixed(0) + " mm³" + (expected !== null ? " (kernel " + expected.toFixed(0) + ")" : "");
}

// The flat top of a grid model is made of very thin triangles. On screen some of them turn inside out and
// would be lit from below as dark specks: use the stored normal whichever side is showing.
function keepNormals(material) {
  const before = material.onBeforeCompile, key = material.customProgramCacheKey();
  material.onBeforeCompile = (shader, gl) => {
    before?.call(material, shader, gl);
    shader.fragmentShader = shader.fragmentShader.replace("#include <normal_fragment_begin>",
      T.ShaderChunk.normal_fragment_begin.replace("gl_FrontFacing ? 1.0 : - 1.0", "1.0"));
  };
  material.customProgramCacheKey = () => key + " kept normals";
}
function applyRemaining(mesh, animated = false, isFinal = false) {
  mesh = typedMesh(mesh);
  if (remainingMesh) {
    remainingMesh.geometry.dispose();
    remainingMesh.material.dispose();
    work.remove(remainingMesh);
  }
  const geometry = new T.BufferGeometry();
  geometry.setAttribute("position", new T.BufferAttribute(mesh.positions, 3));
  geometry.setIndex(new T.BufferAttribute(mesh.indices, 1));
  geometry.computeVertexNormals();
  remainingMesh = part(work, geometry, 0xc4924a, 0, 0, 0);
  remainingMesh.material.dispose();
  remainingMesh.material = woodFor();
  remainingMesh.material.side = T.DoubleSide;
  if (stockSim?.method === "heightfield") keepNormals(remainingMesh.material);
  remainingMesh.castShadow = remainingMesh.receiveShadow = true;
  // Curved and carved parts: outline against the background (the exact solid's creases already outline it).
  // On a grid model the outline follows every small step and looks like dots.
  if (!CLASSIC && stockSim?.method !== "heightfield") linkSilhouette(remainingMesh, silhouette(remainingMesh.geometry, { color: EDGE.color, width: EDGE.width }));
  if (animated) remainingMesh.userData.live = geometry;
  else shapeRemaining(mesh, isFinal);
  paintRemaining();
}
// Crease normals and feature edges for a finished mesh. Small meshes are built inline; large ones in a
// worker so scrubbing never stalls. Cached per position array. Resolves {geometry, edges}.
const finished = new WeakMap();
// Turned work and carvings come from a grid whose stair steps must not become creases: wider smoothing
// angle for rotary and only a few, long edges. Flat stock keeps 30 degrees.
// Edges only, off the main thread (large machine meshes).
function edgesAsync(positions, indices, angle, maxRatio) {
  startWorker();
  return new Promise((resolve, reject) => {
    const id = ++creaseId;
    creaseJobs.set(id, { resolve, reject });
    creaseWorker.postMessage({ id, positions: positions.slice(), indices: indices.slice(), angle, maxRatio, mode: "edges" });
  });
}
function startWorker() {
  if (creaseWorker) return;
  creaseWorker = host.lookWorker();
  creaseWorker.onmessage = ({ data }) => {
    const job = creaseJobs.get(data.id);
    creaseJobs.delete(data.id);
    if (!job) return;
    if (data.error) return job.reject(Error(data.error));
    if (!data.positions) return job.resolve(data.edges);
    const geometry = new T.BufferGeometry();
    geometry.setAttribute("position", new T.BufferAttribute(data.positions, 3));
    geometry.setAttribute("normal", new T.BufferAttribute(data.normals, 3));
    job.resolve({ geometry, edges: data.edges && linesFrom(data.edges, EDGE) });
  };
}
function finishedShape(positions, indices) {
  if (finished.has(positions)) return finished.get(positions);
  const angle = rotary ? 100 : 30, maxRatio = rotary ? 0.02 : 0.5;
  // Every small step of a grid model would get a line, and a carving would be covered by them. Without them the
  // finished part looks as it did on the way there.
  const lines = stockSim?.method !== "heightfield";
  let promise;
  if (indices.length / 3 < 20000 || typeof Worker === "undefined") {
    promise = Promise.resolve({
      geometry: creasedGeometry(positions, indices, angle, rotary ? null : stairSteps(positions, indices)),
      edges: lines ? linesFrom(featureEdges(positions, indices, 30, maxRatio), EDGE) : null,
    });
  } else {
    startWorker();
    promise = new Promise((resolve, reject) => {
      const id = ++creaseId;
      creaseJobs.set(id, { resolve, reject });
      creaseWorker.postMessage({ id, positions: positions.slice(), indices: indices.slice(), angle, edgeAngle: 30, maxRatio, stairs: !rotary, lines });
    });
  }
  finished.set(positions, promise);
  return promise;
}
function swapShape(mesh, shape) {
  const old = mesh.geometry;
  mesh.geometry = shape.geometry;
  if (old !== mesh.userData.live) old.dispose();
  for (const c of [...mesh.children]) if (c.name === "feature edges") mesh.remove(c);
  if (shape.edges) mesh.add(shape.edges);
  mesh.material.flatShading = false;
  mesh.material.needsUpdate = true;
}
// Playback and in-between stages show the fast grid mesh (flat shaded on flat stock, smooth on turned work).
// The finished stage swaps in crease-aware normals and true-crease edges as soon as they are ready; the
// positions are identical so nothing jumps.
function shapeRemaining(mesh, isFinal) {
  if (CLASSIC) {
    remainingMesh.geometry.setAttribute("position", new T.BufferAttribute(mesh.positions, 3));
    remainingMesh.geometry.setIndex(new T.BufferAttribute(mesh.indices, 1));
    remainingMesh.geometry.computeVertexNormals();
    return;
  }
  const target = remainingMesh;
  const old = target.geometry;
  let fast = new T.BufferGeometry();
  fast.setAttribute("position", new T.BufferAttribute(mesh.positions, 3));
  fast.setIndex(new T.BufferAttribute(mesh.indices, 1));
  // The steps of a grid model get one stored normal per face.
  if (stockSim?.method === "heightfield") fast = fast.toNonIndexed();
  fast.computeVertexNormals();
  target.geometry = fast;
  old.dispose();
  for (const c of [...target.children]) if (c.name === "feature edges") target.remove(c);
  target.material.flatShading = !rotary && !!fast.index; // normals from screen derivatives speckle on thin triangles
  target.material.needsUpdate = true;
  target.userData.want = mesh.positions;
  if (!isFinal) return;
  finishedShape(mesh.positions, mesh.indices).then((shape) => {
    if (remainingMesh === target && target.userData.want === mesh.positions && target.geometry === fast)
      swapShape(target, shape);
    look.touch();
    render();
  }).catch(() => {});
}

function paintRemaining() {
  if (!remainingMesh) return;
  remainingMesh.material.transparent = false;
  remainingMesh.material.opacity = 1;
  remainingMesh.material.depthWrite = true;
  remainingMesh.material.needsUpdate = true;
}

function machineShown() {
  return shown.showMachine;
}

function followTool() {
  if (mode !== "detail" || !moves.length) return;
  const offset = camera.position.clone().sub(controls.target);
  if (offset.lengthSq() < 1e-8) offset.set(80, -140, 70);
  controls.target.copy(marker.position);
  camera.position.copy(controls.target).add(offset);
}

function setRemainingGeometry(mesh, isFinal) {
  mesh = typedMesh(mesh);
  shapeRemaining(mesh, isFinal);
}

function updateRemaining(now) {
  if (stockSim.drawn) return; // only the finished part, which place() shows at the end
  const target = Math.max(0, Math.min(moves.length, now));
  if (stockSim.playback) {
    // Playback edits one live geometry in place. Only the finished part gets crease normals and edges,
    // as a copy swapped in; any later seek swaps the live geometry back.
    const live = remainingMesh.userData.live;
    const done = target >= moves.length - 1e-9;
    if (stockSim.playback.seek(target)) {
      live.attributes.position.needsUpdate = true;
      live.computeVertexNormals();
      live.computeBoundingSphere();
      if (remainingMesh.userData.creased) uncrease(live);
    }
    const u = remainingMesh.userData;
    const apply = (shape) => {
      remainingMesh.geometry = shape.geometry;
      for (const c of [...remainingMesh.children]) if (c.name === "feature edges") remainingMesh.remove(c);
      if (shape.edges) remainingMesh.add(shape.edges);
      remainingMesh.material.flatShading = false;
      remainingMesh.material.needsUpdate = true;
      u.creased = true;
    };
    if (done && !u.creased && !CLASSIC) {
      // The finished part is the same every time: build it once (worker), reuse it after later seeks.
      if (u.shape) apply(u.shape);
      else if (!u.pending) {
        u.pending = true;
        finishedShape(live.attributes.position.array.slice(), live.index.array).then((shape) => {
          u.pending = false;
          u.shape = shape;
          if (remainingMesh && remainingMesh.userData === u && t >= moves.length - 1e-9 && !u.creased) {
            apply(shape);
            look.touch();
            render();
          }
        }).catch(() => { u.pending = false; });
      }
    } else if (!done && remainingMesh.userData.creased) uncrease(live);
    return;
  }
  const finished = target >= moves.length - 1e-9;
  const shown = meshAt(stockSim, finished ? moves.length : target);
  if (shownCheckpoint === shown.t && remainingMesh) return;
  setRemainingGeometry(shown.mesh, finished);
  shownCheckpoint = shown.t;
}

let lastArchiveScan;

async function analyze(report, job) {
  const token = ++stockToken;
  finishStop();
  status(report.status + " · Calculating stock and collisions…");
  async function loadStock() {
    const here = await finishHere(job, token).catch((error) => console.warn("Finished part from the server:", error));
    if (token !== stockToken) return;
    if (here) {
      stockSim = { ...here, stock: job.stock.slice(), rotary };
      liveJob = job;
      if (beforeFollow) setLayers({ showRemaining: FOLLOW_LAYERS.showRemaining });
      applyFinished(here.mesh);
      place();
      // The exact solid starts from a whole board.
      if (!here.before.length) await buildExact(job, here, token);
      place();
      return here;
    }
    const payload =
      cadRequest?.archive !== null && cadRequest?.archive !== undefined
        ? { archive: cadRequest.archive, progressive: true }
        : {
            job,
            source: cadRequest?.source || "",
            rotary,
            progressive: rotary,
          };
    const response = await fetch("/api/stock", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const stock = await response.json();
    if (!response.ok) throw Error(stock.error || "CAD remaining stock failed");
    if (token !== stockToken) return;
    stockSim = { ...stock, stock: job.stock.slice(), rotary };
    liveJob = job;
    if (beforeFollow) setLayers({ showRemaining: FOLLOW_LAYERS.showRemaining });
    if (stock.animation) {
      stockSim.playback = rotaryPlayback(stock.animation);
      delete stock.animation;
      delete stockSim.animation;
      stockSim.playback.seek(t);
      applyRemaining(stockSim.playback.mesh, true);
    } else {
      const shown = meshAt(stockSim, t);
      applyRemaining(shown.mesh, false, shown.t >= moves.length - 1e-9);
      shownCheckpoint = shown.t;
      if (stock.before?.length || !cutting) startCutting(job, stock.before?.length ? meshAt(stockSim, 0).mesh : null);
    }
    place();
    if (!rotary) await buildExact(job, stock, token);
    place();
    return stock;
  }
  async function collisions() {
    // Only checksum-pinned replays have immutable paths. Recheck the machine
    // meshes below on every load because the scene can change independently.
    const key = Number.isInteger(cadRequest?.archive) && report.sha256
      ? JSON.stringify([report.sha256, job, rotary]) : null;
    const collision = backendCollisions
      ? { findings: [], limitations: [] } // the backend check reports program collisions in Checks
      : key && lastArchiveScan?.key === key
      ? lastArchiveScan.collision
      : await scanCollisions({
          job,
          moves,
          rotary,
          onProgress: ({ done, total }) => {
            if (token !== stockToken) throw Error("Superseded preview");
            status((stockSim ? "Stock ready" : "Calculating stock") +
              " · Collision scan " + done + "/" + total);
          },
        });
    if (token !== stockToken) return;
    if (key) lastArchiveScan = {key, collision};
    await loadRailBodies();
    if (token !== stockToken) return;
    base.updateMatrixWorld(true);
    const bedParts = [];
    for (const child of base.children) {
      if (child === y || child.userData.drawing) continue;
      child.traverse((obj) => {
        if (obj.isMesh && obj.geometry && !obj.userData.edges)
          bedParts.push({
            name: obj.name || "bed",
            geometry: obj.geometry,
            matrixWorld: obj.matrixWorld.clone(),
          });
      });
    }
    let machineFindings = [];
    if (bedParts.length) {
      const obstacles = machineObstacles(bedParts);
      const step = Math.max(1, Math.ceil(moves.length / 400));
      const sample = moves.filter((_, i) => i % step === 0);
      const machine = await scanCollisions({
        job: { ...job, fixtures: [] },
        moves: sample,
        rotary: false,
        machine: obstacles,
        machineMatrix: (_pose, local) => {
          return local.clone().premultiply(seat.matrixWorld);
        },
      });
      machineFindings = machine.findings.filter((f) =>
        f.includes("machine mesh"),
      );
    }
    return { collision, machineFindings };
  }
  try {
    const [stockResult, scanResult] = await Promise.allSettled([loadStock(), collisions()]);
    if (token !== stockToken) return;
    if (scanResult.status === "rejected") throw scanResult.reason;
    const { collision, machineFindings } = scanResult.value;
    const stock = stockResult.value;
    if (stockResult.status === "rejected") {
      emit("simulation", {
        findings: [...collision.findings, ...machineFindings],
        limitations: [...collision.limitations, stockResult.reason.message],
      });
      throw stockResult.reason;
    }
    const findings = [...collision.findings, ...machineFindings];
    status(report.status +
      " · " +
      moves.length +
      " segments · " +
      stock.kernel +
      (stockSim.playback ? " · " + stockSim.playback.count + " stages · final removal " : stockSim.drawn ? " · removed " : " remaining solid · removed ") +
      stock.removedVolume.toFixed(0) +
      " mm³" + exactNote + " · " +
      (backendCollisions
        ? "collisions: see Checks"
        : findings.length === 0
        ? "no collisions found in the 3D scan"
        : findings.length + (findings.length === 1 ? " collision" : " collisions") + " to fix"));
    emit("simulation", {
      findings,
      limitations: [...collision.limitations, ...stock.limitations],
      stock,
    });
    place();
  } catch (error) {
    console.error(error);
    if (token === stockToken)
      status("Simulation incomplete · " + error.message);
  }
}

export function seek(n) {
  stop();
  jogPoint = null;
  t = Math.max(0, Math.min(moves.length, n));
  place();
}
// Live follow of the machine: place the cutter without stopping the caller's own clock.
let drawn = null;
export function follow(n) {
  // A slow graphics chip gets fewer pictures, never a queue of old ones that freezes the page.
  const gl = renderer.getContext();
  if (drawn && gl.fenceSync) {
    if (gl.getSyncParameter(drawn, gl.SYNC_STATUS) !== gl.SIGNALED) return pace.picture(false);
    gl.deleteSync(drawn);
    drawn = null;
  }
  pace.picture(true);
  if (playing) stop();
  jogPoint = null;
  t = Math.max(0, Math.min(moves.length, n));
  showPin();
  place();
  if (gl.fenceSync) {
    drawn = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
    gl.flush();
  }
}
// The ring at the place in the program, where no cutter is drawn or it is hard to see.
function showPin() {
  if (!followPin) {
    const mat = (color, opacity) => new T.MeshBasicMaterial({ color, depthTest: false, transparent: true, opacity });
    followPin = new T.Group();
    followPin.name = "follow marker";
    followPin.add(new T.Mesh(new T.RingGeometry(0.86, 1, 48), mat(0xff3b30, 0.95)));
    for (const o of followPin.children) { o.renderOrder = 11; o.userData.noEdges = o.userData.path = true; }
    scene.add(followPin);
  }
  followPin.position.copy(inScene(pointAt(moves, t).point));
  followPin.visible = true;
}
// Following shows the path done so far over a clear board; the solid only has a few in-between stages.
// A board that earlier jobs of the series have cut in is shown as it is now, not as a new one.
const FOLLOW_LAYERS = { showMachine: false, showPath: true, get showRemaining() { return !!stockSim?.before?.length; }, showRapids: false, showFuture: true, showStock: true };
export function followLayers(on, again = false) {
  if (on === !!beforeFollow && !again) return;
  if (on && !beforeFollow) beforeFollow = Object.fromEntries(Object.keys(FOLLOW_LAYERS).map((k) => [k, shown[k]]));
  setLayers({ ...(on ? FOLLOW_LAYERS : beforeFollow) });
  if (!on) {
    beforeFollow = null;
    if (followPin) followPin.visible = false;
  }
  if (moves.length) view(on ? "pathView" : mode);
}
export function jog(point) {
  stop();
  jogPoint = point;
  place();
}
export function block(on) {
  single = on;
}
export function planar(on) {
  if (on) stop();
  else {
    resize();
    place();
  }
}

// Handle for tests and screenshots: the camera and controls of this view.
export const viewer = {
  camera, controls, look, renderer, scene, render: () => render(),
  // Aim at the job from a direction (x, y, z) at `factor` times the job span.
  closeUp(direction = [0.5, -1, 0.9], factor = 1.6) {
    const d = new T.Vector3(...direction).normalize();
    controls.target.copy(center);
    camera.position.copy(center).addScaledVector(d, Math.max(span, 20) * factor);
    controls.update();
    look.touch();
    render();
  },
};

// Edges checkbox: on by default; hides the part, silhouette and machine edge lines together.
setEdgesVisible(scene, shown.showEdges);

// Collisions for the program come from the backend check when the app turns this on; the viewer then
// skips its own program scan (the machine-mesh check stays) and says "see Checks" in the status line.
let backendCollisions = false;
export function useBackendCollisions(on) {
  backendCollisions = !!on;
}

// A red ring and dot at a program point, drawn over everything, for a clicked finding. `point` is
// [x, y, z] in work coordinates or [x, y, z, aDeg]: with A the point is in the stock frame and is turned
// about X by +A like the stock is. null removes it. The camera never moves.
let findingMarker = null;
export function showMarker(point, label) {
  if (findingMarker) {
    findingMarker.traverse((o) => { o.geometry?.dispose(); o.material?.dispose(); });
    findingMarker.parent?.remove(findingMarker);
    findingMarker = null;
  }
  if (Array.isArray(point) && point.length >= 3 && point.slice(0, 3).every(Number.isFinite)) {
    const r = Math.max(2.5, span * 0.012);
    const mat = () => new T.MeshBasicMaterial({ color: 0xff2b2b, depthTest: false, transparent: true, opacity: 0.95 });
    const group = new T.Group();
    const ring = new T.Mesh(new T.TorusGeometry(r, r * 0.12, 12, 40), mat());
    const dot = new T.Mesh(new T.SphereGeometry(r * 0.25, 16, 12), mat());
    for (const o of [ring, dot]) { o.renderOrder = 10; o.userData.noEdges = true; group.add(o); }
    group.name = "finding marker";
    group.userData.label = label || "";
    const p = new T.Vector3(point[0], point[1], point[2]);
    if (Number.isFinite(point[3]) && point[3] !== 0) p.applyAxisAngle(new T.Vector3(1, 0, 0), (point[3] * Math.PI) / 180);
    group.position.copy(inScene(p.toArray()));
    group.quaternion.copy(camera.quaternion); // ring faces the camera when placed
    scene.add(group);
    findingMarker = group;
    if (label) renderer.domElement.setAttribute("aria-description", label);
  }
  render();
}
