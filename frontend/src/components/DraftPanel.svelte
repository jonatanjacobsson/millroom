<script>
  import CutterIcon from "./CutterIcon.svelte";
  import { fieldsOf, LABELS, MORE_TYPES, TYPES } from "$web/draft.mjs";
  import { api } from "../lib/api.js";
  import { cutterNote, suggestCutter } from "../lib/cutters.js";
  import { draft } from "../lib/draft.svelte.js";
  import { own } from "../lib/own.svelte.js";
  import { lastSetup, stayOpen } from "../lib/remember.js";
  import { session } from "../lib/session.svelte.js";
  import { MATERIALS, materialOf } from "../lib/shapes.js";
  import { ABOUT, boardSize, cutterGaps, DEPTHS, FIELDS, KINDS, LONG, PICKS, PLACE, plainGap, turnsBar, zeroPlace } from "../lib/words.js";
  import BoardSize from "./BoardSize.svelte";
  import Field from "./Field.svelte";
  import MachineFacts from "./MachineFacts.svelte";

  let { show } = $props();
  let message = $state("");
  let busy = $state(false);
  let reach = $state.raw(null);
  let s = $derived(draft.state);
  let parts = $derived(s.program !== "nc");
  let fields = $derived(draft.op.type === "other" ? [] : fieldsOf(draft.op));
  // An existing program names its cutters by number. A part made here has one.
  let slots = $derived((draft.numbers.length ? draft.numbers : [0]).map((n) => {
    const tool = n ? s.tools?.[n] : s.tool;
    return { n, tool, note: n ? cutterNote(s.source, n) : "", unknown: cutterGaps(tool), index: draft.choices.findIndex((t) => JSON.stringify(t) === JSON.stringify(tool)) };
  }));
  let unknown = $derived(slots.flatMap((x) => x.unknown));
  // The board and the cutters of last time are offered, never filled in unseen.
  const last = lastSetup();
  let offer = $derived.by(() => {
    if (!last.stock) return null;
    const stock = s.stock.trim() ? "" : last.stock.join(",");
    const tools = slots.filter((x) => !x.tool).map((x) => ({ n: x.n, tool: x.n ? suggestCutter(x.n, s.source, draft.choices, last.tools) : last.tools?.[1] })).filter((x) => x.tool);
    return stock || tools.length ? { stock, tools } : null;
  });
  function same() {
    const { stock, tools } = offer;
    if (stock) {
      s.stock = stock;
      s.material ||= last.material ?? "";
    }
    for (const { n, tool } of tools) draft.setTool(tool, n);
    typed();
  }
  let outside = $derived.by(() => {
    const box = s.stock.split(",").map(Number);
    if (!reach?.X || !reach?.Y || box.length !== 6 || !box.every(Number.isFinite)) return "";
    return [["X", 0], ["Y", 1]].filter(([a, i]) => reach[a][0] < box[i] || reach[a][1] > box[i + 3]).map(([a, i]) => a + " " + reach[a].join(" to ") + " with a board from " + box[i] + " to " + box[i + 3]).join(", ");
  });
  let gaps = $derived(draft.gaps.map((g) => plainGap(g, LABELS)));

  // How far the program goes helps to see where its zero is. It is shown, never used as the size of the board.
  $effect(() => {
    const source = parts ? "" : s.source;
    reach = null;
    if (!source.trim()) return;
    let current = true;
    const timer = setTimeout(() => api("insight", { source }).then((r) => current && (reach = r.extents_mm), () => {}), 300);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  });
  function typed() {
    message = "";
    draft.changed();
  }
  // The choices of a field for this kind of cut, the usual one first.
  function picks(key) {
    const own = MORE_TYPES[draft.op.type]?.outline;
    if (key === "outline") return own.map((v) => PICKS.outline.find(([id]) => id === v));
    return PICKS[key].filter(([v]) => v !== "on" || draft.op.type === "contour");
  }
  // Start speeds for this cutter and wood. Only empty fields are filled in.
  async function startSpeeds() {
    const material = materialOf(s.material) || "softwood", { speeds } = await api("cutters", { tool: $state.snapshot(s.tool), material });
    const filled = fields.filter((k) => speeds[k] && !String(draft.op.values[k] ?? "").trim());
    for (const k of filled) draft.op.values[k] = String(speeds[k]);
    draft.changed();
    return filled.length ? "Filled in for " + MATERIALS[material].toLowerCase() + ". " + speeds.note + "." : "Nothing was empty. Clear a field to have it filled in.";
  }
  async function run(work) {
    busy = true;
    message = "";
    try {
      message = (await work()) ?? "";
    } catch (e) {
      message = e.message;
    } finally {
      busy = false;
    }
  }
</script>

{#snippet inputs(keys)}
  <div class="grid">
    {#each keys as key (key)}
      {#if PICKS[key]}
        <label>
          {FIELDS[key]}
          <select bind:value={() => draft.op.values[key] ?? picks(key)[0][0], (v) => (draft.op.values[key] = v)}>
            {#each picks(key) as [v, words] (v)}<option value={v}>{words}</option>{/each}
          </select>
        </label>
      {:else if LONG.includes(key)}
        <label class="wide">{FIELDS[key]}<textarea rows={key === "text" ? 2 : 4} spellcheck="false" bind:value={() => draft.op.values[key] ?? "", (v) => (draft.op.values[key] = v)}></textarea></label>
      {:else}<Field number label={(key === "depth" && DEPTHS[draft.op.type]) || FIELDS[key]} bind:value={draft.op.values[key]} />{/if}
    {/each}
  </div>
{/snippet}

<h2 tabindex="-1">{parts ? "What should it look like?" : "Tell Millroom about the board"}</h2>
<p>{parts ? "Describe the board, the cutter and the cuts. You see the result in the next step." : "The file only holds the moves. Millroom needs the board and the cutter to check them."}</p>

{#if s.synthetic}
  <div class="state">
    <b>These are example values</b>They are made up. Put in your own board, cutter and speeds.
    <div class="row"><button type="button" onclick={() => draft.ownValues()}>These are my own values now</button></div>
  </div>
{/if}

{#if offer}
  <div class="state calm">
    <b>The same as last time?</b>
    {#if offer.stock}<p>{boardSize(last.stock)}{last.material ? ", " + last.material : ""}. Zero: {zeroPlace(last.stock)}.</p>{/if}
    {#each offer.tools as { n, tool } (n)}<p>Cutter{n ? " number " + n : ""}: {tool.name}</p>{/each}
    <button type="button" onclick={same}>Yes, use {offer.stock && offer.tools.length ? "these" : "this"}</button>
  </div>
{/if}

<!-- Every input below writes into the draft; the form only notes that something changed. -->
<form onsubmit={(e) => e.preventDefault()}>
  <div class="fields" oninput={typed} onchange={typed}>
    <Field label="Name" placeholder="Shelf bracket" bind:value={s.brief} />
    <h3>The board</h3>
    <Field label="Wood or other material" placeholder="Pine" bind:value={s.material} />
    {#if reach?.X && reach?.Y && reach?.Z}
      <p class="state calm"><b>The program moves</b>X {reach.X.join(" to ")}, Y {reach.Y.join(" to ")} and Z {reach.Z.join(" to ")} mm from its zero. Zero is set in your CAM program.</p>
    {/if}
    <BoardSize bind:value={s.stock} fromFile={!parts} turns={!parts && turnsBar(s.source)} />
    {#if outside}<p class="warn">The program goes outside the board: {outside}. That is right only if the cutter should pass beside it. Check the size and where zero is.</p>{/if}
  </div>

  <h3>{slots.length > 1 ? "The cutters" : "The cutter"}</h3>
  {#if slots.length > 1}<p>The program uses {slots.length} cutters. Say which cutter each number is.</p>{/if}
  {#each slots as { n, tool, note, unknown, index } (n)}
    <div class="fields">
      <label>
        {n ? "Cutter number " + n : "Cutter"}
        <select value={String(index)} onchange={(e) => draft.setTool(draft.choices[+e.currentTarget.value], n)}>
          <option value="-1">Choose</option>
          {#each draft.choices as tool, i (i)}<option value={String(i)}>{tool.name}, {tool.diameter} mm</option>{/each}
        </select>
      </label>
    </div>
    {#if tool}<p class="cutter"><CutterIcon shape={tool.shape} size={52} /><span>{tool.name}<small>Ø{tool.diameter} mm, cuts {tool.flute} mm</small></span></p>{/if}
    {#if note}<p class="dim">The file says: {note}</p>{/if}
    {#if unknown.length}<p class="warn">Not known for this cutter: {unknown.join(", ")}. Add it before you go on.</p>{/if}
    <button type="button" onclick={() => { draft.slot = n; show("tools"); }}>{unknown.length ? "Add the sizes" : "Sizes and new cutters"}</button>
  {/each}

  {#if parts}
    <h3>The cuts</h3>
    {#if s.ops.length > 1}
      <p class="dim">They are cut in this order, with the same cutter.</p>
      <ol>
        {#each s.ops as op, i (i)}
          <li>
            <button type="button" class="cut" aria-pressed={i === s.active} onclick={() => (s.active = i)}>{i + 1}. {op.name || KINDS[op.type]}</button>
            <button type="button" aria-label={"Cut " + (i + 1) + " earlier"} disabled={!i} onclick={() => draft.move(i, -1)}>↑</button>
            <button type="button" aria-label={"Cut " + (i + 1) + " later"} disabled={i === s.ops.length - 1} onclick={() => draft.move(i, 1)}>↓</button>
            <button type="button" aria-label={"Remove cut " + (i + 1)} onclick={() => draft.remove(i)}>✕</button>
          </li>
        {/each}
      </ol>
    {/if}
    <div class="fields" oninput={typed} onchange={typed}>
      <label>
        Kind of cut
        <select value={draft.op.type} onchange={(e) => draft.setMode(e.currentTarget.value)}>
          {#each [...Object.keys(TYPES), ...Object.keys(MORE_TYPES)] as id (id)}<option value={id}>{KINDS[id]}</option>{/each}
          {#if draft.op.type === "other"}<option value="other">{KINDS.other}</option>{/if}
        </select>
      </label>
      {#if ABOUT[draft.op.type]}<p class="dim">{ABOUT[draft.op.type]}</p>{/if}
      {@render inputs(fields.filter((k) => PLACE.includes(k)))}
      {#if fields.length}<h4>How it is cut</h4>
        <button type="button" disabled={busy || !s.tool} onclick={() => run(startSpeeds)}>Fill in speeds to start with</button>
        {@render inputs(fields.filter((k) => !PLACE.includes(k)))}{/if}
      {#if s.ops.length > 1}<Field label="Name of this cut (optional)" maxlength="80" bind:value={draft.op.name} />{/if}
    </div>
    <button type="button" disabled={s.program === "lua"} onclick={() => draft.add()}>Add another cut</button>
  {/if}

  <details open={!!s.allowance}>
    <summary>Cutting through the board</summary>
    <div class="fields" oninput={typed} onchange={typed}>
      <Field number min="0" label="How far below the board may the cutter go? (mm)" bind:value={s.allowance} />
      <p class="dim">Only with a board under it that may be cut. Leave it empty to be warned if a cut goes through.</p>
    </div>
  </details>
  <details open={!!s.seriesNumber}>
    <summary>Several programs on the same board</summary>
    <div class="fields" oninput={typed} onchange={typed}>
      <div class="grid">
        <Field number min="1" max="999" label="Board number (empty = next)" bind:value={s.seriesNumber} />
        <Field number min="1" max="99" label="Which program in order" bind:value={s.seriesStep} />
        <Field maxlength="40" label="Name" bind:value={s.seriesName} />
        <label>
          Before this program the board is
          <select bind:value={s.turned}>
            <option value="">Left as it is</option>
            <option value="x">Turned over, front edge to the back</option>
            <option value="y">Turned over, left edge to the right</option>
          </select>
        </label>
      </div>
    </div>
    <p class="dim">Earlier programs count as already cut out of the board.</p>
    <button type="button" disabled={busy} onclick={() => run(async () => {
      const file = await draft.saveInSeries();
      return file && "Saved as " + file;
    })}>Save as part of the board</button>
  </details>
  <details {@attach stayOpen("settings")}>
    <summary>More settings</summary>
    <div class="fields" oninput={typed} onchange={typed}>
      <label>Clamps and screws to check against (optional)<textarea rows="3" placeholder="60,0,0,75,15,12" bind:value={s.fixtures}></textarea></label>
      <p class="dim">One per line: left, front, bottom, right, back and top, measured from zero in mm. You can leave this out and place the clamps at the machine, when you have seen the path.</p>
      <Field number min="1" max="299" label={"Height of the plate that holds the router, above the table (mm, empty = " + (own.plateHeight ? own.plateHeight + ", as in Your machine" : "not known, so not checked") + ")"} bind:value={s.plateHeight} />
      {#if parts}
        <label class="tick"><input type="checkbox" checked={s.program === "lua"} disabled={s.ops.length > 1 || draft.op.type !== "rect"} onchange={(e) => draft.setMode(e.currentTarget.checked ? "lua" : "rect")} /> Make the program with Lua (one groove only)</label>
        <button type="button" onclick={() => draft.setMode("nc")}>Write the G-code yourself</button>
      {:else}
        <label>G-code<textarea class="nc" rows="10" spellcheck="false" bind:value={s.source}></textarea></label>
        <button type="button" onclick={() => draft.setMode("rect")}>Describe the cuts instead</button>
      {/if}
      {#if session.result && !(session.key === "draft" && !parts)}
        <button type="button" onclick={() => draft.setSource(session.result.source, s.brief || session.title)}>Edit the G-code of the open program</button>
      {/if}
    </div>
    <MachineFacts />
  </details>

  <div class="end">
    {#if message}<p role="status">{message}</p>{/if}
    {#if !draft.stored}<p class="warn">This part is too large to keep in the browser. A reload loses it.</p>{/if}
    {#if gaps.length}<p>Still needed: {gaps.join(", ")}.</p>{/if}
    <div class="row">
      <button type="button" class="go" disabled={!!gaps.length || !!unknown.length} onclick={() => session.go("draft")}>Show me the cut</button>
      <button type="button" disabled={busy || !!gaps.length || !!unknown.length} onclick={() => run(async () => "Saved as part number " + (await draft.saveJob()))}>Save</button>
      <button type="button" onclick={() => show(session.bare ? "look" : "open")}>Back</button>
    </div>
  </div>
</form>

<style>
  .cutter { display: flex; align-items: center; gap: 12px; }
  .cutter small { display: block; }
  ol { margin: 0 0 10px; padding: 0; list-style: none; }
  li { display: flex; gap: 6px; margin-bottom: 6px; }
  .cut { flex: 1; min-width: 0; text-align: left; overflow-wrap: anywhere; }
  .wide { grid-column: 1 / -1; }
  .fields .tick { display: flex; align-items: center; gap: 9px; }
  .tick input { width: 20px; height: 20px; }
  .nc { font: 14px/1.5 ui-monospace, monospace; white-space: pre; }
  .end { position: sticky; z-index: 5; bottom: 0; margin: 18px -28px -28px; padding: 4px 28px; border-top: 1px solid var(--line); border-radius: 0 0 16px 16px; background: var(--bg); }
  .end p { margin: 8px 0 0; }
  @media (max-width: 900px) { .end { margin: 18px -16px -18px; padding: 4px 16px; border-radius: 0; } }
</style>
