<script>
  import { machine } from "../lib/machine.svelte.js";
  import { screen } from "../lib/screen.svelte.js";

  $effect(() => screen.watch(() => true, true));
  let old = $derived(screen.ageShown);
</script>

<section aria-label="The MASSO screen">
  {#if screen.picture}
    <img class={{ old: !screen.on || old > 30 }} src={"data:image/png;base64," + screen.picture.png} width={screen.picture.width} height={screen.picture.height} alt="What the MASSO screen showed {old} seconds ago" />
    <p role="status">{old} s ago. {screen.on ? "A new picture comes every few seconds." : ""}</p>
  {:else if screen.on && !screen.problem}<p role="status">{machine.connected ? "Getting the picture…" : "The machine is not connected."}</p>{/if}
  {#if screen.problem}<p class="warn" role="alert">No new picture: {screen.problem}</p>{/if}
  <label><input type="checkbox" checked={screen.on} onchange={(e) => screen.set(e.currentTarget.checked)} /> Let Millroom take pictures of the MASSO screen</label>
  <p class="dim">You can only look, not press. Turn this off if the machine feels slow. It counts for every open page, and the place in the cut is then estimated.</p>
</section>

<style>
  section { margin: 12px 0; }
  img { display: block; width: 100%; max-width: 460px; height: auto; border: 1px solid var(--line); border-radius: 9px; }
  .old { opacity: 0.55; }
  label { display: flex; align-items: center; gap: 8px; min-height: 44px; }
</style>
