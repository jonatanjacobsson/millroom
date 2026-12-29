// Programs with several cutters. A job names them by their number in the program: job.tools = {"1": {...}, "2": {...}}.
// job.tool is the first one. The review, the collision check and the remaining stock on the server read both, and
// judge every line by the cutter that is fitted there (rust/crates/server/src/program_cutters.rs).
import { buildJob, missing, stateFromJob } from "../../../web/draft.mjs";

const bare = (line) => line.replace(/\([^()]*\)/g, " ").replace(/;.*/, "").toUpperCase();

// The cutter in the router at the end of each line, 0 before the first change. T alone only fetches the next one.
export function activeCutters(source) {
  let next = 0, active = 0;
  return String(source ?? "").split(/\r?\n/).map((text) => {
    const code = bare(text), t = code.match(/T\s*0*(\d+)/);
    if (t) next = Number(t[1]);
    if (/M0*6(?!\d)/.test(code)) active = next;
    return active;
  });
}
export const cutterNumbers = (source) => [...new Set(activeCutters(source))].filter(Boolean);

// What the file itself writes about a cutter, "(T1 D=6. CR=0. - flat end mill)".
export function cutterNote(source, n) {
  for (const [, note] of String(source ?? "").matchAll(/\(([^()]*)\)/g)) if (new RegExp("\\bT0*" + n + "(?!\\d)", "i").test(note)) return note.trim();
  return "";
}
const noteDiameter = (note) => Number(note.match(/\b(?:D|DIA)\s*=?\s*(\d+(?:\.\d*)?)/i)?.[1]) || null;

// Agents give a list with numbers or an object. Here it is always an object.
export function cutterMap(job) {
  const tools = job?.tools;
  if (Array.isArray(tools)) return Object.fromEntries(tools.filter((t) => t?.number != null).map(({ number, ...t }) => [String(number), t]));
  return tools && typeof tools === "object" ? { ...tools } : {};
}

// { "2": cutter } for the numbers the program uses, as far as they are known. One cutter and one number belong
// together also when the number is not 1.
export function usedCutters(job, source) {
  const numbers = cutterNumbers(source), given = cutterMap(job);
  if (!Object.keys(given).length && numbers.length === 1 && job.tool) given[numbers[0]] = job.tool;
  return Object.fromEntries(numbers.filter((n) => given[n]).map((n) => [String(n), given[n]]));
}
// The job as it is kept. tools is only there when the program changes cutter.
export function withCutters(job, source) {
  const numbers = cutterNumbers(source), used = usedCutters(job, source), { tools: _, ...rest } = job;
  const tool = used[numbers[0]] ?? job.tool ?? Object.values(cutterMap(job))[0];
  return { ...rest, ...(tool && { tool }), ...(numbers.length > 1 && Object.keys(used).length && { tools: used }) };
}
// Every time a cutter is fitted, in order: [{ n, tool, line }]. tool is null when it is not known.
export function cutterChanges(job, source) {
  const active = activeCutters(source), map = usedCutters(job, source);
  const at = active.flatMap((n, i) => (n && n !== active[i - 1] ? [{ n, tool: map[n] ?? null, line: i + 1 }] : []));
  return at.length ? at : cutterList(job, source);
}
// Each cutter of the program beside the machine's name for the same number. table: rows of /api/controller/tools.
export function compareCutters(cutters, table) {
  return cutters.filter((c) => c.n).map((c) => {
    const row = table.find((t) => t.index === c.n && t.name), wide = row?.diameter > 0 ? row.diameter : null;
    const warn = !row ? "Look up which cutter has this number before you start."
      : wide && c.tool?.diameter > 0 && Math.abs(wide - c.tool.diameter) > 0.05 ? "The machine says " + wide + " mm wide, the program " + c.tool.diameter + " mm." : "";
    return { ...c, there: row ? [row.name, wide && wide + " mm"].filter(Boolean).join(", ") : "", warn };
  });
}
// Each cutter once, with the line where it is first fitted.
export function cutterList(job, source) {
  const active = activeCutters(source), numbers = [...new Set(active)].filter(Boolean), map = usedCutters(job, source);
  if (!numbers.length) return job.tool ? [{ n: null, tool: job.tool, line: 1 }] : [];
  return numbers.map((n) => ({ n, tool: map[n] ?? null, line: active.indexOf(n) + 1 }));
}

// The part form and the job. web/draft.mjs knows one cutter; the others are kept beside it.
export function stateOf(job) {
  const state = stateFromJob(job), tools = job.source ? usedCutters(job, job.source) : {};
  if (Object.keys(tools).length) state.tools = tools;
  // A part that starts from the example is a board of its own.
  if (job.series?.number === 0) state.seriesNumber = state.seriesStep = "";
  return state;
}
const numbersOf = (state) => (state.program === "nc" ? cutterNumbers(state.source) : []);
export function jobOf(state) {
  const numbers = numbersOf(state);
  if (!numbers.length) return buildJob(state);
  const gaps = gapsOf(state);
  if (gaps.length) throw Error("Missing · " + gaps.join(" · "));
  return withCutters({ ...buildJob({ ...state, tool: state.tools[numbers[0]] }), tools: state.tools }, state.source);
}
export function gapsOf(state) {
  const numbers = numbersOf(state);
  if (!numbers.length) return missing(state);
  return [...missing({ ...state, tool: {} }), ...numbers.filter((n) => !state.tools?.[n]).map((n) => "cutter number " + n)];
}

// Which cutter is probably meant by a number: the one used last time, one that carries the number in its name, or
// the only one with the diameter the file writes. It is offered, never filled in.
export function suggestCutter(n, source, tools, last = {}) {
  const size = noteDiameter(cutterNote(source, n)), fits = (t) => !size || Math.abs(t.diameter - size) < 0.05;
  if (last[n] && fits(last[n])) return last[n];
  const named = tools.filter((t) => new RegExp("\\bT0*" + n + "(?!\\d)", "i").test(t.name ?? "") && fits(t));
  if (named.length) return named.at(-1);
  const same = size ? tools.filter(fits) : [];
  return same.length === 1 ? same[0] : null;
}

// Around a place in the program: the change it is probably waiting at, and the next one. changes have t, the
// estimated time of the change in seconds. The machine does not say what it waits for, so near is a guess.
export function changesAt(changes, { time, state }) {
  const known = changes.filter((c) => c.n), off = (c) => Math.abs(c.t - time);
  const near = state === "operator" ? known.filter((c) => off(c) <= 90).sort((a, b) => off(a) - off(b))[0] ?? null : null;
  const after = near ? near.t : time;
  return { near, next: ["finished", "stopped"].includes(state) ? null : known.find((c) => c.t > after + 1) ?? null };
}

// The machine's own list, changed on the page. rows: from /api/controller/tools. edits: { "5": { name: "…" } }.
export const TABLE_FIELDS = { name: "Name", diameter: "Diameter (mm)", type: "Type, in the words of the machine", flutes: "Number of cutting edges", notes: "Notes" };
const NUMBERS = ["diameter", "flutes"];
export const tableText = (row, key) => (row?.[key] == null || (NUMBERS.includes(key) && !row[key]) ? "" : String(row[key]));
// Only what was changed is asked for. An emptied number means 0, which the machine shows as not set.
export function tableWishes(rows, edits) {
  return Object.entries(edits).flatMap(([n, form]) => {
    const row = rows.find((r) => r.index === Number(n));
    const changed = Object.entries(form).filter(([key, text]) => text.trim() !== tableText(row, key));
    return changed.length ? [{ index: Number(n), ...Object.fromEntries(changed.map(([key, text]) => [key, NUMBERS.includes(key) ? Number(text.trim().replace(",", ".") || 0) : text.trim() || (key === "type" ? null : "")])) }] : [];
  });
}
