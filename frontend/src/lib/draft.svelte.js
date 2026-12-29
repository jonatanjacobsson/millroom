// The part being drafted. The rules (what is missing, how a job is built) are web/draft.mjs, shared with
// the old app, and so is the copy kept in this browser: a draft started in one app continues in the other.
import { demo } from "$web/demo.mjs";
import { addOp, blankState, loadDraft, moveOp, MORE_TYPES, removeOp, saveDraft, TYPES } from "$web/draft.mjs";
import { formTool } from "$web/tool.mjs";
import { api } from "./api.js";
import { cutterNumbers, gapsOf, jobOf, stateOf } from "./cutters.js";
import { session } from "./session.svelte.js";

const storage = (() => {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
})();
const kept = storage && loadDraft(storage);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

class Draft {
  state = $state(kept || blankState());
  tools = $state.raw([demo.tool]);
  stored = $state(true);
  gaps = $derived(gapsOf(this.state));
  // The cutter numbers of an existing program. slot: the one whose sizes are being looked at.
  numbers = $derived(this.state.program === "nc" ? cutterNumbers(this.state.source) : []);
  slot = $state(0);
  op = $derived(this.state.ops[this.state.active]);
  mode = $derived(this.state.program === "parts" ? this.op.type : this.state.program);
  empty = $derived(same({ ...$state.snapshot(this.state), active: 0 }, blankState()));
  used = $derived([this.state.tool, ...Object.values(this.state.tools ?? {})].filter(Boolean));
  // A cutter of the draft may be a version that is not in the saved list.
  choices = $derived([...this.tools, ...this.used.filter((t, i, all) => !this.tools.some((x) => same(x, t)) && all.findIndex((x) => same(x, t)) === i).map((t) => $state.snapshot(t))]);

  constructor() {
    session.draftJob = () => jobOf($state.snapshot(this.state));
    session.draftState = () => $state.snapshot(this.state);
    session.changePart = () => this.fromOpen();
  }
  // Every change is kept at once, and a review of the draft no longer counts.
  changed() {
    this.stored = !storage || saveDraft(storage, this.state);
    session.outdated();
  }
  replace(state) {
    if (!this.empty && !confirm("You have a part you began" + (this.state.brief ? ", " + this.state.brief : "") + ". Replace it?\n\nTo keep it, press Cancel, choose Continue and save it first.")) return false;
    this.state = state;
    this.changed();
    return true;
  }
  setMode(value) {
    const s = this.state;
    if (value === "nc") s.program = "nc";
    else if (value === "lua") {
      s.program = "lua";
      if (s.ops.length === 1) s.ops[0].type = "rect";
      s.active = 0;
    } else {
      s.program = "parts";
      if (value in TYPES || value in MORE_TYPES) s.ops[s.active].type = value;
    }
    this.changed();
  }
  add() {
    addOp(this.state);
    this.changed();
  }
  remove(i) {
    removeOp(this.state, i);
    this.changed();
  }
  move(i, step) {
    moveOp(this.state, i, step);
    this.changed();
  }
  setTool(tool, n = this.numbers.includes(this.slot) ? this.slot : this.numbers[0]) {
    const copy = tool ? structuredClone($state.snapshot(tool)) : null;
    if (n) this.state.tools = { ...this.state.tools, [n]: copy };
    if (!n || n === this.numbers[0]) this.state.tool = copy;
    this.changed();
  }
  ownValues() {
    if (!confirm("Have you put in your own board, clamps, cutter and speeds? The example values are made up.")) return;
    this.state.synthetic = false;
    this.changed();
  }
  fromOpen() {
    return this.replace(stateOf(session.result.job));
  }
  // Only the program text and its name. Stock, fixtures and tool stay what the draft says.
  setSource(source, brief) {
    this.state.source = source;
    this.state.brief = brief;
    this.state.program = "nc";
    this.changed();
  }
  async loadTools() {
    this.tools = [demo.tool, ...(await api("tools")).map((r) => r.data)];
  }
  async saveTool(base, name, center, fields) {
    const { data } = await api("tools", formTool({ ...base, name, center_cut: center === "" ? null : center === "yes" }, fields));
    this.tools = [...this.tools, data];
    this.setTool(data);
    return data;
  }
  async saveJob() {
    const { id } = await api("jobs", jobOf($state.snapshot(this.state)));
    return id;
  }
  // null when the user chose not to replace an existing step.
  async saveInSeries() {
    const s = $state.snapshot(this.state);
    const body = {
      job: jobOf({ ...s, seriesNumber: "", seriesStep: "" }),
      number: Number(s.seriesNumber) || null,
      step: Number(s.seriesStep) || null,
      name: s.seriesName.trim() || null,
      turned: s.turned || null,
    };
    let saved;
    try {
      saved = await api("series", { ...body, replace: false });
    } catch (e) {
      if (!/already has a step/.test(e.message)) throw e;
      if (!confirm(e.message + "\n\nReplace it?")) return null;
      saved = await api("series", { ...body, replace: true });
    }
    const { number, step, name, turned } = saved.series;
    Object.assign(this.state, { seriesNumber: String(number), seriesStep: String(step), seriesName: name ?? "", turned: turned ?? "" });
    this.changed();
    return saved.file;
  }
}
export const draft = new Draft();
