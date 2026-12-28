<script>
  // Everything to fix: what the collision check found, and what only the review found.
  import { rangeTarget, target } from "$web/validateui.mjs";
  import { session } from "../lib/session.svelte.js";
  import { beyond, plainCollision } from "../lib/words.js";
  import Finding from "./Finding.svelte";

  let { rows } = $props();

  let selected = $state(null);
  function go(id, to) {
    selected = id;
    if (to?.line) session.goto(to.line, to.point);
  }
</script>

{#each rows as { group: g, items }, i (g?.id ?? "finding " + i)}
  {#if g}
    <section aria-current={selected === g.id}>
      <h3>{plainCollision(g).title}</h3>
      {#if plainCollision(g).help}<p>{plainCollision(g).help}</p>{/if}
      <p class="dim">{[g.countText, g.depthText].filter(Boolean).join(", ")}</p>
      <div class="row">
        {#if target(g).line}<button type="button" onclick={() => go(g.id, target(g))}>Show me line {target(g).line}</button>{/if}
      </div>
      {#if selected === g.id && g.worst.nc}<code>{g.worst.nc}</code>{/if}
      {#each items as item, n (n)}
        {#if item.line && beyond(item, g)}<button type="button" class="plain" onclick={() => go(g.id, { line: item.line })}>Also seen at {item.lines.replaceAll("L", "line ")}</button>{/if}
      {/each}
      {#if g.lines.length > 1}
        <details>
          <summary>All places</summary>
          <div class="row">
            {#each g.lines.slice(0, 40) as [a, b], n (n)}
              <button type="button" onclick={() => go(g.id, rangeTarget(g, n))}>{a === b ? "Line " + a : "Lines " + a + " to " + b}</button>
            {/each}
            {#if g.lines.length > 40}<small>and {g.lines.length - 40} more</small>{/if}
          </div>
        </details>
      {/if}
    </section>
  {:else}<Finding item={items[0]} />{/if}
{/each}

<style>
  section { margin: 10px 0; padding: 12px 14px; border: 1px solid var(--fault); border-radius: 10px; }
  section[aria-current="true"] { background: var(--ground); }
  h3 { margin: 0; font-size: 17px; }
  p { margin: 4px 0; }
  code { overflow-wrap: anywhere; }
</style>
