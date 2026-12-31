<script>
  import { formatInsight } from "$web/insight.mjs";
  import { draft } from "../lib/draft.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import { measures } from "../lib/measures.svelte.js";
  import { stayOpen } from "../lib/remember.js";
  import { validation } from "../lib/validation.svelte.js";
  import { holdsNow, loadRows, loadTips, plainNotChecked, problems, verdict } from "../lib/words.js";
  import Collisions from "./Collisions.svelte";
  import Finding from "./Finding.svelte";
  import Program from "./Program.svelte";
  import ToAgent from "./ToAgent.svelte";

  let { show } = $props();
  let check = $derived(validation.shown);
  let found = $derived(session.found);
  let rows = $derived(problems(found.fix, check.sections));
  let says = $derived(verdict(session.report.status, found, check));
  let once = $derived(found.machine.filter((m) => !holdsNow(m))), now = $derived(found.machine.filter(holdsNow));
  // The collision check does not know the speeds you allow, but the review has compared them.
  let speedsKnown = $derived(!session.report.missing.some((k) => /^max_(feed|plunge)/.test(k)));
  let unseen = $derived((check.notChecked ?? []).filter((text) => !(speedsKnown && text.startsWith("feed against the axis limits"))));
  let load = $derived(loadRows(session.result.advice)), tips = $derived(loadTips(load));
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

{#if session.bare}
  {#each found.setup as item, i (i)}<Finding {item} />{/each}
  <div class="row"><button type="button" class="go" onclick={() => show("make")}>Give the board and the cutter</button></div>
  {#if found.fix.length}<h3>Already seen in the program</h3>{/if}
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
{#if tips.length}
  <h3>Speeds and depth worth a thought</h3>
  <p class="dim">Nothing here is wrong with the program. It is compared with a general rule for a hobby router.</p>
  {#each tips as { title, says }, i (i)}<div class="state calm"><b>{title}</b>{#each says as text, k (k)}<p>{text}.</p>{/each}</div>{/each}
{/if}
{#if !session.bare}<div class="row"><button type="button" class={{ go: !says.fix }} onclick={() => show("ready")}>Get the machine ready</button></div>{/if}

{#if found.machine.length}
  <details {@attach stayOpen("machine")}>
    <summary>{found.machine.length} {found.machine.length === 1 ? "thing is" : "things are"} not known about your machine</summary>
    <p>This says nothing against the program. But until everything here is known, it stays BLOCKED. You are led through the measuring, with pictures.</p>
    {#if once.length}
      <h4>Once, for the machine</h4>
      <ul>{#each once as item (item.title)}<li>{item.title}</li>{/each}</ul>
      <div class="row">
        <button type="button" onclick={() => measures.start("check", show)}>Measure your machine</button>
        {#if once.some((m) => m.exact === "firmware")}<button type="button" onclick={() => show("machine")}>Choose your controller</button>{/if}
      </div>
    {/if}
    {#if now.length}
      <h4>For this program, when the cutter is fitted and zero is set</h4>
      <ul>{#each now as item (item.title)}<li>{item.title}</li>{/each}</ul>
      {#if !replay && !session.bare}<div class="row"><button type="button" onclick={() => measures.start("check", show, "standing")}>Tell how the machine stands</button></div>{/if}
    {/if}
  </details>
{/if}
{#if unseen.length}
  <details {@attach stayOpen("unseen")}>
    <summary>{unseen.length} {unseen.length === 1 ? "thing" : "things"} the collision check could not see</summary>
    <ul>{#each unseen as text, i (i)}<li>{plainNotChecked(text)}</li>{/each}</ul>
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
  {#if load.length}
    <h4>How hard the cutter works</h4>
    {#each load as { title, numbers }, i (i)}<p class="dim">{title}: {numbers}</p>{/each}
    {#if session.result.advice.not_compared}<p class="dim">{session.result.advice.not_compared}</p>{/if}
  {/if}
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
