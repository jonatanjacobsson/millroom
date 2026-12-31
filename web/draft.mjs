// Part form model. No DOM here, so tests can run it under Node.
export const DRAFT_KEY = "millroom.draft";

export const GEOMETRY_LABELS = {
  x: "Start X",
  y: "Start Y",
  width: "Width",
  height: "Height",
  depth: "Depth",
  stepdown: "Stepdown",
  clearance: "Clearance Z",
  rpm: "RPM",
  feed: "Feed mm/min",
  plunge: "Plunge mm/min",
  stepover: "Stepover mm",
  diameter: "Finished Ø mm",
  radius: "Corner radius mm (blank 0)",
  tabs: "Holding tabs",
  tab_width: "Tab width mm (blank 10)",
  tab_height: "Tab height mm (blank 3)",
};
// Fields that are a choice instead of a number. Blank keeps the server default.
export const CHOICES = {
  tabs: [
    ["", "Yes (default)"],
    ["false", "No tabs · part comes free"],
  ],
};
export const TOOL_LABELS = {
  diameter: "Cutter Ø mm",
  flute: "Flute length mm",
  stickout: "Stickout mm",
  shank: "Shank Ø mm",
  holder: "Holder Ø mm",
  rpm_limit: "Max RPM",
};

// Cutter and part diameters need separate DOM ids. JSON keys stay "diameter".
const CLASHES = ["diameter", "tabs"]; // the cutter field and the F-key nav
export const fieldId = (key) => (CLASHES.includes(key) ? "shape-" + key : key);
export const toolFieldId = (key) => (key === "diameter" ? "tool-diameter" : key);

const CUT = ["depth", "stepdown", "clearance", "rpm", "feed", "plunge"];
export const TYPES = {
  rect: {
    kind: "rectangle",
    label: "Rectangular centerline groove",
    fields: ["x", "y", "width", "height", ...CUT],
    optional: [],
  },
  pocket: {
    kind: "pocket",
    label: "Finished rectangular pocket",
    fields: ["x", "y", "width", "height", ...CUT, "stepover"],
    optional: [],
  },
  circle: {
    kind: "circle",
    label: "Circular pocket or hole",
    fields: ["x", "y", "diameter", ...CUT, "stepover"],
    optional: [],
  },
  profile: {
    kind: "profile",
    label: "Outside profile with holding tabs",
    fields: ["x", "y", "width", "height", ...CUT, "radius", "tabs", "tab_width", "tab_height"],
    optional: ["radius", "tabs", "tab_width", "tab_height"],
  },
};

// Operations for shaped cutters, posted by the Rust core. The simple form keeps them as they are, like a cut
// an agent drafted. `outline` lists the ways to say what to cut, the first is the default; fieldsOf adds
// the fields that go with the chosen one.
const DOWN = ["depth", "stepdown", "clearance", "rpm", "feed", "plunge"];
const ONCE = ["depth", "clearance", "rpm", "feed", "plunge"];
export const MORE_TYPES = {
  surface: { kind: "surface", label: "Flatten the whole board", fields: [...DOWN, "stepover"], optional: [] },
  contour: { kind: "contour", label: "Cut along an outline", outline: ["rect", "circle", "text", "svg", "dxf"], fields: ["side", ...DOWN, "tabs", "tab_width", "tab_height", "lead", "finish"], optional: ["side", "tabs", "tab_width", "tab_height", "lead", "finish"] },
  area: { kind: "area", label: "Clear out a shape", outline: ["rect", "circle", "text", "svg", "dxf"], fields: [...DOWN, "stepover", "strategy", "finish"], optional: ["strategy", "finish"] },
  vcarve: { kind: "vcarve", label: "V-carved letters or drawing", outline: ["text", "svg", "dxf", "rect", "circle"], fields: DOWN, optional: ["depth", "stepdown"] },
  engrave: { kind: "engrave", label: "Engraved lines", outline: ["text", "line", "svg", "dxf", "rect", "circle"], fields: DOWN, optional: ["stepdown"] },
  edge: { kind: "edge", label: "Shaped edge", outline: ["rect", "circle", "svg", "dxf"], fields: ["side", "size", ...DOWN], optional: ["side", "size", "depth", "stepdown"] },
  groove: { kind: "groove", label: "Dovetail or T-slot groove", fields: ["points", "groove_width", ...ONCE], optional: ["groove_width"] },
  keyhole: { kind: "keyhole", label: "Keyhole to hang it on", fields: ["x", "y", "length", "angle", ...ONCE], optional: ["angle"] },
  drill: { kind: "drill", label: "Drilled holes", fields: ["points", ...DOWN], optional: [] },
};
MORE_TYPES.inlay = {
  kind: "inlay", label: "Inlay: pocket or plug", outline: ["text", "svg", "dxf", "rect", "circle"],
  fields: ["part", ...DOWN, "stepover", "glue_gap", "fit", "proud", "vee_angle", "cleared_by", "finish"],
  optional: ["stepover", "glue_gap", "fit", "proud", "vee_angle", "cleared_by", "finish"],
};
const ALL_TYPES = { ...TYPES, ...MORE_TYPES };
const OUTLINES = {
  rect: ["x", "y", "width", "height", "radius"],
  circle: ["x", "y", "diameter"],
  text: ["text", "letters", "x", "y", "font"],
  svg: ["svg", "x", "y", "svg_width"],
  dxf: ["dxf", "layer", "x", "y", "svg_width"],
  line: ["points"],
};
const MAY_LACK = ["radius", "font", "svg_width", "layer"];
const MORE_LABELS = {
  outline: "What to cut",
  text: "Text",
  letters: "Letter height",
  font: "Font",
  svg: "SVG path",
  svg_width: "Drawing width",
  dxf: "DXF drawing",
  layer: "Layer",
  strategy: "Strategy",
  lead: "Lead radius",
  finish: "Finishing pass",
  part: "Pocket or plug",
  glue_gap: "Room for glue",
  fit: "Play",
  proud: "Height above the board",
  vee_angle: "Angle of the V cutter",
  cleared_by: "Flat cutter used before",
  points: "Points",
  side: "Side",
  size: "Chamfer size",
  groove_width: "Groove width",
  length: "Length",
  angle: "Direction",
};
export const LABELS = { ...GEOMETRY_LABELS, ...MORE_LABELS };
// Form fields whose key in the job is another one.
const JOB_KEY = { letters: "height", svg_width: "width", groove_width: "width" };
const WORDS = ["text", "font", "svg", "dxf", "layer", "side", "part", "strategy"];

const outlineOf = (op) => {
  const list = ALL_TYPES[op.type]?.outline;
  return list && (list.includes(op.values.outline) ? op.values.outline : list[0]);
};
export function fieldsOf(op) {
  const type = ALL_TYPES[op.type];
  if (!type) return [];
  return type.outline ? ["outline", ...OUTLINES[outlineOf(op)], ...type.fields] : type.fields;
}
const optionalOf = (op) => [...ALL_TYPES[op.type].optional, ...(ALL_TYPES[op.type].outline ? ["outline", ...MAY_LACK] : [])];

const parsePoints = (value) =>
  text(value).split(/[\n;]/).filter((x) => x.trim()).map((line) => {
    const parts = line.trim().split(/[\s,]+/);
    return parts.map((x) => (x === "" ? NaN : Number(x)));
  });
const goodPoints = (value) => parsePoints(value).every((p) => p.length === 2 && p.every(Number.isFinite));

const typeOfKind = (kind) =>
  Object.keys(ALL_TYPES).find((type) => ALL_TYPES[type].kind === (kind || "rectangle"));
const text = (v) => (v == null ? "" : String(v));
const filled = (v) => text(v).trim() !== "";

export const blankOp = (type = "rect") => ({ type, name: "", values: {}, extra: {} });

export function blankState() {
  return {
    v: 1,
    synthetic: false,
    brief: "",
    material: "",
    stock: "",
    fixtures: "",
    allowance: "",
    plateHeight: "",
    seriesNumber: "",
    seriesStep: "",
    seriesName: "",
    turned: "",
    program: "parts",
    ops: [blankOp()],
    active: 0,
    source: "",
    tool: null,
  };
}

function opFromObject(object) {
  const type = typeOfKind(object.kind);
  const name = text(object.name);
  if (!type) return { type: "other", name, values: {}, extra: {}, raw: { ...object } };
  const values = {},
    extra = {};
  const how = ALL_TYPES[type].outline;
  if (how) {
    values.outline = object.text != null ? "text" : object.svg != null ? "svg" : object.dxf != null ? "dxf" : object.points ? "line" : object.diameter != null ? "circle" : "rect";
    if (!how.includes(values.outline)) return { type: "other", name, values: {}, extra: {}, raw: { ...object } };
  }
  const fields = fieldsOf({ type, values });
  for (const [key, value] of Object.entries(object)) {
    if (key === "name" || key === "kind") continue;
    const own = Object.keys(JOB_KEY).find((k) => JOB_KEY[k] === key && fields.includes(k)) ?? key;
    if (key === "tabs" && typeof value === "number") extra[key] = value;
    else if (((key === "lead" || key === "finish") && typeof value === "boolean") || (key === "layer" && Array.isArray(value))) extra[key] = value;
    else if (key === "points" && fields.includes(key) && Array.isArray(value)) values[key] = value.map((p) => p.join(", ")).join("\n");
    else if (fields.includes(own)) values[own] = text(value);
    else if (value != null) extra[key] = value;
  }
  return { type, name, values, extra };
}

export function stateFromJob(job) {
  const state = blankState();
  state.synthetic = Boolean(job.synthetic);
  state.brief = text(job.brief);
  state.material = text(job.material);
  state.stock = Array.isArray(job.stock) ? job.stock.join(",") : "";
  state.fixtures = (job.fixtures || []).map((box) => box.join(",")).join("\n");
  state.allowance = text(job.breakthrough_allowance_mm);
  state.plateHeight = text(job.plate_height_mm);
  state.tool = job.tool ? { ...job.tool } : null;
  state.seriesNumber = text(job.series?.number);
  state.seriesStep = text(job.series?.step);
  state.seriesName = text(job.series?.name);
  state.turned = text(job.series?.turned);
  if (Array.isArray(job.operations) && job.operations.length)
    state.ops = job.operations.map(opFromObject);
  else if (job.shape) state.ops = [opFromObject(job.shape)];
  else if (job.rectangle) state.ops = [opFromObject(job.rectangle)];
  if (job.source) {
    state.source = job.source;
    state.program = "nc";
  } else if (job.generator === "lua") state.program = "lua";
  return state;
}

function numbers(values, keys) {
  const out = {};
  for (const key of keys)
    if (key !== "outline" && filled(values[key]))
      out[JOB_KEY[key] ?? key] = key in CHOICES ? String(values[key]) === "true"
        : WORDS.includes(key) ? values[key]
        : key === "points" ? parsePoints(values[key])
        : Number(values[key]);
  return out;
}

export function operationObject(op) {
  if (op.type === "other") {
    const raw = { ...op.raw };
    if (op.name.trim()) raw.name = op.name.trim();
    else delete raw.name;
    return raw;
  }
  const out = { ...op.extra, kind: ALL_TYPES[op.type].kind, ...numbers(op.values, fieldsOf(op)) };
  if (op.name.trim()) out.name = op.name.trim();
  return out;
}

export const parseBox = (line) =>
  line.split(",").map((x) => (x.trim() ? Number(x) : NaN));

const completeBox = (line) => {
  const box = parseBox(line);
  return box.length === 6 && box.every(Number.isFinite);
};

// Every entry here blocks a review. Nothing is filled in for the user.
export function missing(state) {
  const out = [];
  if (!state.material.trim()) out.push("material");
  if (!completeBox(state.stock)) out.push("stock box (six numbers)");
  if (!state.tool) out.push("tool");
  state.fixtures
    .split("\n")
    .filter((x) => x.trim())
    .forEach((line, i) => {
      if (!completeBox(line)) out.push("fixture " + (i + 1) + " (six numbers)");
    });
  if (filled(state.allowance) && !Number.isFinite(Number(state.allowance)))
    out.push("breakthrough allowance (number or blank)");
  if (filled(state.plateHeight) && !(Number(state.plateHeight) > 0 && Number(state.plateHeight) < 300))
    out.push("Z plate height (mm above the table, 0 to 300, or blank)");
  const whole = (v, top) => /^\d+$/.test(text(v).trim()) && Number(v) >= 1 && Number(v) <= top;
  if (filled(state.seriesNumber) || filled(state.seriesStep)) {
    if (!whole(state.seriesNumber, 999)) out.push("job number (1 to 999)");
    if (!whole(state.seriesStep, 99)) out.push("step in the job series (1 to 99)");
  }
  if (state.program === "nc") {
    if (!state.source.trim()) out.push("G-code");
    return out;
  }
  if (state.program === "lua" && (state.ops.length > 1 || state.ops[0].type !== "rect"))
    out.push("Lua covers one rectangle groove only");
  state.ops.forEach((op, i) => {
    if (op.type === "other") return;
    const optional = optionalOf(op);
    const gaps = fieldsOf(op).filter(
      (key) => (!optional.includes(key) && !filled(op.values[key])) || (key === "points" && !goodPoints(op.values[key])),
    );
    if (gaps.length)
      out.push(
        (state.ops.length > 1 ? "operation " + (i + 1) + ": " : "") +
          gaps.map((key) => LABELS[key]).join(", "),
      );
  });
  return out;
}

function setupFields(state) {
  const job = {
    synthetic: state.synthetic,
    brief: state.brief,
    material: state.material,
    stock: parseBox(state.stock),
    fixtures: state.fixtures
      .split("\n")
      .filter((x) => x.trim())
      .map(parseBox),
    tool: state.tool ?? undefined,
  };
  if (filled(state.allowance))
    job.breakthrough_allowance_mm = Number(state.allowance);
  // Optional: the Z plate height above the table. Absent means the measured 64 mm.
  if (filled(state.plateHeight))
    job.plate_height_mm = Number(state.plateHeight);
  if (filled(state.seriesNumber))
    job.series = {
      number: Number(state.seriesNumber),
      step: Number(state.seriesStep),
      ...(filled(state.seriesName) && { name: state.seriesName.trim() }),
      ...(filled(state.turned) && { turned: state.turned }),
    };
  return job;
}

// A single unnamed operation keeps the existing single-geometry job fields.
const listed = (state) => state.ops.length > 1 || Boolean(state.ops[0].name.trim());

export function buildJob(state) {
  const gaps = missing(state);
  if (gaps.length) throw Error("Missing · " + gaps.join(" · "));
  const job = setupFields(state);
  if (state.program === "nc") job.source = state.source;
  else if (state.program === "lua") {
    job.rectangle = operationObject(state.ops[0]);
    delete job.rectangle.kind;
    delete job.rectangle.name;
    job.generator = "lua";
  } else if (listed(state)) job.operations = state.ops.map(operationObject);
  else if (state.ops[0].type === "rect") {
    job.rectangle = operationObject(state.ops[0]);
    delete job.rectangle.kind;
  } else job.shape = operationObject(state.ops[0]);
  return job;
}

export function addOp(state, type) {
  const current = state.ops[state.active];
  const next = blankOp(type ?? (current.type === "other" ? "rect" : current.type));
  // Cutting values repeat between operations on one tool. Positions and sizes do not.
  for (const key of ["clearance", "rpm", "feed", "plunge", "stepdown", "stepover"])
    if (filled(current.values[key]) && fieldsOf(next).includes(key))
      next.values[key] = current.values[key];
  state.ops.push(next);
  state.active = state.ops.length - 1;
  state.program = "parts";
}

export function removeOp(state, i) {
  if (state.ops.length < 2) state.ops = [blankOp()];
  else state.ops.splice(i, 1);
  if (state.active > i) state.active--;
  state.active = Math.max(0, Math.min(state.active, state.ops.length - 1));
}

export function moveOp(state, i, step) {
  const j = i + step;
  if (j < 0 || j >= state.ops.length) return;
  [state.ops[i], state.ops[j]] = [state.ops[j], state.ops[i]];
  if (state.active === i) state.active = j;
  else if (state.active === j) state.active = i;
}

export function opSummary(op, i) {
  const label =
    op.type === "other"
      ? (op.raw.kind || "custom") + " · edit through F5"
      : ALL_TYPES[op.type].label;
  const v = op.values;
  const size = filled(v.text) && op.type !== "other"
    ? v.text
    : op.type === "circle"
    ? filled(v.diameter) && "Ø" + v.diameter
    : filled(v.width) && filled(v.height) && v.width + " × " + v.height;
  return [
    i + 1 + ". " + (op.name.trim() || label),
    op.name.trim() && label,
    size,
    filled(v.depth) && "depth " + v.depth,
  ]
    .filter(Boolean)
    .join(" · ");
}

export function saveDraft(storage, state) {
  try {
    storage.setItem(DRAFT_KEY, JSON.stringify(state));
    return true;
  } catch {
    return false;
  }
}

export function loadDraft(storage) {
  try {
    const raw = JSON.parse(storage.getItem(DRAFT_KEY));
    if (raw?.v !== 1 || !Array.isArray(raw.ops) || !raw.ops.length) return null;
    const known = (op) =>
      op && typeof op.name === "string" && op.values && (op.type in ALL_TYPES || (op.type === "other" && op.raw));
    if (!raw.ops.every(known)) return null;
    const state = { ...blankState(), ...raw };
    state.active = Math.max(0, Math.min(state.active | 0, state.ops.length - 1));
    return state;
  } catch {
    return null;
  }
}
