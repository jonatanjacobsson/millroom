<script>
  import { demo } from "$web/demo.mjs";
  import { loadEvidence } from "$web/evidence.mjs";
  import { api } from "../lib/api.js";
  import { checklist } from "../lib/checklist.js";
  import { stayOpen } from "../lib/remember.js";
  import { session } from "../lib/session.svelte.js";
  import { validation } from "../lib/validation.svelte.js";
  import { verdict } from "../lib/words.js";
  import CheckItem from "./CheckItem.svelte";
  import Sources from "./Sources.svelte";

  let { show } = $props();
  const REST = { identity: "The setup it was checked with", program: "The program", blockers: "What the check says" };
  const isExample = (job) => ["brief", "stock", "rectangle"].every((key) => JSON.stringify(job[key]) === JSON.stringify(demo[key]));
  let book = $state.raw(null);
  let values = $state.raw({});
  let problem = $state("");
  let ticks = $state({});

  let list = $derived(book && session.result ? checklist(book.sections, { job: session.result.job, cutters: session.changes }) : { phases: [], rest: [] });
  // Every cutter is counted in the review here; the server's sheet knows one. The stricter word is shown.
  let says = $derived(book && session.report ? verdict(session.report.status, session.found, validation.shown) : {});
  let status = $derived(book?.status === "MANUAL REVIEW" && session.report?.status === "MANUAL REVIEW" ? "MANUAL REVIEW" : "BLOCKED");

  // A sheet belongs to one review. Another program or a new review never keeps the old one on screen.
  $effect(() => {
    const result = session.result;
    let current = true;
    book = null;
    problem = "";
    ticks = {};
    if (result && !result.bare)
      Promise.all([api("playbook", result.archive != null ? { archive: result.archive } : result.job), loadEvidence("f8")]).then(
        ([made, saved]) => {
          if (!current) return;
          values = saved;
          const digest = made.sha256 || "Missing";
          book = {
            ...made,
            example: result.job.series?.number === 0 || (result.archive == null && isExample(result.job)),
            sections: (made.sections ?? []).map((s) => ({ ...s, checks: s.checks?.map((c, i) => ({ ...c, id: [digest, s.id, i, c.action].join(" · ") })) })),
          };
        },
        (e) => current && (problem = "The checklist could not be made: " + e.message),
      );
    return () => (current = false);
  });
</script>

<h2>Checklist for this program</h2>
{#if session.bare}
  <p>The list is made from the board, the cutter and the program. Millroom does not know the board and the cutter yet.</p>
  <button type="button" class="go" onclick={() => show("make")}>Give the board and the cutter</button>
{:else if book}
  {#if book.example}<p class="example" role="note">This is the built-in example, not your part.</p>{/if}
  <p>{session.title}</p>
  <div class="state">
    <b>{status}</b>
    <p>This list helps you at the machine. It is not an approval to cut: you decide.</p>
    {#if says.fix}<p>{says.title} in the program first.</p><button type="button" onclick={() => show("check")}>Show what to fix</button>{/if}
    {#if session.found.machine.length}<p>{session.found.machine.length} {session.found.machine.length === 1 ? "thing is" : "things are"} not known about your machine. They are listed under Details.</p>{/if}
  </div>
  {#each list.phases as phase (phase.id)}
    <details class="card" open={phase.id !== "changed"}>
      <summary>{phase.title} <span>{phase.checks.filter((c) => ticks[c.id]).length} of {phase.checks.length}</span></summary>
      {#each phase.checks as c (c.id)}
        <CheckItem page="f8" id={c.id} action={c.title} help={c.help} detail={c.action + ". " + c.detail} {values} bind:checked={() => !!ticks[c.id], (v) => (ticks[c.id] = v)} />
      {/each}
    </details>
  {/each}
  <details class="card" {@attach stayOpen("checklist")}>
    <summary>Details</summary>
    <p>The exact words and values of the check. What is marked Missing has not been filled in.</p>
    <ul>{#each session.found.machine as item (item.title)}<li>Not known: {item.title}</li>{/each}</ul>
    {#each list.rest as section (section.id)}
      <h3>{REST[section.id] ?? section.title}</h3>
      {#if section.facts}
        <dl>{#each section.facts as fact, i (i)}<div class={{ missing: fact.missing || fact.incomplete }}><dt>{fact.label}</dt><dd>{fact.missing ? "Missing" : fact.value}</dd></div>{/each}</dl>
      {/if}
      {#each section.checks ?? [] as c (c.id)}
        <CheckItem page="f8" id={c.id} action={c.action} detail={c.detail} {values} bind:checked={() => !!ticks[c.id], (v) => (ticks[c.id] = v)} />
      {/each}
    {/each}
    <p class="dim">{book.disclaimer}</p>
    <p class="dim">SHA-256 {book.sha256 || "Missing"}</p>
    {#if book.sources?.length}<Sources refs={book.sources} />{/if}
  </details>
{:else if problem}<p class="warn" role="alert">{problem}</p>
{:else if session.busy || session.result}<p role="status">{session.busy || "Making the checklist"}…</p>
{:else}<p>{session.error ? session.error + " " : ""}Open a program first. The list is made for that program.</p>{/if}

<style>
  h2 { margin: 8px 0; overflow-wrap: anywhere; }
  p { overflow-wrap: anywhere; line-height: 1.45; }
  .example { padding: 8px 10px; border: 1px solid var(--warn); }
  .card { margin: 8px 0; padding: 4px 12px; border: 1px solid var(--line); }
  .card > summary { font-size: 17px; }
  .card > summary span { color: var(--dim); font-size: 14px; }
  dl { margin: 0; }
  dl div { display: grid; grid-template-columns: minmax(110px, 1fr) 2fr; gap: 12px; padding: 6px 0; border-top: 1px solid var(--line); }
  dt { color: var(--dim); }
  dd { margin: 0; overflow-wrap: anywhere; }
  .missing dd { color: var(--warn); }
</style>
