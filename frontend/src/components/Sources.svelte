<script>
  let { refs } = $props();
</script>

<div class="refs">
  {#each refs as ref, i (i)}
    <a class={{ owner: ["Owner", "Forum"].includes(ref.kind) }} href={ref.url} target="_blank" rel="noopener noreferrer">{ref.kind} · {ref.label}</a>
  {/each}
</div>

<style>
  .refs { display: flex; flex-wrap: wrap; gap: 6px 14px; padding: 10px 0; border-top: 1px solid var(--line); font-size: 13px; }
  a { color: var(--ok); overflow-wrap: anywhere; }
  .owner { color: var(--warn); }
</style>
