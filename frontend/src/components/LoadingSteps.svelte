<script>
  // What is being done, beside the picture.
  import { loading } from "../lib/loading.svelte.js";
</script>

<ol>
  {#each loading.steps as step (step.id)}
    <li class={step.state} aria-current={step.state === "now" ? "step" : undefined}>
      <b>{step.name}</b>
      {#if step.note}<small>{step.note}</small>{/if}
    </li>
  {/each}
</ol>

<style>
  ol { display: grid; gap: 14px; margin: 18px 0; padding: 0; list-style: none; }
  li { position: relative; padding-left: 32px; color: var(--dim); }
  li::before { content: ""; position: absolute; left: 2px; top: 3px; width: 18px; height: 18px; border: 2px solid var(--line); border-radius: 50%; }
  .now, .done { color: var(--ink); }
  .now::before { border-color: var(--main); border-right-color: transparent; animation: turn 1s linear infinite; }
  .done::before { content: "✓"; display: grid; place-content: center; border-color: var(--main); background: var(--main); color: var(--on-go); font: 700 13px/1 system-ui, sans-serif; }
  @keyframes turn { to { transform: rotate(1turn); } }
  @media (prefers-reduced-motion: reduce) { .now::before { animation: none; } }
  small { display: block; }
</style>
