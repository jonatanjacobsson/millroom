// Download and machine handoff of the reviewed program. Everything here belongs to one review result:
// as soon as another program or a new review is on screen it is gone. The server repeats every check.
import { checkExport, prepareBlockers, saveText } from "$web/export.mjs";
import { api } from "./api.js";
import { session } from "./session.svelte.js";

const blank = { busy: "", download: null, prepared: null, sent: false, downloadError: "", error: "" };

class Handoff {
  #kept = $state.raw({ result: null, ...blank });
  now = $derived(this.#kept.result === session.result ? this.#kept : { result: session.result, ...blank });
  replay = $derived(session.result?.archive != null);
  blockers = $derived(prepareBlockers(session.result, { archive: this.replay }));

  // Keeps an answer only while the program it was asked for is still the one on screen.
  #keep(result, values) {
    if (result === session.result) this.#kept = { ...this.now, result, ...values };
  }
  async #run(busy, failed, work) {
    const result = session.result;
    if (!result || this.now.busy) return;
    this.#keep(result, { busy, [failed]: "" });
    try {
      this.#keep(result, await work(result));
    } catch (e) {
      this.#keep(result, { [failed]: e.message });
    } finally {
      this.#keep(result, { busy: "" });
    }
  }
  download() {
    return this.#run("download", "downloadError", async (result) => {
      const file = await api("export", { job: result.job });
      const { verified } = await checkExport(file, result.report.sha256);
      if (result !== session.result) return {};
      saveText(document, file.filename, file.nc);
      return { download: { ...file, nc: null, verified } };
    });
  }
  prepare() {
    return this.#run("prepare", "error", async ({ job, report }) => {
      this.#keep(session.result, { prepared: null, sent: false });
      return { prepared: await api("handoff", { job, revision: report.revision, sha256: report.sha256 }) };
    });
  }
  // Stores the file on the controller's USB drive. It does not load or start anything.
  send() {
    const file = this.now.prepared;
    if (!file || this.now.sent || this.now.busy) return;
    if (!confirm("Confirm manual review of the tool, setup, offsets and path. Store " + file.name + " on the USB drive of the MASSO? No load or start.")) return;
    return this.#run("send", "error", async () => {
      await api("handoff/send", { ...file, confirm: true });
      return { sent: true };
    });
  }
}
export const handoff = new Handoff();
