// Stop marks for the motion sliders. Pure: no DOM, no network.
// Marks come from the reviewed program's own lines and are mapped to slider
// positions, where position t means "t path segments are done".
// Nothing here invents a tool name, a dwell unit or a duration.

export const KIND = {
  tool: "Tool change",
  stop: "Program stop",
  optional: "Optional stop",
  dwell: "Dwell",
  spindleOn: "Spindle start",
  spindleOff: "Spindle stop",
  end: "Program end",
  gap: "Trace gap",
  halt: "Trace stopped",
};

// Programs without a mark kind of their own can still be rendered as "other".
const PRIORITY = ["tool", "stop", "optional", "end", "halt", "gap", "dwell", "spindleOn", "spindleOff"];

function stripComments(line) {
  if (line.indexOf("(") < 0 && line.indexOf(";") < 0) return [line, ""];
  const notes = [];
  let out = line.replace(/\(([^()]*)\)/g, (_, c) => (notes.push(c.trim()), " "));
  const semi = out.indexOf(";");
  if (semi >= 0) {
    notes.push(out.slice(semi + 1).trim());
    out = out.slice(0, semi);
  }
  return [out, notes.filter(Boolean).join(" ")];
}

const QUICK = /[MmGgTt]\s*\d/;
const WORD = /([A-Za-z])\s*([-+]?(?:\d+\.?\d*|\.\d+))/g;

function diameterFrom(text) {
  const m = /(?:[Ø⌀ø]|\bdia(?:meter)?\.?\s*|\bD\s*)(\d+(?:\.\d+)?)|(\d+(?:\.\d+)?)\s*mm\b/i.exec(text || "");
  if (!m) return null;
  const v = Number(m[1] ?? m[2]);
  return Number.isFinite(v) && v > 0 ? v : null;
}

// Events in source order. `line` is 1-based like the review's move.line.
export function parseEvents(source) {
  const lines = String(source ?? "").split(/\r?\n/);
  const events = [];
  const subs = []; // [{o, from, to}] subprogram bodies, 1-based inclusive
  let pending = null; // a T word waiting for its M6
  let openSub = null;
  let coming = null; // the cutter fetched last
  let lastPureComment = "";
  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i];
    const n = i + 1;
    const hasC = raw.indexOf("(") >= 0 || raw.indexOf(";") >= 0;
    if (!hasC && !QUICK.test(raw) && !/^\s*[Oo]\s*\d/.test(raw)) continue;
    const [code, note] = stripComments(raw);
    const text = code.replace(/^\s*%\s*$/, "").replace(/\bN\s*\d+/gi, " ");
    if (!text.trim()) {
      lastPureComment = note || "";
      continue;
    }
    const words = [];
    let w;
    WORD.lastIndex = 0;
    while ((w = WORD.exec(text))) words.push([w[1].toUpperCase(), Number(w[2])]);
    const before = lastPureComment;
    lastPureComment = "";
    if (!words.length) continue;
    const has = (letter, value) => words.some(([l, v]) => l === letter && v === value);
    const word = (letter) => words.find(([l]) => l === letter)?.[1];
    // Subprogram boundaries (M98 programs): O1234 ... M99.
    const first = words[0];
    if (first[0] === "O" && !openSub) {
      openSub = { o: first[1], from: n, to: lines.length };
      subs.push(openSub);
    }
    const tWord = Number.isFinite(word("T")) ? word("T") : null;
    const flush = () => {
      if (!pending) return;
      events.push({ line: pending.line, kind: "tool", m6: false, tool: pending.tool, name: pending.name, diameter: diameterFrom(pending.name) });
      pending = null;
    };
    const named = note || (/tool|T\s*\d|[Øø⌀]|\bdia/i.test(before) ? before : "");
    if (tWord !== null) coming = tWord;
    if (has("M", 6)) {
      const tool = tWord ?? pending?.tool ?? coming;
      const name = note || pending?.name || named || null;
      pending = null;
      events.push({ line: n, kind: "tool", m6: true, tool, name, diameter: diameterFrom(name) });
    } else {
      // T without M6 on this line: a tool select. It is an M6 partner when an
      // M6 follows before any motion; otherwise it is the program's own change.
      const moves = words.some(([l, v]) => (l === "G" && v >= 0 && v <= 3) || "XYZA".includes(l));
      if (moves || tWord !== null) flush();
      if (tWord !== null) pending = { line: n, tool: tWord, name: named || null };
    }
    if (has("M", 0)) events.push({ line: n, kind: "stop" });
    else if (has("M", 1)) events.push({ line: n, kind: "optional" });
    if (has("G", 4)) {
      const s = word("S");
      const p = word("P");
      const x = word("X");
      events.push({
        line: n,
        kind: "dwell",
        seconds: Number.isFinite(s) ? s : null, // only S is documented as seconds
        p: Number.isFinite(p) ? p : Number.isFinite(x) ? x : null,
        pWord: Number.isFinite(p) ? "P" : Number.isFinite(x) ? "X" : null,
      });
    }
    if (has("M", 3) || has("M", 4)) {
      const s = word("S");
      events.push({ line: n, kind: "spindleOn", dir: has("M", 3) ? "M3" : "M4", rpm: Number.isFinite(s) ? s : null });
    }
    if (has("M", 5)) events.push({ line: n, kind: "spindleOff" });
    if (has("M", 2) || has("M", 30)) events.push({ line: n, kind: "end", code: has("M", 30) ? "M30" : "M2" });
    if (has("M", 98)) {
      const pNo = word("P");
      if (Number.isFinite(pNo)) events.push({ line: n, kind: "call", target: pNo });
    }
    if (has("M", 99) && openSub) {
      openSub.to = n;
      openSub = null;
    }
  }
  if (pending) events.push({ line: pending.line, kind: "tool", m6: false, tool: pending.tool, name: pending.name, diameter: diameterFrom(pending.name) });
  events.sort((a, b) => a.line - b.line);
  return { events, subs };
}

function subAt(subs, line) {
  for (const s of subs) if (line >= s.from && line <= s.to) return s;
  return null;
}

// Slider position of each event: the number of path segments finished when the
// program reaches the event. Walks the path once; subprograms are re-entered
// on every call so repeated M98 bodies mark every pass.
export function mapEvents({ events, subs }, paths) {
  const placed = [];
  const main = events.filter((e) => !subAt(subs, e.line));
  const bySub = new Map(subs.map((s) => [s, events.filter((e) => e.line >= s.from && e.line <= s.to)]));
  const lowerBound = (list, line) => {
    let lo = 0;
    let hi = list.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (list[mid].line < line) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  };
  const fire = (list, from, to, pos) => {
    for (let k = from; k < to; k++) if (list[k].kind !== "call") placed.push({ ...list[k], pos });
  };
  let mainCursor = 0; // next unfired main event
  let prevSub = null;
  let prevLine = 0;
  let subCursor = 0;
  for (let i = 0; i < paths.length; i++) {
    const line = paths[i].line;
    if (!Number.isFinite(line)) continue;
    const sub = subAt(subs, line);
    if (sub) {
      const list = bySub.get(sub);
      if (prevSub !== sub || line <= prevLine) {
        subCursor = lowerBound(list, sub.from);
        // The call in the main flow is where the main events before it happen.
        let c = mainCursor;
        while (c < main.length && !(main[c].kind === "call" && main[c].target === sub.o)) c++;
        if (c < main.length) {
          fire(main, mainCursor, c, i);
          mainCursor = c + 1;
        }
      }
      const stop = lowerBound(list, line + 1);
      fire(list, subCursor, stop, i);
      subCursor = Math.max(subCursor, stop);
      prevSub = sub;
      prevLine = line;
    } else {
      prevSub = null;
      const stop = lowerBound(main, line + 1);
      fire(main, mainCursor, stop, i);
      mainCursor = Math.max(mainCursor, stop);
    }
  }
  fire(main, mainCursor, main.length, paths.length);
  return placed;
}

// Places where playback skips motion: a path that does not start where the
// previous one ended (an unknown approach, or a block outside the known trace).
export function findGaps(paths, tol = 1e-6) {
  const out = [];
  for (let i = 1; i < paths.length; i++) {
    const a = paths[i - 1].to;
    const b = paths[i].from;
    if (
      Math.abs(a[0] - b[0]) > tol ||
      Math.abs(a[1] - b[1]) > tol ||
      Math.abs(a[2] - b[2]) > tol ||
      Math.abs((paths[i - 1].a1 ?? 0) - (paths[i].a0 ?? 0)) > tol
    )
      out.push({
        line: paths[i].line,
        kind: "gap",
        pos: i,
        prevLine: paths[i - 1].line,
      });
  }
  return out;
}

export function describe(mark) {
  const L = "L" + mark.line;
  switch (mark.kind) {
    case "tool": {
      const id = mark.tool === null || mark.tool === undefined ? "tool unknown" : "T" + mark.tool;
      const bits = [];
      if (mark.name) bits.push(mark.name);
      else bits.push("name unknown");
      if (Number.isFinite(mark.diameter) && !(mark.name && /\d/.test(mark.name))) bits.push("Ø" + mark.diameter + " mm");
      return `${mark.m6 === false ? "Tool select" : "Tool change"} · ${id} · ${bits.join(" · ")}${mark.m6 === false ? " · no M6 in program" : ""} · ${L}`;
    }
    case "stop":
      return `Program stop M0 · ${L}`;
    case "optional":
      return `Optional stop M1 · ${L}`;
    case "dwell": {
      const t = Number.isFinite(mark.seconds)
        ? mark.seconds + " s"
        : Number.isFinite(mark.p)
          ? mark.pWord + mark.p + " (unit per controller)"
          : "time not given";
      return `Dwell G4 · ${t} · ${L}`;
    }
    case "spindleOn":
      return `Spindle start ${mark.dir}${Number.isFinite(mark.rpm) ? " · S" + mark.rpm : ""} · ${L}`;
    case "spindleOff":
      return `Spindle stop M5 · ${L}`;
    case "end":
      return `Program end ${mark.code} · ${L}`;
    case "gap":
      return `Trace gap · motion after L${mark.prevLine} is not shown · ${L}`;
    case "halt":
      return `Trace stopped · ${mark.line ? L : "no line recorded"} · later lines are not drawn`;
    default:
      return L;
  }
}

// Marks for one reviewed program. `paths` is segments(report); `trace` is the
// review's trace summary; `tools` is an optional {number: {name, diameter}} table.
export function buildMarks({ source, paths, trace = null, tools = null }) {
  const parsed = parseEvents(source);
  const marks = mapEvents(parsed, paths);
  for (const g of findGaps(paths)) marks.push(g);
  if (trace && trace.stopped) {
    const line = Number(trace.stopped_at);
    marks.push({ kind: "halt", line: Number.isFinite(line) ? line : 0, pos: paths.length });
  }
  for (const m of marks) {
    if (m.kind !== "tool") continue;
    const known = tools?.[m.tool];
    if (known) {
      m.name = m.name ?? known.name ?? null;
      m.diameter = m.diameter ?? (Number.isFinite(known.diameter) ? known.diameter : null);
    }
  }
  marks.sort((a, b) => a.pos - b.pos || a.line - b.line);
  for (const m of marks) m.text = describe(m);
  return { marks, sections: sections(marks, paths.length), total: paths.length };
}

// Tool sections between tool changes. Only programs with a tool change have them.
export function sections(marks, total) {
  // M6 fits a cutter. T alone only fetches the next one, unless the program has no M6 at all.
  const all = marks.filter((m) => m.kind === "tool"), fitted = all.filter((m) => m.m6);
  const changes = fitted.length ? fitted : all;
  if (!changes.length) return [];
  const out = [];
  let start = 0;
  let label = null;
  for (const c of changes) {
    if (c.pos > start) out.push({ from: start, to: c.pos, label, tool: label });
    start = c.pos;
    label = c.tool === null || c.tool === undefined ? null : "T" + c.tool;
  }
  if (total > start) out.push({ from: start, to: total, label, tool: label });
  out.forEach((s, i) => (s.index = i));
  return out;
}

// Merge marks closer than `minGap` slider units into clusters. Output size is
// bounded by the track width, not by the program length.
export function mergeMarks(marks, total, widthPx, minGapPx = 12) {
  if (!marks.length || !(widthPx > 0)) return [];
  const scale = widthPx / Math.max(1, total);
  const clusters = [];
  let cur = null;
  for (const m of marks) {
    const x = m.pos * scale;
    if (cur && x - cur.lastX < minGapPx) {
      cur.items.push(m);
      cur.lastX = x;
    } else {
      cur = { items: [m], firstX: x, lastX: x };
      clusters.push(cur);
    }
  }
  return clusters.map((c) => {
    const kinds = {};
    for (const m of c.items) kinds[m.kind] = (kinds[m.kind] || 0) + 1;
    const lead = PRIORITY.find((k) => kinds[k]) ?? c.items[0].kind;
    const first = c.items.find((m) => m.kind === lead) ?? c.items[0];
    const count = c.items.length;
    return {
      count,
      kind: lead,
      pos: first.pos,
      line: first.line,
      items: c.items,
      kinds,
      text:
        count === 1
          ? first.text
          : count <= 6
            ? c.items.map((m) => m.text).join("\n")
            : `${count} stops · ` +
              Object.entries(kinds)
                .map(([k, v]) => `${v} ${KIND[k] ?? k}`.toLowerCase())
                .join(", ") +
              ` · L${c.items[0].line}–L${c.items[count - 1].line}`,
    };
  });
}

// Previous or next distinct stop position relative to t. Returns null at the ends.
export function neighbour(marks, t, dir) {
  if (!marks.length) return null;
  let lo = 0;
  let hi = marks.length;
  if (dir > 0) {
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (marks[mid].pos <= t) lo = mid + 1;
      else hi = mid;
    }
    return lo < marks.length ? marks[lo] : null;
  }
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (marks[mid].pos < t) lo = mid + 1;
    else hi = mid;
  }
  return lo > 0 ? marks[lo - 1] : null;
}

// The last stop at or before position t (what the readout shows once passed).
export function currentStop(marks, t) {
  let lo = 0;
  let hi = marks.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (marks[mid].pos <= t) lo = mid + 1;
    else hi = mid;
  }
  return lo > 0 ? marks[lo - 1] : null;
}

// Everything that happens at the last stop position at or before t, as one
// short line: "Tool change T2, Spindle start M3, Dwell G4 · L135".
export function readout(marks, t) {
  const last = currentStop(marks, t);
  if (!last) return null;
  const same = marks.filter((m) => m.pos === last.pos);
  const brief = (m) => {
    if (m.kind === "tool") return (m.m6 === false ? "Tool select" : "Tool change") + (m.tool == null ? "" : " T" + m.tool) + (m.name ? " (" + m.name + ")" : "");
    return m.text.split(" · ").slice(0, m.kind === "dwell" ? 2 : 1).join(" ");
  };
  const first = same[0];
  return same.slice(0, 3).map(brief).join(", ") + (same.length > 3 ? " +" + (same.length - 3) : "") + " · L" + first.line;
}

export function sectionAt(secs, t) {
  for (let i = secs.length - 1; i >= 0; i--) if (t >= secs[i].from) return secs[i];
  return null;
}

// Bench stages: replay cases carry `start` segment indexes; the others one
// slider step per stage.
export function stageMarks(stages, { replay = false, total = stages.length } = {}) {
  const marks = stages.map((s, i) => {
    const pos = replay ? (s.start ?? 0) : i;
    return {
      kind: "tool",
      pos,
      line: s.line ?? 0,
      tool: null,
      name: s.label ?? null,
      text: `${s.label ?? "Stage " + (i + 1)}${s.line ? " · L" + s.line : ""}`,
    };
  });
  const secs = marks.map((m, i) => ({
    from: m.pos,
    to: i + 1 < marks.length ? marks[i + 1].pos : total,
    label: (stages[i].label ?? "").split(/\s+/)[0] || "S" + (i + 1),
    index: i,
  }));
  return { marks, sections: secs, total };
}
