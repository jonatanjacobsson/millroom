// Shared illustrative setup for collision and stock simulation. Never grants clearance.
import { material } from "./toolpath.mjs";

export const ROTARY_CENTER_Z = 65;
export const ILLUSTRATIVE = {
  flute: 30,
  holder: 32,
  holderLength: 40,
  chuckRadius: 50,
  chuckLength: 32,
  jaw: [15, 20, 10],
  jawRadius: 36,
};

export function setupTool(tool = {}, diameter) {
  const d = diameter ?? tool.diameter ?? 6;
  const stickout = tool.stickout ?? 30;
  return {
    name: tool.name ?? "Illustrative cutter",
    diameter: d,
    radius: d / 2,
    flute: tool.flute ?? stickout,
    stickout,
    shank: tool.shank ?? d,
    shankRadius: Math.max(d, tool.shank ?? d) / 2,
    holder: tool.holder ?? ILLUSTRATIVE.holder,
    holderRadius: (tool.holder ?? ILLUSTRATIVE.holder) / 2,
    holderLength: tool.holderLength ?? ILLUSTRATIVE.holderLength,
  };
}

export function rotaryFixtures(stock) {
  const left = stock[0];
  const radius = stock[4];
  const jaw = ILLUSTRATIVE.jaw;
  const grip = radius + jaw[2] / 2;
  const fixtures = [
    {
      name: "chuck",
      kind: "cylinder-x",
      radius: Math.max(ILLUSTRATIVE.chuckRadius, radius + 8),
      x0: left - 20 - ILLUSTRATIVE.chuckLength / 2,
      x1: left - 20 + ILLUSTRATIVE.chuckLength / 2,
    },
  ];
  for (let j = 0; j < 4; j++) {
    const a = (j * Math.PI) / 2;
    const radial = radius + jaw[1] / 2;
    const cy = radial * Math.cos(a);
    const cz = radial * Math.sin(a);
    fixtures.push({
      name: "jaw " + (j + 1),
      kind: "oriented-box",
      size: jaw,
      center: [left - 3, cy, cz],
      rotationX: a,
    });
  }
  return fixtures;
}

export function boxFixtures(boxes = []) {
  return boxes.map((box, i) => ({ name: "fixture " + (i + 1), kind: "box", box }));
}

export function poseAt(move, u) {
  const point = move.from.map((v, k) => v + u * (move.to[k] - v));
  const angle = move.a0 + (move.a1 - move.a0) * u;
  return { point, angle, diameter: move.diameter };
}

export function sampleCount(move, { stepMm = 0.8, stepDeg = 4 } = {}) {
  const dist = Math.hypot(
    move.to[0] - move.from[0],
    move.to[1] - move.from[1],
    move.to[2] - move.from[2],
  );
  const dang = Math.abs(move.a1 - move.a0);
  return Math.max(1, Math.ceil(dist / stepMm), Math.ceil(dang / stepDeg));
}

export function toolFrame(point, angle, rotary) {
  if (!rotary) return { tip: point.slice(), axis: [0, 0, 1] };
  const tip = material(point, angle);
  const axis = material([0, 0, 1], angle);
  return { tip, axis };
}

export function along(tip, axis, distance) {
  return [
    tip[0] + axis[0] * distance,
    tip[1] + axis[1] * distance,
    tip[2] + axis[2] * distance,
  ];
}

export function yieldTick() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}
