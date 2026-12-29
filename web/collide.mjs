// Swept mesh collision using three-mesh-bvh. Illustrative geometry only.
import { squareBar } from "./rotaryview.mjs";
import * as T from "./vendor/three.module.js";
import { MeshBVH } from "./vendor/three-mesh-bvh.module.js";
import {
  along,
  boxFixtures,
  poseAt,
  sampleCount,
  setupTool,
  toolFrame,
  yieldTick,
} from "./sim.mjs";
import { rotaryUnitBodies, dims as rotaryDims } from "./rotaryunit.mjs";
import { geometryFor } from "./setupgeo.mjs";
import { headBodies, plateBox } from "./setupunit.mjs";

const Y = new T.Vector3(0, 1, 0);
const tmpAxis = new T.Vector3();
const tmpMat = new T.Matrix4();
const tmpPos = new T.Vector3();
const tmpQuat = new T.Quaternion();
const tmpScale = new T.Vector3(1, 1, 1);
const rayDir = new T.Vector3(1, 0.137, 0.271).normalize();
const ray = new T.Ray();

function indexed(geometry) {
  if (!geometry.index) {
    const n = geometry.getAttribute("position").count;
    const idx = n > 65535 ? new Uint32Array(n) : new Uint16Array(n);
    for (let i = 0; i < n; i++) idx[i] = i;
    geometry.setIndex(new T.BufferAttribute(idx, 1));
  }
  geometry.boundsTree = new MeshBVH(geometry);
  return geometry;
}

function boxGeometry(box) {
  const g = new T.BoxGeometry(
    box[3] - box[0],
    box[4] - box[1],
    box[5] - box[2],
  );
  g.translate((box[0] + box[3]) / 2, (box[1] + box[4]) / 2, (box[2] + box[5]) / 2);
  return indexed(g);
}

function orientedBox(size, center, rotationX = 0) {
  const g = new T.BoxGeometry(size[0], size[1], size[2]);
  if (rotationX) g.rotateX(rotationX);
  g.translate(...center);
  return indexed(g);
}

function cylinderX(radius, x0, x1, radial = 32) {
  const g = new T.CylinderGeometry(radius, radius, x1 - x0, radial);
  g.rotateZ(Math.PI / 2);
  g.translate((x0 + x1) / 2, 0, 0);
  return indexed(g);
}

function cylinderY(radius, height, radial = 20) {
  return indexed(new T.CylinderGeometry(radius, radius, height, radial));
}

function stockGeometry(stock, rotary, section) {
  if (!rotary) return boxGeometry(stock);
  if (section?.width) return indexed(squareBar(T, stock, section));
  return cylinderX(stock[4], stock[0], stock[3], 48);
}

function obstacle(name, geometry, role) {
  geometry.computeBoundingBox();
  return { name, geometry, role, box: geometry.boundingBox };
}

function contains(obstacle, point) {
  if (!obstacle.box.containsPoint(tmpPos.set(...point))) return false;
  ray.origin.set(...point);
  ray.direction.copy(rayDir);
  const hits = obstacle.geometry.boundsTree.raycast(ray, T.DoubleSide);
  const unique = [];
  for (const hit of hits) {
    if (!unique.some((d) => Math.abs(d - hit.distance) < 1e-4))
      unique.push(hit.distance);
  }
  return unique.length % 2 === 1;
}

const toolBox = new T.Box3();
const toolSphere = new T.Sphere();
function hits(obstacle, geometry, matrix) {
  if (!geometry.boundsTree) geometry.boundsTree = new MeshBVH(geometry);
  if (!geometry.boundingBox) geometry.computeBoundingBox();
  toolBox.copy(geometry.boundingBox).applyMatrix4(matrix);
  if (!toolBox.intersectsBox(obstacle.box)) return false;
  return obstacle.geometry.boundsTree.intersectsGeometry(geometry, matrix);
}

function maybeContains(obstacle, geometry, matrix, probe) {
  if (contains(obstacle, probe)) return true;
  toolBox.copy(geometry.boundingBox).applyMatrix4(matrix);
  toolBox.getBoundingSphere(toolSphere);
  return contains(obstacle, toolSphere.center.toArray());
}

function placeCylinder(mesh, tip, axis, z0, z1) {
  tmpAxis.set(...axis).normalize();
  tmpQuat.setFromUnitVectors(Y, tmpAxis);
  const mid = along(tip, axis, (z0 + z1) / 2);
  tmpPos.set(...mid);
  tmpScale.set(1, 1, 1);
  tmpMat.compose(tmpPos, tmpQuat, tmpScale);
  mesh.matrix.copy(tmpMat);
  mesh.matrixWorld.copy(tmpMat);
}

function makeToolMeshes(tool) {
  return {
    cutter: cylinderY(tool.radius, Math.max(0.2, tool.flute)),
    shank: cylinderY(tool.shankRadius, Math.max(0.2, tool.stickout - tool.flute)),
    holder: cylinderY(tool.holderRadius, tool.holderLength),
  };
}

function addFinding(findings, seen, line, text) {
  const key = line + " " + text;
  if (seen.has(key)) return;
  seen.add(key);
  findings.push("L" + line + " " + text);
}

export function buildObstacles({ job, rotary, geo = geometryFor(job) }) {
  const obstacles = [];
  obstacles.push({
    ...obstacle("stock", stockGeometry(job.stock, rotary, job.section), "stock"),
    rotaryRadius: rotary ? job.stock[4] : null,
  });
  // Rotating bodies are static in stock coordinates; fixed bodies stay in machine coordinates.
  const unit = rotary ? rotaryUnitBodies(job.stock, { geo }) : null;
  const fixtures = rotary
    ? [...unit.rotating, ...unit.fixed]
    : boxFixtures(job.fixtures);
  for (const fixture of fixtures) {
    const geometry =
      fixture.kind === "oriented-box"
        ? orientedBox(fixture.size, fixture.center, fixture.rotationX)
        : fixture.kind === "box"
          ? boxGeometry(fixture.box)
          : cylinderX(fixture.radius, fixture.x0, fixture.x1);
    const item = obstacle(
      fixture.estimate ? fixture.name + " (estimated size)" : fixture.name,
      geometry,
      "fixture",
    );
    if (fixture.group === "fixed") item.machineFrame = true;
    obstacles.push(item);
  }
  // Envelope for the Z plate test: bodies that turn with A are covered by their full revolution.
  if (!rotary) {
    for (const item of obstacles) {
      const b = item.box;
      item.env = { min: [b.min.x, b.min.y, b.min.z], max: [b.max.x, b.max.y, b.max.z] };
    }
  } else {
    for (const item of obstacles) {
      const b = item.box;
      const r = item.machineFrame
        ? null
        : Math.max(Math.abs(b.min.y), Math.abs(b.max.y), Math.abs(b.min.z), Math.abs(b.max.z));
      item.env = r === null
        ? { min: [b.min.x, b.min.y, b.min.z], max: [b.max.x, b.max.y, b.max.z] }
        : { min: [b.min.x, -r, -r], max: [b.max.x, r, r] };
    }
  }
  return obstacles;
}

// Table surface in job coordinates: stock bottom for planar jobs, centre height below the A axis for rotary.
const tableZOf = (job, rotary) => (rotary ? -rotaryDims.centerHeight : job.stock[2]);

// The Z plate keeps its height above the table and follows the cutter in X and Y only.
function plateHits(geo, tableZ, point, obstacles, line, findings, seen) {
  const p = plateBox(point, geo, tableZ);
  for (const item of obstacles) {
    const e = item.env;
    if (!e) continue;
    if (p.min[0] < e.max[0] && p.max[0] > e.min[0] && p.min[1] < e.max[1] && p.max[1] > e.min[1] &&
        p.min[2] < e.max[2] && p.max[2] > e.min[2])
      addFinding(findings, seen, line, "Z plate (follows X and Y, thickness estimated) intersects " + item.name);
  }
}

// Router bodies (collet nut, body from 27 mm, clamp, housing) hang from the tip and follow Z.
function makeHeadMeshes(geo, stickout) {
  return headBodies(geo, stickout).map((b) => {
    let g;
    if (b.kind === "cyl") {
      g = new T.CylinderGeometry(b.r, b.r, b.len, 32);
      g.rotateX(Math.PI / 2);
    } else g = new T.BoxGeometry(...b.size);
    g.translate(...b.c);
    g.computeBoundingBox();
    g.boundsTree = new MeshBVH(indexed(g));
    return { name: b.name, geometry: g, zMin: b.c[2] - (b.kind === "cyl" ? b.len : b.size[2]) / 2 };
  });
}

const headInverse = new T.Matrix4();
const headCenter = new T.Vector3();
// A small obstacle can sit wholly inside a router part without crossing its surface.
function partHoldsObstacle(item, part, matrix) {
  toolBox.copy(part.geometry.boundingBox).applyMatrix4(matrix);
  if (!toolBox.intersectsBox(item.box)) return false;
  headInverse.copy(matrix).invert();
  item.box.getCenter(headCenter).applyMatrix4(headInverse);
  return contains({ box: part.geometry.boundingBox, geometry: part.geometry }, headCenter.toArray());
}
const headTurned = new T.Matrix4();
const headFixed = new T.Matrix4();
const headProbe = new T.Vector3();
function checkHead({ findings, seen, line, rotary, pose, head, obstacles }) {
  const label = (n) => n[0].toUpperCase() + n.slice(1);
  const p = pose.point;
  let turnedReady = false, fixedReady = false;
  for (const item of obstacles) {
    const turned = rotary && !item.machineFrame;
    const limit = item.env ? item.env.max[2] + 1e-4 : Infinity;
    for (const part of head) {
      // Quick reject: the part hangs above everything this obstacle reaches in machine Z.
      if (p[2] + part.zMin > limit) continue;
      let m;
      if (turned) {
        if (!turnedReady) {
          // material() moves the tip into the stock frame; offsets turn by -A about X.
          const tip = toolFrame(p, pose.angle, true).tip;
          headTurned.makeRotationX(-(pose.angle * Math.PI) / 180).setPosition(tip[0], tip[1], tip[2]);
          turnedReady = true;
        }
        m = headTurned;
      } else {
        if (!fixedReady) {
          headFixed.makeTranslation(p[0], p[1], p[2]);
          fixedReady = true;
        }
        m = headFixed;
      }
      if (hits(item, part.geometry, m) || partHoldsObstacle(item, part, m) ||
          maybeContains(item, part.geometry, m,
            part.geometry.boundingBox.getCenter(headProbe).applyMatrix4(m).toArray()))
        addFinding(findings, seen, line, label(part.name) + " intersects " + item.name);
    }
  }
}

export function machineObstacles(parts) {
  return parts.map((part) => {
    const geometry = part.geometry.clone();
    if (part.matrixWorld) geometry.applyMatrix4(part.matrixWorld);
    return obstacle(part.name, indexed(geometry), "machine");
  });
}

function checkPose({
  findings,
  seen,
  line,
  rapid,
  rotary,
  pose,
  tool,
  meshes,
  obstacles,
  machine,
  machineMatrix,
  intoSpoilboard,
  bored = new Map(),
}) {
  const frame = toolFrame(pose.point, pose.angle, rotary);
  // Fixed unit parts do not turn: the cutter keeps its machine pose for them.
  const fixedFrame = rotary ? toolFrame(pose.point, 0, false) : frame;
  const cutterTop = tool.flute;
  const shankTop = tool.stickout;
  const holderTop = tool.stickout + tool.holderLength;
  const parts = [
    ["cutter", meshes.cutter, 0, cutterTop, tool.radius],
    ["shank", meshes.shank, cutterTop, shankTop, tool.shankRadius],
    ["holder", meshes.holder, shankTop, holderTop, tool.holderRadius],
  ];
  for (const [label, geometry, z0, z1, radius] of parts) {
    if (z1 - z0 < 0.05) continue;
    let matrix, probe, fixedMatrix, fixedProbe;
    const prepare = () => {
      placeCylinder({ matrix: tmpMat, matrixWorld: tmpMat }, frame.tip, frame.axis, z0, z1);
      matrix = tmpMat.clone();
      probe = along(frame.tip, frame.axis, (z0 + z1) / 2);
    };
    const prepareFixed = () => {
      placeCylinder({ matrix: tmpMat, matrixWorld: tmpMat }, fixedFrame.tip, fixedFrame.axis, z0, z1);
      fixedMatrix = tmpMat.clone();
      fixedProbe = along(fixedFrame.tip, fixedFrame.axis, (z0 + z1) / 2);
    };
    for (const item of obstacles) {
      const own = item.machineFrame ? fixedFrame : frame;
      // Feed contact with stock is expected and cannot create a finding.
      if (item.role === "stock" && label === "cutter" && !rapid) continue;
      // Rotation about X leaves both the X span and radial clearance invariant.
      // Keep borderline contacts for the original mesh and containment tests.
      const margin = 1e-4;
      if (own.tip[0] - radius > item.box.max.x + margin ||
          own.tip[0] + radius < item.box.min.x - margin) continue;
      const bottom = (z0 + z1 - Math.max(0.2, z1 - z0)) / 2;
      if (item.rotaryRadius && pose.point[2] + bottom > item.rotaryRadius + margin) continue;
      let m, pr;
      if (item.machineFrame) {
        if (!fixedMatrix) prepareFixed();
        m = fixedMatrix;
        pr = fixedProbe;
      } else {
        if (!matrix) prepare();
        m = matrix;
        pr = probe;
      }
      const overlap = hits(item, geometry, m) || maybeContains(item, geometry, m, pr);
      if (!overlap) continue;
      if (item.role === "stock") {
        if (label === "holder")
          addFinding(findings, seen, line, "Holder intersects stock");
        else if (label === "shank")
          addFinding(findings, seen, line, "Unfluted shank reaches stock");
        else if (rapid) {
          // Straight up out of the cut: the cutter only passes where it has just been.
          const { from, to } = pose;
          const upright = from && to && from[0] === to[0] && from[1] === to[1];
          // Or back down a hole that is already this deep (pecking).
          const retract = upright && to[2] >= Math.min(from[2], bored.get(from[0] + " " + from[1]) ?? Infinity) - 1e-6;
          if (!retract)
            addFinding(findings, seen, line, "Rapid intersects stock");
        }
      } else if (item.role === "fixture") {
        addFinding(
          findings,
          seen,
          line,
          label[0].toUpperCase() + label.slice(1) + " intersects " + item.name,
        );
      }
    }
    // A through cut may enter the spoilboard under the stock, down to the stated allowance.
    if (machine && machineMatrix && !(label === "cutter" && intoSpoilboard?.(pose.point, radius))) {
      if (!matrix) prepare();
      const world = machineMatrix(pose, matrix);
      for (const item of machine) {
        if (hits(item, geometry, world))
          addFinding(
            findings,
            seen,
            line,
            "Illustrative machine mesh · " + label + " intersects " + item.name,
          );
      }
    }

  }
}

export async function scanCollisions({
  job,
  moves,
  rotary = false,
  machine = null,
  machineMatrix = null,
  onProgress = null,
} = {}) {
  const findings = [];
  const bored = new Map();
  const seen = new Set();
  const geo = geometryFor(job);
  // Parts that are only drawn, not known to be on this machine, hit nothing (machine.rs, drawing).
  const unknown = new Set(geo.unknown);
  const headOf = (tool) => unknown.has("router") ? [] : makeHeadMeshes(geo, tool.stickout).filter((b) => !unknown.has(b.name));
  const obstacles = buildObstacles({ job, rotary, geo });
  const tableZ = tableZOf(job, rotary);
  const deepest = job.stock[2] - (job.breakthrough_allowance_mm ?? 0) - 1e-6;
  const intoSpoilboard = (p, r) =>
    p[2] >= deepest &&
    p[0] >= job.stock[0] - r && p[0] <= job.stock[3] + r &&
    p[1] >= job.stock[1] - r && p[1] <= job.stock[4] + r;
  let tool = setupTool(job.tool, moves[0]?.diameter);
  let meshes = makeToolMeshes(tool);
  let head = headOf(tool);
  let lastYield = performance.now();
  for (let i = 0; i < moves.length; i++) {
    const move = moves[i];
    const diameter = move.diameter ?? job.tool.diameter;
    if (diameter !== tool.diameter) {
      tool = setupTool(job.tool, diameter);
      meshes = makeToolMeshes(tool);
      head = headOf(tool);
    }
    const coarse = moves.length > 20000;
    const n = sampleCount(
      move,
      coarse ? { stepMm: 1.6, stepDeg: 8 } : { stepMm: 0.8, stepDeg: 4 },
    );
    for (let s = 0; s <= n; s++) {
      const pose = poseAt(move, s / n);
      pose.from = move.from;
      pose.to = move.to;
      if (!unknown.has("plate")) plateHits(geo, tableZ, pose.point, obstacles, move.line, findings, seen);
      checkHead({ findings, seen, line: move.line, rotary, pose, head, obstacles });
      checkPose({
        findings,
        seen,
        line: move.line,
        rapid: move.rapid,
        rotary,
        pose,
        tool,
        meshes,
        obstacles,
        machine,
        machineMatrix,
        intoSpoilboard,
        bored,
      });
    }
    if (!move.rapid && move.from[0] === move.to[0] && move.from[1] === move.to[1]) {
      const spot = move.from[0] + " " + move.from[1];
      bored.set(spot, Math.min(bored.get(spot) ?? Infinity, move.from[2], move.to[2]));
    }
    if (onProgress && i % 50 === 0 && (i === 0 || performance.now() - lastYield >= 12)) {
      onProgress({ phase: "collision", done: i + 1, total: moves.length });
      await yieldTick();
      lastYield = performance.now();
    }
  }
  return {
    findings,
    first: findings[0] ?? null,
    obstacles: obstacles.map((o) => o.name),
    limitations: [
      "Illustrative cutter, holder, chuck and fixtures. Setup unverified.",
      ...(unknown.size ? ["Not checked, sizes not known: " + [...unknown].join(", ").replace("z,", "Z height,") + "."] : []),
      ...(rotary ? ["Rotary unit bodies: dimensions from photos, drawings and listings, partly measured; boxes and cylinders, (estimated size) marks guesses."] : []),
      "Swept samples use three-mesh-bvh crossing and containment tests.",
      "Unknown G53 gaps are omitted. A clean scan cannot authorize machining.",
    ],
  };
}
