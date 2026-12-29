// MASSO Link as Millroom runs it (/api/link). Asked for only while a page shows it.
import { api } from "./api.js";
import { machine } from "./machine.svelte.js";

const LANG = "millroom.lang"; // the same choice as in the guides (web/steps.mjs)
function kept() {
  try {
    return localStorage.getItem(LANG);
  } catch {
    return null;
  }
}

class Link {
  now = $state.raw(null);
  lang = $state(kept() || (navigator.language?.startsWith("sv") ? "sv" : "en"));
  busy = $state(false);
  problem = $state("");
  #lookers = 0;
  #timer = 0;
  #turn = 0;

  speak(lang) {
    this.lang = lang;
    try {
      localStorage.setItem(LANG, lang);
    } catch {
      /* Only a convenience. */
    }
  }
  watch() {
    this.#lookers++;
    this.#ask();
    return () => --this.#lookers || clearTimeout(this.#timer);
  }
  async #ask() {
    clearTimeout(this.#timer);
    const turn = ++this.#turn;
    try {
      if (!document.hidden && !this.busy) {
        const now = await api("link", undefined, AbortSignal.timeout(10000));
        if (turn === this.#turn) this.#take(now);
      }
    } catch {
      /* The machine's own question tells when Millroom is gone. */
    }
    if (turn === this.#turn && this.#lookers) {
      this.#timer = setTimeout(() => this.#ask(), ["fetching", "starting"].includes(this.now?.phase) ? 1000 : 4000);
    }
  }
  #take(now) {
    const before = this.now;
    this.now = now;
    if (before && (before.phase !== now.phase || before.software !== now.software)) machine.look();
  }
  async #act(work) {
    this.busy = true;
    this.problem = "";
    this.#turn++;
    try {
      return await work();
    } catch (e) {
      this.problem = e.message;
      return null;
    } finally {
      this.busy = false;
      this.#ask();
    }
  }
  // path: choose, fetch, cancel, use, start
  async do(path, data = {}) {
    return this.#act(async () => {
      this.#take(await api("link/" + path, data));
      return true;
    });
  }
  // The code goes through Millroom to MASSO Link and stays nowhere else, also not on this page.
  giveCode(host, code) {
    return this.#act(() => machine.setUp(host, code));
  }
}
export const link = new Link();
