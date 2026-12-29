// Follow the running program. Read only. With MASSO Link 3 the place comes from the machine's screen every few
// seconds (lib/screen.svelte.js), and is an estimate in between; without it, all of it is estimated from the percent
// and the run clock of the controller (web/follow.mjs).
import { createTracker, makePlan, timeOfLine } from "$web/follow.mjs";
import { api } from "./api.js";
import { changesAt } from "./cutters.js";
import { stem } from "$web/series.mjs";
import { machine, suggestRemoteName } from "./machine.svelte.js";
import { screen } from "./screen.svelte.js";
import { keptJob, session } from "./session.svelte.js";
import { viewer } from "./viewer.svelte.js";

const WORDS = {
  waiting: "Waiting for start at the machine",
  running: "Running",
  held: "Standing still · check the machine",
  operator: "Waiting for you at the machine",
  stopped: "Stopped before the end",
  finished: "Finished",
};
export const keyOf = (file) => "machine/" + encodeURIComponent(file);

class Follow {
  on = $state(false);
  file = $state(""); // the program loaded at the machine
  loading = $state(false);
  place = $state.raw(null); // the estimate, a few times a second
  lines = $state(0);
  total = $state(0);
  #changes = $state.raw([]); // every cutter change with its estimated time
  cutter = $derived(this.place && this.#changes.length ? changesAt(this.#changes, this.place) : { near: null, next: null });
  #kept = $state.raw(null); // the text kept when the file was sent, the only one known to belong to it
  confirmed = $derived(!!this.file && this.#kept !== null && session.result?.source === this.#kept);
  // With a kept copy any other text is certainly wrong, and so is the copy of another machine file.
  usable = $derived(!!session.result && (this.confirmed || (this.#kept === null && !session.key.startsWith("machine/"))));
  known = $derived(this.#kept !== null);
  // A reading of the screen moves the picture only when the file at the machine is the one shown.
  same = $derived(this.confirmed || (this.usable && suggestRemoteName(stem(session.title) + ".nc").toLowerCase() === this.file.toLowerCase()));
  quiet = $derived(machine.status && machine.link.quiet_s > 4 ? Math.round(machine.link.quiet_s) : 0);
  lost = $derived(!!this.quiet || !machine.status);
  state = $derived(this.lost ? "off" : this.loading ? "loading" : (this.place?.state ?? "off"));
  text = $derived.by(() => {
    if (!machine.status) return machine.title + (this.place ? " · showing the last estimate" : "");
    if (this.quiet) return "No answer for " + this.quiet + " s" + (this.place ? " · showing the estimate" : "");
    if (this.loading) return "Loading " + this.file;
    if (!machine.status.file) return "No program loaded at the machine";
    return this.place ? WORDS[this.place.state] : machine.title + " · " + machine.status.progress + " %";
  });
  #tracker = null;
  #plan = null;
  plan = $state.raw(null); // the same, for the page
  #planned = null; // the review the plan was made from
  #frame = 0;
  #drawn = 0;
  #placed = -1;
  #shot = null; // the last picture that was used
  #unwatch = null;

  start() {
    if (this.on) return;
    this.on = true;
    viewer.setFollowing(true);
    this.#unwatch = screen.watch(() => machine.running);
    this.#frame = requestAnimationFrame(this.#draw);
    if (machine.link) this.answer(machine.link);
  }
  stop() {
    if (!this.on) return;
    this.on = false;
    this.#unwatch?.();
    cancelAnimationFrame(this.#frame);
    this.#forget();
    this.file = "";
    this.#planned = null;
    viewer.setFollowing(false);
  }
  // The file was sent again under the same name: read the kept copy anew.
  again(name = this.file) {
    if (this.file === name) this.file = "";
  }
  #forget() {
    this.#tracker = this.place = null;
    this.#placed = -1;
  }
  async answer(link) {
    if (!this.on || this.loading) return;
    const status = link.connected && link.status;
    if (!status) return; // the estimate stays, marked as lost
    if (!status.file) {
      this.file = "";
      return this.#forget();
    }
    if (status.file !== this.file) {
      this.#forget();
      return this.#load(status.file);
    }
    const result = session.result;
    if (!this.usable || !session.motion.length || !viewer.loaded) return this.#forget();
    if (result !== this.#planned) {
      this.#planned = result;
      this.lines = result.source.split("\n").length;
      this.plan = this.#plan = makePlan(session.motion, this.lines);
      this.total = this.#plan.total;
      this.#changes = session.changes.map((c) => ({ ...c, t: timeOfLine(this.#plan, c.line) }));
      this.#forget();
      viewer.followLayers();
    }
    this.#tracker ??= createTracker(this.#plan);
    // An old answer says nothing new: keep going on the estimate until the controller answers again.
    if (!(link.quiet_s > 4)) this.#tracker.update(status, performance.now());
    this.#fix();
  }
  #fix() {
    const now = screen.now;
    if (!now?.reading || now.id === this.#shot || !this.same || screen.age > 20) return;
    this.#shot = now.id;
    this.#tracker.fix(now.reading, screen.age, performance.now());
  }
  async #load(file) {
    this.file = file;
    this.#kept = null;
    this.loading = true;
    try {
      const kept = await api("controller/program/" + encodeURIComponent(file));
      if (!this.on || machine.status?.file !== file) return;
      this.#kept = kept.source;
      if (!this.confirmed) await session.open(keyOf(file), { tab: session.tab, job: keptJob(kept) });
    } catch {
      // No kept copy. The program that is open is used, and said not to be confirmed.
    } finally {
      this.loading = false;
    }
  }
  #draw = (now) => {
    if (!this.on) return;
    this.#frame = requestAnimationFrame(this.#draw);
    if (!this.#tracker || !viewer.loaded || session.result !== this.#planned) return;
    const place = this.#tracker.read(now), text = now - this.#drawn >= 250;
    if (place.index !== this.#placed || text) viewer.follow((this.#placed = place.index));
    if (!text) return;
    this.#drawn = now;
    this.place = place;
  };
}
export const follow = new Follow();
machine.onanswer = (link) => follow.answer(link);
