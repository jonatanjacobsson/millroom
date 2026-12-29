<script>
  import { session } from "../lib/session.svelte.js";
  import { viewer } from "../lib/viewer.svelte.js";
  import Loading from "./Loading.svelte";

  const start = (canvas) => {
    viewer.start(canvas).catch((e) => (session.error = "3D view unavailable · " + e.message));
  };
  let stage = $state(null);
  // On a phone the picture may be scrolled away when a line is shown in it.
  $effect(() => {
    if (viewer.asked) stage.scrollIntoView({ block: "nearest" });
  });
  let note = $derived(viewer.rotaryNote);
</script>

<div class="stage" bind:this={stage} aria-busy={!!session.busy}>
  <canvas {@attach start} aria-label="Interactive machine simulation"></canvas>
  {#if session.busy}
    <Loading text={session.busy} />
  {:else if !viewer.loaded}
    <div class="over none" role="status">{session.error || "No program open"}</div>
  {/if}
  {#if note}
    <details class="note">
      <summary>K12-100 rotary unit · from photos and drawings, partly measured{note.conflict ? " · height conflict, not verified" : ""}</summary>
      {#if note.conflict}<b>{note.conflict}</b><br />{/if}
      {note.notice} Jaws Ø{note.jaws.toFixed(1)} mm{note.inRange ? "" : " (outside listed range)"}, {note.grip} mm grip assumed.
      Illustrative, never authorizes machining.<br />Measure: {note.measure.join("; ")}.
    </details>
  {/if}
</div>

<style>
  .stage { position: relative; scroll-margin-top: 60px; flex: 1; min-height: 220px; overflow: hidden; background: var(--stage); }
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; touch-action: none; }
  .over { position: absolute; inset: 0; display: flex; gap: 12px; align-items: center; justify-content: center; padding: 20px; text-align: center; color: #fff; background: rgb(6 13 16 / 0.72); }
  .none { background: var(--stage); } /* the last program is still in the scene */
  .note { position: absolute; left: 8px; bottom: 8px; border: 0; max-width: min(340px, 70%); max-height: 55%; overflow: auto; padding: 6px 8px; font-size: 13px; line-height: 1.35; color: #d7e3e8; background: rgb(6 13 16 / 0.78); border: 1px solid #3a4a50; border-radius: 4px; }
</style>
