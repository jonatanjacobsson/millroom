<script>
  import { recorded, saveEvidence } from "$web/evidence.mjs";

  // values: the recorded values of the page ("f7" guide, "f8" playbook). A tick lasts until reload.
  let { page, id, action, help = "", detail = "", values, checked = $bindable(false) } = $props();
</script>

<div class="item">
  <label class="tick"><input type="checkbox" bind:checked /><strong>{action}</strong></label>
  {#if help}<p class="help">{help}</p>{/if}
  <label>Your note
    <input type="text" autocomplete="off" spellcheck="false" placeholder="What you saw or measured" aria-label={"Your note for " + action}
      value={recorded(values, id)} oninput={(e) => saveEvidence(page, id, e.currentTarget.value, values)} />
  </label>
  {#if detail}<details><summary>Details</summary><p>{detail}</p></details>{/if}
</div>

<style>
  .item { padding: 10px 0; border-top: 1px solid var(--line); }
  label { display: block; font-size: 13px; color: var(--dim); }
  .tick { display: flex; gap: 10px; align-items: flex-start; margin-bottom: 6px; font-size: 16px; color: inherit; cursor: pointer; }
  .tick input { flex: none; width: 22px; height: 22px; margin: 0; }
  strong { overflow-wrap: anywhere; }
  .help { margin: 0 0 8px 32px; }
  p { margin: 0; overflow-wrap: anywhere; }
</style>
