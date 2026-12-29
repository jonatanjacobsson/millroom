<script>
  import { clockText, makePlan } from "$web/follow.mjs";
  import { session } from "../lib/session.svelte.js";
  import { viewer } from "../lib/viewer.svelte.js";
  import { cutterNote } from "../lib/cutters.js";
  import ToAgent from "./ToAgent.svelte";
  import { boardSize, cutterName, readBar, zeroPlace } from "../lib/words.js";

  let { show } = $props();
  const mm = (n) => String(Math.round(n * 100) / 100);
  let job = $derived(session.result.job);
  let replay = $derived(session.result.archive != null);
  let size = $derived(boardSize(job.stock, job.section));
  // Without a known speed for the fast moves this is only near the truth, so it always says "about".
  let seconds = $derived(session.motion.length && !session.report.rotary ? makePlan(session.motion, session.lines.length).total : 0);
  let cut = $derived.by(() => {
    const low = session.report.insight?.extents_mm?.Z?.[0], stock = job.stock;
    if (low == null || !stock || session.report.rotary || low >= stock[5]) return "";
    const past = stock[2] - low;
    return mm(stock[5] - low) + " mm" + (past > 1e-3 ? ", " + mm(past) + " mm below the board" : "");
  });
  let facts = $derived([
    [readBar(job.stock?.join()) ? "Bar" : "Board", size && size + (job.material ? ", " + job.material : "")],
    [session.cutters.length > 1 ? "Cutters, in order" : "Cutter", session.cutters.map(cutterName).join("\n")],
    ["Zero", zeroPlace(job.stock)],
    ["Deepest cut", cut],
    ["Time, about", seconds ? clockText(seconds) : ""],
  ].filter(([, value]) => value));
  // Before the board is known the size of the path is what there is to recognise.
  let reach = $derived.by(() => {
    const e = session.report.insight?.extents_mm;
    return ["X", "Y", "Z"].filter((a) => e?.[a]).map((a) => `${a} ${mm(e[a][0])} to ${mm(e[a][1])}`).concat(session.report.rotary ? "It also turns the rotary axis, A" : []).join("\n");
  });
  let known = $derived([
    ["The cutter moves, in mm from zero", reach],
    [session.cutters.length > 1 ? "Cutters, in order" : "Cutter", session.cutters.map((c) => "Number " + c.n + (cutterNote(session.result.source, c.n) ? ". The file says: " + cutterNote(session.result.source, c.n) : "")).join("\n")],
    ["Time, about", seconds ? clockText(seconds) : ""],
  ].filter(([, value]) => value));
  function change() {
    if (session.key === "draft" || session.changePart()) show("make");
  }
</script>

{#if session.bare && !session.busy && !session.motion?.length}
<h2 tabindex="-1">There is no path in this file</h2>
<p class="state"><b>{session.report.status}</b>Millroom found no moves it can read. Is it the .nc file your CAM program made for the machine?</p>
<div class="row"><button type="button" class="go" onclick={() => show("check")}>Show me why</button><button type="button" onclick={() => show("open")}>Open another file</button></div>
{:else if session.bare}
<h2 tabindex="-1">This is the path of your program</h2>
<p class="state"><b>{session.report.status}</b>Only the path was read. Nothing is checked until Millroom knows your board and your cutter.</p>
<dl>{#each known as [name, value] (name)}<div><dt>{name}</dt><dd>{value}</dd></div>{/each}</dl>
<p>Blue lines cut, orange lines are fast moves. The three short lines meet at zero: red points right, green away from you and blue up.</p>
<div class="row"><button type="button" class="go" onclick={() => show("make")}>Next: the board and the cutter</button></div>
{:else}
<h2 tabindex="-1">Is this what you want to cut?</h2>
{#if job.synthetic}<p class="state"><b>This is an example</b>The sizes are made up. They are not your board or your cutter.</p>{/if}
<dl>{#each facts as [name, value] (name)}<div><dt>{name}</dt><dd>{value}</dd></div>{/each}</dl>
{#if replay}<p class="dim">An earlier program, only to look at. Its board and cutter are estimated from the file.</p>{/if}
{#if session.error}<p class="warn" role="alert">{session.error}</p>{/if}
<p>Play the cut under the picture, and see that it does what you expect.</p>
<div class="row">
  <button type="button" class="go" onclick={() => show("check")}>Yes, show the check</button>
  {#if session.job}<button type="button" onclick={change}>Change it</button>{/if}
  <button type="button" disabled={!viewer.loaded} onclick={() => viewer.finished()}>Show it finished</button>
</div>
{#if session.key === "live"}<ToAgent />{/if}
{/if}

<style>
  dl { display: grid; gap: 12px; margin: 18px 0; }
  dt { color: var(--dim); font-size: 15px; }
  dd { margin: 0; font-size: 18px; font-weight: 600; overflow-wrap: anywhere; white-space: pre-line; }
</style>
