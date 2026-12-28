// Jobs an agent publishes over MCP. They open by themselves, but never in place of a program that is being
// followed, that the address asked for, or while a part is being described; then they wait. The draft is never touched.
import { api } from "./api.js";
import { follow } from "./follow.svelte.js";
import { session } from "./session.svelte.js";

const KEY = "millroom.next.liveSeen";
const seen = (value) => {
  try {
    if (value === undefined) return localStorage.getItem(KEY);
    localStorage.setItem(KEY, value);
  } catch {
    /* Without storage every reload offers the latest publish. */
  }
};

class Live {
  waiting = $state.raw(null); // { title, stamp }
  asked = $state(false); // the first answer is in
  #last = 0;

  // asked: the address named a program.
  start(asked) {
    api("live")
      .then((data) => this.#take(data, asked))
      .catch(() => {})
      .finally(() => {
        this.asked = true;
        new EventSource("/api/live/stream").onmessage = (e) => this.#take(JSON.parse(e.data));
      });
  }
  #take(data, wait = false) {
    if (!data?.seq || !data.job || data.seq === this.#last) return;
    this.#last = data.seq;
    const stamp = String(data.updated ?? data.seq);
    if (seen() === stamp) return;
    this.waiting = { title: data.job.brief || "Untitled job", stamp };
    if (wait && session.key === "live") this.dismiss();
    else if (!wait && !follow.on && !["make", "tools"].includes(session.tab)) this.open();
  }
  open() {
    this.dismiss();
    session.go("live");
  }
  dismiss() {
    if (this.waiting) seen(this.waiting.stamp);
    this.waiting = null;
  }
}
export const live = new Live();
