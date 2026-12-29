// The link to the controller: its state, connecting, and storing a file. One question at a time, shared by
// everything on the page. Nothing here can start, stop or move the machine; the server has no such command.
import { suggestRemoteName } from "$web/controller.mjs";
import { api } from "./api.js";
import { session } from "./session.svelte.js";
import { alarmHelp } from "./words.js";

class Machine {
  link = $state.raw(null); // the last answer from Millroom
  problem = $state(""); // no contact with Millroom itself
  busy = $state("");
  percent = $state(null); // of the file being sent; only MASSO Link 3 tells it
  status = $derived((!this.problem && this.link?.connected && this.link.status) || null);
  connected = $derived(!this.problem && !!this.link?.connected);
  looking = $derived(!this.problem && !this.connected && (this.link?.auto ?? true));
  running = $derived(this.status?.active === 2); // a program is active, also while it waits for the operator
  link3 = $derived(this.link?.backend === "link3");
  more = $derived((this.connected && this.link.machine) || null); // what only MASSO Link 3 tells
  alarmHelp = $derived(this.alarm ? alarmHelp(this.alarm) : "");
  alarm = $derived(this.more?.state === "alarm" ? this.more.alarm?.text || "see the MASSO screen" : "");
  toolChange = $derived(this.more?.waiting?.reason === "tool_change");
  state = $derived(!this.connected ? "off" : this.alarm || this.status?.prompt === 0 ? "operator" : this.running ? "running" : "idle");
  title = $derived(
    this.problem ? "No contact with Millroom"
      : this.looking ? "Looking for the machine…"
      : this.alarm ? "Alarm: " + this.alarm
      : this.toolChange ? "Waiting for you to change the cutter"
        : { off: "Not connected", running: "Running", operator: "Waiting for you", idle: this.status ? "Idle" : "Connected" }[this.state],
  );
  onanswer = () => {};
  #turn = 0;
  #timer = 0;

  start() {
    document.addEventListener("visibilitychange", () => document.hidden || this.busy || this.#poll());
    this.#poll();
  }
  // Every second while connected, slower while looking, not at all while the page is hidden.
  #next() {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => !document.hidden && this.#poll(), this.connected ? 1000 : 5000);
  }
  // An answer to an older question never replaces a newer one.
  async #ask(path, data, signal) {
    const turn = ++this.#turn;
    clearTimeout(this.#timer);
    try {
      const answer = await api(path, data, signal);
      if (turn === this.#turn) {
        this.link = answer.session ?? answer;
        this.problem = "";
        this.onanswer(this.link);
      }
      return answer;
    } finally {
      if (turn === this.#turn) this.#next();
    }
  }
  async #poll() {
    try {
      await this.#ask("controller", undefined, AbortSignal.timeout(10000));
    } catch (e) {
      this.problem = e.name === "TimeoutError" ? "It did not answer within 10 s" : e.message;
      this.#next();
    }
  }
  async #act(busy, path, data) {
    this.busy = busy;
    try {
      return await this.#ask(path, data);
    } finally {
      this.busy = "";
    }
  }
  // Now, not when the clock says so.
  look() {
    if (!this.busy) this.#poll();
  }
  // Gives MASSO Link the address and the access code.
  setUp(host, code) {
    return this.#act("Connecting", "link/machine", { host, code });
  }
  connect(host) {
    return this.#act("Connecting", "controller/connect", { host });
  }
  disconnect() {
    return this.#act("Disconnecting", "controller/disconnect", {});
  }
  async tools() {
    return (await this.#act("Reading the tool table", "controller/tools")).tools;
  }
  // The list of changes first. Nothing is written until the person says yes to it.
  planTools(tools) {
    return api("controller/tools/plan", { tools });
  }
  async writeTools(plan) {
    this.busy = "Writing the tool table";
    try {
      return await api("controller/tools/write", { plan });
    } finally {
      this.busy = "";
    }
  }
  // The setup goes with a file only when that very program is open here; then the run can be followed in 3D.
  setupFor(content) {
    return session.result?.source === content && session.job ? session.result.job : null;
  }
  async send(name, content) {
    const job = this.setupFor(content);
    const watch = this.link3 && setInterval(async () => {
      const now = await api("controller/status").catch(() => null);
      if (this.busy === "Sending") this.percent = now?.transfer?.percent ?? this.percent;
    }, 700);
    try {
      return (await this.#act("Sending", "controller/upload", { name, content, ...(job && { job }) })).uploaded;
    } finally {
      clearInterval(watch);
      this.percent = null;
    }
  }
  // The T numbers without a name in the machine's list. Empty when that is not known: it never stops a send.
  async missingCutters(name, content) {
    if (!this.link3) return [];
    try {
      return (await api("controller/check", { name, content })).missing ?? [];
    } catch {
      return [];
    }
  }
  health() {
    return api("controller/health");
  }
}
export const machine = new Machine();
export { suggestRemoteName };
