// The runs at the machine, as the server saw them: the one that goes on and the earlier ones.
import { api } from "./api.js";
import { machine } from "./machine.svelte.js";

class Runs {
  now = $state.raw(null);
  before = $state.raw(null); // seconds that the last whole run of the same program cut
  list = $state.raw([]);
  #timer = 0;

  // Asks while a page shows it. Returns what ends it.
  watch = () => {
    const ask = async () => {
      if (!document.hidden) {
        try {
          const answer = await api("runs");
          this.now = answer.now;
          this.before = answer.before_s;
          this.list = answer.runs;
        } catch {
          // The page tells about lost contact elsewhere; the list stays as it was.
        }
      }
      this.#timer = setTimeout(ask, machine.running ? 5000 : 20000);
    };
    ask();
    return () => clearTimeout(this.#timer);
  };
}
export const runs = new Runs();
