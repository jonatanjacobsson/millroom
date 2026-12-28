<script>
  import { clockText } from "$web/follow.mjs";
  import { stayOpen } from "../lib/remember.js";
  import { runs } from "../lib/runs.svelte.js";

  const ENDS = { finished: "finished", stopped: "stopped before the end" };
  const when = (t) => new Date(t * 1000).toLocaleString(undefined, { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  let open = $state(false);
</script>

{#if runs.list.length}
  <details bind:open {@attach stayOpen("runs")}>
    <summary>Earlier runs</summary>
    <ul>
      {#each runs.list.slice(0, 20) as r (r.started + r.file)}
        <li>
          <b>{r.file}</b>
          <span>{when(r.started)} · cut for {r.joined ? "at least " : ""}{clockText(r.cut_s)}{r.waited_s >= 60 ? ", waited " + clockText(r.waited_s) : ""} · <span class={{ warn: r.state !== "finished" }}>{ENDS[r.state]}{r.state === "stopped" ? " at " + r.progress + " %" : ""}</span></span>
        </li>
      {/each}
    </ul>
    <p class="dim">Seen by Millroom while it had contact with the machine. Runs without contact are not here.</p>
  </details>
{/if}

<style>
  ul { list-style: none; padding: 0; margin: 0; }
  li { display: grid; gap: 2px; padding: 8px 0; border-bottom: 1px solid var(--line); overflow-wrap: anywhere; }
</style>
