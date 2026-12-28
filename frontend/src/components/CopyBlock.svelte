<script>
  import { copyText } from "../lib/copy.js";

  let { text, label } = $props();
  let state = $state("Copy");

  async function copy() {
    state = (await copyText(text)) ? "Copied" : "Select the text";
    setTimeout(() => (state = "Copy"), 1500);
  }
</script>

<div><pre>{text}</pre><button type="button" aria-label={"Copy " + label} onclick={copy}>{state}</button></div>

<style>
  div { display: flex; gap: 6px; align-items: flex-start; margin: 6px 0; }
  pre { flex: 1; min-width: 0; margin: 0; padding: 10px; border: 1px solid var(--line); background: var(--ground); font: 13px/1.5 ui-monospace, monospace; white-space: pre-wrap; overflow-wrap: anywhere; }
  button { flex: none; }
</style>
