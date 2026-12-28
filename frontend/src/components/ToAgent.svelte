<script>
  import { copyText } from "../lib/copy.js";
  import { messageFor } from "../lib/message.js";
  import { session } from "../lib/session.svelte.js";
  import { validation } from "../lib/validation.svelte.js";

  // go: the main thing to do on this screen.
  let { go = false } = $props();
  let said = $state("");
  let state = $state("");
  let place = $state(false);
  let groups = $derived((validation.shown.sections ?? []).flatMap((s) => s.groups));
  let text = $derived(messageFor({
    title: session.title, job: session.result.job, report: session.report, cutters: session.cutters, fix: session.found.fix, groups,
    lines: session.lines, said, line: place ? session.line : 0,
    unfinished: !!validation.shown.retry || validation.shown.tone === "idle",
  }));
  async function copy() {
    state = (await copyText(text)) ? "done" : "refused";
  }
</script>

<label>
  {session.found.fix.length || groups.length ? "Anything to add for Claude?" : "Want something changed? Tell Claude"}
  <textarea rows="2" bind:value={said} oninput={() => (state = "")} placeholder="For example: make the pocket 2 mm deeper"></textarea>
</label>
{#if session.line}<label class="check"><input type="checkbox" bind:checked={place} onchange={() => (state = "")} /> It is about the place in the picture, line {session.line}</label>{/if}
<div class="row"><button type="button" class={{ go }} disabled={validation.shown.busy} onclick={copy}>{validation.shown.busy ? "Wait for the check" : "Copy for Claude"}</button></div>
<p class="dim" role="status">{#if state === "done"}Copied. Paste it in your chat with Claude. The new version opens here by itself.{:else if state === "refused"}The browser did not allow it. Select the text below and copy it.{:else}Copies your words, the board, the cutters and what the check found.{/if}</p>
{#if state === "refused"}<pre>{text}</pre>{/if}

<style>
  .check { display: flex; gap: 8px; align-items: center; margin: 8px 0; }
  .check input { flex: none; width: auto; margin: 0; }
  textarea { width: 100%; resize: vertical; }
  pre { max-height: 260px; overflow: auto; padding: 10px; border: 1px solid var(--line); font: 13px/1.5 ui-monospace, monospace; white-space: pre-wrap; overflow-wrap: anywhere; user-select: all; }
</style>
