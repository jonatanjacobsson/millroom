<script>
  import { formatInsight } from "$web/insight.mjs";
  import { draft } from "../lib/draft.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import { stayOpen } from "../lib/remember.js";
  import { validation } from "../lib/validation.svelte.js";
  import { plainNotChecked, problems, verdict } from "../lib/words.js";
  import Collisions from "./Collisions.svelte";
  import Finding from "./Finding.svelte";
  import Program from "./Program.svelte";
  import ToAgent from "./ToAgent.svelte";

  let { show } = $props();
  let check = $derived(validation.shown);
  let found = $derived(session.found);
  let rows = $derived(problems(found.fix, check.sections));
  let says = $derived(verdict(session.report.status, found, check));
  let replay = $derived(session.result.archive != null);
  // An agent made it, so the agent corrects it.
  let fromAgent = $derived(session.key === "live");
  let fromFile = $derived(!!session.job?.source);

  function change() {
    if (session.key === "draft" || session.changePart()) show("make");
  }
  // The corrected file keeps the board and the cutter that were given for the first one.
  async function openAgain(e) {
    const input = e.currentTarget, file = input.files[0];
    if (!file) return;
    const text = await file.text();
    if (session.key === "draft" || session.changePart()) {
      draft.setSource(text, file.name);
      session.open("draft", { tab: "check" }).then(() => (location.hash = "draft"));
    }
    input.value = "";
  }
</script>

<h2 tabindex="-1">{says.title}</h2>
<p class={{ state: true, calm: !says.fix && session.report.status !== "BLOCKED" }} role="status"><b>{session.report.status}</b>{says.text}</p>

{#if check.busy}
  <p class="dim" role="status">{check.headline}</p>
  <progress max="1" value={check.progress ?? undefined} aria-label={check.headline}></progress>
  <button type="button" onclick={() => validation.cancel()}>Stop the collision check</button>
{:else if check.retry}
  <p class="warn">The collision check did not finish. {check.detail}</p>
  <button type="button" onclick={() => validation.again()}>Check again</button>
{/if}

<Collisions {rows} />
{#if !replay && (says.fix || fromAgent)}<ToAgent go={fromAgent && !!says.fix} />{/if}
{#if says.fix && !replay}
  <div class="row">
    {#if fromFile}
      <label class={["button", "pick", { go: !fromAgent }]}><span>Open the corrected file</span><input type="file" accept=".nc,.txt,.tap,.cnc,.gcode" onchange={openAgain} /></label>
      <button type="button" onclick={change}>Change board or cutter</button>
    {:else}<button type="button" class={{ go: !fromAgent }} onclick={change}>Change the part</button>{/if}
  </div>
{/if}

{#if found.look.length}
  <h3>Check at the machine</h3>
  {#each found.look as item, i (i)}<Finding {item} />{/each}
{/if}
<div class="row"><button type="button" class={{ go: !says.fix }} onclick={() => show("ready")}>Get the machine ready</button></div>

{#if found.machine.length}
  <details {@attach stayOpen("machine")}>
    <summary>{found.machine.length} {found.machine.length === 1 ? "thing is" : "things are"} not known about your machine</summary>
    <p>This is the same for every program and says nothing about this one. Until they are measured and written in the machine profile, every program stays BLOCKED.</p>
    <ul>{#each found.machine as item (item.title)}<li>{item.title}</li>{/each}</ul>
  </details>
{/if}
{#if check.notChecked?.length}
  <details {@attach stayOpen("unseen")}>
    <summary>{check.notChecked.length} {check.notChecked.length === 1 ? "thing" : "things"} the collision check could not see</summary>
    <ul>{#each check.notChecked as text, i (i)}<li>{plainNotChecked(text)}</li>{/each}</ul>
  </details>
{/if}
<details {@attach stayOpen("code")}>
  <summary>G-code</summary>
  <Program />
</details>
<details {@attach stayOpen("exact")}>
  <summary>Details</summary>
  <h4>Exact words of the check</h4>
  {#each session.report.errors as text, i (i)}<p class="dim">{text}</p>{:else}<p class="dim">No findings.</p>{/each}
  {#if session.report.missing.length}<p class="dim">Missing in the machine profile: {session.report.missing.join(", ")}</p>{/if}
  <h4>Collision check</h4>
  <p class="dim">{check.headline}{check.detail ? " · " + check.detail : ""}</p>
  {#each (check.sections ?? []).flatMap((x) => x.groups) as g (g.id)}<p class="dim">{g.title} · {g.ranges}{g.fix ? " · " + g.fix : ""}</p>{/each}
  {#each check.notChecked ?? [] as text, i (i)}<p class="dim">{text}</p>{/each}
  {#if check.missing?.length}<p class="dim">Missing setup data · {check.missing.join(", ")}</p>{/if}
  <h4>The file</h4>
  {#each formatInsight(session.report.insight || session.result.insight) as text, i (i)}<p class="dim">{text}</p>{/each}
  <h4>Limits of this check</h4>
  {#each session.limits as text, i (i)}<p class="dim">{text}</p>{/each}
  <p class="dim">SHA-256 {session.report.sha256}</p>
</details>

<style>
  ul { margin: 0 0 14px; padding-left: 20px; }
  progress { margin-bottom: 10px; }
</style>
