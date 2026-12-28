<script>
  // One thing from the review, in plain words, with the way to its place in the program.
  import { session } from "../lib/session.svelte.js";

  let { item } = $props();
  let shown = $state(false);
  let nc = $derived(item.line ? session.lines[item.line - 1]?.trim() : "");
  function go() {
    shown = true;
    session.goto(item.line);
  }
</script>

<section>
  <h3>{item.title}</h3>
  {#if item.help}<p>{item.help}</p>{/if}
  {#if item.line}
    <button type="button" onclick={go}>Show me line {item.line}</button>
    {#if item.count > 1}<p class="dim">{item.count} places: {item.lines.replaceAll("L", "line ")}</p>{/if}
    {#if shown && nc}<code>{nc}</code>{/if}
  {/if}
</section>

<style>
  section { margin: 10px 0; padding: 12px 14px; border: 1px solid var(--fault); border-radius: 10px; }
  h3 { margin: 0; font-size: 17px; }
  p { margin: 4px 0 10px; }
  code { display: block; margin-top: 8px; overflow-wrap: anywhere; }
</style>
