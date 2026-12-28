// Screen-space edge lines: quads of constant pixel width (WebGL ignores LineBasicMaterial.linewidth),
// pulled slightly toward the eye so they sit on the surface without flicker, hidden where the surface
// hides them. Also a silhouette outline for curved parts (inverted hull, constant pixel width).
// Illustrative; never authorizes machining.
import * as T from "./vendor/three.module.js";

export const edgeState = { on: true };

const VERT = `
attribute vec2 corner; attribute vec3 a; attribute vec3 b;
uniform vec2 uRes; uniform float uWidth; uniform float uPull; uniform float uNear;
void main() {
  vec4 va = modelViewMatrix * vec4(a, 1.0), vb = modelViewMatrix * vec4(b, 1.0);
  va.xyz *= 1.0 - uPull; vb.xyz *= 1.0 - uPull;
  float n = -uNear;
  if (va.z > n && vb.z > n) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  if (va.z > n) va = mix(va, vb, (n - va.z) / (vb.z - va.z));
  if (vb.z > n) vb = mix(vb, va, (n - vb.z) / (va.z - vb.z));
  vec4 ca = projectionMatrix * va, cb = projectionMatrix * vb;
  vec2 sa = ca.xy / ca.w * uRes * 0.5, sb = cb.xy / cb.w * uRes * 0.5;
  vec2 d = sb - sa; float l = length(d);
  d = l > 1e-4 ? d / l : vec2(1.0, 0.0);
  vec2 nrm = vec2(-d.y, d.x);
  vec4 c = mix(ca, cb, corner.x);
  vec2 px = nrm * corner.y * uWidth * 0.5 + d * (corner.x * 2.0 - 1.0) * uWidth * 0.5;
  gl_Position = c + vec4(px / (uRes * 0.5) * c.w, 0.0, 0.0);
}`;
const FRAG = `
uniform vec3 uColor; uniform float uOpacity;
void main() { gl_FragColor = vec4(uColor, uOpacity); }`;

const corners = new Float32Array([0, -1, 1, -1, 1, 1, 0, 1]);
const tmp = new T.Vector2();

// `segments` is a Float32Array of x0 y0 z0 x1 y1 z1 ... `width` is in CSS pixels.
export function fatLines(segments, { color = 0x1a1410, opacity = 0.9, width = 1.6, pull = 0.0012 } = {}) {
  const g = new T.InstancedBufferGeometry();
  g.setAttribute("corner", new T.BufferAttribute(corners, 2));
  g.setIndex([0, 1, 2, 0, 2, 3]);
  const buf = new T.InstancedInterleavedBuffer(segments, 6);
  g.setAttribute("a", new T.InterleavedBufferAttribute(buf, 3, 0));
  g.setAttribute("b", new T.InterleavedBufferAttribute(buf, 3, 3));
  g.instanceCount = segments.length / 6;
  const uniforms = {
    uRes: { value: new T.Vector2(1, 1) }, uWidth: { value: width }, uPull: { value: pull }, uNear: { value: 0.3 },
    uColor: { value: new T.Color(color) }, uOpacity: { value: opacity },
  };
  const material = new T.ShaderMaterial({
    vertexShader: VERT, fragmentShader: FRAG, uniforms, transparent: opacity < 1, depthWrite: false, depthTest: true,
    side: T.DoubleSide,
  });
  const mesh = new T.Mesh(g, material);
  mesh.frustumCulled = false;
  mesh.name = "feature edges";
  mesh.renderOrder = 2;
  mesh.userData.edges = true;
  mesh.userData.width = width;
  mesh.visible = edgeState.on;
  mesh.onBeforeRender = (renderer, scene, camera) => {
    renderer.getDrawingBufferSize(tmp);
    uniforms.uRes.value.copy(tmp);
    uniforms.uWidth.value = mesh.userData.width * renderer.getPixelRatio();
    uniforms.uNear.value = camera.near;
  };
  return mesh;
}

const SIL_VERT = `
uniform vec2 uRes; uniform float uWidth; uniform float uPush;
void main() {
  vec4 mv = modelViewMatrix * vec4(position, 1.0);
  mv.xyz *= 1.0 + uPush; // away from the eye: only the fringe beyond the front surface stays visible
  vec4 c = projectionMatrix * mv;
  vec3 nv = normalMatrix * normal;
  vec2 n2 = (projectionMatrix * vec4(nv, 0.0)).xy * uRes;
  float l = length(n2);
  n2 = l > 1e-6 ? n2 / l : vec2(0.0);
  gl_Position = c + vec4(n2 * uWidth / (uRes * 0.5) * c.w, 0.0, 0.0);
}`;

// Outline of a smooth part: the same geometry, back faces only, pushed outward by `width` pixels.
export function silhouette(geometry, { color = 0x1a1410, width = 1.8, push = 0.012 } = {}) {
  const uniforms = { uRes: { value: new T.Vector2(1, 1) }, uWidth: { value: width }, uPush: { value: push }, uColor: { value: new T.Color(color) } };
  const material = new T.ShaderMaterial({
    vertexShader: SIL_VERT,
    fragmentShader: "uniform vec3 uColor; void main(){ gl_FragColor = vec4(uColor, 1.0); }",
    uniforms, side: T.BackSide,
  });
  const mesh = new T.Mesh(geometry, material);
  mesh.name = "silhouette";
  mesh.userData.edges = true;
  mesh.userData.width = width;
  mesh.visible = edgeState.on;
  mesh.frustumCulled = false;
  mesh.onBeforeRender = (renderer) => {
    renderer.getDrawingBufferSize(tmp);
    uniforms.uRes.value.copy(tmp);
    uniforms.uWidth.value = mesh.userData.width * renderer.getPixelRatio();
  };
  return mesh;
}

// Keep a silhouette's geometry equal to its parent's whenever the parent's geometry is replaced.
export function linkSilhouette(parent, hull) {
  let current = parent.geometry;
  Object.defineProperty(parent, "geometry", {
    configurable: true,
    get: () => current,
    set: (g) => { current = g; hull.geometry = g; },
  });
  parent.add(hull);
}

export function setEdgesVisible(root, on) {
  edgeState.on = on;
  root.traverse((o) => { if (o.userData?.edges) o.visible = on; });
}
