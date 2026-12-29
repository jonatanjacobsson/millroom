// The picture of the MASSO screen, and what Millroom reads from it. The server keeps one picture for everybody and
// asks the machine only while somebody looks (rust/crates/masso/src/link3/watch.rs), so this asks only then too.
import { api } from "./api.js";
import { machine } from "./machine.svelte.js";

class Screen {
  now = $state.raw(null); // { on, error, id, at, age_s, reading }
  picture = $state.raw(null);
  problem = $state("");
  tick = $state(0);
  #got = 0; // when the answer came, on the clock of this page
  #lookers = new Set();
  #timer = 0;
  #turn = 0;
  on = $derived(this.now?.on ?? true);
  reading = $derived(this.now?.reading ?? null);

  // Seconds since the picture was taken.
  get age() {
    return this.now?.age_s == null ? Infinity : this.now.age_s + (performance.now() - this.#got) / 1000;
  }
  get ageShown() {
    return this.tick >= 0 ? Math.round(this.age) : 0;
  }
  // `wanted` tells whether a picture is of use right now, `picture` whether the page shows it.
  watch(wanted = () => true, picture = false) {
    const one = { wanted, picture };
    this.#lookers.add(one);
    this.#ask();
    return () => this.#lookers.delete(one);
  }
  #next() {
    clearTimeout(this.#timer);
    if (this.#lookers.size) this.#timer = setTimeout(() => this.#ask(), 1000);
  }
  async #ask() {
    clearTimeout(this.#timer);
    const turn = ++this.#turn, use = [...this.#lookers].filter((l) => l.wanted());
    try {
      if (!document.hidden && machine.link3 && machine.connected && use.length) {
        const now = await api("controller/live", undefined, AbortSignal.timeout(10000));
        if (turn !== this.#turn) return;
        this.#got = performance.now();
        this.now = now;
        this.problem = now.error ?? "";
        if (now.id && now.id !== this.picture?.id && use.some((l) => l.picture)) this.picture = await api("controller/picture");
      }
    } catch (e) {
      this.problem = e.message;
    } finally {
      this.tick++;
      if (turn === this.#turn) this.#next();
    }
  }
  async set(on) {
    this.#turn++;
    try {
      this.now = await api("controller/live", { on });
      this.#got = performance.now();
      this.problem = this.now.error ?? "";
    } catch (e) {
      this.problem = e.message;
    }
    this.#ask();
  }
}
export const screen = new Screen();
