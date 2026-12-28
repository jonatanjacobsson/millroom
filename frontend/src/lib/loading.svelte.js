// What is shown while a program is on its way to the screen: the stage, how far it is and what is being cut in
// the little picture. session.svelte.js drives it. The estimate itself is in lib/eta.js.
import { cutterList } from "./cutters.js";
import { etaText, expect, learn, progress, STAGES } from "./eta.js";
import { sectionsOf } from "./milling.js";
import { keepLoads, lastLoads } from "./remember.js";

const number = (n) => n.toLocaleString("en-US");
const megabytes = (n) => (n / 1e6).toFixed(1);
const NAMES = { get: "Get the program", check: "Check every move", receive: "Fetch the answer", draw: "Draw the path" };

// Time for the page to show the new stage before work that holds it up. A page in the background draws nothing.
export const painted = () => new Promise((done) => {
  setTimeout(done, 100);
  requestAnimationFrame(() => setTimeout(done));
});

class Loading {
  stage = $state("");
  part = $state(0);
  eta = $state("");
  lines = $state(null); // null until it is known
  bytes = $state.raw(null); // [here, all]
  picture = $state.raw(null); // { material, sections } for lib/milling.js
  steps = $derived(STAGES.map((id) => ({
    id, name: NAMES[id],
    state: id === this.stage ? "now" : STAGES.indexOf(id) < STAGES.indexOf(this.stage) ? "done" : "later",
    note: this.#note(id),
  })));
  #run = null;

  #note(id) {
    if (id === "check") {
      const what = "Depth, reach, fast moves through wood, and what the cutter, its shaft and the router could hit.";
      return (this.lines ? number(this.lines) + " lines. " : "") + what;
    }
    if (id === "receive" && this.bytes?.[1]) return megabytes(this.bytes[0]) + " of " + megabytes(this.bytes[1]) + " MB";
    return "";
  }

  // One program on its way. Calls from a program that was left for another one do nothing.
  begin(key) {
    clearInterval(this.#run?.timer);
    const known = lastLoads(), replay = key.startsWith("archive/");
    const run = (this.#run = { timer: 0, since: 0, counted: null, took: {} });
    const mine = () => this.#run === run;
    this.lines = known.lines?.[key] ?? null;
    this.bytes = this.picture = null;
    this.part = 0;
    this.eta = "";

    const tick = () => {
      if (this.lines == null) return;
      const now = progress(expect(this.lines, known.speed), this.stage, performance.now() - run.since, run.counted);
      this.part = Math.max(this.part, now.part); // never back, also when an estimate is corrected
      this.eta = etaText(now);
    };
    const go = (stage) => {
      if (!mine()) return;
      if (this.stage) run.took[this.stage] = performance.now() - run.since;
      this.stage = stage;
      run.since = performance.now();
      run.counted = null;
      if (stage) tick();
    };
    this.stage = "";
    go("get");
    run.timer = setInterval(tick, 200);
    return {
      stage: go,
      // The job is known: its lines give the time, its cutters the picture.
      check: (job) => {
        if (!mine()) return;
        // Shapes have no program yet. The programs made from them are short.
        this.lines = job.source ? job.source.split("\n").length : 0;
        this.picture = { material: job.material, sections: sectionsOf(job, cutterList(job, job.source)) };
        go("check");
      },
      // Part of the answer is here. all is 0 when the server does not say how much there is.
      received: (here, all) => {
        if (!mine()) return;
        if (this.stage !== "receive") go("receive");
        run.counted = all ? here / all : null;
        this.bytes = [here, all];
      },
      // lines: of the program that is on screen now, or null when it did not get there.
      end: (lines = null) => {
        if (!mine()) return;
        go("");
        clearInterval(run.timer);
        this.#run = null;
        if (lines == null) return;
        // A replay may come from the server's cache, and does not go through the review.
        if (replay) delete run.took.check;
        keepLoads({ speed: learn(known.speed ?? {}, lines, run.took), lines: replay ? { ...known.lines, [key]: lines } : known.lines });
      },
    };
  }
}
export const loading = new Loading();
