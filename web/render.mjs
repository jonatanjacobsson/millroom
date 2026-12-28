import * as T from "./vendor/three.module.js";
import { OrbitControls } from "./vendor/OrbitControls.js";
import { segments, rotaryPath } from "./toolpath.mjs";
import { createLook, creasedGeometry, edgeLines } from "./look.mjs";

const $ = selector => document.querySelector(selector);
const canvas = $("canvas");
const renderer = new T.WebGLRenderer({canvas, antialias:true, alpha:true});
const camera = new T.PerspectiveCamera(38,1,0.1,1000);
camera.up.set(0,0,1);
const controls = new OrbitControls(camera,canvas);
const scene = new T.Scene();
const group = new T.Group();
scene.add(group);
const look = createLook({renderer,scene,groundZ:-1e4});
renderer.setPixelRatio(look.quality.pixelRatio);
function draw() {
  look.prepare();
  renderer.render(scene,camera);
}
controls.addEventListener("change",draw);
new ResizeObserver(()=>{
  camera.aspect = canvas.clientWidth/canvas.clientHeight;
  camera.updateProjectionMatrix();
  renderer.setSize(canvas.clientWidth,canvas.clientHeight,false);
  draw();
}).observe(canvas);
async function get(path) {
  const response = await fetch("/api/render/"+path);
  const data = await response.json();
  if (!response.ok) throw Error(data.error);
  return data;
}
function solid(mesh) {
  // Crease-aware normals: flat faces flat, curves smooth, edges drawn only at true creases.
  const positions = Float32Array.from(mesh.positions), indices = Uint32Array.from(mesh.indices);
  const m = new T.Mesh(creasedGeometry(positions,indices,30),
    new T.MeshStandardMaterial({color:0x83aabd,roughness:.45,metalness:.1,envMapIntensity:.7,side:T.DoubleSide}));
  m.castShadow = m.receiveShadow = true;
  m.add(edgeLines(positions,indices,{angle:30,color:0x0a1218,opacity:.9,width:1.6}));
  return m;
}
function display(data) {
  for (const child of group.children) {
    child.traverse(o=>{o.geometry?.dispose();o.material?.dispose();});
  }
  group.clear();
  const part = solid(data.mesh), blank = solid(data.blank);
  group.add(part,blank);
  const fit = new T.Box3().setFromObject(blank);
  look.catcher.position.z = fit.min.z-.05;
  look.fit(fit);
  const lines = [];
  for (const move of segments(data.report).filter(m=>!m.rapid)) {
    const points = data.rotary ? rotaryPath(move) : [move.from,move.to];
    for (let i=1;i<points.length;i++) lines.push(...points[i-1],...points[i]);
  }
  const geo = new T.BufferGeometry();
  geo.setAttribute("position",new T.Float32BufferAttribute(lines,3));
  const path = new T.LineSegments(geo,new T.LineBasicMaterial({color:0xff9c38,depthTest:false}));
  path.renderOrder = 1;
  group.add(path);
  const targets = data.probes.map(([p,n,d])=>new T.Vector3(...p).addScaledVector(new T.Vector3(...n),d));
  const marks = new T.Points(new T.BufferGeometry().setFromPoints(targets),
    new T.PointsMaterial({color:0x63ffe1,size:9,sizeAttenuation:false,depthTest:false}));
  marks.renderOrder = 2;
  group.add(marks);
  function layers() {
    part.visible = $("#layer").selectedIndex===0;
    blank.visible = $("#layer").selectedIndex===1;
    path.visible = $("#path").checked;
    marks.visible = $("#probes").checked;
    draw();
  }
  for (const el of document.querySelectorAll("input,select")) el.onchange = layers;
  const box = new T.Box3().setFromObject(blank);
  $("#reset").onclick = ()=>{
    box.getCenter(controls.target);
    const distance = box.getSize(new T.Vector3()).length()*Math.max(1,1/camera.aspect);
    camera.position.copy(controls.target).addScaledVector(new T.Vector3(.55,-.95,1.25),distance);
    controls.update();
    layers();
  };
  $("#reset").onclick();
}
let current;
async function select(summary,row,button) {
  current=button;
  for (const b of document.querySelectorAll("nav button")) b.classList.toggle("active",b===button);
  $("#title").textContent = row.failures.length ? "Geometry failed" : "Geometry passed";
  $("#checks").textContent = row.failures.join("\n");
  $("pre").textContent = $("#meta").textContent = "";
  group.visible=false;
  draw();
  try {
    const data = await get(summary.run+"/"+row.name);
    if (current!==button) return;
    group.visible=true;
    display(data);
    $("pre").textContent = data.source;
    $("#meta").textContent = [summary.run,row.kernel,row.removed?.toFixed(2)+" mm³ removed",
      data.rotary ? "A about X · sampled · provisional" : "XYZ",...(row.limitations||[])].join(" · ");
    $("#checks").textContent = [...row.failures,
      ...(row.expected ? ["Volume · "+row.expected.toFixed(2)+" → "+row.removed.toFixed(2)+" mm³"] : []),
      ...(row.removed_delta != null ? ["Change · "+row.removed_delta.toFixed(3)+" mm³ · "+(row.same_nc?"same NC":"NC changed")] : []),
      ...(row.readings||[]).map(({expected,actual},i)=>"P"+(i+1)+"  "+expected+" → "+(actual?.toFixed(3)??"miss")+" mm"),
      "NC review · "+row.status,...data.report.errors,"Missing · "+data.report.missing.join(", "),
      "SHA-256 · "+row.sha256].join("\n");
  } catch(e) {
    if (current===button) $("#checks").textContent += "\n"+e.message;
  }
}
const summary = await get("latest");
for (const row of summary.cases) {
  const b = document.createElement("button");
  b.textContent = (row.failures.length ? "× " : "✓ ")+row.name;
  b.onclick = ()=>select(summary,row,b);
  $("nav").append(b);
}
if (summary.cases.length) $("nav button").click();
else $("#state").textContent="Generate the first offline run with scripts/millroom render-tests";
