// The open program: what was asked for, the review of it and where the reader is in it.
import { buildMarks } from "$web/marks.mjs";
import { stem } from "$web/series.mjs";
import { segments } from "$web/toolpath.mjs";
import { motionIndex } from "$web/validateui.mjs";
import { api } from "./api.js";
import { cutterChanges, cutterList, gapsOf, jobOf, stateOf } from "./cutters.js";
import { loading, painted } from "./loading.svelte.js";
import { keepSetup } from "./remember.js";
import { noPicture, sortFindings } from "./words.js";
import { validation } from "./validation.svelte.js";
import { viewer } from "./viewer.svelte.js";

const TIMING =
  "Illustrative Makita mount and centered stock. Playback uses programmed F and segment length. Rapid rates, missing feeds and rotary units stay unverified. Unknown approaches omitted. Collision and remaining stock use estimated geometry.";

function spindleSpeeds(lines) {
  let rpm = null;
  return lines.map((text) => (rpm = text.replace(/\([^()]*\)|;.*/g, "").match(/S\s*(\d+(?:\.\d+)?)/i)?.[1] ?? rpm));
}

// run: this program on its way to the screen, see lib/loading.svelte.js.
function reviewed(job, run) {
  run.check(job);
  return api("review", job, undefined, run.received);
}

// The copy kept when a file was sent: its setup with the exact text. The shapes it was drafted from are left
// out, since the review takes either shapes or text, and the text is what the machine runs.
export function keptJob({ job, source }) {
  const { operations, shape, rectangle, sheet, generator, ...setup } = job;
  return { ...setup, source };
}

class Session {
  key = $state(""); // which entry of the job list is open
  busy = $state("");
  error = $state("");
  notice = $state("");
  tab = $state("open"); // the screen, see lib/steps.svelte.js
  result = $state.raw(null);
  job = $state.raw(null); // as it was sent to the review
  motion = $state.raw([]);
  marks = $state.raw(undefined);
  report = $derived(this.result?.report ?? null);
  lines = $derived(this.result ? this.result.source.split(/\r?\n/) : []);
  bare = $derived(!!this.result?.bare); // only the path was read: the board and the cutter are not known
  speeds = $derived(spindleSpeeds(this.lines));
  line = $derived(viewer.motion?.m.line ?? 0);
  title = $derived(this.result ? stem(this.report.series?.file) || this.result.job.brief || "Local NC program" : "");
  cutters = $derived(this.result ? cutterList(this.result.job, this.result.source) : []); // in the order they are fitted
  changes = $derived(this.result ? cutterChanges(this.result.job, this.result.source) : []); // a cutter can come back
  // Sorted by who can act on them. The exact texts are in report.errors.
  found = $derived(sortFindings(this.report, viewer.simulation?.findings));
  limits = $derived(this.result ? [...this.report.limitations, ...(viewer.simulation?.limitations ?? []), TIMING] : []);
  #turn = 0;

  // The draft panel gives the job of the current draft.
  draftJob = () => {
    throw Error("No draft");
  };
  draftState = () => null;
  // Copies the open program into the draft. False when the user keeps the draft there is. Set by the draft.
  changePart = () => false;
  // Open a program and put it in the address, so a reload or a link comes back to it.
  go(key) {
    if (key === this.key) this.open(key);
    location.hash = key;
  }
  // The draft was edited: what is on screen is no longer a review of it.
  outdated() {
    if (this.key !== "draft" || (!this.result && !this.busy)) return;
    this.#turn++;
    this.#clear();
    this.error = "You changed the part. Show it again to see the new path.";
  }
  #clear() {
    this.result = this.job = null;
    this.motion = [];
    this.marks = undefined;
    this.busy = this.error = this.notice = "";
    validation.clear();
    viewer.clear();
  }

  // The latest job an agent published. Its shapes are kept when they give the very same program.
  async #live(review) {
    const data = await api("live");
    if (!data?.job) throw Error("No job from an AI agent since Millroom was started");
    const { source: posted, ...job } = data.job, source = data.source || posted, digest = data.mill_review?.sha256;
    const synthetic = Boolean(data.job.synthetic || data.synthetic);
    let pair = null;
    if (job.operations || job.shape || job.rectangle)
      pair = await review({ ...job, synthetic }).catch((e) => {
        if (source) return null;
        throw e;
      });
    if (source && (!pair || (digest && pair[1].report.sha256 !== digest))) pair = await review({ ...keptJob({ job, source }), synthetic });
    if (!pair) throw Error("The job from the AI agent has no program");
    const differs = digest && pair[1].report.sha256 !== digest;
    return [...pair, "Made by an AI agent. Not an approval to cut." + (differs ? " The program here is not the same as the agent's draft." : "")];
  }

  // key: "draft", "live", "job/<id>", "series/<number>/<step>", "archive/<index>" or "machine/<file>",
  // the copy kept when that file was sent. job: when the caller has it already.
  async open(key, { tab = key === "live" ? "check" : "look", job: given } = {}) {
    const turn = ++this.#turn, current = () => turn === this.#turn;
    this.key = key;
    this.#clear();
    this.tab = tab;
    this.busy = "Checking the program";
    const run = loading.begin(key);
    let shown = null;
    try {
      const [job, result, notice = ""] = given ? [given, await reviewed(given, run)] : await this.#review(key, run);
      if (!current()) return;
      run.stage("draw");
      await painted();
      if (!current()) return;
      this.job = job;
      this.notice = notice;
      const motion = segments(result.report);
      this.result = result;
      this.motion = motion;
      if (!result.bare) {
        if (["draft", "live"].includes(key.split("/")[0])) keepSetup(result.job);
        validation.start(result.source, result.job);
      }
      if (!motion.length) {
        this.error = "The path of the cutter could not be read. Open Check to see why.";
        return;
      }
      this.busy = "Drawing the path";
      await painted();
      await viewer.show(result, motion, current);
      if (!current()) return;
      shown = this.lines.length;
      this.marks = buildMarks({ source: result.source, paths: motion, trace: result.report.trace, tools: result.job.tools });
      // What you get is the first question, so the part is shown cut. Play starts over from the beginning.
      if (tab === "look" && !result.bare && !result.report.rotary && motion.length < 50000) viewer.finished();
    } catch (e) {
      if (current()) this.error = this.result ? noPicture(e) : "Could not check this: " + e.message;
    } finally {
      run.end(shown);
      if (current()) this.busy = "";
    }
  }
  async #review(key, run) {
    const [kind, a] = key.split("/");
    const review = async (job) => [job, await reviewed(job, run)];
    // A replay has no job of its own: its stock and tool are inferred for display only.
    if (kind === "archive") return [null, { ...(await api("archive/" + a, undefined, undefined, run.received)), archive: Number(a) }];
    if (kind === "machine") return review(keptJob(await api("controller/program/" + a)));
    if (kind === "series") return review(await api(key));
    if (kind === "live") return this.#live(review);
    if (kind === "draft") {
      const state = this.draftState();
      // A file whose board or cutter is not known yet: its path is shown, and nothing else is said about it.
      if (state?.program === "nc" && state.source.trim() && gapsOf(state).length) {
        const job = { brief: state.brief, source: state.source };
        run.check(job);
        return [job, { ...(await api("path", { source: state.source }, undefined, run.received)), job, bare: true }];
      }
      return review(this.draftJob());
    }
    if (kind === "job") {
      const row = (await api("jobs")).find((r) => String(r.id) === a);
      if (!row) throw Error("Unknown saved job " + a);
      return review(jobOf(stateOf(row.data.job)));
    }
    throw Error("Unknown program " + key);
  }
  // Go to the first traced motion at or after a program line. exact: only that very line.
  goto(line, point = null, exact = false) {
    if (!viewer.loaded) return;
    if (viewer.following) {
      this.notice = "Stop following the machine to look at another line.";
      return;
    }
    const i = exact ? this.motion.findIndex((m) => m.line === line) : motionIndex(this.motion, line);
    if (i < 0) {
      this.notice = exact ? "The cutter does not move on that line, or its place is not known yet." : "The cutter does not move at or after line " + line + ".";
      return;
    }
    this.notice = "";
    viewer.seek(i);
    viewer.asked++;
    if (exact) return;
    if (viewer.view === "overview") viewer.setView("pathView");
    viewer.mark(point, "Line " + line);
  }
}
export const session = new Session();
