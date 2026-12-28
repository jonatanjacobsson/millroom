// The little picture while a program loads: a router that cuts the front edge of a board, with the shapes of the
// job's own cutters. Only a picture: the board, the depths and the way it goes are made up, and nothing in it is
// read from the program. This half works out the wood and the moves (tested in Node), millingart.js draws them.
import { ICONS } from "./cutterart.js";

export const BOARD = { w: 110, t: 20 }; // mm, the top is z = 0
export const STEP = 0.25; // width of a column of wood
const COLUMNS = BOARD.w / STEP;
const AWAY = 62; // where the router is out of the picture
const HOVER = 7;
const SPEED = { feed: 55, down: 30, fast: 170 }; // mm/s, much faster than a router cuts

// What a cutter is mostly used for, and what an operation does.
const BY_SHAPE = {
  face: "flatten", ball: "carve", tapered_ball: "carve", vee: "grooves", engraving: "grooves", dovetail: "grooves", tslot: "grooves", keyhole: "grooves",
  chamfer: "edges", roundover: "edges", cove: "edges", ogee: "edges", drill: "holes",
};
const BY_KIND = {
  rectangle: "outline", profile: "outline", sheet: "outline", contour: "outline", pocket: "pocket", circle: "pocket", area: "pocket", surface: "flatten",
  vcarve: "grooves", engrave: "grooves", groove: "grooves", keyhole: "grooves", inlay: "pocket", edge: "edges", drill: "holes",
};
const clamp = (n, low, high) => Math.min(high, Math.max(low, n));

// Up to four pieces of work: [{ shape, diameter, name, style }]. Several cutters each get their own; with one
// cutter it is the kinds of operations that differ. cutters as cutterList() gives them.
export function sectionsOf(job, cutters = []) {
  const looks = (tool) => ({ shape: ICONS[tool?.shape] ? tool.shape : "straight", diameter: tool?.diameter > 0 ? tool.diameter : 6, name: tool?.name ?? "" });
  if (cutters.length > 1) {
    let flat = 0;
    return cutters.slice(0, 4).map(({ tool }) => {
      const look = looks(tool);
      return { ...look, style: BY_SHAPE[look.shape] ?? ["pocket", "outline"][flat++ % 2] };
    });
  }
  const look = looks(cutters[0]?.tool ?? job?.tool);
  const operations = job?.operations ?? [job?.shape ?? (job?.rectangle && { kind: "rectangle" })].filter(Boolean);
  const kinds = operations.map((o) => (o.kind === "circle" && o.diameter === look.diameter ? "holes" : BY_KIND[o.kind ?? "rectangle"]));
  const styles = [...new Set(kinds.filter(Boolean))].slice(0, 4);
  return (styles.length ? styles : [BY_SHAPE[look.shape] ?? "pocket"]).map((style) => ({ ...look, style }));
}

// The outline of a cutter in mm. Very thin and very wide ones are drawn a little thicker and narrower.
export function cutterOf({ shape, diameter }) {
  const icon = ICONS[shape], widest = Math.max(...icon.half.map((p) => p[0]));
  const scale = clamp(diameter, 5, 28) / (2 * widest);
  const half = icon.half.map(([r, z]) => [r * scale, z * scale]);
  const radius = widest * scale, high = half.at(-1)[1];
  // The lowest height at which the cutter is at least this wide: what it leaves beside its middle.
  const leaves = Array.from({ length: Math.floor(radius / STEP) + 1 }, (_, i) => {
    const r = i * STEP;
    if (r <= half[0][0]) return half[0][1];
    for (let k = 1; k < half.length; k++) {
      const [a, b] = [half[k - 1], half[k]];
      if (r <= b[0]) return b[0] === a[0] ? a[1] : a[1] + ((b[1] - a[1]) * (r - a[0])) / (b[0] - a[0]);
    }
    return high;
  });
  return { half, radius, high, leaves, flutes: icon.flutes, bearing: (icon.bearing ?? 0) * scale };
}

// The moves for one piece of work between a and b: [x, z, fast].
export function movesOf(style, a, b, cutter) {
  const r = cutter.radius, deep = Math.min(BOARD.t * 0.7, cutter.high * 0.75), middle = (a + b) / 2;
  const [from, to] = b - a > 2 * r ? [a + r, b - r] : [middle, middle];
  const out = [];
  const over = (x) => out.push([x, HOVER, true]);
  const spread = (most) => {
    const n = clamp(Math.floor((b - a) / (2 * r + 4)), 1, most);
    return Array.from({ length: n }, (_, i) => a + ((b - a) * (i + 0.5)) / n);
  };
  if (style === "flatten") {
    const [start, end] = [-r - 2, BOARD.w + r + 2];
    out.push([start, HOVER, true], [start, -2.4], [end, -2.4]);
  } else if (style === "edges") {
    for (const x of [-cutter.bearing, BOARD.w + cutter.bearing]) {
      over(x);
      out.push([x, -cutter.high * 0.75]);
      over(x);
    }
  } else if (style === "holes") {
    for (const x of spread(4)) {
      over(x);
      for (const part of [0.5, 1]) out.push([x, -deep * part], [x, 1, true]);
    }
  } else if (style === "grooves") {
    for (const [i, x] of spread(5).entries()) {
      over(x);
      out.push([x, -deep * [0.8, 0.45, 0.65][i % 3]]);
      over(x);
    }
  } else if (style === "outline") {
    for (const part of [0.34, 0.67, 1]) for (const x of from === to ? [from] : [from, to]) {
      over(x);
      out.push([x, -deep * part]);
      over(x);
    }
  } else if (style === "carve") {
    const n = 48, wave = (u) => 0.55 - 0.45 * Math.cos(u * Math.PI * 4) * Math.cos(u * 1.3);
    for (const [k, part] of [0.55, 1].entries()) {
      const at = (i) => (k ? 1 - i / n : i / n);
      if (!k) over(from);
      for (let i = 0; i <= n; i++) out.push([from + (to - from) * at(i), -deep * part * wave(at(i))]);
    }
  } else {
    for (const [i, part] of [0.34, 0.67, 1].entries()) {
      const [start, end] = i % 2 ? [to, from] : [from, to];
      if (!i) over(start);
      out.push([start, -deep * part], [end, -deep * part]);
    }
  }
  return out;
}

// All that happens to one board, as steps for Mill: { fit }, { to, fast } and { wait }.
function planOf(sections, cutters) {
  const wide = ["flatten", "edges"], shared = sections.filter((s) => !wide.includes(s.style)).length;
  const steps = [], width = (BOARD.w - 8) / Math.max(1, shared);
  let place = 0;
  for (const [i, section] of sections.entries()) {
    const same = i > 0 && sections[i - 1].shape === section.shape && sections[i - 1].diameter === section.diameter && sections[i - 1].name === section.name;
    const a = wide.includes(section.style) ? 0 : 4 + width * place++ + 1.5;
    const b = wide.includes(section.style) ? BOARD.w : a + width - 3;
    const moves = movesOf(section.style, a, b, cutters[i]);
    if (!same) steps.push({ fit: i, x: moves[0][0] });
    for (const [x, z, fast] of moves) steps.push({ to: [x, z], fast: !!fast });
    const x = moves.at(-1)[0], next = sections[i + 1];
    const stays = next && next.shape === section.shape && next.diameter === section.diameter && next.name === section.name;
    steps.push({ to: [x, stays ? HOVER : AWAY], fast: true });
  }
  return [...steps, { wait: 1.2 }];
}

export class Mill {
  constructor(sections) {
    this.sections = sections;
    this.cutters = sections.map(cutterOf);
    this.plan = planOf(sections, this.cutters);
    this.chips = [];
    this.pace = 1 + 0.4 * (sections.length - 1); // more to show in the same wait
    this.shift = 0; // how far the board is from its place, a new one slides in
    this.#board();
  }
  #board() {
    this.wood = new Float32Array(COLUMNS);
    this.at = 0;
    this.waited = 0;
    this.fitted = this.plan[0].fit;
    this.x = this.plan[0].x;
    this.z = 24; // already on its way down, so that a short wait shows some cutting too
    this.cutting = false;
  }
  get cutter() {
    return this.cutters[this.fitted];
  }
  // Takes away the wood under the cutter. Returns how much, in square mm.
  #cut() {
    const { leaves } = this.cutter, middle = Math.round(this.x / STEP);
    let gone = 0;
    for (let k = 1 - leaves.length; k < leaves.length; k++) {
      const i = middle + k;
      if (i < 0 || i >= COLUMNS) continue;
      const z = Math.max(-BOARD.t, this.z + leaves[Math.abs(k)]);
      if (z < this.wood[i]) {
        gone += this.wood[i] - z;
        this.wood[i] = z;
      }
    }
    return gone * STEP;
  }
  #throw(gone) {
    for (let n = Math.min(4, gone * 1.5 + Math.random()); n >= 1 && this.chips.length < 160; n--)
      this.chips.push({
        x: this.x + (Math.random() - 0.5) * 2 * this.cutter.radius, z: Math.max(0.5, this.z),
        vx: (Math.random() - 0.5) * 90, vz: 30 + Math.random() * 60, turn: Math.random() * 6, size: 0.6 + Math.random() * 1.3, age: 0,
      });
  }
  // seconds since the last picture
  step(seconds) {
    for (const c of this.chips) {
      c.age += seconds;
      c.vz -= 240 * seconds;
      c.x += c.vx * seconds;
      c.z += c.vz * seconds;
      c.turn += 9 * seconds;
    }
    this.chips = this.chips.filter((c) => c.age < 1.6 && c.z > -BOARD.t - 12);
    this.cutting = false;
    if (this.shift > 0) this.shift = Math.max(0, this.shift - 260 * seconds);
    let left = seconds;
    while (left > 1e-9) {
      const now = this.plan[this.at];
      if (now.wait) {
        this.waited += left;
        if (this.waited > now.wait) {
          this.#board();
          this.shift = 170;
        }
        return;
      }
      if (now.fit != null) {
        if (now.fit !== this.fitted) this.x = now.x;
        this.fitted = now.fit;
        this.at++;
        continue;
      }
      const dx = now.to[0] - this.x, dz = now.to[1] - this.z, far = Math.hypot(dx, dz);
      const speed = now.fast ? SPEED.fast * this.pace : this.pace * (Math.abs(dz) > Math.abs(dx) && dz < 0 ? SPEED.down : SPEED.feed);
      // Small steps, so that a slow picture still leaves a smooth cut.
      const go = Math.min(far, speed * left, now.fast ? Infinity : 0.4);
      if (far > 0) {
        this.x += (dx * go) / far;
        this.z += (dz * go) / far;
      }
      left -= go / speed;
      if (far - go < 1e-6) {
        [this.x, this.z] = now.to;
        this.at++;
      }
      if (!now.fast) {
        const gone = this.#cut();
        if (gone > 0) {
          this.cutting = true;
          this.#throw(gone);
        }
      }
    }
  }
}
