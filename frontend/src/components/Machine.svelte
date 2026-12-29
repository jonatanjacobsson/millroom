<script>
  // Whose machine the checks reckon with. Every answer may be left out: what is not stated is not checked, and the
  // review says so. The server keeps the answers in my-machine.json.
  import { api } from "../lib/api.js";
  import { own } from "../lib/own.svelte.js";
  import { AREAS, MODELS } from "../lib/own.js";
  import Field from "./Field.svelte";

  let { show } = $props();
  const s = own.setup ?? {};
  let first = $derived(own.installed && !own.setup);
  let model = $state(!s.model ? "" : MODELS.includes(s.model) ? s.model : "other");
  let name = $state(s.model && !MODELS.includes(s.model) ? s.model : "");
  let x = $state(s.area_mm ? String(s.area_mm[0]) : ""), y = $state(s.area_mm ? String(s.area_mm[1]) : "");
  let router = $state(s.router ?? ""), diameter = $state(s.router_diameter_mm ? String(s.router_diameter_mm) : "");
  let controller = $state(s.controller ?? "");
  let busy = $state(false), problem = $state("");

  function picked() {
    const area = AREAS[model];
    x = area ? String(area[0]) : "";
    y = area ? String(area[1]) : "";
  }
  async function store(answers) {
    busy = true;
    problem = "";
    try {
      await api("machine", answers);
      // The 3D view reads the sizes when the page opens.
      if (first) history.replaceState(null, "", location.pathname);
      location.reload();
    } catch (error) {
      problem = "Not saved: " + error.message;
      busy = false;
    }
  }
  function save(e) {
    e.preventDefault();
    if (!x !== !y) return (problem = "Give both sizes of the working area, or leave both empty.");
    store({
      model: (model === "other" ? name.trim() || "Another machine" : model) || null, area_mm: x ? [Number(x), Number(y)] : null,
      router: router || null, router_diameter_mm: router === "other" ? Number(diameter) : null, controller: controller || null,
    });
  }
</script>

<h2 tabindex="-1">{first ? "Welcome. Which machine do you have?" : "Your machine"}</h2>
<p>Millroom uses this to check your programs. Leave out what you do not know: it is then not checked, and the check says so.</p>
{#if own.installed === false && !own.setup}
  <p class="state calm"><b>This copy uses the workshop it was made in</b>Its measured sizes are in the project folder. If you save here, your answers are used instead.</p>
{/if}
<form class="fields" onsubmit={save}>
  <label>
    Machine
    <select bind:value={model} onchange={picked}>
      <option value="">I do not want to say</option>
      {#each MODELS as m (m)}<option>{m}</option>{/each}
      <option value="other">Another machine</option>
    </select>
  </label>
  {#if model === "other"}<Field label="What is it called?" maxlength="80" bind:value={name} />{/if}
  {#if model}
    <div class="grid">
      <Field number min="50" max="10000" label="Working area, left to right (mm)" bind:value={x} />
      <Field number min="50" max="10000" label="Working area, front to back (mm)" bind:value={y} />
    </div>
    {#if AREAS[model]}<p class="dim">Worked out from the size in inches. Change it if your machine reaches less.</p>{/if}
  {/if}
  <label>
    Router or spindle
    <select bind:value={router}>
      <option value="">I do not know</option>
      <option value="makita">Makita RT0700 or RT0701 (65 mm)</option>
      <option value="other">Another one</option>
    </select>
  </label>
  {#if router === "other"}
    <Field number required min="20" max="200" label="How wide is its body? (mm)" bind:value={diameter} />
    <p class="dim">Often 65, 71 or 80. It is taken to be this wide all the way down to the collet, so it may warn a little early.</p>
  {/if}
  <label>
    Controller
    <select bind:value={controller}>
      <option value="">I do not know</option>
      <option value="masso5">MASSO G3, software 5</option>
      <option value="masso6">MASSO G3, software 6</option>
      <option value="other">Something else</option>
    </select>
  </label>
  {#if controller === "other"}
    <p class="dim">You can open, look at and check programs. Sending and following work only with MASSO, and the check knows the codes of MASSO.</p>
  {/if}
  <p class="dim">The 3D picture always shows an Onefinity Elite Journeyman with a Makita, whatever you choose here.</p>
  {#if problem}<p class="warn" role="alert">{problem}</p>{/if}
  <div class="row">
    <button class="go" disabled={busy}>Save</button>
    {#if first}<button type="button" disabled={busy} onclick={() => store({})}>Skip this</button>
    {:else}<button type="button" onclick={() => show("open")}>Back</button>{/if}
    {#if own.installed === false && own.setup}
      <button type="button" disabled={busy} onclick={() => store({ forget: true })}>Use the workshop's sizes again</button>
    {/if}
  </div>
</form>
