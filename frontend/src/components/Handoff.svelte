<script>
  import { handoff } from "../lib/handoff.svelte.js";

  let now = $derived(handoff.now);
</script>

<p>For simple parts made here. Millroom compares the wood that is removed with the part you described, and keeps a full record.</p>
<button type="button" disabled={!!handoff.blockers.length || !!now.busy} onclick={() => handoff.prepare()}>
  {now.busy === "prepare" ? "Comparing…" : "Compare and prepare"}
</button>
{#if handoff.blockers.length}
  <p class="dim">Not possible yet:</p>
  <ul>{#each handoff.blockers as reason, i (i)}<li>{reason}</li>{/each}</ul>
{/if}
<div aria-live="polite">
  {#if now.error}<p class="warn">{now.error}</p>{/if}
  {#if now.prepared}
    <p>{now.prepared.folder}/{now.prepared.name}</p>
    <p class="dim">{now.prepared.kernel} · {now.prepared.removed.toFixed(2)} mm³ removed, as the part says. This does not prove the position, the clearance or which cutter is fitted.</p>
    <button type="button" disabled={now.sent || !!now.busy} onclick={() => handoff.send()}>
      {now.sent ? "On the machine" : now.busy === "send" ? "Sending…" : "Send this copy to the machine"}
    </button>
    <p class="dim">Stores the file only. Load and start it at the machine.</p>
  {/if}
</div>

<style>
  p { margin: 6px 0; overflow-wrap: anywhere; }
  ul { margin: 0; padding-left: 18px; font-size: 13px; }
  li { overflow-wrap: anywhere; }
</style>
