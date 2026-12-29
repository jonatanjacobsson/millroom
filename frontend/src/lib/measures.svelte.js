// What has been measured with the steps of web/measures.mjs. The server keeps it, and its reviews use it.
import { holds, missingOf, stepsFor } from "$web/measures.mjs";
import { api } from "./api.js";
import { session } from "./session.svelte.js";

class Measures {
  machine = $state.raw(null);
  program = $state.raw(null); // the last program that was measured, which may be another or an old one
  reach = $state(true); // the ends of the axes and the height of the nut are asked for
  now = $state(0);
  known = $state(false);
  from = $state({ machine: "machine", program: "ready" }); // the screens that Back returns to
  // The measures of the program that is open, while they hold.
  open = $derived(holds(this.program, session.report?.sha256, this.now) ? this.program : null);
  machineLeft = $derived(missingOf(stepsFor("machine", { reach: this.reach }), this.machine).length);
  programLeft = $derived(missingOf(stepsFor("program"), this.open).length);
  #take(all) {
    ({ machine: this.machine, program: this.program, asks_reach: this.reach, now: this.now } = all);
    this.known = true;
  }
  // screen: "limits" for the machine, "standing" for the open program.
  start(from, show, screen = "limits") {
    this.from = { ...this.from, [screen === "limits" ? "machine" : "program"]: from };
    show(screen);
  }
  async load() {
    this.#take(await api("measures"));
  }
  async save(part) {
    this.#take(await api("measures", part));
  }
}
export const measures = new Measures();
