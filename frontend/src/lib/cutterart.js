// Pictures of cutters. ICONS are drawn by hand, one for each shape, so that they can be told apart when small.
// `dimensions` lays out the sizes of a real cutter on its side view. All of it is seen from the side, tip down.

// Right half of the cutting part in a box 20 wide and 34 high, from the tip up: [radius, height].
const arc = (cx, cz, r, from, to, n = 8) => Array.from({ length: n + 1 }, (_, i) => ((from + ((to - from) * i) / n) * Math.PI) / 180).map((a) => [cx + r * Math.cos(a), cz + r * Math.sin(a)]);
const flat = [[5, 0], [5, 21]];
export const ICONS = {
  straight: { half: flat, flutes: "upright" },
  upcut: { half: flat, flutes: "up" },
  downcut: { half: flat, flutes: "down" },
  compression: { half: flat, flutes: "both" },
  face: { half: [[10, 0], [10, 8], [4, 12]], flutes: "blades" },
  ball: { half: [...arc(0, 6, 6, -90, 0), [6, 21]], flutes: "up" },
  bull: { half: [[2.5, 0], ...arc(3, 3, 3, -90, 0), [6, 21]], flutes: "up" },
  tapered_ball: { half: [...arc(0, 1.6, 1.6, -90, -10), [5, 23]], flutes: "up" },
  vee: { half: [[0, 0], [9, 12], [9, 15], [4, 18]], flutes: "upright" },
  engraving: { half: [[0.6, 0], [4, 17]], flutes: "half" },
  chamfer: { half: [[3, 5], [10, 12], [10, 16], [4, 19]], bearing: 4.4, flutes: "upright" },
  roundover: { half: [[3, 5], ...arc(10, 5, 7, 180, 90), [10, 16], [4, 19]], bearing: 4.4, flutes: "upright" },
  cove: { half: [[3, 5], ...arc(3, 12, 7, -90, 0), [10, 16], [4, 19]], bearing: 4.4, flutes: "upright" },
  ogee: { half: [[3, 5], ...arc(6.5, 5, 3.5, 180, 90), ...arc(6.5, 12, 3.5, -90, 0), [10, 16], [4, 19]], bearing: 4.4, flutes: "upright" },
  dovetail: { half: [[9, 0], [4.5, 13]], flutes: "upright" },
  tslot: { half: [[10, 0], [10, 7], [3, 7], [3, 18]], flutes: "blades" },
  keyhole: { half: [[8, 0], [8, 6], [3, 6], [3, 20]], flutes: "upright" },
  drill: { half: [[0, 0], [4, 3], [4, 25]], flutes: "steep" },
  profile: { half: [[3, 0], [8, 4], [5, 9], [9, 15], [4, 19]], flutes: "upright" },
};
export const SHANK = 4; // half its width in an icon

// The whole outline of a half, as the points of a polygon. `top` is the height that becomes y = 0.
export const outlineOf = (half, top, scale = 1) =>
  [...half, ...half.toReversed().map(([r, z]) => [-r, z])].map(([r, z]) => +(r * scale).toFixed(2) + "," + +((top - z) * scale).toFixed(2)).join(" ");

const widthAt = (half, z) => {
  for (let i = 1; i < half.length; i++) {
    const [a, b] = [half[i - 1], half[i]];
    if (z <= b[1] && z >= a[1]) return b[1] === a[1] ? Math.max(a[0], b[0]) : a[0] + ((b[0] - a[0]) * (z - a[1])) / (b[1] - a[1]);
  }
  return half.at(-1)[0];
};

// The drawing area of the big picture, in its own units.
export const VIEW = { w: 440, h: 434 };
const NUT = 46, FLOOR = 372, MIDDLE = 172;

// Side view with its measures. `half` is the outline of the cutting part in mm. `values` are the stated sizes.
// The shaft is cut short when it is long, as in a workshop drawing, so that the edge stays big.
export function dimensions(shape, half, values) {
  const high = Math.max(...half.map((p) => p[1])), widest = Math.max(...half.map((p) => p[0]));
  const shank = values.shank > 0 ? values.shank / 2 : Math.min(widest, half.at(-1)[0]);
  const free = values.stickout > high ? values.stickout - high : null;
  const wanted = Math.max(high * 0.45, widest * 0.9);
  const shaft = free == null ? wanted : Math.min(free, wanted);
  const scale = Math.min((FLOOR - NUT) / (high + shaft), 105 / Math.max(widest, shank));
  const y = (z) => FLOOR - z * scale, x = (r) => MIDDLE + r * scale;
  const edge = y(high), nut = y(high + shaft);
  const marks = [];
  const wide = (key, r, z, at) => marks.push({ key, kind: "wide", x1: x(-r), x2: x(r), from: y(z), y: at });
  const tall = (key, z1, z2, r, column, top) => marks.push({ key, kind: "tall", y1: y(z1), y2: top ?? y(z2), from: x(r), x: column });
  const at = (z) => widthAt(half, z);

  const head = Number(values.head_height) || 0, tip = half.find((p) => p[0] > 0)?.[0] ?? 0;
  const widestAt = half.find((p) => p[0] === widest)[1];
  wide("diameter", widest, widestAt, FLOOR + 40);
  if (values.bearing_diameter > 0) {
    wide("bearing_diameter", values.bearing_diameter / 2, 0, FLOOR + 16);
    if (values.bearing_height > 0) tall("bearing_height", 0, values.bearing_height, values.bearing_diameter / 2, 292);
  } else if (["chamfer", "roundover", "cove", "ogee"].includes(shape)) wide("pilot_diameter", tip, 0, FLOOR + 16);
  if (["vee", "engraving"].includes(shape)) wide("tip_diameter", half[0][1] === 0 && half[1]?.[1] === 0 ? half[1][0] : half[0][0], 0, FLOOR + 16);
  if (["tslot", "keyhole"].includes(shape)) {
    tall("head_height", 0, head || half[1][1], widest, 300);
    const z = head + (high - head) * 0.55;
    wide("neck_diameter", at(z), z, y(z));
  }
  tall("flute", 0, high, at(high), 344);
  wide("shank", shank, high + shaft * 0.28, y(high + shaft * 0.28));
  tall("stickout", 0, high + shaft, shank, 396, nut);

  const point = ([r, z]) => ({ px: x(r), py: y(z) });
  const label = (key, spot, dx, dy, sign = "") => marks.push({ key, kind: "leader", ...point(spot), lx: Math.max(60, x(spot[0]) + dx), ly: y(spot[1]) + dy, sign });
  const base = values.bearing_height > 0 && values.bearing_diameter > 0 ? Number(values.bearing_height) : 0;
  if (shape === "bull") {
    const r = Number(values.corner_radius) || widest * 0.3;
    label("corner_radius", [-(widest - r * 0.29), r * 0.29], -52, -34, "R");
  }
  if (shape === "tapered_ball") {
    const r = Number(values.tip_radius) || tip;
    label("tip_radius", [-r * 0.71, r * 0.29], -62, -22, "R");
    label("angle_deg", [-at(high * 0.62), high * 0.62], -58, 0);
  }
  if (["roundover", "cove", "ogee"].includes(shape)) {
    const r = Number(values.profile_radius) || widest / 3, z = base + r * 0.7;
    label("profile_radius", [-at(z), z], -50, -44, "R");
  }
  if (shape === "chamfer") label("angle_deg", [-at((base + widestAt) / 2), (base + widestAt) / 2], -56, -24);
  if (shape === "dovetail") label("angle_deg", [-at(high * 0.6), high * 0.6], -58, 0);
  if (["vee", "engraving"].includes(shape)) label("included_angle_deg", [-at(widestAt * 0.45), widestAt * 0.45], -60, -10);
  if (shape === "drill") label("point_angle_deg", [-at(widestAt * 0.5), widestAt * 0.5], -66, -16);
  return {
    scale, edge, nut, floor: FLOOR, middle: MIDDLE,
    cut: outlineOf(half, high, scale),
    shank: { x: x(-shank), y: nut, width: 2 * shank * scale, height: edge - nut },
    holder: values.holder > 0 ? Math.min(values.holder / 2 * scale, 150) : null,
    broken: free != null && free > shaft + 1e-6 ? edge + (nut - edge) * 0.72 : null,
    bearing: base ? { x: x(-values.bearing_diameter / 2), y: y(base), width: values.bearing_diameter * scale, height: base * scale } : null,
    marks,
  };
}
