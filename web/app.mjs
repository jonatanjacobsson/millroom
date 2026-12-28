import { segments, project, draw } from "./toolpath.mjs";
import { mountConnect } from "./connect.mjs";
import { demo } from "./demo.mjs";
import { formTool } from "./tool.mjs";
import { mountController } from "./controller.mjs";
import { mountFollow } from "./follow.mjs";
import { mountSeries, stem } from "./series.mjs";
import { mountCamera } from "./camera.mjs";
import { formatInsight } from "./insight.mjs";
import { buildMarks } from "./marks.mjs";
import { mountMarks } from "./marksui.mjs";
import { mountValidate, motionIndex } from "./validateui.mjs";
import {
  CHOICES,
  GEOMETRY_LABELS,
  TOOL_LABELS,
  TYPES,
  addOp,
  blankState,
  buildJob,
  fieldId,
  loadDraft,
  missing,
  moveOp,
  opSummary,
  removeOp,
  saveDraft,
  stateFromJob,
  toolFieldId,
} from "./draft.mjs";
import {
  checkExport,
  groupedFindings,
  prepareBlockers,
  saveText,
} from "./export.mjs";
const $ = (id) => document.getElementById(id);
const storage = (() => {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
})();
const LIVE_KEY = "millroom.liveSeen";
let archiveRows = [];
const PROFILE_NOTES = {
  controller:
    "research/masso/controller-link.md · serial G3-12345 on a G3 Touch; docs/setup.md recorded G3-Touch-12345",
  type: "docs/setup.md · dashboard observation 2026-12-20",
  dashboard_level: "docs/setup.md · dashboard observation 2026-12-20",
  firmware:
    "research/masso/controller-link.md · protocol discovery reply @5-Axis v5.09. The USB backup headed v5.03 is older than the running controller.",
  lua_enabled:
    "Unverified: controller-link.md does not record Lua entitlement. docs/editor.md notes the dashboard said Advanced; documented Lua baseline is Professional 5.13.",
  setup_source:
    "Unverified: docs/setup.md requires date, controller settings, offsets and tool evidence. Controller-link records identity and firmware, not current offsets or a complete setup snapshot.",
  g54_tool_center_bounds_mm:
    "Unverified: controller-link.md cannot read machine position or offsets. Historical USB travel is not G54 tool-center bounds.",
  clearance_z_mm:
    "Unverified: no recorded clearance above obstacles in local research.",
  lowest_tip_z_mm:
    "Unverified: no recorded lowest allowed tip height in local research.",
  max_feed_mm_min:
    "Unverified: controller-link.md does not record a current maximum feed. The v5.03 settings export is not current machine evidence.",
  max_plunge_mm_min:
    "Unverified: no current maximum plunge is recorded in local research.",
  rpm_range:
    "Unverified: Makita RT0700 / RT0701 family is confirmed, but spindle control and a measured RPM range are not. Historical VFD 24,000 RPM scaling does not establish Makita speed control.",
  installed_tool:
    "Unverified: controller-link.md lists tool-table names, not the cutter currently in the spindle.",
  model:
    "research/onefinity/guide.md · owner-confirmed Onefinity Elite Journeyman. Generation and measured travel remain unconfirmed.",
  nominal_cut_area_mm:
    "machine.json nominal 48 × 32 inch cut area. research/onefinity/guide.md: nominal size cannot establish usable travel.",
  router:
    "research/onefinity/guide.md · Makita RT0700 / RT0701 family confirmed. Assembly dimensions and spindle control unverified.",
};
let tools = [],
  jobs = [],
  result,
  plane = "XY";
let toolViewer = null,
  state = blankState();
for (const [id, fields, domId] of [
  ["rect", GEOMETRY_LABELS, fieldId],
  ["geometry", TOOL_LABELS, toolFieldId],
])
  for (const [key, text] of Object.entries(fields)) {
    const choices = id === "rect" && CHOICES[key];
    const label = document.createElement("label"),
      input = document.createElement(choices ? "select" : "input");
    label.textContent = text;
    if (choices)
      input.append(...choices.map(([value, name]) => new Option(name, value)));
    else {
      input.type = "number";
      input.step = "any";
      input.inputMode = "decimal";
    }
    input.id = domId(key);
    label.append(input);
    $(id).append(label);
  }
async function api(path, data) {
  const r = await fetch(
    "/api/" + path,
    data
      ? {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(data),
        }
      : {},
  );
  const body = await r.json().catch(() => {
    throw Error("Server reply " + r.status + " is not JSON");
  });
  if (!r.ok) throw Error(body.error);
  return body;
}
function options(id, labels) {
  $(id).replaceChildren(...labels.map((v, i) => new Option(v, i)));
}
function details(t) {
  return [
    t.shape,
    t.shank && "Skaft Ø" + t.shank + " mm",
    t.length && "L " + t.length + " mm",
    t.teeth && "Z" + t.teeth,
    t.tip_radius && "R " + t.tip_radius,
    t.price_sek && t.price_sek.toFixed(2) + " SEK",
    t.catalog_angle_deg && t.catalog_angle_deg + "°",
  ]
    .filter(Boolean)
    .join(" · ");
}
function spec() {
  let t = tools[$("tool").value];
  $("spec").textContent = t
    ? [
        details(t),
        "Ø " + t.diameter,
        "flute " + t.flute,
        "stickout " + (t.stickout ?? "?"),
        "holder Ø " + (t.holder ?? "?") + " mm",
      ]
        .filter(Boolean)
        .join(" · ")
    : "No tool selected";
}
function fill(t = {}) {
  $("toolerror").textContent = "";
  $("catalog").textContent = details(t);
  $("name").value = t.name ?? "";
  for (let k in TOOL_LABELS) $(toolFieldId(k)).value = t[k] ?? "";
  $("center").value = t.center_cut == null ? "" : t.center_cut ? "yes" : "no";
  previewTool();
}
const toolNumbers = () =>
  Object.fromEntries(
    Object.keys(TOOL_LABELS).map((k) => [k, $(toolFieldId(k)).valueAsNumber]),
  );
function editedTool() {
  const base = tools[$("tools").value] || {};
  const fields = {};
  for (const key of Object.keys(TOOL_LABELS)) {
    const input = $(toolFieldId(key));
    fields[key] = input.value === "" ? null : input.valueAsNumber;
  }
  return formTool(
    {
      ...base,
      name: $("name").value,
      center_cut: $("center").value === "" ? null : $("center").value === "yes",
    },
    fields,
  );
}
async function previewTool() {
  if (page !== 4 || !$("toolCanvas")) return;
  try {
    toolViewer ??= await import("./toolview.mjs");
    toolViewer.showTool(editedTool());
  } catch (e) {
    $("toolUnknown").textContent = "Preview unavailable · " + e.message;
  }
}
function menu(i) {
  for (let id of ["tool", "tools"]) {
    options(
      id,
      tools.map((t) => t.name),
    );
    if (id === "tool" && i < 0) $(id).prepend(new Option("— choose tool —", ""));
    $(id).selectedIndex = Math.max(0, i);
  }
  spec();
}
function syncTool() {
  const wanted = JSON.stringify(state.tool);
  let i = state.tool ? tools.findIndex((t) => JSON.stringify(t) === wanted) : -1;
  if (state.tool && i < 0) i = tools.push(state.tool) - 1;
  menu(i);
}
const persist = () => saveDraft(storage, state);
// Copy what is typed into the model before anything reads or redraws it.
function capture() {
  for (const key of ["brief", "material", "stock", "fixtures", "allowance", "plateHeight", "seriesNumber", "seriesStep", "seriesName", "turned", "source"])
    state[key] = $(key).value;
  const op = state.ops[state.active];
  op.name = $("opName").value;
  if (op.type in TYPES)
    for (const key of TYPES[op.type].fields)
      op.values[key] = $(fieldId(key)).value;
}
function writeForm() {
  for (const key of ["brief", "material", "stock", "fixtures", "allowance", "plateHeight", "seriesNumber", "seriesStep", "seriesName", "turned", "source"])
    $(key).value = state[key] ?? "";
  const op = state.ops[state.active];
  const parts = state.program !== "nc";
  $("mode").value = state.program === "parts" ? (op.type in TYPES ? op.type : "other") : state.program;
  $("mode").querySelector('[value="lua"]').disabled = state.ops.length > 1;
  $("opName").value = op.name;
  const fields = TYPES[op.type]?.fields ?? [];
  for (const key in GEOMETRY_LABELS) {
    const input = $(fieldId(key));
    input.value = op.values[key] ?? "";
    input.parentElement.hidden = !fields.includes(key);
  }
  $("opsBox").hidden = !parts;
  $("rect").style.display = parts && op.type in TYPES ? "grid" : "none";
  $("otherNote").hidden = !parts || op.type in TYPES;
  $("profileNote").hidden = !parts || op.type !== "profile";
  $("nc").hidden = parts;
  $("syntheticNote").hidden = !state.synthetic;
  syncTool();
  renderOps();
  summary();
}
function summary() {
  $("setupInfo").textContent = [
    state.material || "Material missing",
    state.tool?.name || "Tool missing",
    state.stock ? "Stock " + state.stock : "Stock missing",
  ].join(" · ");
  const gaps = missing(state);
  $("formMissing").textContent = gaps.length
    ? "Missing · " + gaps.join(" · ")
    : "Required fields are filled. Review checks them.";
  $("formMissing").classList.toggle("warn", gaps.length > 0);
}
function renderOps() {
  const n = state.ops.length;
  const button = (label, name, disabled, action) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = label;
    b.setAttribute("aria-label", name);
    b.disabled = disabled;
    b.onclick = action;
    return b;
  };
  const edit = (fn) => () => {
    capture();
    fn();
    writeForm();
    persist();
    dirty();
  };
  $("operations").replaceChildren(
    ...state.ops.map((op, i) => {
      const row = document.createElement("li");
      const pick = button(opSummary(op, i), "Edit operation " + (i + 1), false, () => {
        capture();
        state.active = i;
        writeForm();
        persist();
      });
      pick.className = "opPick" + (i === state.active ? " primary" : "");
      row.append(
        pick,
        button("↑", "Move operation " + (i + 1) + " up", !i, edit(() => moveOp(state, i, -1))),
        button("↓", "Move operation " + (i + 1) + " down", i === n - 1, edit(() => moveOp(state, i, 1))),
        button("✕", "Remove operation " + (i + 1), false, edit(() => removeOp(state, i))),
      );
      return row;
    }),
  );
}
function formChanged() {
  capture();
  persist();
  $("operations").querySelectorAll(".opPick")[state.active].textContent =
    opSummary(state.ops[state.active], state.active);
  summary();
  dirty();
}
function load(j) {
  state = stateFromJob(j);
  writeForm();
  persist();
}
function mode() {
  const value = $("mode").value;
  capture();
  if (value === "nc") state.program = "nc";
  else if (value === "lua") {
    state.program = "lua";
    if (state.ops.length === 1) state.ops[0].type = "rect";
    state.active = 0;
  } else if (value in TYPES) {
    state.program = "parts";
    state.ops[state.active].type = value;
  } else state.program = "parts";
  writeForm();
  persist();
  dirty();
}
function job() {
  capture();
  return buildJob(state);
}
function newPart() {
  state = blankState();
  writeForm();
  persist();
  dirty();
  go(5);
  $("partForm").open = true;
  $("file").value = "";
  $("notice").textContent =
    "New part · every field is blank. Enter material, stock, tool and sizes.";
}
function plot() {
  const canvas = $("plot"),
    c = canvas.getContext("2d");
  c.clearRect(0, 0, 960, 490);
  if (!result) return;
  const { report, job } = result,
    view = project(report, plane),
    i = +$("step").value;
  const [u, v] = [...plane].map((a) => "XYZ".indexOf(a)),
    boxes = [job.stock, ...job.fixtures];
  const pts = boxes
    .flatMap((b) => [
      [b[u], b[v]],
      [b[u + 3], b[v + 3]],
    ])
    .concat(view.paths.flatMap((p) => [p.from, p.to]));
  const xs = pts.map((p) => p[0]),
    ys = pts.map((p) => p[1]),
    xmin = xs.reduce((x, y) => Math.min(x, y)),
    ymin = ys.reduce((x, y) => Math.min(x, y));
  const w = xs.reduce((x, y) => Math.max(x, y)) - xmin,
    h = ys.reduce((x, y) => Math.max(x, y)) - ymin,
    s = Math.min(850 / w, 390 / h),
    x = 480 - (xmin + w / 2) * s,
    y = 245 + (ymin + h / 2) * s;
  boxes.forEach((b, k) => {
    c.fillStyle = k ? "#f4b170aa" : "#d7e5df";
    c.strokeStyle = k ? "#995225" : "#77988b";
    const args = [
      x + s * b[u],
      y - s * b[v + 3],
      s * (b[u + 3] - b[u]),
      s * (b[v + 3] - b[v]),
    ];
    c.fillRect(...args);
    c.strokeRect(...args);
  });
  c.lineWidth = 3;
  draw(c, { paths: view.paths.slice(0, i) }, { x, y, scale: s });
  const p = view.paths[i - 1];
  if (p) {
    c.fillStyle = "#132e2d";
    c.beginPath();
    c.arc(x + p.to[0] * s, y - p.to[1] * s, 7, 0, 7);
    c.fill();
  }
  $("position").textContent =
    plane +
    " · " +
    i +
    "/" +
    view.paths.length +
    (p
      ? " · L" +
        p.line +
        " · " +
        (p.rapid ? "Rapid" : "Feed") +
        " · Z " +
        p.z +
        " mm"
      : " · First approach omitted");
  for (const id of ["xy", "xz", "yz"])
    $(id).classList.toggle("primary", plane === id.toUpperCase());
}
let refreshConnect = null,
  generation = 0,
  page = 2,
  motion = [],
  viewer = null,
  currentLine = 0,
  flat = false;
const captions = [
  "Setup",
  "Program",
  null, // F3 is unused: the link can neither jog nor probe
  "Tools & Offsets",
  "MCP & part form",
  "Machine & files",
  "Field guide",
  "Job playbook",
];
const SHORT = ["Setup", "Program", null, "Tools", "MCP", "Machine", "Guide", "Playbook"];
let guideReady = null;
async function showGuide() {
  try {
    guideReady ??= Promise.all([
      import("./steps.mjs").then((mod) => mod.mountSteps($("steps"))),
      import("./guide.mjs").then((mod) => mod.mountGuide()),
    ]);
    await guideReady;
  } catch (e) {
    $("notice").textContent = e.message;
  }
}
async function showPlaybook() {
  try {
    const { mountPlaybook, renderUnreviewed } = await import("./playbook.mjs");
    if (!result) return renderUnreviewed(state.brief);
    const example = result.archive == null && isExample(result.job);
    await mountPlaybook(async () => {
      if (result.archive != null) return api("playbook", { archive: result.archive });
      return { ...(await api("playbook", result.job)), example };
    });
  } catch (e) {
    $("notice").textContent = e.message;
  }
}
function isExample(j) {
  return ["brief", "stock", "rectangle"].every(
    (key) => JSON.stringify(j[key]) === JSON.stringify(demo[key]),
  );
}
const buttons = captions.map((title, i) => {
  if (!title) return null;
  const b = document.createElement("button");
  b.innerHTML =
    "<b>F" + (i + 1) + '</b><span class="navLong">' + title +
    '</span><span class="navShort">' + SHORT[i] + "</span>";
  b.onclick = () => go(i + 1);
  $("tabs").append(b);
  return b;
});
function show(id, on) {
  $(id).hidden = !on;
}
function go(n) {
  if (page !== n && motion.length) {
    viewer?.stop();
  }
  page = n;
  buttons.forEach((b, i) => b?.classList.toggle("primary", i + 1 === n));
  show("console", n === 2 || n === 5);
  show("run", n === 2);
  show("harness", n === 5);
  $("console").classList.toggle("plain", n === 5); // 3D belongs to F2 only
  document.body.classList.toggle("onGuide", n === 7);
  for (const [k, id] of [
    [1, "settings"],
    [4, "library"],
    [6, "files"],
    [7, "guide"],
    [8, "playbook"],
  ])
    show(id, n === k);
  if (n === 4) {
    $("tools").value = $("tool").value || 0;
    fill(tools[$("tools").value]);
    table();
    previewTool();
  }
  if (n === 6) seriesView?.refresh();
  if (n === 5) {
    summary();
    refreshConnect?.();
  }
  if (n === 7) showGuide();
  if (n === 8) showPlaybook();
  if (n === 2 && motion.length) viewer?.planar(flat);
  if (n === 2)
    $("state").textContent = motion.length ? "SIM STOPPED" : "NO PREVIEW";
  if (n === 5)
    $("state").textContent = "MCP";
  if (n !== 2 && n !== 5) $("state").textContent = "OFFLINE · F" + n;
  window.scrollTo(0, 0);
}
document
  .querySelectorAll("[data-page]")
  .forEach((b) => (b.onclick = () => go(+b.dataset.page)));
function reportTab(on) {
  show("report", on);
  show("code", !on);
  $("program").classList.toggle("primary", !on);
  $("alarms").classList.toggle("primary", on);
}
$("program").onclick = () => reportTab(false);
$("alarms").onclick = () => reportTab(true);
function enabled(ok) {
  for (const id of [
    "play",
    "hold",
    "rewind",
    "finished",
    "timeline",
  ])
    $(id).disabled = !ok;
  for (const el of document.querySelectorAll("#views button"))
    if (el.id !== "cameraToggle") el.disabled = !ok;
}
function barStatus(text) {
  $("barStatus").textContent = text;
  $("barStatus").dataset.state = /^BLOCKED|^Not reviewed|^Review required/.test(text)
    ? "blocked"
    : "manual";
}
// What may be downloaded or prepared follows the current review only.
function updateActions() {
  const archived = result?.archive != null;
  const blockers = prepareBlockers(result, { archive: archived });
  $("preparePart").disabled = blockers.length > 0;
  list("prepareWhy", blockers);
  $("prepareBox").hidden = !blockers.length;
  $("downloadNc").disabled = result
    ? archived
    : !(state.program === "nc" && state.source.trim());
}
const marksTrack = mountMarks($("timeline"), { motion: true });
const marksFlat = mountMarks($("step"));
// The collision answer comes from the backend core. Clicking a finding moves the 3D view, the slider and the code.
const validation = mountValidate($("validate"), {
  goto(line, point) {
    if (!ready()) return;
    const i = motionIndex(motion, line);
    if (i < 0) {
      $("notice").textContent = "No traced motion at or after L" + line + ".";
      return;
    }
    $("notice").textContent = "";
    viewer.seek(i);
    viewer.showMarker?.(point, "L" + line);
    reportTab(false);
  },
});
function setMarks(model) {
  marksTrack.set(model);
  marksFlat.set(model);
}
function reset() {
  setMarks(undefined);
  validation.clear();
  viewer?.showMarker?.(null);
  $("sendPart").hidden = true;
  $("handoff").textContent = "";
  $("seriesBox").hidden = true;
  $("exportInfo").replaceChildren();
  viewer?.stop();
  result = null;
  $("save").disabled = $("edit").disabled = false;
  motion = [];
  currentLine = 0;
  enabled(false);
  $("step").max = 0;
  $("empty").textContent = "Review required · F5 to generate or F6 to load";
  show("empty", true);
  $("status").textContent = "Review required";
  for (const k of [
    "position",
    "findings",
    "insight",
    "code",
    "limits",
    "notice",
    "machineStatus",
    "pose",
    "feedDisplay",
    "rpmDisplay",
    "toolName",
    "footprint",
    "jobTitle",
  ])
    $(k).textContent = "";
  $("state").textContent = "NO PREVIEW";
  $("timeline").value = 0;
  plot();
  barStatus("Review required");
  updateActions();
}
function list(id, items) {
  $(id).replaceChildren(
    ...items.map((s) => {
      let p = document.createElement("p");
      p.textContent = s;
      return p;
    }),
  );
}
function findingLines(extra = []) {
  const { report } = result;
  return [
    ...(groupedFindings(result) ?? report.errors),
    ...(report.missing.length
      ? ["Missing setup data · " + report.missing.join(", ")]
      : []),
    ...extra,
  ];
}
function notReviewed(headline, reasons) {
  $("status").textContent = "Not reviewed · " + headline;
  barStatus("Not reviewed · " + headline);
  list("findings", reasons);
  show("empty", true);
  $("empty").textContent = "Not reviewed · " + headline;
  reportTab(true);
}
function line(n) {
  if (n === currentLine) return;
  currentLine = n;
  const code = $("code");
  code.scrollTop = Math.max(0, (n - 0.5) * 24 - code.clientHeight / 2);
  renderRows();
}
let sourceLines = [];
function renderRows() {
  const code = $("code"),
    start = Math.max(0, Math.floor(code.scrollTop / 24) - 10);
  const frag = document.createDocumentFragment();
  for (let i = start; i < Math.min(sourceLines.length, start + 50); i++) {
    const row = document.createElement("div"),
      num = document.createElement("span");
    num.textContent = i + 1;
    row.append(num, sourceLines[i]);
    row.onclick = () => jump(i + 1);
    if (i + 1 === currentLine) row.className = "current";
    row.style.cssText =
      "position:absolute;height:24px;line-height:24px;min-width:100%;top:" +
      i * 24 +
      "px";
    frag.append(row);
  }
  code.firstChild?.replaceChildren(frag);
}
$("code").onscroll = renderRows;
function display({ point, m, playing }) {
  if (!result) return;
  $("feedDisplay").nextElementSibling.hidden = m.rapid;
  $("feedDisplay").nextElementSibling.textContent = result.report.rotary
    ? "F word"
    : "mm/min";
  $("feedDisplay").textContent = m.rapid ? "rapid" : (m.feed ?? "—");
  $("rpmDisplay").textContent = speeds[m.line - 1] ?? "—";
  $("state").textContent = playing ? "SIM RUNNING" : "SIM STOPPED";
  line(m.line);
}
document.addEventListener("motion", (e) => display(e.detail));
document.addEventListener("simulation", (e) => {
  if (!result) return;
  const extra = e.detail.findings.slice(0, 24);
  list("findings", findingLines([
    ...extra,
    ...(e.detail.findings.length > extra.length
      ? [e.detail.findings.length - extra.length + " further collisions"]
      : []),
  ]));
  list("limits", [
    ...result.report.limitations,
    ...e.detail.limitations,
    "Illustrative Makita mount and centered stock. Playback uses programmed F and segment length. Rapid rates, missing feeds and rotary units stay unverified. Unknown approaches omitted. Collision and remaining stock use estimated geometry.",
  ]);
});
let speeds = [];
function codeRows(src) {
  let rpm = null;
  speeds = [];
  sourceLines = src.split(/\r?\n/);
  for (const s of sourceLines) {
    const speed = s
      .replace(/\([^()]*\)|;.*/g, "")
      .match(/S\s*(\d+(?:\.\d+)?)/i);
    if (speed) rpm = speed[1];
    speeds.push(rpm);
  }
  const spacer = document.createElement("section");
  spacer.style.cssText =
    "position:relative;height:" + sourceLines.length * 24 + "px";
  $("code").replaceChildren(spacer);
  $("code").scrollTop = 0;
  renderRows();
}
// One spinner in the middle of the picture. "review" and "follow" can wait at the same time.
const waits = new Map();
function loading(who, text = "") {
  if (text) waits.set(who, text);
  else waits.delete(who);
  const last = [...waits.values()].at(-1);
  $("loading").hidden = !last;
  $("loadingText").textContent = last ?? "";
  $("stage").setAttribute("aria-busy", String(!!last));
}
let reviewing = 0, seriesView = null;
async function review(save = false, archive = null, preset = null) {
  reviewing++;
  try {
    return await reviewOnce(save, archive, preset);
  } finally {
    if (!--reviewing) loading("review");
  }
}
async function reviewOnce(save, archive, preset) {
  const token = ++generation;
  reset();
  if (archive !== null) $("save").disabled = $("edit").disabled = true;
  let body = preset;
  if (archive === null && !preset) {
    try {
      body = job();
    } catch (e) {
      const gaps = missing(state);
      notReviewed(
        gaps.length + (gaps.length === 1 ? " item missing" : " items missing"),
        gaps.length ? gaps.map((gap) => "Missing · " + gap) : [e.message],
      );
      return;
    }
  }
  loading("review", "Checking the program");
  try {
    const r =
      archive !== null
        ? await api("archive/" + archive)
        : await api(save ? "jobs" : "review", body);
    if (token !== generation) return;
    result = save ? r.data : r;
    if (archive !== null) result.archive = Number(archive);
    if (save) {
      jobs.unshift(r);
      historyMenu();
      $("saved").selectedIndex = 1;
      $("notice").textContent = "Saved revision " + r.id;
    }
    const a = result.report,
      j = result.job;
    updateActions();
    motion = segments(a);
    $("status").textContent =
      a.status + " · " + a.moves.length + " motion blocks";
    const counts =
      a.status +
      " · " +
      a.errors.length +
      (a.errors.length === 1 ? " finding · " : " findings · ") +
      a.missing.length +
      " missing settings";
    barStatus(counts);
    list("insight", formatInsight(a.insight || result.insight));
    list("findings", findingLines());
    validation.start(result.source, j);
    list("limits", [
      ...a.limitations,
      "Illustrative Makita mount and centered stock. Playback uses programmed F and segment length. Rapid rates, missing feeds and rotary units stay unverified. Unknown approaches omitted. Collision scan and stock removal run after the path loads.",
    ]);
    $("step").max = motion.length;
    $("step").value = motion.length;
    setTimeout(() => {
      if (token !== generation) return;
      setMarks(buildMarks({ source: result.source, paths: motion, trace: a.trace }));
    }, 0);
    // The short name here; what is assumed about the tool stays in its full name (hover, F1 and F4).
    $("toolName").textContent = j.tool.name.split(" - ")[0];
    $("toolName").title = j.tool.name;
    $("jobTitle").textContent = stem(a.series?.file) || j.brief || "Local NC program";
    // Flat drawings add something only for a turning part; Top and Side show the rest.
    for (const id of ["xy", "xz", "yz"]) show(id, Boolean(a.rotary));
    seriesView?.strip();
    codeRows(result.source);
    reportTab(true);
    if (!motion.length) {
      $("empty").textContent = "No complete XYZ segment · see Checks";
      return;
    }
    loading("review", "Drawing the path");
    viewer = await (await import("./machinedom.mjs")).mountMachine();
    if (token !== generation) return;
    viewer.useBackendCollisions?.(true);
    enabled(true);
    setPlane(false);
    viewer.preview(result, motion);
    show("empty", false);
  } catch (e) {
    if (token !== generation) return;
    $("notice").textContent = e.message;
    if (result) {
      show("empty", true);
      $("empty").textContent = "Preview unavailable · " + e.message;
    } else notReviewed(e.message, [e.message]);
  }
}
$("preparePart").onclick = async () => {
  const snapshot = result;
  const {revision, sha256} = snapshot.report;
  $("preparePart").disabled = true;
  $("sendPart").hidden = true;
  $("handoff").textContent = "Comparing CAD removal with feature volume…";
  try {
    const file = await api("handoff", {job:snapshot.job, revision, sha256});
    if (snapshot !== result) return;
    $("handoff").textContent = file.folder + "/" + file.name + " · " +
      file.kernel + " · " + file.removed.toFixed(2) + " mm³ · " + sha256;
    $("sendPart").hidden = false;
    $("sendPart").onclick = async () => {
      if (snapshot !== result || !confirm("Confirm manual review of the tool, setup, offsets and path. Store " +
        file.name + " on G3-12345 USB? No load or start.")) return;
      $("sendPart").disabled = true;
      try {
        await api("handoff/send", {...file, confirm:true});
        $("notice").textContent = "Stored " + file.name + " on USB. No load or start.";
      } catch (e) {
        $("notice").textContent = e.message;
      } finally {
        $("sendPart").disabled = false;
      }
    };
  } catch (e) {
    if (snapshot === result) $("handoff").textContent = "Not prepared · " + e.message;
  } finally {
    if (snapshot === result) $("preparePart").disabled = false;
  }
};
$("downloadNc").onclick = async () => {
  const snapshot = result,
    token = generation;
  const body = snapshot ? { job: snapshot.job } : { nc: state.source };
  go(2);
  reportTab(true);
  const box = $("exportInfo");
  box.textContent = "Preparing the NC copy…";
  $("report").scrollTop = 0;
  $("downloadNc").disabled = true;
  try {
    const file = await api("export", body);
    if (token !== generation) return;
    const { verified } = await checkExport(file, snapshot?.report.sha256);
    if (token !== generation) return;
    saveText(document, file.filename, file.nc);
    const errors = file.review?.errors ?? file.review?.report?.errors;
    const gaps = file.review?.missing ?? file.review?.report?.missing;
    list("exportInfo", [
      "Downloaded " + file.filename,
      "Status " + file.status + " · not approved to run" +
        (errors ? " · " + errors.length + " findings" : "") +
        (gaps ? " · " + gaps.length + " missing settings" : ""),
      "SHA-256 " + file.sha256,
      verified
        ? "This browser checked the text against the SHA-256."
        : "Plain HTTP: this browser cannot re-check the SHA-256. Compare it on the workshop host.",
    ]);
    barStatus(file.status + " · NC copy downloaded · not approved");
  } catch (e) {
    if (token === generation)
      box.textContent = "Download failed · " + e.message;
  } finally {
    if (token === generation) updateActions();
  }
};
function historyMenu() {
  options("saved", [
    "Example setup",
    ...jobs.map((j) => "#" + j.id + " " + j.data.job.brief),
  ]);
  $("saved").selectedIndex = 0;
}
function dirty() {
  generation++;
  reset();
}
$("setup").oninput = (e) => {
  if (e.target.closest("#guide") || e.target.closest("#playbook")) return;
  if (
    (!e.target.closest("#library") &&
      !["saved", "archive"].includes(e.target.id)) ||
    e.target.id === "tool"
  )
    dirty();
};
document.addEventListener("input", (e) => {
  if (
    e.target.matches(
      "#brief,#material,#stock,#fixtures,#allowance,#plateHeight,#seriesForm input,#seriesForm select,#opName,#source,#rect input,#rect select",
    )
  )
    formChanged();
});
$("mode").onchange = mode;
$("tool").onchange = () => {
  state.tool = tools[$("tool").value] ?? null;
  spec();
  persist();
  summary();
  dirty();
};
$("addOp").onclick = () => {
  capture();
  addOp(state);
  writeForm();
  persist();
  dirty();
};
$("ownValues").onclick = () => {
  if (!confirm("Confirm that stock, fixtures, tool and cutting values are your own, not example values."))
    return;
  state.synthetic = false;
  writeForm();
  persist();
  dirty();
};
document.querySelectorAll("[data-new]").forEach((b) => (b.onclick = newPart));
$("file").onchange = async () => {
  const f = $("file").files[0];
  if (!f) return;
  dirty();
  const token = generation;
  const bytes = await f.arrayBuffer();
  let match = -1,
    note = "";
  // crypto.subtle only exists on HTTPS and localhost.
  if (globalThis.crypto?.subtle) {
    const digest = Array.from(
      new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
      (v) => v.toString(16).padStart(2, "0"),
    ).join("");
    match = archiveRows.findIndex((r) => r.sha256 === digest);
  } else
    note =
      "Plain HTTP page: the browser cannot hash files. Loaded as a local file without the USB archive match.";
  if (token !== generation) return;
  $("fileNote").textContent = note;
  if (match >= 0) {
    $("archive").value = String(match);
    go(2);
    return review(false, match);
  }
  const text = new TextDecoder().decode(bytes);
  capture();
  state.source = text;
  state.brief = f.name;
  state.program = "nc";
  writeForm();
  persist();
  updateActions();
  $("file").value = "";
  try {
    const scanned = await api("insight", { source: text });
    if (token !== generation) return;
    list("insight", formatInsight(scanned));
    reportTab(true);
  } catch (e) {
    note += " " + e.message;
  }
  go(2);
  $("notice").textContent =
    note || f.name + " loaded. Press Review to check it against the current setup.";
};
$("edit").onclick = () => {
  capture();
  if (result) state.source = result.source;
  else if (!state.source) {
    $("notice").textContent = "Load or generate a program first";
    return;
  }
  state.program = "nc";
  writeForm();
  persist();
  dirty();
  go(5);
  $("partForm").open = true;
};
function table() {
  $("toolTable").replaceChildren(
    ...tools.map((t, i) => {
      const b = document.createElement("button");
      b.textContent = t.name + "  ·  Ø" + t.diameter + " mm";
      b.classList.toggle("primary", i === +$("tools").value);
      b.onclick = () => {
        $("tools").value = i;
        fill(t);
        for (const row of $("toolTable").children)
          row.classList.toggle("primary", row === b);
      };
      b.ondblclick = () => {
        $("name").focus();
        $("name").select();
      };
      return b;
    }),
  );
}
$("tools").onchange = () => {
  fill(tools[$("tools").value]);
  table();
};
$("library").addEventListener("input", (e) => {
  if (e.target.closest("#geometry") || e.target.id === "name" || e.target.id === "center")
    previewTool();
});
$("library").addEventListener("change", (e) => {
  if (e.target.id === "center") previewTool();
});
function chooseTool(i) {
  capture();
  state.tool = tools[i];
  menu(i);
  persist();
  summary();
  dirty();
}
$("useTool").onclick = () => {
  chooseTool(+$("tools").value);
  $("notice").textContent = "Selected " + state.tool.name;
};
$("add").onclick = async () => {
  try {
    let r = await api("tools", {
      ...tools[$("tools").value],
      name: $("name").value,
      ...toolNumbers(),
      center_cut: $("center").value === "" ? null : $("center").value === "yes",
    });
    tools.push(r.data);
    chooseTool(tools.length - 1);
    table();
    fill(r.data);
    previewTool();
    $("notice").textContent = "Tool version saved";
  } catch (e) {
    $("toolerror").textContent = e.message;
  }
};
function runReview(save = false) {
  go(2);
  review(save);
}
$("review").onclick = () => runReview();
$("save").onclick = () => runReview(true);
$("barStatus").onclick = () => {
  go(2);
  reportTab(true);
};
document
  .querySelectorAll("[data-review]")
  .forEach((b) => (b.onclick = () => runReview()));
$("saved").ondblclick = $("load").onclick = () => {
  const i = +$("saved").value;
  load(i ? jobs[i - 1].data.job : demo);
  runReview();
};
function setPlane(on) {
  flat = on;
  show("plot", on);
  show("flat", on);
  show("track", !on);
  show("machineCanvas", !on);
  show("triad", !on);
  show("layers", !on);
  $("layers").style.display = on ? "none" : "flex";
  viewer?.planar(on);
  if (on) {
    $("play").disabled = $("timeline").disabled = false;
    for (const b of $("views").children) b.classList.remove("primary");
    plot();
  }
}
$("step").oninput = () => {
  viewer?.seek(+$("step").value);
  plot();
};
for (const id of ["xy", "xz", "yz"])
  $(id).onclick = () => {
    plane = id.toUpperCase();
    setPlane(true);
    $("step").oninput();
  };
$("views").addEventListener(
  "click",
  (e) => {
    if (
      e.target.tagName === "BUTTON" &&
      !["xy", "xz", "yz"].includes(e.target.id)
    ) {
      setPlane(false);
    }
  },
  true,
);
function ready() {
  if (!viewer || !motion.length) return false;
  if (flat || $("compare").classList.contains("primary")) $("overview").click();
  return true;
}
$("hold").onclick = () => viewer?.stop();
$("rewind").onclick = () => {
  if (ready()) viewer.seek(0);
};
$("play").addEventListener("click", ready, true);
function jump(n) {
  if (!ready()) return;
  const i = motion.findIndex((m) => m.line === n);
  if (i < 0) {
    $("notice").textContent =
      "Select a traced motion line. The first approach is omitted.";
    return;
  }
  $("notice").textContent = "";
  viewer.seek(i);
  reportTab(false);
}
function mountMeasured(data) {
  const box = $("measured");
  for (const group of data.groups) {
    const head = document.createElement("h4"), source = document.createElement("small"), list = document.createElement("ul");
    head.textContent = group.title;
    source.textContent = group.source + (group === data.groups[0] ? " · " + data.updated : "");
    for (const [state, name, text] of group.items) {
      const row = document.createElement("li"), label = document.createElement("b"), value = document.createElement("span");
      row.dataset.state = state;
      label.textContent = name;
      value.textContent = text;
      row.append(label, value);
      list.append(row);
    }
    box.append(head, source, list);
  }
}
function openHash() {
  const n = /^#f([124-8])$/i.exec(location.hash)?.[1];
  if (n) go(+n);
}
window.addEventListener("hashchange", openHash);
document.addEventListener("keydown", (e) => {
  if (e.altKey || e.metaKey) return;
  if (/^F[124-8]$/.test(e.key)) {
    e.preventDefault();
    go(+e.key[1]);
    return;
  }
  if (e.key === "Escape") {
    if (motion.length) viewer?.stop();
    return;
  }
  if (/INPUT|TEXTAREA|SELECT/.test(e.target.tagName)) return;
  if (
    page === 2 &&
    e.ctrlKey &&
    ["s", "r"].includes(e.key.toLowerCase())
  ) {
    e.preventDefault();
    if (!e.repeat)
      $(
        { s: "play", r: "rewind" }[e.key.toLowerCase()],
      ).click();
  }
});
try {
  mountMeasured(await api("measured"));
  const profile = await api("profile");
  for (const [k, v] of Object.entries(profile)) {
    const row = document.createElement("div"),
      label = document.createElement("span"),
      note = document.createElement("small"),
      b = document.createElement("b");
    row.className = "item";
    label.textContent = k.replaceAll("_", " ");
    note.textContent = PROFILE_NOTES[k] || "No local source recorded for this field.";
    label.append(note);
    b.textContent = Array.isArray(v)
      ? v.join(" × ")
      : String(v ?? "Unverified");
    row.append(label, b);
    $("profile").append(row);
  }
  tools = [demo.tool, ...(await api("tools")).map((r) => r.data)];
  jobs = await api("jobs");
  historyMenu();
  const draft = storage && loadDraft(storage);
  if (draft) {
    state = draft;
    writeForm();
    persist();
  } else load(demo);
  if (draft && missing(state).length) {
    go(5);
    $("partForm").open = true;
    reset();
  } else {
    go(2);
    await review();
  }
  openHash();
} catch (e) {
  $("notice").textContent = e.message;
}

archiveRows = await api("archive");
options(
  "archive",
  archiveRows.map(
    (r) =>
      r.file +
      (/^(1001|egg|Lightsaber)\.nc$/.test(r.file) ? " · XYZ + A" : " · XYZ"),
  ),
);
$("replay").disabled = !archiveRows.length;
$("replay").onclick = () => {
  go(2);
  review(false, $("archive").value);
};
refreshConnect = mountConnect({ api, go });
mountController({
  api,
  // The setup goes with a file only when that very program is open here.
  setupFor: (text) => (result && result.source === text ? result.job : null),
  follow: () => {
    go(2);
    if (!following.on) following.set(true);
  },
});
seriesView = mountSeries({
  api,
  current: () => result,
  notice: (text) => { $("notice").textContent = text; },
  open: async (kept) => {
    go(2);
    load(kept);
    await review(false, null, kept);
  },
  form: {
    read: () => {
      capture();
      const number = Number(state.seriesNumber) || null, step = Number(state.seriesStep) || null;
      return { number, step, job: buildJob({ ...state, seriesNumber: "", seriesStep: "" }) };
    },
    write: (s) => {
      Object.assign(state, { seriesNumber: String(s.number), seriesStep: String(s.step), seriesName: s.name ?? "", turned: s.turned ?? "" });
      writeForm();
      persist();
    },
  },
});
seriesView.refresh();
const following = mountFollow({
  api,
  wait: (text) => loading("follow", text),
  program: () => result && { id: result.report.sha256 ?? generation, moves: motion, lines: result.source.split("\n").length },
  open: async (kept) => {
    go(2);
    load(kept);
    await review(false, null, kept);
    if (!result) throw Error("The kept program could not be read");
    viewer?.followLayers(true, true);
  },
  move: (n) => {
    viewer?.followLayers(true);
    viewer?.follow(n);
  },
  // The simulator's own start and hold must not be mistaken for the machine's while following.
  busy: (on) => {
    document.body.classList.toggle("following", on);
    if (on) viewer?.stop();
    viewer?.followLayers(on);
  },
});
mountCamera({ api });
$("cameraToggle").disabled = false;
watchLive();
async function applyLive(data, stay) {
  if (!data?.seq || !data.job) return;
  // A publish already shown must not replace the draft after a reload.
  const stamp = String(data.updated ?? data.seq);
  try {
    if (storage?.getItem(LIVE_KEY) === stamp) return;
    storage?.setItem(LIVE_KEY, stamp);
  } catch {
    /* Without storage every reload shows the latest publish. */
  }
  const { source: posted, ...geometry } = data.job;
  const source = data.source || posted;
  const synthetic = Boolean(data.job.synthetic || data.synthetic);
  const digest = data.mill_review?.sha256;
  go(2);
  // Keep the operations for the part form and F8 when they give the same NC.
  if (geometry.operations || geometry.shape || geometry.rectangle) {
    load({ ...geometry, synthetic });
    await review(false, null, { ...geometry, synthetic });
  }
  if (source && (!result || (digest && result.report.sha256 !== digest))) {
    const { operations, shape, rectangle, sheet, generator, ...setup } = geometry;
    const exact = { ...setup, synthetic, source };
    load(exact);
    await review(false, null, exact);
  }
  if (stay) go(stay);
  const same = digest && result?.report.sha256 === digest;
  $("notice").textContent =
    "MCP live preview · " +
    (result?.report.status || data.status || "not reviewed") +
    (digest && !same ? " · NC differs from the MCP draft" : "") +
    " · preview cannot authorize machining";
}
function watchLive() {
  let last = 0;
  const take = (data, stay = 0) => {
    if (!data?.seq || data.seq === last) return;
    last = data.seq;
    applyLive(data, stay).catch((e) => {
      $("notice").textContent = e.message;
    });
  };
  const listen = () => {
    const es = new EventSource("/api/live/stream");
    es.onmessage = (ev) => {
      try {
        take(JSON.parse(ev.data));
      } catch (e) {
        $("notice").textContent = e.message;
      }
    };
  };
  // A job from before this page opened must not leave a linked F5, F7 or F8.
  const linked = Number(/^#f([124-8])$/i.exec(location.hash)?.[1] || 0);
  api("live")
    .then((data) => take(data, linked))
    .catch(() => {})
    .finally(listen);
}
