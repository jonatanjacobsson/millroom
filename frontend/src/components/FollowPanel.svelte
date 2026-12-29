<script>
  import { clockText, overtime } from "$web/follow.mjs";
  import { follow } from "../lib/follow.svelte.js";
  import { machine } from "../lib/machine.svelte.js";
  import { nav } from "../lib/nav.svelte.js";
  import { cutterName } from "../lib/words.js";
  import Connection from "./Connection.svelte";
  import MassoScreen from "./MassoScreen.svelte";
  import Runs from "./Runs.svelte";
  import { screen } from "../lib/screen.svelte.js";
  import { runs } from "../lib/runs.svelte.js";

  let { show, camera = $bindable(false) } = $props();
  let place = $derived(follow.place);
  let masso = $state(false);
  let read = $derived(machine.connected && screen.ageShown < 60 ? screen.reading : null);
  const AXES = ["x", "y", "z", "a"];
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
  <p>About line {place.line} of {follow.lines}{!place.real || place.real.age_s > 20 ? ", estimated" + (place.real ? ". Last read from the machine " + (place.real.age_s < 60 ? Math.round(place.real.age_s) + " s" : clockText(place.real.age_s)) + " ago" : "") : going ? ", estimated since the last reading" : ""}.</p>
{/if}
{#if read?.work}
  <dl aria-label="Where the machine is">
    {#each AXES as axis (axis)}<div><dt>{axis.toUpperCase()}</dt><dd>{read.work[axis] === undefined ? "not known" : read.work[axis].toFixed(3)}{#if read.work[axis] === undefined && read.machine?.[axis] !== undefined}<small>{read.machine[axis].toFixed(3)} from the machine's own zero</small>{/if}</dd></div>{/each}
  </dl>
  <p class="dim">{["Read from the MASSO screen " + screen.ageShown + " s ago", read.offset && "zero " + read.offset, read.line && "line " + read.line + " marked", read.feed != null && "speed " + read.feed + " mm/min, " + read.feed_percent + " %"].filter(Boolean).join(" · ")}</p>
{:else if read?.why && machine.running}<p class="dim">{read.why}.</p>{/if}
{#if machine.running && machine.link3 && !screen.on}<p class="dim">Pictures of the MASSO screen are turned off, so the place is estimated.</p>{/if}
{#if machine.running && read && follow.usable && !follow.same}<p class="warn">The machine runs a file with another name, so its position does not move this picture.</p>{/if}
{#if machine.alarm}<p class="warn" role="alert"><b>{machine.title}</b> {machine.alarmHelp}</p>{/if}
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
<p class="state calm"><b>Start, pause and stop at the machine</b>Millroom only watches. {machine.link3 ? "The place is read from the MASSO screen every few seconds and estimated in between. Leave F2 open on the MASSO screen." : "The place is estimated from the time and the percent: the machine does not tell where the cutter is."}</p>
<div class="row">
  <button type="button" onclick={() => nav.help("alarm")}>Something is wrong</button>
  <button type="button" aria-expanded={camera} onclick={() => (camera = !camera)}>Camera</button>
  {#if machine.link3}<button type="button" aria-expanded={masso} onclick={() => (masso = !masso)}>MASSO screen</button>{/if}
  <button type="button" onclick={() => show("look")}>Stop following</button>
</div>
{#if masso}<MassoScreen />{/if}
<p class="dim">Stop following only changes this page. The machine goes on.</p>
{#if machine.connected && !follow.file}<p>No program is loaded at the machine. Send one, then load it on the MASSO screen.</p>{/if}
<Runs />
<Connection />

<style>
  dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); gap: 8px; margin: 12px 0 4px; }
  dl div { padding: 6px 10px; border: 1px solid var(--line); border-radius: 9px; }
  small { display: block; color: var(--dim); font-size: 13px; }
  dt { color: var(--dim); font-weight: 600; }
  dd { margin: 0; font-size: 19px; font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
</style>
