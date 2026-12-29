<script>
  import { mountMarks } from "$web/marksui.mjs";
  import { stayOpen } from "../lib/remember.js";
  import { session } from "../lib/session.svelte.js";
  import { viewer } from "../lib/viewer.svelte.js";
  import { cutterName } from "../lib/words.js";

  // Without a board and a cutter there is a path to look at, and nothing more.
  const PATH_ONLY = ["pathView", "topView", "sideView", "showRapids", "showFuture"];
  const has = ([id]) => !viewer.bare || PATH_ONLY.includes(id);
  const VIEWS = [["pathView", "Part"], ["overview", "Whole machine"], ["detail", "Router"], ["topView", "From above"], ["sideView", "From the side"]];
  const LAYERS = [
    ["showMachine", "Machine"], ["showStock", "Board"], ["showEdges", "Edges"], ["showRemaining", "Wood that is left"],
    ["showFixtures", "Clamps"], ["showPath", "Path so far"], ["showRapids", "Fast moves"], ["showFuture", "Path to come"],
  ];
  let { camera = $bindable(false) } = $props();
  let track = $state.raw(null);
  let more = $state(false);
  const marks = (input) => {
    track = mountMarks(input);
  };
  $effect(() => track?.set(session.marks));
  $effect(() => track?.update(viewer.time));
  // The cutter in the router at this place.
  let cutter = $derived(session.changes.findLast((c) => c.line <= session.line) ?? session.changes[0]);
  let move = $derived(viewer.motion?.m);

  const to = (n) => {
    viewer.stop();
    viewer.seek(Math.max(0, Math.min(viewer.length, n)));
  };
  // To the end of this move, or to the start of it.
  const step = (dir) => to(dir > 0 ? Math.floor(viewer.time + 1e-6) + 1 : Math.ceil(viewer.time - 1e-6) - 1);
  // The arrow keys of the browser would go a thousandth of a move at a time.
  function keys(e) {
    const far = viewer.length / 20;
    const run = { ArrowRight: () => step(1), ArrowUp: () => step(1), ArrowLeft: () => step(-1), ArrowDown: () => step(-1), PageUp: () => to(viewer.time + far), PageDown: () => to(viewer.time - far) }[e.key];
    if (!run || e.ctrlKey || e.altKey || e.metaKey) return;
    e.preventDefault();
    run();
  }
</script>

<div class={{ track: true, more, several: session.cutters.length > 1 }} hidden={viewer.following} style:--done={viewer.length ? viewer.time / viewer.length : 0}>
  <input
    {@attach marks}
    type="range"
    min="0"
    max={viewer.length}
    step="0.001"
    value={viewer.time}
    disabled={!viewer.loaded}
    oninput={(e) => viewer.seek(+e.currentTarget.value)}
    onkeydown={keys}
    aria-label="Place in the cut"
    aria-valuetext={viewer.length ? Math.round((100 * viewer.time) / viewer.length) + " percent" : undefined}
  />
</div>
<div class="bar">
  <button type="button" class="play" hidden={viewer.following} disabled={!viewer.loaded} onclick={() => (viewer.playing ? viewer.stop() : viewer.play())}>{viewer.playing ? "Pause" : "Play"}</button>
  <div class="steps" hidden={viewer.following}>
    <button type="button" disabled={!viewer.loaded || viewer.time <= 0} onclick={() => step(-1)} aria-label="One move back" title="One move back">‹</button>
    <button type="button" disabled={!viewer.loaded || viewer.time >= viewer.length} onclick={() => step(1)} aria-label="One move forward" title="One move forward">›</button>
  </div>
  <label class="view">
    <span>Look at</span>
    <select value={viewer.view} disabled={!viewer.loaded} onchange={(e) => viewer.setView(e.currentTarget.value)}>
      {#each VIEWS.filter(has) as [id, name] (id)}<option value={id}>{viewer.bare && id === "pathView" ? "Path" : name}</option>{/each}
    </select>
  </label>
</div>
{#if session.cutters.length > 1 && viewer.loaded && viewer.layers.showPath && viewer.layers.showFuture}
  <ul class="cutters" aria-label="Colours of the path">
    {#each session.cutters as c (c.n)}<li><i style:background={viewer.cutterColor(session.cutters.map((q) => q.n), c.n)}></i>{cutterName(c)}</li>{/each}
  </ul>
{/if}
<details bind:open={more} {@attach stayOpen("picture")}>
  <summary>More about the picture</summary>
  <div class="now">
    <code>{viewer.pose}</code>
    <span>Speed <b>{move ? (move.rapid ? "fast move" : (move.feed ?? "not known")) : "none"}</b>{#if move && !move.rapid}{session.report?.rotary ? " F word" : " mm/min"}{/if}</span>
    <span>Router <b>{move ? (session.speeds[move.line - 1] ?? "not known") : "none"}</b> rpm</span>
    <span title={cutter?.tool?.name}>{viewer.tool || (cutter && cutterName(cutter))}</span>
    {#if viewer.footprint}<span class="warn">{viewer.footprint}</span>{/if}
  </div>
  <div class="now" hidden={viewer.following}>
    <button type="button" disabled={!viewer.loaded} onclick={() => viewer.seek(0)}>To the start</button>
    <button type="button" disabled={!viewer.loaded || viewer.bare} onclick={() => viewer.finished()}>Finished part</button>
    <label>Playing speed
      <select value={viewer.rate} onchange={(e) => viewer.setRate(Number(e.currentTarget.value))}>
        {#each [0.25, 0.5, 1, 2, 5, 20] as rate (rate)}<option value={rate}>{rate} ×</option>{/each}
      </select>
    </label>
    <button type="button" aria-expanded={camera} onclick={() => (camera = !camera)}>Camera</button>
  </div>
  <div class="now" role="group" aria-label="Show in the picture">
    {#each LAYERS.filter(has) as [id, name] (id)}
      <label class="layer"><input type="checkbox" checked={viewer.layers[id]} onchange={(e) => viewer.setLayer(id, e.currentTarget.checked)} /> {name}</label>
    {/each}
  </div>
  <p class="dim" role="status">{viewer.status}</p>
</details>

<style>
  .cutters { display: flex; flex-wrap: wrap; gap: 4px 16px; margin: 0; padding: 0 16px 8px; list-style: none; }
  .cutters li { display: flex; align-items: center; gap: 8px; }
  .cutters i { width: 20px; height: 6px; border-radius: 3px; }
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 14px; padding: 4px 16px 10px; }
  .play { min-width: 110px; min-height: 48px; }
  .steps { display: flex; gap: 6px; }
  .steps button { width: 52px; min-height: 48px; padding: 0; font-size: 26px; line-height: 1; }
  /* The whole width and a finger high: anywhere on it can be pressed or dragged. */
  .track { padding: 8px 16px 0; }
  .track :global(.scrub) { --thumb: 32px; }
  .track input { appearance: none; height: 48px; margin: 0; background: none; cursor: pointer; touch-action: pan-y; }
  .track input:disabled { opacity: 0.5; cursor: default; }
  .track input:focus-visible { outline: 3px solid var(--focus); outline-offset: -2px; border-radius: 12px; }
  .track input::-webkit-slider-runnable-track { height: 14px; border-radius: 7px; background: linear-gradient(to right, var(--main) calc(16px + var(--done) * (100% - 32px)), var(--line) 0); }
  .track input::-webkit-slider-thumb { appearance: none; width: 32px; height: 32px; margin-top: -9px; border: 4px solid var(--bg); border-radius: 50%; background: var(--main); box-shadow: 0 0 0 2px var(--main); }
  .track input::-moz-range-track { height: 14px; border-radius: 7px; background: var(--line); }
  .track input::-moz-range-progress { height: 14px; border-radius: 7px; background: var(--main); }
  .track input::-moz-range-thumb { box-sizing: border-box; width: 32px; height: 32px; border: 4px solid var(--bg); border-radius: 50%; background: var(--main); box-shadow: 0 0 0 2px var(--main); }
  .view { display: flex; align-items: center; gap: 8px; font-size: 15px; }
  .view { margin-left: auto; }
  .view select { display: inline-block; width: auto; min-height: 48px; }
  details { padding: 0 16px; }
  .now { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 16px; margin-bottom: 10px; font-size: 15px; }
  .now code { white-space: pre-wrap; }
  .now select { display: inline-block; width: auto; }
  .layer { display: flex; align-items: center; gap: 7px; min-height: 36px; }
  .layer input { width: 19px; height: 19px; }
  /* web/marksui.mjs brings colours for a dark page. */
  .track :global(.stopnow) { color: var(--dim); font: 13px/18px system-ui, sans-serif; }
  /* Its buttons say Stop, which beside Play reads as stopping the machine. They come with the details. */
  .track:not(.more) :global(:is(.stopnav, .stopnow, .mk)) { display: none; }
  /* Under the slider: which cutter is in, when there is more than one. */
  .track:not(.more, .several) :global(.mrail) { display: none; }
  .track :global(.mrail) { height: 26px; }
  .track :global(.mrail .sec) { padding-left: 8px; background: var(--tint); color: var(--ink); font: 600 14px/22px system-ui, sans-serif; }
  .track :global(.mrail .sec.odd) { background: var(--was); }
  .track.more :global(.mrail .sec) { padding-left: 22px; }
  .track :global(.stopnav) { margin-top: 4px; }
  .track :global(.stopnav button) { min-height: 32px; padding: 2px 10px; font-size: 13px; }
</style>
