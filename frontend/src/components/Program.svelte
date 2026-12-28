<script>
  import { session } from "../lib/session.svelte.js";

  const ROW = 24;
  let box = $state(null);
  let top = $state(0);
  let height = $state(0);
  // Only the rows in sight exist: programs have up to half a million lines.
  let first = $derived(Math.max(0, Math.floor(top / ROW) - 10));
  let rows = $derived(session.lines.slice(first, first + Math.ceil(height / ROW) + 20).map((text, i) => ({ n: first + i + 1, text })));

  $effect(() => {
    if (box && height && session.line) box.scrollTop = Math.max(0, (session.line - 0.5) * ROW - box.clientHeight / 2);
  });
</script>

<p class="dim">Press a line to see it in the picture.</p>
<div class="code" role="region" aria-label="Program" bind:this={box} bind:clientHeight={height} onscroll={(e) => (top = e.currentTarget.scrollTop)}>
  <div class="all" style:height={session.lines.length * ROW + "px"}>
    {#each rows as { n, text } (n)}
      <button type="button" class={{ current: n === session.line }} style:top={(n - 1) * ROW + "px"} onclick={() => session.goto(n, null, true)}>
        <span>{n}</span>{text}
      </button>
    {/each}
  </div>
</div>

<style>
  .code { height: min(420px, 50dvh); overflow: auto; border: 1px solid var(--line); font: 13px/24px ui-monospace, monospace; }
  .all { position: relative; }
  .all button { position: absolute; left: 0; min-width: 100%; height: 24px; min-height: 0; padding: 0 8px 0 0; border: 0; border-radius: 0; background: none; font: inherit; text-align: left; white-space: pre; }
  .all button:hover { background: var(--ground); }
  .all button.current { background: var(--tint); }
  span { display: inline-block; width: 64px; padding-right: 12px; text-align: right; color: var(--dim); }
</style>
