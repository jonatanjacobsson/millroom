<script>
  import { api } from "../lib/api.js";

  let facts = $state.raw(null);
  let problem = $state("");
  async function load(e) {
    if (!e.currentTarget.open || facts) return;
    try {
      const [measured, profile] = await Promise.all([api("measured"), api("profile")]);
      facts = { measured, profile: Object.entries(profile) };
      problem = "";
    } catch (error) {
      problem = error.message;
    }
  }
</script>

<details ontoggle={load}>
  <summary>What this machine can do</summary>
  {#if problem}<p class="warn">{problem}</p>{/if}
  {#if facts}
    {#each facts.measured.groups as group, i (i)}
      <h4>{group.title}</h4>
      <p class="dim">{group.source}{i ? "" : " · " + facts.measured.updated}</p>
      <dl>{#each group.items as [state, name, text], k (k)}<dt data-state={state}>{name}</dt><dd>{text}</dd>{/each}</dl>
    {/each}
    <h4>Recorded profile used by the checks</h4>
    <dl>
      {#each facts.profile as [name, value] (name)}
        <dt>{name.replaceAll("_", " ")}</dt><dd>{Array.isArray(value) ? value.join(" × ") : String(value ?? "Unverified")}</dd>
      {/each}
    </dl>
  {/if}
</details>

<style>
  dl { margin: 0; font-size: 13px; }
  dt { margin-top: 6px; color: var(--dim); }
  dd { margin: 0; overflow-wrap: anywhere; }
</style>
