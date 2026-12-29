<script>
  // The machine's own list of cutters: change it here, see what changes, say yes, and only then is it written.
  import { TABLE_FIELDS, tableText, tableWishes } from "../lib/cutters.js";
  import { machine } from "../lib/machine.svelte.js";
  import Field from "./Field.svelte";

  let rows = $state.raw(null);
  let edits = $state({}); // number -> the texts of its fields
  let open = $state(0);
  let another = $state("");
  let plan = $state.raw(null);
  let working = $state("");
  let message = $state("");
  let problem = $state("");
  let wishes = $derived(rows ? tableWishes(rows, edits) : []);
  let free = $derived(machine.connected && !machine.running && !machine.busy && !working);
  const cutters = $derived(rows?.filter((r) => !r.read_only) ?? []);
  const about = (r) => [r.name || "no name", r.diameter > 0 && r.diameter + " mm", r.in_spindle && "in the spindle"].filter(Boolean).join(" · ");
  const value = (v) => (v === true ? "yes" : v === false ? "no" : v == null || v === "" ? "nothing" : String(v));

  async function run(what, work) {
    message = problem = "";
    working = what;
    try {
      await work();
    } catch (e) {
      problem = e.message;
    } finally {
      working = "";
    }
  }
  const read = () => run("read", async () => {
    rows = await machine.tools();
    plan = null;
  });
  function edit(n) {
    const row = rows.find((r) => r.index === n);
    edits[n] ??= Object.fromEntries(Object.keys(TABLE_FIELDS).map((key) => [key, tableText(row, key)]));
    open = n;
  }
  function add() {
    const n = Number(another);
    if (!Number.isInteger(n) || n < 1 || n > 100) return (problem = "The number is 1 to 100.");
    problem = another = "";
    edit(n);
  }
  const look = () => run("plan", async () => (plan = await machine.planTools($state.snapshot(wishes))));
  const write = () => run("write", async () => {
    const asked = plan.plan;
    plan = null; // it can be used once
    const done = await machine.writeTools(asked);
    edits = {};
    open = 0;
    rows = await machine.tools();
    message = done.verified ? "Written, and read back from the machine." : "";
    problem = done.problem ?? "";
  });
  function drop() {
    edits = {};
    open = 0;
    plan = null;
  }
</script>

<section>
  <h3>The list in the machine</h3>
  <p class="dim">The machine has a list of its own, with a number for each cutter. The programs use those numbers.</p>
  {#if plan}
    <h4>This will change</h4>
    <ul>
      {#each plan.changes as c (c.index + c.field)}
        <li class={{ warn: c.measured }}><b>Number {c.index} · {c.label}</b><span>{value(c.from)} → {value(c.to)}</span></li>
      {:else}<li>Nothing: the machine already has this.</li>{/each}
    </ul>
    {#each plan.warnings as w (w)}<p class="warn">{w}.</p>{/each}
    <div class="row">
      {#if plan.plan}<button type="button" disabled={!free} onclick={write}>Yes, write this to the machine</button>{/if}
      <button type="button" disabled={!!working} onclick={() => (plan = null)}>Back</button>
    </div>
  {:else if rows}
    <ul>
      {#each cutters as r (r.index)}
        <li>
          <button type="button" class="line" aria-expanded={open === r.index} onclick={() => (open === r.index ? (open = 0) : edit(r.index))}><b>{r.index}</b> {about(r)}</button>
          {#if open === r.index}{@render form(r.index)}{/if}
        </li>
      {/each}
      {#each Object.keys(edits).map(Number).filter((n) => !cutters.some((r) => r.index === n)) as n (n)}
        <li><b>{n}</b> new{@render form(n)}</li>
      {/each}
    </ul>
    <div class="row new">
      <Field label="Another number" number bind:value={another} />
      <button type="button" disabled={!another} onclick={add}>Add</button>
    </div>
    <p class="dim">Lengths and offsets are measured at the machine, and are not changed here.</p>
    <div class="row">
      <button type="button" disabled={!free || !wishes.length} onclick={look}>{working === "plan" ? "Looking…" : "See what will change"}</button>
      {#if wishes.length}<button type="button" disabled={!!working} onclick={drop}>Undo my changes</button>{/if}
      <button type="button" disabled={!free} onclick={read}>Read the list again</button>
    </div>
  {:else}
    <button type="button" disabled={!free} onclick={read}>{working === "read" ? "Reading…" : "Show the list"}</button>
  {/if}
  {#if working === "write"}<p role="status">Writing to the machine, and reading it back…</p>{/if}
  {#if !machine.connected}<p class="dim">The machine is not connected.</p>{:else if machine.running}<p class="dim">Wait until the program is done.</p>{/if}
  {#if message}<p role="status">{message}</p>{/if}
  {#if problem}<p class="warn" role="alert">{problem}</p>{/if}
</section>

{#snippet form(n)}
  <div class="grid">
    {#each Object.entries(TABLE_FIELDS) as [key, label] (key)}<Field {label} number={["diameter", "flutes"].includes(key)} bind:value={edits[n][key]} />{/each}
  </div>
{/snippet}

<style>
  section { margin-top: 28px; padding-top: 14px; border-top: 1px solid var(--line); }
  ul { padding: 0; list-style: none; }
  li { margin-bottom: 8px; overflow-wrap: anywhere; }
  li span { display: block; }
  .line { width: 100%; text-align: left; font-weight: 400; }
  .grid { margin: 8px 0 14px; }
  .new { align-items: end; }
</style>
