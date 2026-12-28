// Backend validation in the page. The top half is pure (no DOM, no network) and is tested in Node;
// mountValidate() below draws it and talks to /api/validate. The browser holds no opinion of its own
// about collisions: it shows what the backend core answered. A result never authorizes machining.

export const SECTIONS = [
  { key: "collision", title: "Collisions" },
  { key: "margin", title: "Margins" },
  { key: "limit", title: "Limits" },
  { key: "process", title: "Process" },
];
const TERMINAL = ["done", "error", "cancelled", "interrupted", "timeout"];
export const isTerminal = (state) => TERMINAL.includes(state?.state);

const number = (n) => Math.round(n).toLocaleString("en-US");
const plural = (n, one, many = one + "s") => number(n) + " " + (n === 1 ? one : many);

// "Checking 120,000 of 440,000 moves" while it runs; the phase only when the core has not counted yet.
export function progressText(state) {
  const p = state?.progress ?? {};
  if (state?.state === "queued")
    return state.ahead > 0 ? "Waiting for " + plural(state.ahead, "other check") : "Waiting to start";
  if (p.total > 0) return "Checking " + number(p.done) + " of " + number(p.total) + " moves";
  return "Checking" + (p.phase && p.phase !== "queued" ? " · " + p.phase : "…");
}
export function progressFraction(state) {
  const p = state?.progress ?? {};
  return p.total > 0 ? Math.max(0, Math.min(1, p.done / p.total)) : null;
}

export function rangeText(lines, limit = 4) {
  const parts = (lines ?? []).map(([a, b]) => (a === b ? "L" + a : "L" + a + "–" + b));
  if (parts.length <= limit) return parts.join(", ");
  return parts.slice(0, limit).join(", ") + " and " + (parts.length - limit) + " more";
}

const PART = {
  flute: "Cutter flutes", shank: "Cutter shank", collet_nut: "Collet nut", router_body: "Router body",
  clamp: "Clamp", z_plate: "Z plate", holder: "Tool holder",
};
export const partName = (part) => PART[part] ?? (part ? String(part).replace(/_/g, " ") : "Tool");

export function groupTitle(g) {
  const where = g.target ? " · " + String(g.target).replace(/_/g, " ") : "";
  const what = g.severity === "collision" || g.severity === "margin" ? partName(g.part) + where : (g.code ?? g.kind ?? "").replace(/_/g, " ");
  return (g.estimated ? what + " (estimated size)" : what) || "Finding";
}

export function groupModel(g) {
  const fix = g.fix ?? {};
  const worst = g.worst ?? {}, first = g.first ?? {};
  const depth = Number.isFinite(worst.depth_mm) ? worst.depth_mm : null;
  return {
    id: g.id,
    severity: g.severity,
    title: groupTitle(g),
    count: g.count ?? 0,
    countText: plural(g.count ?? 0, g.unit === "poses" ? "pose" : "move"),
    ranges: rangeText(g.lines),
    depthText: depth === null ? "" : (g.severity === "margin" ? "inside margin by " : "") + depth.toFixed(depth < 1 ? 2 : 1) + " mm" +
      (g.severity === "collision" ? " deep" : ""),
    worst: { line: worst.line ?? null, nc: worst.nc ?? "", point: worst.point ?? null },
    first: { line: first.line ?? (g.lines?.[0]?.[0] ?? null), nc: first.nc ?? "", point: first.point ?? null },
    fix: fix.text || (fix.action && fix.action !== "none" ? fix.action.replace(/_/g, " ") : ""),
    needsUser: !!fix.needs_user,
    lines: g.lines ?? [],
  };
}

// What the page shows for one status answer. Nothing but a finished CLEAN answer is ever called clean.
export function model(state) {
  if (!state) return { tone: "idle", headline: "Not checked", detail: "", sections: [], notChecked: [], busy: false };
  const base = { id: state.id, sections: [], notChecked: [], busy: false, progress: null, stats: null };
  if (state.state === "queued" || state.state === "running")
    return { ...base, tone: "busy", busy: true, headline: progressText(state), progress: progressFraction(state),
      detail: "Collisions are not decided yet." };
  if (state.state !== "done") {
    const headline = { error: "Check failed", timeout: "Check stopped at the time limit", cancelled: "Check cancelled",
      interrupted: "Check was interrupted" }[state.state] ?? "Not checked";
    return { ...base, tone: "unchecked", headline: headline + " · not checked",
      detail: state.error ?? "The program was not fully checked.", retry: true };
  }
  const r = state.result ?? {};
  const groups = (r.groups ?? []).map(groupModel);
  const sections = SECTIONS.map((s) => ({ ...s, groups: groups.filter((g) => g.severity === s.key) }))
    .filter((s) => s.groups.length);
  const known = new Set(SECTIONS.map((s) => s.key));
  const other = groups.filter((g) => !known.has(g.severity));
  if (other.length) sections.push({ key: "other", title: "Other", groups: other });
  const notChecked = (r.not_checked ?? []).map((n) => n.what + (n.why ? " · " + n.why : ""));
  const missing = (r.review?.missing ?? []).filter((k) => !/^fixtures?$/.test(k)); // the owner places clamps at the machine
  const collisions = sections.find((s) => s.key === "collision")?.groups.reduce((n, g) => n + g.count, 0) ?? 0;
  let tone, headline;
  if (r.result === "CLEAN" && !notChecked.length) {
    tone = "clean";
    headline = "No known collision in the stated geometry";
  } else if (collisions) {
    tone = "collision";
    headline = plural(collisions, "collision") + " in " + plural(sections[0].groups.length, "group");
  } else if (groups.length) {
    tone = "findings";
    headline = plural(groups.length, "finding group");
  } else {
    tone = "unchecked";
    headline = "Not fully checked";
  }
  if (r.result === "INCOMPLETE" && tone !== "unchecked") headline += " · not fully checked";
  const stats = r.stats ?? {};
  const detail = [
    stats.moves ? number(stats.moves) + " moves" : "",
    Number.isFinite(stats.seconds) ? stats.seconds.toFixed(stats.seconds < 10 ? 1 : 0) + " s" : "",
    Number.isFinite(r.error_mm?.total) ? "±" + r.error_mm.total.toFixed(2) + " mm" : "",
    r.core?.stub ? "stub core: nothing was checked" : "",
    "Preview only · does not authorize machining",
  ].filter(Boolean).join(" · ");
  return { ...base, tone, headline, detail, sections, notChecked, missing, groupCount: groups.length };
}

// Motion index to seek to for a program line: the first traced motion at or after it.
export function motionIndex(motion, line) {
  if (!Number.isInteger(line) || !motion?.length) return -1;
  let best = -1;
  for (let i = 0; i < motion.length; i++) {
    if (motion[i].line === line) return i;
    if (motion[i].line > line && best < 0) best = i;
  }
  return best;
}

// Where a click goes. "worst" is the deepest line of the group, "first" its first line, a range its start.
export function target(group, which = "worst") {
  const at = which === "first" ? group.first : group.worst;
  const point = at.point ?? group.worst.point ?? group.first.point;
  const line = at.line ?? group.first.line ?? group.worst.line;
  return { line, point: Array.isArray(point) ? point : null };
}
export const rangeTarget = (group, i) => {
  const [a] = group.lines[i] ?? [];
  return { line: a ?? null, point: null };
};

// ---------------------------------------------------------------------------------------- DOM

const CSS = `
.vui{margin:8px 0;padding:8px;border:1px solid var(--line,#245056);border-radius:4px}
.vui h3{margin:0 0 4px;font-size:1em}
.vui .vhead{display:flex;gap:8px;align-items:baseline;flex-wrap:wrap}
.vui .vhead b{overflow-wrap:anywhere}
.vui[data-tone=collision] .vhead b{color:#ff6b6b}
.vui[data-tone=clean] .vhead b{color:#6ee7a0}
.vui[data-tone=unchecked] .vhead b,.vui[data-tone=findings] .vhead b{color:var(--orange,#ff9e26)}
.vui progress{width:100%;height:6px}
.vui .vdetail{color:var(--dim,#a1b9bd);font-size:.9em;overflow-wrap:anywhere}
.vui section{margin-top:8px}
.vui section>h4{margin:0 0 4px;font-size:.9em;text-transform:uppercase;letter-spacing:.04em;color:var(--dim,#a1b9bd)}
.vui .vgroup{display:block;width:100%;text-align:left;margin:0 0 4px;padding:6px;min-height:44px;border:1px solid var(--line,#245056);background:transparent;color:inherit;border-radius:3px;cursor:pointer}
.vui .vgroup:hover,.vui .vgroup:focus-visible{border-color:var(--cyan,#20e2ed)}
.vui .vgroup[aria-current=true]{border-color:var(--cyan,#20e2ed);background:rgba(32,226,237,.08)}
.vui .vgroup span{display:block;overflow-wrap:anywhere}
.vui .vsub{color:var(--dim,#a1b9bd);font-size:.9em}
.vui .vfix{font-size:.9em}
.vui .vfix em{color:var(--orange,#ff9e26);font-style:normal}
.vui .vlines{display:flex;flex-wrap:wrap;gap:4px;margin:0 0 6px}
.vui .vlines button,.vui .vact button{min-height:32px;padding:2px 8px}
.vui ul{margin:0;padding-left:18px}
`;

export function mountValidate(host, { goto, fetchJson } = {}) {
  const doc = host.ownerDocument;
  if (!doc.getElementById("vui-css")) {
    const style = doc.createElement("style");
    style.id = "vui-css";
    style.textContent = CSS;
    doc.head.append(style);
  }
  host.className = "vui";
  host.hidden = true;
  let state = null, stamp = 0, timer = null, input = null, selected = null;
  const call =
    fetchJson ??
    (async (url, body) => {
      const response = await fetch(url, body
        ? { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }
        : undefined);
      const data = await response.json();
      if (!response.ok) throw Error(data.error || "Validation request failed");
      return data;
    });
  const el = (tag, text, attrs = {}) => {
    const e = doc.createElement(tag);
    if (text !== undefined) e.textContent = text;
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
    return e;
  };

  function draw() {
    const m = model(state);
    host.hidden = !state;
    host.dataset.tone = m.tone;
    const head = el("div", undefined, { class: "vhead", role: "status", "aria-live": "polite" });
    head.append(el("h3", "Collision check"), el("b", m.headline));
    const out = [head];
    if (m.busy) {
      const bar = el("progress", "", { max: "1", "aria-label": m.headline });
      if (m.progress !== null) bar.value = m.progress;
      const cancel = el("button", "Cancel check", { type: "button" });
      cancel.onclick = stop;
      out.push(bar, cancel);
    }
    if (m.detail) out.push(el("p", m.detail, { class: "vdetail" }));
    if (m.retry && input) {
      const again = el("button", "Check again", { type: "button" });
      again.onclick = () => begin(input);
      out.push(again);
    }
    for (const s of m.sections) {
      const sec = el("section");
      sec.append(el("h4", s.title + " · " + s.groups.length));
      for (const g of s.groups) {
        const row = el("button", undefined, { type: "button", class: "vgroup", "aria-current": String(selected === g.id) });
        row.append(el("span", g.title));
        row.append(el("span", [g.countText, g.depthText].filter(Boolean).join(" · "), { class: "vsub" }));
        if (g.worst.line) row.append(el("span", "Deepest at L" + g.worst.line + (g.worst.nc ? " · " + g.worst.nc : ""), { class: "vsub" }));
        if (g.fix) {
          const fix = el("span", undefined, { class: "vfix" });
          fix.append(el("em", g.needsUser ? "Ask the user · " : "Suggested · "), g.fix);
          row.append(fix);
        }
        row.onclick = () => {
          selected = g.id;
          go(target(g, "worst"));
          draw();
        };
        sec.append(row);
        if (g.lines.length) {
          const lines = el("div", undefined, { class: "vlines" });
          g.lines.slice(0, 6).forEach(([a, b], i) => {
            const link = el("button", a === b ? "L" + a : "L" + a + "–" + b, { type: "button", "aria-label": "Go to line " + a });
            link.onclick = () => go(rangeTarget(g, i));
            lines.append(link);
          });
          if (g.lines.length > 6) lines.append(el("span", "+" + (g.lines.length - 6) + " more", { class: "vsub" }));
          sec.append(lines);
        }
      }
      out.push(sec);
    }
    if (m.notChecked?.length || m.missing?.length) {
      const sec = el("section");
      sec.append(el("h4", "Not checked · missing setup"));
      const ul = el("ul");
      for (const t of m.notChecked) ul.append(el("li", t));
      if (m.missing?.length) ul.append(el("li", "Missing setup data · " + m.missing.join(", ")));
      sec.append(ul);
      out.push(sec);
    }
    host.replaceChildren(...out);
  }

  function go(t) {
    if (t?.line) goto?.(t.line, t.point);
  }
  async function poll(mine, id) {
    try {
      const next = await call("/api/validate/" + id);
      if (mine !== stamp) return;
      state = next;
      draw();
      if (!isTerminal(next)) timer = setTimeout(() => poll(mine, id), next.progress?.total > 200000 ? 2000 : 1000);
    } catch (e) {
      if (mine !== stamp) return;
      state = { state: "error", error: e.message };
      draw();
    }
  }
  async function begin(body) {
    clearTimeout(timer);
    const mine = ++stamp;
    input = body;
    selected = null;
    state = { state: "queued", progress: { done: 0, total: 0, phase: "queued" } };
    draw();
    try {
      state = await call("/api/validate", body);
      if (mine !== stamp) return;
      draw();
      if (!isTerminal(state)) timer = setTimeout(() => poll(mine, state.id), 500);
    } catch (e) {
      if (mine !== stamp) return;
      state = { state: "error", error: e.message };
      draw();
    }
  }
  function stop() {
    if (!state?.id || isTerminal(state)) return;
    call("/api/validate/" + state.id + "/cancel", {}).then((s) => {
      state = s;
      draw();
    }, () => {});
  }
  function clear() {
    ++stamp;
    clearTimeout(timer);
    if (state?.id && !isTerminal(state)) call("/api/validate/" + state.id + "/cancel", {}).catch(() => {});
    state = input = selected = null;
    draw();
  }
  return { start: (nc, job) => begin({ nc, job }), clear, cancel: stop, get state() { return state; } };
}
