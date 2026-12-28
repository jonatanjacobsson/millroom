<script>
  import { clockText, makePlan } from "$web/follow.mjs";
  import { session } from "../lib/session.svelte.js";
  import { viewer } from "../lib/viewer.svelte.js";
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
  function change() {
    if (session.key === "draft" || session.changePart()) show("make");
  }
</script>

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

<style>
  dl { display: grid; gap: 12px; margin: 18px 0; }
  dt { color: var(--dim); font-size: 15px; }
  dd { margin: 0; font-size: 18px; font-weight: 600; overflow-wrap: anywhere; white-space: pre-line; }
</style>
