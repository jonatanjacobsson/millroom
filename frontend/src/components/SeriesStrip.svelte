<script>
  import { stem, stepsOf, TURNED } from "$web/series.mjs";
  import { api } from "../lib/api.js";
  import { session } from "../lib/session.svelte.js";

  let series = $derived(session.report?.series);
  let rows = $state.raw([]);
  $effect(() => {
    // Number 0 is the built-in example, which is not among the user's own boards.
    if (series) (series.number ? api("series").then((r) => r.series) : api("series/example").then((r) => [r])).then((r) => (rows = r), () => (rows = []));
  });
  let own = $derived(rows.find((r) => r.number === series?.number));
  let steps = $derived.by(() => {
    const found = stepsOf(rows, series);
    return found.length || !series ? found : [{ ...series, state: "now" }];
  });
</script>

{#if series}
  <nav aria-label="Job series">
    <b>{[own?.project, own?.board].filter(Boolean).join(" · ") || "Board " + String(series.number).padStart(3, "0")}</b>
    {#each steps as step (step.step)}
      {#if step.turned}<span role="img" title={TURNED[step.turned]} aria-label={TURNED[step.turned]}>↻</span>{/if}
      <button
        type="button"
        data-state={step.state}
        aria-current={step.state === "now" ? "step" : undefined}
        title={step.state === "cut" ? "Taken as already cut" : undefined}
        onclick={() => step.state !== "now" && session.go("series/" + series.number + "/" + step.step)}
      >{step.state === "cut" ? "✓ " : ""}{String(step.step).padStart(2, "0")} {stem(step.file).replace(/^\d+-\d+-/, "")}</button>
    {/each}
  </nav>
{/if}

<style>
  nav { display: flex; gap: 6px; align-items: center; overflow-x: auto; margin: 6px 10px 0; }
  nav > * { flex: none; }
  b { color: var(--main); }
  span { color: var(--warn); }
  button[data-state="cut"] { color: var(--ok); }
</style>
