// The backend collision check: start, poll, cancel. The page has no opinion of its own about collisions.
import { isTerminal, model } from "$web/validateui.mjs";
import { api } from "./api.js";

class Validation {
  state = $state.raw(null);
  shown = $derived(model(this.state));
  #turn = 0;
  #timer = 0;
  #input = null;

  start(nc, job) {
    this.#input = { nc, job };
    return this.again();
  }
  async again() {
    clearTimeout(this.#timer);
    const turn = ++this.#turn;
    this.state = { state: "queued", progress: { done: 0, total: 0, phase: "queued" } };
    await this.#take(turn, () => api("validate", this.#input), 500);
  }
  async #take(turn, ask, wait) {
    let next;
    try {
      next = await ask();
    } catch (e) {
      next = { state: "error", error: e.message };
    }
    if (turn !== this.#turn) {
      // Superseded while it was being started: do not leave it running on the server.
      if (next.id && !isTerminal(next)) this.#cancel(next.id);
      return;
    }
    this.state = next;
    if (isTerminal(next)) return;
    const pause = next.progress?.total > 200000 ? 2000 : 1000;
    this.#timer = setTimeout(() => this.#take(turn, () => api("validate/" + next.id), pause), wait);
  }
  #cancel(id) {
    return api("validate/" + id + "/cancel", {}).catch(() => null);
  }
  async cancel() {
    if (!this.state?.id || isTerminal(this.state)) return;
    const turn = this.#turn;
    const next = await this.#cancel(this.state.id);
    if (next && turn === this.#turn) this.state = next;
  }
  clear() {
    clearTimeout(this.#timer);
    this.#turn++;
    if (this.state?.id && !isTerminal(this.state)) this.#cancel(this.state.id);
    this.state = this.#input = null;
  }
}
export const validation = new Validation();
