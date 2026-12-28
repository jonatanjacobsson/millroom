import {readFileSync} from "node:fs";
import * as T from "../web/vendor/three.module.js";
import {segments, rotaryPath} from "../web/toolpath.mjs";

const scene = JSON.parse(readFileSync(process.argv[2]));
const failures = [];
const paths = segments(scene.report);
if (paths.length !== scene.segments.length || paths.some((p,i) =>
  Object.keys(scene.segments[i]).some(k => JSON.stringify(p[k]) !== JSON.stringify(scene.segments[i][k] ?? undefined))))
  failures.push("Viewer and CAD segments differ");
const geometry = new T.BufferGeometry();
geometry.setAttribute("position", new T.Float32BufferAttribute(scene.mesh.positions,3));
geometry.setIndex(scene.mesh.indices);
const solid = new T.Mesh(geometry, new T.MeshBasicMaterial({side:T.DoubleSide}));
const cuts = [];
for (const move of paths.filter(p => !p.rapid)) {
  const points = scene.rotary ? rotaryPath(move) : [move.from, move.to];
  for (let i = 1; i < points.length; i++) {
    cuts.push(new T.Line3(new T.Vector3(...points[i-1]), new T.Vector3(...points[i])));
  }
}
const readings = scene.probes.map(([point,normal,expected],i)=>{
  const axis = new T.Vector3(...normal);
  const start = new T.Vector3(...point).addScaledVector(axis,100);
  const hit = new T.Raycaster(start,axis.clone().negate()).intersectObject(solid)[0];
  const actual = hit ? 100-hit.distance : null;
  if (actual===null || Math.abs(actual-expected)>0.1) failures.push("Surface probe "+(i+1));
  if (scene.rotary && expected < 10) {
    const target = new T.Vector3(...point).addScaledVector(axis, expected);
    if (!cuts.some(line => line.closestPointToPoint(target, true, new T.Vector3())
        .distanceTo(target) < 0.001)) failures.push("Rotary path probe "+(i+1));
  }
  return {expected,actual};
});
console.log(JSON.stringify({failures,readings}));
