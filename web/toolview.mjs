import * as T from "./vendor/three.module.js";
import { OrbitControls } from "./vendor/OrbitControls.js";
import { describeTool } from "./tool.mjs";

const COLORS = {
  cutter: 0xe7a42a,
  shank: 0xb8c9cd,
  "catalog shank": 0x8aa0a6,
  "catalog length": 0x6d868c,
  holder: 0x637982,
};

let canvas,
  stage,
  legend,
  unknown,
  scaleLabel,
  renderer,
  scene,
  camera,
  controls,
  assembly,
  grid,
  axes,
  labels = [],
  current = null,
  view = "iso",
  ready = false;

function $(id) {
  return document.getElementById(id);
}

export function makeToolCylinder(radius, height, color) {
  const mesh = new T.Mesh(
    new T.CylinderGeometry(radius, radius, Math.max(0.2, height), 48),
    new T.MeshStandardMaterial({
      color,
      roughness: 0.48,
      metalness: 0.22,
    }),
  );
  mesh.rotation.x = Math.PI / 2;
  return mesh;
}

export function makeToolProfile(profile, color) {
  const mesh = new T.Mesh(
    new T.LatheGeometry(profile.map(([r, z]) => new T.Vector2(r, z)), 48),
    new T.MeshStandardMaterial({ color, roughness: 0.48, metalness: 0.22, side: T.DoubleSide }),
  );
  mesh.rotation.x = Math.PI / 2;
  return mesh;
}

export function makeToolRing(radius) {
  const mesh = new T.Mesh(
    new T.TorusGeometry(radius, Math.max(0.25, radius * 0.06), 10, 48),
    new T.MeshStandardMaterial({
      color: 0xff9e26,
      roughness: 0.4,
      metalness: 0.1,
    }),
  );
  return mesh;
}

export function clearToolGroup(group) {
  if (!group) return;
  for (const child of [...group.children]) {
    child.geometry?.dispose();
    child.material?.dispose();
    group.remove(child);
  }
}

export function addDescribedParts(group, desc) {
  for (const part of desc.parts) {
    if (part.kind === "ring") {
      const mesh = makeToolRing(part.radius);
      mesh.position.z = part.z;
      group.add(mesh);
      continue;
    }
    const mesh = part.profile ? makeToolProfile(part.profile, COLORS[part.name] ?? 0xb8c9cd) : makeToolCylinder(
      part.radius,
      part.z1 - part.z0,
      COLORS[part.name] ?? 0xb8c9cd,
    );
    if (part.shankUnknown) {
      mesh.material.transparent = true;
      mesh.material.opacity = 0.45;
    }
    mesh.position.z = part.profile ? part.z0 : (part.z0 + part.z1) / 2;
    mesh.userData.part = part.name;
    group.add(mesh);
  }
}

function clearAssembly() {
  clearToolGroup(assembly);
}

function niceStep(span) {
  const raw = span / 6;
  const pow = 10 ** Math.floor(Math.log10(Math.max(raw, 0.1)));
  const n = raw / pow;
  return (n >= 5 ? 5 : n >= 2 ? 2 : 1) * pow;
}

function rebuildGrid(span) {
  if (grid) {
    scene.remove(grid);
    grid.geometry.dispose();
    grid.material.dispose();
  }
  const step = niceStep(span);
  const extent = Math.ceil(span / step) * step;
  const pts = [];
  for (let v = -extent; v <= extent + 1e-6; v += step) {
    pts.push(-extent, v, 0, extent, v, 0, v, -extent, 0, v, extent, 0);
  }
  const geo = new T.BufferGeometry();
  geo.setAttribute("position", new T.Float32BufferAttribute(pts, 3));
  grid = new T.LineSegments(
    geo,
    new T.LineBasicMaterial({ color: 0x245056, transparent: true, opacity: 0.7 }),
  );
  scene.add(grid);
  if (scaleLabel) scaleLabel.textContent = "Grid " + step + " mm · Z up · tip at Z0";
}

function fit(desc) {
  const height = Math.max(desc.height, desc.flute ?? 8, 12);
  const radius = Math.max(desc.radius, 4);
  const span = Math.max(height, radius * 4, 20);
  controls.target.set(0, 0, height * 0.45);
  const dist = span * 2.4;
  const dir =
    view === "side"
      ? new T.Vector3(0, -1, 0.08)
      : view === "top"
        ? new T.Vector3(0, -0.0001, 1)
        : new T.Vector3(0.85, -1.35, 0.72);
  camera.near = Math.max(0.05, span / 400);
  camera.far = Math.max(400, span * 40);
  camera.updateProjectionMatrix();
  camera.position.copy(controls.target).add(dir.setLength(dist));
  controls.update();
  rebuildGrid(span);
}

function placeLabels(desc) {
  for (const el of labels) el.remove();
  labels = [];
  if (!stage) return;
  const add = (text, x, y, z) => {
    const el = document.createElement("span");
    el.className = "toolLabel";
    el.textContent = text;
    el.dataset.x = x;
    el.dataset.y = y;
    el.dataset.z = z;
    stage.append(el);
    labels.push(el);
  };
  if (desc.diameter && desc.flute)
    add("Ø " + desc.diameter, desc.diameter / 2 + 1.2, 0, desc.flute * 0.45);
  if (desc.flute) add("flute " + desc.flute, -(desc.radius + 2), 0, desc.flute);
  if (desc.stickout) add("stickout " + desc.stickout, desc.radius + 2, 0, desc.stickout);
  else add("stickout unknown", desc.radius + 2, 0, Math.max(desc.flute ?? 6, 6));
  if (desc.holder && desc.stickout)
    add(
      desc.holderLength
        ? "holder Ø " + desc.holder
        : "holder Ø " + desc.holder + " · L ?",
      desc.holder / 2 + 1.5,
      0,
      desc.stickout + (desc.holderLength ? desc.holderLength * 0.5 : 0),
    );
}

function syncLabels() {
  if (!canvas || !camera) return;
  const w = canvas.clientWidth,
    h = canvas.clientHeight;
  for (const el of labels) {
    const p = new T.Vector3(+el.dataset.x, +el.dataset.y, +el.dataset.z).project(
      camera,
    );
    const visible = p.z > -1 && p.z < 1;
    el.hidden = !visible;
    el.style.left = ((p.x * 0.5 + 0.5) * w).toFixed(1) + "px";
    el.style.top = ((-p.y * 0.5 + 0.5) * h).toFixed(1) + "px";
  }
}

function render() {
  if (!ready) return;
  renderer.render(scene, camera);
  syncLabels();
}

function resize() {
  if (!ready || !canvas) return;
  const w = canvas.clientWidth,
    h = canvas.clientHeight;
  if (!w || !h) return;
  renderer.setSize(w, h, false);
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
  render();
}

function writeLegend(desc) {
  if (legend) {
    legend.replaceChildren(
      ...desc.parts.map((part) => {
        const p = document.createElement("p");
        p.textContent = part.label;
        return p;
      }),
    );
    if (!desc.parts.length) {
      const p = document.createElement("p");
      p.textContent = "No drawable cutter · enter diameter and flute length";
      legend.append(p);
    }
    for (const note of desc.notes) {
      const p = document.createElement("p");
      p.textContent = note;
      legend.append(p);
    }
  }
  if (unknown) {
    unknown.textContent = desc.missing.length
      ? "Unknown · " + desc.missing.join(" · ")
      : "";
  }
}

export function mountToolView() {
  if (ready) {
    resize();
    return;
  }
  canvas = $("toolCanvas");
  stage = $("toolStage");
  legend = $("toolLegend");
  unknown = $("toolUnknown");
  scaleLabel = $("toolScale");
  if (!canvas) return;
  scene = new T.Scene();
  scene.background = new T.Color(0x060d10);
  camera = new T.PerspectiveCamera(38, 1, 0.1, 2000);
  camera.up.set(0, 0, 1);
  renderer = new T.WebGLRenderer({ canvas, antialias: true });
  renderer.setPixelRatio(Math.min(2, devicePixelRatio));
  controls = new OrbitControls(camera, renderer.domElement);
  scene.add(new T.HemisphereLight(0xffffff, 0x82989d, 2));
  const key = new T.DirectionalLight(0xffffff, 1.4);
  key.position.set(40, -50, 80);
  scene.add(key);
  assembly = new T.Group();
  scene.add(assembly);
  axes = new T.AxesHelper(12);
  scene.add(axes);
  controls.addEventListener("change", render);
  new ResizeObserver(resize).observe(stage);
  for (const id of ["toolIso", "toolSide", "toolTop"]) {
    const button = $(id);
    if (!button) continue;
    button.onclick = () => {
      view = id === "toolSide" ? "side" : id === "toolTop" ? "top" : "iso";
      for (const other of ["toolIso", "toolSide", "toolTop"])
        $(other)?.classList.toggle("primary", other === id);
      if (current) fit(current);
      render();
    };
  }
  $("toolIso")?.classList.add("primary");
  ready = true;
  resize();
}

export function showTool(tool) {
  mountToolView();
  if (!ready) return describeTool(tool);
  const desc = describeTool(tool);
  current = desc;
  clearAssembly();
  addDescribedParts(assembly, desc);
  axes.scale.setScalar(Math.max(8, desc.radius * 1.6, (desc.height || 12) * 0.18));
  placeLabels(desc);
  writeLegend(desc);
  fit(desc);
  resize();
  render();
  return desc;
}
