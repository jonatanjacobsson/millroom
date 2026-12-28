// Shared look for the machine, part bench, chess and render views: tone mapping, a neutral
// environment made in code, one soft key light with a shadow camera fitted to the job, a contact
// shadow on the table, material presets and a procedural wood that runs along X through cut faces.
// Nothing is downloaded. Illustrative; never authorizes machining.
import * as T from "./vendor/three.module.js";
import { fatLines } from "./edges.mjs";
import { host } from "./viewhost.mjs";

// Slow or small devices get a smaller shadow map and no antialiasing-heavy extras.
export function quality(width = 1024) {
  const small = width < 600 || (typeof navigator !== "undefined" && (navigator.hardwareConcurrency || 8) <= 4);
  return { map: small ? 1024 : 2048, pixelRatio: Math.min(small ? 1.5 : 2, (typeof devicePixelRatio === "number" ? devicePixelRatio : 1)), small };
}

// A neutral studio made of lit boxes, turned into a reflection map. Z is up.
export function studioEnvironment(renderer) {
  const room = new T.Scene();
  room.background = new T.Color(0x6d767b);
  const add = (w, d, h, x, y, z, color, power) => {
    const m = new T.Mesh(new T.BoxGeometry(w, d, h), new T.MeshBasicMaterial({ color: new T.Color(color).multiplyScalar(power) }));
    m.position.set(x, y, z);
    room.add(m);
  };
  add(60, 60, 1, 0, 0, 22, 0xffffff, 5);
  add(1, 40, 14, -26, 0, 8, 0xfff0dd, 3.2);
  add(1, 40, 14, 26, 0, 8, 0xd9ecff, 2.2);
  add(40, 1, 12, 0, 26, 8, 0xffffff, 1.6);
  add(60, 60, 1, 0, 0, -12, 0x3a4144, 1);
  const pmrem = new T.PMREMGenerator(renderer);
  const texture = pmrem.fromScene(room, 0.04).texture;
  pmrem.dispose();
  room.traverse((o) => { o.geometry?.dispose(); o.material?.dispose(); });
  return texture;
}

export function createLook({ renderer, scene, shadowSize, groundZ = 0, intensity = 1, classic = false }) {
  const q = quality(renderer.domElement?.clientWidth || 1024);
  if (classic) {
    // The earlier flat look, kept for comparison and for very slow devices.
    scene.add(new T.HemisphereLight(0xffffff, 0x82989d, 2));
    for (const [x, y, z, v] of [[-500, -400, 1200, 2], [800, 500, 700, 1.3]]) {
      const light = new T.DirectionalLight(0xffffff, v);
      light.position.set(x, y, z);
      scene.add(light);
    }
    return { classic: true, quality: q, dirty: false, fit() {}, touch() {}, prepare() {} };
  }
  renderer.toneMapping = T.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 0.6 * intensity;
  renderer.outputColorSpace = T.SRGBColorSpace;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = T.PCFSoftShadowMap;
  renderer.shadowMap.autoUpdate = false; // refreshed only when geometry moves
  scene.environment = studioEnvironment(renderer);
  scene.environmentIntensity = 0.28;
  const key = new T.DirectionalLight(0xfff1de, 3 * intensity);
  key.castShadow = true;
  key.shadow.mapSize.set(shadowSize || q.map, shadowSize || q.map);
  key.shadow.radius = 5;
  key.shadow.bias = -0.0004;
  key.shadow.normalBias = 0.02;
  const fill = new T.DirectionalLight(0xcfe6ff, 0.35 * intensity);
  scene.add(key, key.target, fill);
  const catcher = new T.Mesh(new T.PlaneGeometry(1, 1), new T.ShadowMaterial({ opacity: 0.3, color: 0x0b0806 }));
  catcher.receiveShadow = true;
  catcher.name = "contact shadow";
  catcher.position.z = groundZ;
  catcher.renderOrder = -1;
  scene.add(catcher);
  const look = {
    key, fill, catcher, quality: q, dirty: true,
    // Fit the shadow camera to the job box, not the whole machine, so shadows stay sharp.
    // The light comes in low from the left: from high up, the gentle slopes of a relief all look the same.
    fit(box, direction = new T.Vector3(-0.92, -0.3, 0.66)) {
      const b = box.clone();
      const center = b.getCenter(new T.Vector3());
      const size = b.getSize(new T.Vector3());
      const radius = Math.max(size.length() / 2, 1);
      key.position.copy(center).addScaledVector(direction.clone().normalize(), radius * 3);
      key.target.position.copy(center);
      key.target.updateMatrixWorld();
      const cam = key.shadow.camera;
      cam.left = -radius * 1.15; cam.right = radius * 1.15;
      cam.top = radius * 1.15; cam.bottom = -radius * 1.15;
      cam.near = radius * 0.5; cam.far = radius * 6;
      // Bias in world units follows the texel size, so fine meshes neither acne nor peter-pan.
      const texel = (2 * radius * 1.15) / key.shadow.mapSize.x;
      key.shadow.normalBias = texel * 1.6;
      key.shadow.bias = -0.0002;
      cam.updateProjectionMatrix();
      fill.position.copy(center).add(new T.Vector3(radius * 2, radius * 2, -radius * 0.3));
      catcher.scale.set(radius * 6, radius * 6, 1);
      catcher.position.x = center.x;
      catcher.position.y = center.y;
      look.touch();
    },
    touch() { look.dirty = true; },
    // Call right before renderer.render: refreshes the shadow map only when something moved.
    prepare() {
      renderer.shadowMap.needsUpdate = look.dirty;
      look.dirty = false;
    },
  };
  return look;
}

// When to redraw the shadows of a machine that is followed live. They have to follow in every picture: a shadow that
// lags behind the router and then catches up makes its light jump. A device that cannot keep up (most pictures are
// left out because the last one is not done) gets `slow`: then nothing that moves takes shadows, and they follow twice
// a second on what stands still.
export function shadowPace() {
  let late = 0, at = -Infinity;
  return {
    slow: false,
    picture(shown) { late += 0.02 * ((shown ? 0 : 1) - late); if (late > 0.6) this.slow = true; },
    due(now) { if (this.slow && now - at < 400) return false; at = now; return true; },
  };
}
// How near the eye things are drawn. Depth is finest close to this, so half a millimetre leaves so little for the
// machine that faces close to each other flicker.
export const nearPlane = (distance, flat = false) => flat ? distance / 2 : Math.min(40, Math.max(0.5, distance * 0.03));

// Material presets. `kind` is steel, aluminium, paint, plastic, rubber or wood.
let classicMaterials = false;
export const setClassic = (on) => { classicMaterials = !!on; };
export function preset(kind, color) {
  if (classicMaterials) return { color, roughness: 0.55, metalness: 0.18 };
  const p = {
    steel: { roughness: 0.3, metalness: 0.95, envMapIntensity: 1.1 },
    aluminium: { roughness: 0.38, metalness: 0.9, envMapIntensity: 1 },
    paint: { roughness: 0.42, metalness: 0.15, envMapIntensity: 0.8 },
    plastic: { roughness: 0.38, metalness: 0, envMapIntensity: 0.7 },
    rubber: { roughness: 0.85, metalness: 0, envMapIntensity: 0.3 },
    wood: { roughness: 0.62, metalness: 0, envMapIntensity: 0.55 },
  }[kind] || { roughness: 0.5, metalness: 0.2 };
  return { color, ...p };
}

// Wood from a 3D function of the object position, so the same grain shows on cut faces.
// Grain lines run along X. Faces not on the original stock box are shown fresher (lighter, warmer).
export function woodMaterial({ box, base = 0xc4924a, fresh = 0.16, flat = false, closed = false, round = box ? 0 : -1 } = {}) {
  const m = new T.MeshStandardMaterial({ color: base, roughness: 0.62, metalness: 0, envMapIntensity: 0.55, flatShading: flat });
  // Closed solids cast their back faces into the shadow map, which removes self-shadow acne.
  if (closed) m.shadowSide = T.BackSide;
  const lo = box ? box.min.clone() : new T.Vector3(-1e9, -1e9, -1e9);
  const hi = box ? box.max.clone() : new T.Vector3(1e9, 1e9, 1e9);
  m.userData.wood = { uLo: { value: lo }, uHi: { value: hi }, uFresh: { value: fresh }, uRound: { value: round } };
  m.onBeforeCompile = (shader) => {
    Object.assign(shader.uniforms, m.userData.wood);
    shader.vertexShader = shader.vertexShader
      .replace("#include <common>", "#include <common>\nvarying vec3 vObj;")
      .replace("#include <begin_vertex>", "#include <begin_vertex>\nvObj = position;");
    shader.fragmentShader = shader.fragmentShader
      .replace("#include <common>", `#include <common>
varying vec3 vObj; uniform vec3 uLo; uniform vec3 uHi; uniform float uFresh; uniform float uRound;
float h21(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float vn(vec2 p){ vec2 i = floor(p), f = fract(p); f = f*f*(3.0-2.0*f);
  return mix(mix(h21(i), h21(i+vec2(1,0)), f.x), mix(h21(i+vec2(0,1)), h21(i+vec2(1,1)), f.x), f.y); }`)
      .replace("#include <color_fragment>", `#include <color_fragment>
{
  // long streaks along X: noise stretched in x, rings in the y-z section
  float wob = vn(vec2(vObj.x * 0.006, vObj.y * 0.05 + vObj.z * 0.05)) * 6.0;
  float ring = sin((vObj.y * 0.55 + vObj.z * 0.8 + wob) * 1.6);
  float fine = vn(vec2(vObj.x * 0.02, vObj.y * 1.9 + vObj.z * 1.9));
  float g = 0.5 + 0.5 * ring;
  vec3 onBox = step(abs(vObj - uLo), vec3(0.05)) + step(abs(vObj - uHi), vec3(0.05));
  float original = min(1.0, onBox.x + onBox.y + onBox.z);
  // Fainter where wood was cut: strong streaks hide a shallow relief.
  diffuseColor.rgb *= 0.95 + (0.14 * (g - 0.5) + 0.08 * (fine - 0.5)) * mix(0.4, 1.0, original);
  diffuseColor.rgb = mix(diffuseColor.rgb * vec3(1.0 + uFresh, 1.0 + uFresh * 0.8, 1.0 + uFresh * 0.3), diffuseColor.rgb, original);
  // Darker the deeper it is cut, so that a shallow relief shows. uRound: radius of a bar, 0 for a board, -1 for neither.
  float below = uRound > 0.0 ? uRound - length(vObj.yz) : uHi.z - vObj.z;
  float deep = uRound < 0.0 ? 0.0 : 1.0 - exp(-max(0.0, below) / 4.0);
  diffuseColor.rgb *= mix(vec3(1.0), vec3(0.50, 0.40, 0.32), deep * (1.0 - original));
}`);
  };
  m.customProgramCacheKey = () => "wood-v3";
  return m;
}


// Weld coincident vertices (1e-4 mm): returns the first index of each position. Shared by the crease
// normals and the edge finder; cached per position array.
const welds = new WeakMap();
export function weld(positions) {
  const hit = welds.get(positions);
  if (hit) return hit;
  const n = positions.length / 3, canon = new Uint32Array(n), buckets = new Map();
  const q = new Int32Array(n * 3);
  for (let i = 0; i < n * 3; i++) q[i] = Math.round(positions[i] * 1e4);
  for (let i = 0; i < n; i++) {
    const h = ((q[i * 3] * 73856093) ^ (q[i * 3 + 1] * 19349663) ^ (q[i * 3 + 2] * 83492791)) | 0;
    let list = buckets.get(h), found = -1;
    if (list === undefined) buckets.set(h, (list = []));
    else for (const j of list) if (q[j * 3] === q[i * 3] && q[j * 3 + 1] === q[i * 3 + 1] && q[j * 3 + 2] === q[i * 3 + 2]) { found = j; break; }
    if (found < 0) { list.push(i); found = i; }
    canon[i] = found;
  }
  welds.set(positions, canon);
  return canon;
}

// The slope of a V groove or a carving comes from the stock grid as a stair of small level and upright faces.
// Marks those faces: narrow one way, and lower than a real pocket wall. They are drawn as the slope they stand for.
const STEP_MM = 1;
export function stairSteps(positions, indices) {
  const out = new Uint8Array(indices.length / 3);
  let top = -Infinity;
  for (let i = 2; i < positions.length; i += 3) top = Math.max(top, positions[i]);
  for (let t = 0; t < out.length; t++) {
    const [a, b, c] = [0, 1, 2].map((k) => indices[t * 3 + k] * 3);
    const u = [0, 1, 2].map((k) => positions[b + k] - positions[a + k]), v = [0, 1, 2].map((k) => positions[c + k] - positions[a + k]);
    const area = Math.hypot(u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]);
    const long = Math.max(Math.hypot(...u), Math.hypot(...v), Math.hypot(u[0] - v[0], u[1] - v[1], u[2] - v[2])) || 1;
    const low = Math.min(positions[a + 2], positions[b + 2], positions[c + 2]);
    const high = Math.max(positions[a + 2], positions[b + 2], positions[c + 2]) - low;
    if (low > top - 1e-4) continue; // the untouched top: its border to the cut is a real edge
    out[t] = area / long < STEP_MM && high < STEP_MM ? 1 : 0;
  }
  return out;
}

// Feature edges from true creases only: a seam is drawn where the two faces meet at more than
// `angle` degrees, plus open boundaries. Triangle diagonals never qualify. Positions are welded.
export function featureEdges(positions, indices, angle = 30, maxRatio = Infinity) {
  const canon = weld(positions);
  const tris = indices.length / 3, normals = new Float32Array(tris * 3);
  for (let t = 0; t < tris; t++) {
    const a = canon[indices[t * 3]], b = canon[indices[t * 3 + 1]], c = canon[indices[t * 3 + 2]];
    const ux = positions[b * 3] - positions[a * 3], uy = positions[b * 3 + 1] - positions[a * 3 + 1], uz = positions[b * 3 + 2] - positions[a * 3 + 2];
    const vx = positions[c * 3] - positions[a * 3], vy = positions[c * 3 + 1] - positions[a * 3 + 1], vz = positions[c * 3 + 2] - positions[a * 3 + 2];
    const nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
    const l = Math.hypot(nx, ny, nz) || 1;
    normals.set([nx / l, ny / l, nz / l], t * 3);
  }
  const cos = Math.cos((angle * Math.PI) / 180), out = [];
  const faces = new Map();
  for (let t = 0; t < tris; t++) {
    const a = canon[indices[t * 3]], b = canon[indices[t * 3 + 1]], c = canon[indices[t * 3 + 2]];
    for (const [p, q] of [[a, b], [b, c], [c, a]]) {
      if (p === q) continue;
      const k = p < q ? p * 4294967296 + q : q * 4294967296 + p;
      let e = faces.get(k);
      if (!e) faces.set(k, (e = { p, q, t: [] }));
      e.t.push(t);
    }
  }
  const sharp = [];
  for (const e of faces.values()) {
    const [s, u] = e.t;
    if (e.t.length === 2 && normals[s * 3] * normals[u * 3] + normals[s * 3 + 1] * normals[u * 3 + 1] + normals[s * 3 + 2] * normals[u * 3 + 2] >= cos) continue;
    sharp.push(e);
  }
  // A noisy or stair-stepped surface would be all creases: draw nothing rather than speckle.
  if (sharp.length > maxRatio * tris) return new Float32Array(0);
  const steps = Number.isFinite(maxRatio) ? stairSteps(positions, indices) : null;
  for (const { p, q, t } of sharp) {
    if (steps && t.every((f) => steps[f])) continue;
    out.push(positions[p * 3], positions[p * 3 + 1], positions[p * 3 + 2], positions[q * 3], positions[q * 3 + 1], positions[q * 3 + 2]);
  }
  return new Float32Array(out);
}

// Normals that keep flat areas flat, curved ones smooth and edges sharp: each corner averages only
// the faces within `angle` degrees of its own face. Returns a non-indexed geometry.
export function creaseArrays(positions, indices, angle = 30, steps = null) {
  const tris = indices.length / 3;
  const canon = weld(positions);
  const fn = new Float32Array(tris * 3), fa = new Float32Array(tris);
  const around = new Map();
  for (let t = 0; t < tris; t++) {
    const a = indices[t * 3], b = indices[t * 3 + 1], c = indices[t * 3 + 2];
    const ux = positions[b * 3] - positions[a * 3], uy = positions[b * 3 + 1] - positions[a * 3 + 1], uz = positions[b * 3 + 2] - positions[a * 3 + 2];
    const vx = positions[c * 3] - positions[a * 3], vy = positions[c * 3 + 1] - positions[a * 3 + 1], vz = positions[c * 3 + 2] - positions[a * 3 + 2];
    const nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
    const l = Math.hypot(nx, ny, nz);
    fa[t] = l / 2;
    fn.set(l ? [nx / l, ny / l, nz / l] : [0, 0, 1], t * 3);
    for (const v of [a, b, c]) {
      const k = canon[v];
      let list = around.get(k);
      if (!list) around.set(k, (list = []));
      list.push(t);
    }
  }
  const cos = Math.cos((angle * Math.PI) / 180);
  const pos = new Float32Array(tris * 9), nor = new Float32Array(tris * 9);
  for (let t = 0; t < tris; t++) {
    for (let k = 0; k < 3; k++) {
      const v = indices[t * 3 + k];
      let x = 0, y = 0, z = 0;
      for (const u of around.get(canon[v])) {
        const d = fn[t * 3] * fn[u * 3] + fn[t * 3 + 1] * fn[u * 3 + 1] + fn[t * 3 + 2] * fn[u * 3 + 2];
        if (d >= cos || (steps && steps[t] && steps[u])) { x += fn[u * 3] * fa[u]; y += fn[u * 3 + 1] * fa[u]; z += fn[u * 3 + 2] * fa[u]; }
      }
      const l = Math.hypot(x, y, z) || 1;
      pos.set([positions[v * 3], positions[v * 3 + 1], positions[v * 3 + 2]], t * 9 + k * 3);
      nor.set([x / l, y / l, z / l], t * 9 + k * 3);
    }
  }
  return { positions: pos, normals: nor };
}

export function creasedGeometry(positions, indices, angle = 30, steps = null) {
  const { positions: pos, normals: nor } = creaseArrays(positions, indices, angle, steps);
  const g = new T.BufferGeometry();
  g.setAttribute("position", new T.BufferAttribute(pos, 3));
  g.setAttribute("normal", new T.BufferAttribute(nor, 3));
  return g;
}

export function linesFrom(array, { color = 0x1a1410, opacity = 0.9, width = 1.6 } = {}) {
  return fatLines(array, { color, opacity, width });
}

export function edgeLines(positions, indices, { angle = 30, color = 0x1a1410, opacity = 0.9, width = 1.6, maxRatio = Infinity } = {}) {
  return fatLines(featureEdges(positions, indices, angle, maxRatio), { color, opacity, width });
}

// Edges of any BufferGeometry (boxes, cylinders, STL parts), for machine and fixtures: thinner and fainter.
export function geometryEdges(geometry, { angle = 35, color = 0x0b1418, opacity = 0.55, width = 1 } = {}) {
  const pos = geometry.attributes.position.array;
  const idx = geometry.index ? geometry.index.array : Uint32Array.from({ length: pos.length / 3 }, (_, i) => i);
  return edgeLines(pos, idx, { angle, color, opacity, width });
}

// Edge lines for a large mesh, computed in a worker so the page never stalls. Resolves a Float32Array.
let edgeWorker = null;
const edgeJobs = new Map();
let edgeId = 0;
export function computeEdges(positions, indices, angle = 30, maxRatio = Infinity) {
  if (indices.length / 3 < 15000 || typeof Worker === "undefined")
    return Promise.resolve(featureEdges(positions, indices, angle, maxRatio));
  if (!edgeWorker) {
    edgeWorker = host.lookWorker();
    edgeWorker.onmessage = ({ data }) => {
      const job = edgeJobs.get(data.id);
      edgeJobs.delete(data.id);
      if (!job) return;
      if (data.error) job.reject(Error(data.error)); else job.resolve(data.edges);
    };
  }
  return new Promise((resolve, reject) => {
    const id = ++edgeId;
    edgeJobs.set(id, { resolve, reject });
    edgeWorker.postMessage({ id, positions: positions.slice(), indices: indices.slice(), angle, maxRatio, mode: "edges" });
  });
}
