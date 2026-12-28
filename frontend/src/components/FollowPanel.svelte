<script>
  import { clockText, overtime } from "$web/follow.mjs";
  import { follow } from "../lib/follow.svelte.js";
  import { machine } from "../lib/machine.svelte.js";
  import { nav } from "../lib/nav.svelte.js";
  import { cutterName } from "../lib/words.js";
  import Connection from "./Connection.svelte";
  import Runs from "./Runs.svelte";
  import { runs } from "../lib/runs.svelte.js";

  let { show, camera = $bindable(false) } = $props();
  let place = $derived(follow.place);
  const fitted = (c) => cutterName(c) + (c.tool?.stickout ? ", sticking out " + c.tool.stickout + " mm" : "");
  let near = $derived(follow.usable && !follow.lost ? follow.cutter.near : null), next = $derived(follow.usable ? follow.cutter.next : null);
  // While it waits for someone, that is the news and not the time left.
  let going = $derived(place?.state === "running" && !follow.lost);
  $effect(runs.watch);
  let mine = $derived(runs.now?.file === follow.file ? runs.now : null);
  let late = $derived(follow.usable && !follow.lost ? overtime(mine, follow.plan, runs.before) : 0);
</script>

<h2 tabindex="-1">{going ? "About " + clockText(place.left) + " left" : machine.connected ? follow.text : "Follow the cut"}</h2>
{#if place}
  <p role="status">{going ? follow.text : follow.lost || ["finished", "stopped"].includes(place.state) ? "" : "About " + clockText(place.left) + " left when it goes on"}</p>
  <progress max="100" value={follow.total ? (place.time / follow.total) * 100 : 0} aria-label="Estimated progress"></progress>
  <p>About line {place.line} of {follow.lines}.</p>
{/if}
{#if late}
  <div class="state">
    <b>This takes longer than it should</b>
    <p>It has cut for {clockText(mine.cut_s)}, about {clockText(late)} longer than {runs.before ? "last time" : "expected"}.</p>
    <p>Look at the machine. Is the speed turned down on the MASSO screen, or does the cutter cut badly?</p>
  </div>
{/if}
{#if near}
  <div class="state">
    <b>It is probably time to change cutter</b>
    <p>{fitted(near)}</p>
    <p>Read on the MASSO screen what it waits for. After the change the length must be measured again.</p>
    <button type="button" onclick={() => nav.help("change")}>Show me how</button>
  </div>
{/if}
{#if next}<p>Next cutter{going ? ", in about " + clockText(next.t - place.time) : ""}: <b>{fitted(next)}</b></p>{/if}
{#if follow.file}
  <p>
    {follow.file}.
    {#if follow.confirmed}The picture shows the copy kept when it was sent.
    {:else if follow.usable}<span class="warn">The picture shows the program open here. It is not certain that it is the same file.</span>
    {:else if follow.known}<span class="warn">Another program is open here.</span>
      <button type="button" onclick={() => follow.again()}>Show the machine's program</button>
    {:else}<span class="warn">Open the same program here to see it in the picture.</span>{/if}
  </p>
{/if}
<p class="state calm"><b>Start, pause and stop at the machine</b>Millroom only watches. The place is estimated from the time and the percent: the machine does not tell where the cutter is.</p>
<div class="row">
  <button type="button" onclick={() => nav.help("alarm")}>Something is wrong</button>
  <button type="button" aria-expanded={camera} onclick={() => (camera = !camera)}>Camera</button>
  <button type="button" onclick={() => show("look")}>Stop following</button>
</div>
<p class="dim">Stop following only changes this page. The machine goes on.</p>
{#if machine.connected && !follow.file}<p>No program is loaded at the machine. Send one, then load it on the MASSO screen.</p>{/if}
<Runs />
<Connection />
