<script>
  import { loadEvidence } from "$web/evidence.mjs";
  import { mountSteps } from "$web/steps.mjs";
  import { parseGuide } from "../lib/guide.js";
  import { FLOWS, nav } from "../lib/nav.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import { readBoard, zeroPlace } from "../lib/words.js";
  import CheckItem from "./CheckItem.svelte";
  import Identity from "./Identity.svelte";
  import Sources from "./Sources.svelte";
  import "../steps.css";

  let { show } = $props();
  const IDENTITY = "Controller identity on the phone";
  let guide = $state.raw(null);
  let values = $state.raw({});
  let problem = $state("");
  let ticks = $state({});
  let query = $state("");
  let group = $state("");
  let words = $derived(query.trim().toLowerCase().split(/\s+/).filter(Boolean));
  let groups = $derived([...new Set(guide?.cards.map((c) => c.group))]);
  let cards = $derived((guide?.cards ?? []).map((card, i) => {
    const checks = card.rows.filter((r) => r.action);
    const match = (!group || group === card.group) && words.every((w) => card.words.includes(w));
    return { ...card, match, open: match && !!(words.length || group || !i || card.title === IDENTITY), total: checks.length, done: checks.filter((c) => ticks[c.id]).length };
  }));

  async function load() {
    const get = async (path) => {
      const response = await fetch(path);
      if (!response.ok) throw Error(path + " unavailable");
      return response;
    };
    try {
      const [text, sources, saved] = await Promise.all([get("/guide.md").then((r) => r.text()), get("/sources.json").then((r) => r.json()), loadEvidence("f7")]);
      values = saved;
      guide = parseGuide(text, sources);
    } catch (e) {
      problem = "Checklists unavailable · " + e.message;
    }
  }
  load();
  let steps = $state.raw(null);
  const mount = (root) => {
    mountSteps(root).then((made) => (steps = made)).catch((e) => (problem = "Step guide unavailable · " + e.message));
  };
  // Another screen, or the address, asked for a task. In the general guide the place is kept.
  let shown = "";
  $effect(() => {
    if (!steps) return;
    if (nav.page !== "guide") {
      if (shown) shown = "left";
      return;
    }
    // The program may be read after the guide is up. Then its zero counts from there on.
    const stock = session.result?.archive == null ? session.result?.job.stock : null, zero = "." + (stock?.join() ?? "");
    const wanted = nav.flow && nav.flow + "." + nav.task + zero;
    if (wanted === shown) return;
    shown = wanted;
    if (!wanted) return steps.home();
    const { tasks, back, end } = FLOWS[nav.flow], to = ([screen, ...text]) => ({ text, go: () => show(screen) });
    steps.open(nav.task, { tasks, place: zeroPlace(stock), low: !!stock && readBoard(stock.join()).top === "table", back: to(back), end: to(end), moved: (task) => {
      shown = nav.flow + "." + task + zero;
      nav.moved(task);
    } });
  });
</script>

{#if session.report && !nav.flow}<p><a href={nav.href("")}>Back to {session.title}</a></p>{/if}
<div id="steps" {@attach mount}></div>
{#if problem}<p class="warn" role="alert">{problem}</p>{/if}
<details class="all" hidden={!!nav.flow}>
  <summary>All detailed checks and sources</summary>
  {#if guide}
    <p>{guide.intro}</p>
    <p class="dim">Ticks last until reset or reload. Your notes are saved in this browser and on the workshop host. Green links are manufacturer references, amber links are community reports. Nothing here clears a machine blocker or authorizes machining. The texts use the old page names: Millroom F1 is the machine profile, F2 the program, F6 is Send and Follow and F7 this guide.</p>
    <div class="find">
      <input type="search" placeholder="Search for G54, tram, probe, M06…" aria-label="Search guide" bind:value={query} />
      <select aria-label="Topic" bind:value={group}><option value="">All topics</option>{#each groups as name (name)}<option value={name}>{name}</option>{/each}</select>
      <button type="button" onclick={() => { ticks = {}; query = group = ""; }}>New run · reset checks</button>
    </div>
    <p role="status">{cards.filter((c) => c.match).length} of {cards.length} checklists</p>
    {#each cards as card (card.title)}
      <details class="card" hidden={!card.match} open={card.open}>
        <summary>{card.title} <span>{card.done} / {card.total}</span></summary>
        <small>{card.group}</small>
        {#each card.rows as row, i (i)}
          {#if row.action}<CheckItem page="f7" id={row.id} action={row.action} detail={row.detail} {values} bind:checked={() => !!ticks[row.id], (v) => (ticks[row.id] = v)} />
          {:else}<p>{row.text}</p>{/if}
        {/each}
        {#if card.title === IDENTITY}<Identity />{/if}
        <Sources refs={card.links} />
      </details>
    {/each}
  {:else if !problem}<p>Loading…</p>{/if}
</details>

<style>
  .find { display: flex; flex-wrap: wrap; gap: 6px; }
  .find input { flex: 1 1 220px; width: auto; }
  .card { margin: 8px 0; padding: 4px 12px; border: 1px solid var(--line); }
  .card > summary { font-size: 17px; }
  .card > summary span { color: var(--dim); font-size: 14px; }
  p { overflow-wrap: anywhere; line-height: 1.45; }
</style>
