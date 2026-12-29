<script>
  import { fresh, TASKS } from "$web/steps.mjs";
  import { nav } from "../lib/nav.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import { cutterName, zeroPlace } from "../lib/words.js";
  import { machine } from "../lib/machine.svelte.js";
  import { measures } from "../lib/measures.svelte.js";
  import MachineCutters from "./MachineCutters.svelte";

  let { show } = $props();
  // The ticks of the guide (web/steps.mjs), which keeps them in this browser.
  const read = () => {
    try {
      return fresh(JSON.parse(localStorage.getItem("millroom.steps") || "{}"), TASKS, Date.now());
    } catch {
      return {};
    }
  };
  let saved = $derived((nav.page, read())); // again after a visit to the guide
  let job = $derived(session.result && session.result.archive == null ? session.result.job : null);
  let cutters = $derived(job ? session.cutters : []);
  const fitted = (c) => cutterName(c) + (c.tool?.stickout ? ", sticking out " + c.tool.stickout + " mm" : "");
  let tasks = $derived([
    ["on", "Switch the machine on", "And let it find home."],
    ["bit", cutters.length > 1 ? "Fit the first cutter" : "Fit the cutter", cutters.length ? fitted(cutters[0]) : "The one the program is made for."],
    ["zero", "Set zero", job?.stock ? zeroPlace(job.stock) : "Where the program has its zero."],
  ].map(([id, title, text]) => {
    const steps = TASKS.find((t) => t.id === id).steps, marks = Object.values(saved[id]?.marks ?? {});
    const done = marks.filter((m) => m === "ok").length, bad = marks.includes("bad");
    return { id, title, text, bad, all: done === steps.length, state: bad ? "Something is not right" : done === steps.length ? "You ticked everything" : done ? done + " of " + steps.length + " steps" : steps.length + " steps" };
  }));
  let next = $derived(tasks.find((t) => !t.all));
  let standing = $derived(!!job?.tool && !session.bare);
  measures.load().catch(() => {}); // then the card says nothing about what is left
</script>

<h2 tabindex="-1">Get the machine ready</h2>
<p>Do these at the machine. You are led through them in order, with pictures, one step at a time.</p>
{#each tasks as t (t.id)}
  <button type="button" class="task" onclick={() => nav.help("ready", t.id)}>
    <b>{t.title}</b><span>{t.text}</span><small class={{ warn: t.bad }}>{t.state}</small>
  </button>
{/each}
{#if standing}
  <button type="button" class="task" onclick={() => measures.start("ready", show, "standing")}>
    <b>Tell how the machine stands</b><span>When the cutter is fitted and zero is set. The check then knows how far the cutter may go.</span>
    {#if measures.known}<small>{measures.programLeft ? measures.programLeft + " of 5 steps left" : "Everything is filled in"}</small>{/if}
  </button>
{/if}
{#if cutters.length > 1}
  <h3>Cutters to have ready</h3>
  <p>The program asks for them in this order. After each change the length must be measured again at the machine.</p>
  <ol>{#each session.changes as c (c.line)}<li>{fitted(c)}<small>from line {c.line}</small></li>{/each}</ol>
{/if}
{#if machine.link3 && cutters.some((c) => c.n)}<MachineCutters />{/if}
<p class="dim">Your ticks are your own notes. They approve nothing.</p>
<div class="row">
  {#if next}<button type="button" class="go" onclick={() => nav.help("ready", next.id)}>Next: {next.title}</button>{/if}
  <button type="button" class={{ go: !next }} onclick={() => show("send")}>Go on to send</button>
  {#if session.report}<a class="button" href={nav.href("playbook")}>Full checklist for this program</a>{/if}
</div>

<style>
  .task { display: block; width: 100%; margin-bottom: 8px; padding: 12px 15px; text-align: left; }
  ol { padding-left: 22px; }
  li { margin-bottom: 6px; }
  span, small { display: block; font-weight: 400; overflow-wrap: anywhere; }
</style>
