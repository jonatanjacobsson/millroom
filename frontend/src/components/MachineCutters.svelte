<script>
  // The program's cutters next to the machine's own list, by number.
  import { compareCutters } from "../lib/cutters.js";
  import { machine } from "../lib/machine.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import { cutterName } from "../lib/words.js";

  let table = $state.raw(null);
  let problem = $state("");
  let rows = $derived(table ? compareCutters(session.cutters, table) : []);
  async function read() {
    problem = "";
    try {
      table = await machine.tools();
    } catch (e) {
      problem = e.message;
    }
  }
</script>

<h3>Does the machine have the same cutters?</h3>
{#if rows.length}
  <ul>
    {#each rows as r (r.n)}
      <li><b>{cutterName(r)}</b><span>In the machine: {r.there || "no name for number " + r.n}</span>{#if r.warn}<span class="warn">{r.warn}</span>{/if}</li>
    {/each}
  </ul>
  <p class="dim">The list is what someone typed in at the machine. Look at the cutter in your hand too.</p>
{/if}
{#if problem}<p class="warn" role="alert">{problem}</p>{/if}
<button type="button" disabled={!machine.connected || machine.running || !!machine.busy} onclick={read}>{machine.busy === "Reading the tool table" ? "Reading…" : table ? "Read the list again" : "Compare with the machine's list"}</button>
{#if !machine.connected}<p class="dim">The machine is not connected.</p>{:else if machine.running}<p class="dim">Wait until the program is done.</p>{/if}

<style>
  ul { padding: 0; list-style: none; }
  li { margin-bottom: 10px; }
  span { display: block; overflow-wrap: anywhere; }
</style>
