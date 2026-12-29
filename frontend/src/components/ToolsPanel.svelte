<script>
  import { TOOL_LABELS } from "$web/draft.mjs";
  import { formTool } from "$web/tool.mjs";
  import { tick } from "svelte";
  import { api } from "../lib/api.js";
  import { MATERIALS, materialOf, readSize, SHAPES, shapedTool, SIZE_KEYS, SIZES, sizesOf } from "../lib/shapes.js";
  import { draft } from "../lib/draft.svelte.js";
  import CutterDrawing from "./CutterDrawing.svelte";
  import CutterIcon from "./CutterIcon.svelte";
  import Field from "./Field.svelte";
  import MachineTable from "./MachineTable.svelte";
  import { machine } from "../lib/machine.svelte.js";

  let { show } = $props();
  const NAMES = {
    diameter: "Diameter (mm)", flute: "Length of the cutting edge (mm)", shank: "Diameter of the shaft (mm)", length: "Whole length (mm)", teeth: "Number of cutting edges",
    stickout: "Sticks out of the nut (mm)", holder: "Width of the nut (mm)", rpm_limit: "Highest speed (rpm)",
  };
  const KEYS = [...Object.keys(TOOL_LABELS), "length", "teeth"];
  const OWN = ["diameter", "flute", "shank", "length", "teeth"], FITTED = ["stickout", "holder", "rpm_limit"];
  const GROUPS = [
    ["To cut out and hollow", ["straight", "upcut", "downcut", "compression", "face"]],
    ["For round shapes and reliefs", ["ball", "bull", "tapered_ball"]],
    ["For letters and lines", ["vee", "engraving"]],
    ["For edges", ["roundover", "cove", "ogee", "chamfer"]],
    ["For joints, slots and holes", ["dovetail", "tslot", "keyhole", "drill"]],
  ];
  const read = (t) => ({
    name: t.name ?? "",
    shape: t.shape ?? "straight",
    ...Object.fromEntries(SIZE_KEYS.map((k) => [k, String(readSize(t, k) ?? "")])),
    center: t.center_cut == null ? "" : t.center_cut ? "yes" : "no",
    ...Object.fromEntries(KEYS.map((k) => [k, t[k] == null ? "" : String(t[k])])),
  });
  const start = $state.snapshot(draft.state.tools?.[draft.slot] ?? draft.state.tool) ?? draft.choices[0];
  let base = $state.raw(start);
  let form = $state(read(start));
  let message = $state("");
  let error = $state("");
  let adding = $state(""); // "" shows the user's cutters, "shape" all shapes, else the usual sizes of that shape
  let active = $state(""); // the size that is lit in the picture and in the form
  let fields = $state();
  let heading = $state();

  let sizes = $derived(Object.fromEntries(KEYS.map((k) => [k, form[k] === "" ? null : Number(form[k])])));
  let edited = $derived(JSON.stringify(form) !== JSON.stringify(read(base)));
  let special = $derived(Object.fromEntries(SIZE_KEYS.map((k) => [k, form[k] === "" ? null : Number(form[k])])));
  let shaped = $derived(shapedTool(base, form.shape, special));
  let material = $state(materialOf(draft.state.material) || "softwood");
  let answer = $state.raw(null);
  let problem = $state("");
  let library = $state.raw(null);
  api("cutters").then((r) => (library = r), (e) => (error = e.message));

  const usual = (shape) => library?.cutters.filter((c) => c.tool.shape === shape) ?? [];
  const missing = (t) => ["stickout", "holder", "rpm_limit", "center_cut"].filter((k) => t[k] == null).length;
  // Code and meaning of every size of this shape, after ISO 13399.
  let codes = $derived(library?.shapes.find((s) => s.shape === form.shape)?.codes ?? {});
  let terms = $derived(Object.fromEntries((library?.terms ?? []).filter((t) => (codes[t.key] ?? null) === t.code).map((t) => [t.key, t])));
  // Until the sizes make a cutter, a usual one of the same shape shows what to measure.
  let ready = $derived(answer?.shape === form.shape);
  let half = $derived(ready ? answer.outline : usual(form.shape)[0]?.outline);
  let values = $derived({ ...special, ...sizes, ...(ready && { diameter: answer.tool.diameter }) });

  // The server works out the outline and knows the start speeds. It also says which size is missing.
  $effect(() => {
    const tool = formTool({ ...shaped, name: form.name }, sizes), shape = form.shape, body = { tool, material };
    let current = true;
    const timer = setTimeout(() => api("cutters", body).then(
      (r) => current && ((answer = { ...r, shape }), (problem = "")),
      (e) => current && ((answer = null), (problem = e.message)),
    ), 250);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  });

  async function pick(tool) {
    if (edited && !confirm("Drop the unsaved sizes of " + form.name + "?")) return;
    base = tool;
    form = read(tool);
    message = error = adding = active = "";
    await tick();
    heading?.focus();
  }
  function go(key) {
    active = key;
    fields?.querySelector(`[data-size="${key}"]`)?.focus();
  }
  async function save() {
    message = error = "";
    try {
      base = await draft.saveTool(shaped, form.name, form.center, sizes);
      form = read(base);
      message = "Saved, and chosen for the part you are making.";
    } catch (e) {
      error = e.message;
    }
  }
  const plain = (text) => text.replace(/^Unsupported cutter geometry · /, "").replace(/tool\.(\w+)/g, (_, k) => (SIZES[k] ?? NAMES[k] ?? k).replace(/ \(.*/, "").toLowerCase());
</script>

{#snippet size(key, label)}
  <div class={["size", { on: active === key }]} role="presentation" onmouseenter={() => (active = key)}>
    <Field number {label} code={terms[key]?.code} title={terms[key]?.name} data-size={key} onfocus={() => (active = key)} bind:value={form[key]} />
  </div>
{/snippet}

<h2 tabindex="-1">Your cutters</h2>
<div class="tools fields">
  {#if !adding}
    <div class="cards">
      {#each draft.choices as tool, i (i)}
        <button type="button" class="card" aria-pressed={JSON.stringify(tool) === JSON.stringify(base)} onclick={() => pick(tool)}>
          <CutterIcon shape={tool.shape} />
          <span><b>{tool.name}</b><small>Ø{tool.diameter} mm, cuts {tool.flute} mm</small>{#if missing(tool)}<small class="warn">{missing(tool)} to fill in</small>{/if}</span>
        </button>
      {/each}
      <button type="button" class="card add" onclick={() => (adding = "shape")}><i aria-hidden="true">+</i><span><b>Add a cutter</b><small>Choose by what it looks like</small></span></button>
    </div>
  {:else if adding === "shape"}
    <h3>What does it look like?</h3>
    {#each GROUPS as [title, shapes] (title)}
      <h4>{title}</h4>
      <div class="shapes">
        {#each shapes as shape (shape)}
          <button type="button" class="shape" onclick={() => (adding = shape)}><CutterIcon {shape} size={64} /><b>{SHAPES[shape].label}</b><small>{library?.shapes.find((s) => s.shape === shape)?.name ?? ""}</small></button>
        {/each}
      </div>
    {/each}
    <button type="button" onclick={() => (adding = "")}>Back</button>
  {:else}
    <div class="chosen"><CutterIcon shape={adding} size={64} /><h3>{SHAPES[adding].label}</h3></div>
    <p>Choose the size closest to yours. You can change every size in the next step.</p>
    <div class="cards">
      {#each usual(adding) as c (c.id)}
        <button type="button" class="card" onclick={() => pick(c.tool)}><span><b>{c.name}</b><small>cuts {c.tool.flute} mm, shaft {c.tool.shank} mm</small></span></button>
      {/each}
    </div>
    <button type="button" onclick={() => (adding = "shape")}>Back</button>
  {/if}

  {#if !adding}
    <div class="chosen"><CutterIcon shape={form.shape} size={52} /><h3 tabindex="-1" bind:this={heading}>{form.name || "Sizes"}</h3></div>
    <div class="editor">
      <div class="picture">
        {#if half}<CutterDrawing shape={form.shape} {half} {values} {terms} example={!ready} bind:active onpick={go} />{/if}
        <p class="about" aria-live="polite">
          {#if terms[active]}<b>{terms[active].code ?? "No code"}</b> {terms[active].name}. {terms[active].about}
          {:else}Point at a measure to see what it is.{/if}
        </p>
        {#if problem}<p class="warn">{plain(problem)}</p>{/if}
        {#each answer?.tool.notes ?? [] as note, i (i)}<p class="dim">{plain(note)}.</p>{/each}
      </div>

      <div bind:this={fields}>
        <Field label="Name" bind:value={form.name} />
        <label>
          What it looks like
          <select bind:value={form.shape}>
            {#each Object.entries(SHAPES) as [id, { label }] (id)}<option value={id}>{label}</option>{/each}
            {#if !(form.shape in SHAPES)}<option value={form.shape}>{form.shape}</option>{/if}
          </select>
        </label>
        <h4>The cutter itself</h4>
        <div class="grid">
          {#each OWN.slice(0, 2) as key (key)}{@render size(key, key === "flute" && codes.flute === "LU" ? "From the tip to the top of the cutting part (mm)" : NAMES[key])}{/each}
          {#each sizesOf(form.shape) as key (key)}{@render size(key, SIZES[key])}{/each}
          {#each OWN.slice(2) as key (key)}{@render size(key, NAMES[key])}{/each}
        </div>
        <h4>In your router</h4>
        <p class="dim">Measure how far it sticks out each time you fit it. Millroom uses it to see if anything hits the wood.</p>
        <div class="grid">
          {#each FITTED as key (key)}{@render size(key, NAMES[key])}{/each}
          <label>
            Cuts in the centre, so it can go straight down
            <select bind:value={form.center}>
              <option value="">Not known</option><option value="yes">Yes</option><option value="no">No</option>
            </select>
          </label>
        </div>
      </div>
    </div>
    <div class="row">
      <button type="button" onclick={save}>Save this cutter</button>
      <button type="button" disabled={edited} onclick={() => { draft.setTool(base); show("make"); }}>Use it for the part</button>
    </div>
    {#if edited}<p class="dim">Save the new sizes before you use them. Parts you saved earlier keep the cutter they were saved with.</p>{/if}
    {#if message}<p role="status">{message}</p>{/if}

    {#if answer?.speeds}
      <h4>Speeds to start with</h4>
      <label>
        In
        <select bind:value={material}>{#each Object.entries(MATERIALS) as [id, label] (id)}<option value={id}>{label}</option>{/each}</select>
      </label>
      <p>Router {answer.speeds.rpm} rpm, cutting {answer.speeds.feed} mm/min, straight down {answer.speeds.plunge} mm/min{answer.undercut ? "" : `, ${answer.speeds.stepdown} mm deep in each pass`}.</p>
      <p class="dim">{answer.speeds.note}.</p>
    {/if}
    <p class="dim">The letters beside each size are the codes of ISO 13399, the standard that tool makers use in their catalogs. Sizes without letters have no code there that we could confirm.</p>
  {/if}
  {#if error}<p class="warn" role="alert">{error}</p>{/if}
  {#if machine.link3 && !adding}<MachineTable />{/if}
</div>

<style>
  .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 230px), 1fr)); gap: 8px; margin: 12px 0; }
  .card { display: flex; align-items: center; gap: 12px; padding: 10px 12px; text-align: left; overflow-wrap: anywhere; }
  .card span { min-width: 0; }
  .card :is(b, small) { display: block; }
  .card[aria-pressed="true"] { border-color: var(--main); background: var(--tint); }
  .add { border-style: dashed; }
  .add i { width: 28px; font: 300 34px/1 system-ui; text-align: center; color: var(--main); }
  .shapes { display: grid; grid-template-columns: repeat(auto-fill, minmax(132px, 1fr)); gap: 8px; margin-bottom: 14px; }
  .shape { display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 14px 8px 10px; font-size: 14px; }
  .shape small { font-size: 12px; font-weight: 400; }
  .shape:hover, .card:hover { border-color: var(--main); }
  .chosen { display: flex; align-items: center; gap: 14px; margin-top: 18px; }
  .editor { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 330px), 1fr)); gap: 20px; align-items: start; }
  .picture { padding: 10px; border: 1px solid var(--line); border-radius: 9px; }
  .about { min-height: 3em; margin: 6px 0 0; font-size: 15px; }
  .size { border-radius: 9px; }
  .size.on :global(input) { border-color: var(--focus); box-shadow: 0 0 0 1px var(--focus); }
  .size.on :global(abbr) { color: var(--focus); }
  @media (min-width: 900px) { .picture { position: sticky; top: 10px; } }
</style>
