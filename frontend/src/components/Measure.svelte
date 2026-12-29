<script>
  // One measure at a time, with a picture, like the guide in Help. kind: "machine", once for the machine, or
  // "program", how it stands for the program that is open. Each answer is kept as it is given.
  import { MEASURE_ART } from "$web/measureart.mjs";
  import { missingOf, readFields, stepsFor } from "$web/measures.mjs";
  import { tick, untrack } from "svelte";
  import { measures } from "../lib/measures.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import { cutterName, readBoard, zeroPlace } from "../lib/words.js";
  import "../steps.css";

  let { kind, show } = $props();
  const LANG = "millroom.lang"; // the same choice as in the guide
  const TEXT = {
    sv: { machine: "Mät din maskin", program: "Så står maskinen nu", intro: { machine: "Det här görs en gång. Läs av eller mät, ett tal i taget. Hoppa över det du inte vet: det kontrolleras då inte.", program: "Gör det här när fräsen sitter i och nollan är satt. Det gäller bara det här programmet, i högst 12 timmar. Gör om det om du nollställer eller byter fräs." },
      of: "av", ok: "Rätt när", no: "Om inte", skip: "Hoppa över", next: "Spara, nästa", yes: "Ja, nästa", last: "Från förra gången. Skriv om det som har ändrats.", program1: "Programmet är gjort för", zero: "Programmets nolla", left: "Hoppades över", again: "Börja om", check: "Kontrollera programmet igen", done: "Klar", back: "Tillbaka", all: "Allt är ifyllt", some: (n) => `${n} kvar`, note: "Det här godkänner ingenting. Det låter kontrollen jämföra programmet med dina tal.", failed: "Sparades inte: ", first: "Din maskin är inte uppmätt än. Utan den vet kontrollen inte hur långt fräsen når.", goFirst: "Mät maskinen först" },
    en: { machine: "Measure your machine", program: "How the machine stands now", intro: { machine: "You do this once. Read or measure one number at a time. Leave out what you do not know: it is then not checked.", program: "Do this when the cutter is fitted and the zero is set. It holds for this program only, for 12 hours at most. Do it again if you set zero again or change the cutter." },
      of: "of", ok: "Right when", no: "If not", skip: "Leave it out", next: "Save, next", yes: "Yes, next", last: "From last time. Change what is no longer right.", program1: "The program is made for", zero: "The program's zero", left: "Left out", again: "Start over", check: "Check the program again", done: "Done", back: "Back", all: "Everything is filled in", some: (n) => `${n} left`, note: "This approves nothing. It lets the check compare the program with your numbers.", failed: "Not saved: ", first: "Your machine is not measured yet. Without that the check does not know how far the cutter reaches.", goFirst: "Measure the machine first" },
  };
  const read = () => {
    try {
      return localStorage.getItem(LANG);
    } catch {
      return null;
    }
  };
  let lang = $state(read() || (navigator.language?.startsWith("sv") ? "sv" : "en"));
  let t = $derived(TEXT[lang]), i = $derived(lang === "sv" ? 0 : 1);
  const tr = (sv, en) => (lang === "sv" ? sv : en);

  const job = untrack(() => session.result?.job), sha = untrack(() => session.report?.sha256);
  const low = !!job?.stock && readBoard(job.stock.join()).top === "table";
  const tool = job?.tool?.name ?? null;
  let steps = $derived(stepsFor(kind, { reach: measures.reach, low }));
  let at = $state(0), texts = $state([]), problem = $state(""), busy = $state(false), ready = $state(false);
  let step = $derived(steps[at]);
  let kept = $derived(kind === "machine" ? measures.machine : measures.open);
  let last = $derived(kind === "program" && !measures.open ? measures.program : null); // only to start from
  let earlier = $derived(!!step?.fields.length && !step.has(kept) && step.has(last));
  let left = $derived(missingOf(steps, kept).length);
  let root = $state(null);

  const fill = () => (texts = step ? step.get(step.has(kept) ? kept : last) : []);
  measures.load().then(() => {
    const first = steps.indexOf(missingOf(steps, kept)[0]);
    at = first < 0 ? steps.length : first;
    fill();
    ready = true;
  }, (e) => (problem = e.message));

  function go(to) {
    at = to;
    problem = "";
    fill();
    tick().then(() => {
      root?.scrollIntoView?.({ block: "start" });
      root?.querySelector("h3")?.focus({ preventScroll: true });
    });
  }
  async function save(answers) {
    busy = true;
    problem = "";
    try {
      await measures.save({ [kind]: answers && (kind === "program" ? { ...answers, sha256: sha } : answers) });
      return true;
    } catch (e) {
      problem = t.failed + e.message;
      return false;
    } finally {
      busy = false;
    }
  }
  async function next(e) {
    e.preventDefault();
    const got = readFields(step, texts);
    if (got.problem) return (problem = got.problem[i]);
    if (await save(step.put(kept ?? {}, got.v, tool))) go(at + 1);
  }
  async function skip() {
    if (!step.has(kept) || (await save(step.drop(kept)))) go(at + 1);
  }
  async function again() {
    if (await save(null)) go(0);
  }
  function finish() {
    // The review is made again, now with the numbers.
    if (kind === "machine" && measures.from.machine === "standing") show("standing");
    else if (session.result && session.result.archive == null && session.key) session.open(session.key, { tab: "check" });
    else show(kind === "machine" ? "machine" : "check");
  }
  function speak() {
    lang = lang === "sv" ? "en" : "sv";
    problem = "";
    try {
      localStorage.setItem(LANG, lang);
    } catch {
      /* The choice is then lost on reload. */
    }
  }
  const said = (s) => s.get(kept).map((v, n) => (s.fields.length > 1 ? s.fields[n].label[i] + " " : "") + v + " " + s.fields[n].unit).join(", ") || (tool ?? "");
</script>

<div id="measure" lang={lang} bind:this={root}>
  <div class="stepsTop">
    <button type="button" onclick={() => show(measures.from[kind])}>‹ {t.back}</button>
    <button type="button" onclick={speak}>{lang === "sv" ? "English" : "Svenska"}</button>
  </div>
  <h2 tabindex="-1">{t[kind]}</h2>
  {#if !at}<p>{t.intro[kind]}</p>{/if}
  {#if ready}
    {#if kind === "program" && measures.reach && !["X", "Y", "Z"].every((a) => measures.machine?.ends_mm?.[a])}
      <p class="state"><b>{t.first}</b><button type="button" onclick={() => measures.start("standing", show)}>{t.goFirst}</button></p>
    {/if}
    <div class="stepDots">
      {#each steps as s, n (s.id)}
        <button type="button" data-state={s.has(kept) ? "ok" : ""} aria-current={n === at} aria-label="{n + 1}. {s[lang][0]}" onclick={() => go(n)}>{s.has(kept) ? "✓" : n + 1}</button>
      {/each}
    </div>
    {#if step}
      <form class="stepCard" onsubmit={next}>
        <div class="stepArt"><svg viewBox="0 0 400 240" role="img" aria-label={step[lang][0]}>{@html MEASURE_ART[step.art](tr, texts.map((v) => v.replace(/[^\d.,−-]/g, "").slice(0, 9)))}</svg></div>
        <div class="stepText">
          <small>{at + 1} {t.of} {steps.length}</small>
          <h3 tabindex="-1">{step[lang][0]}</h3>
          <p>{step[lang][1]}</p>
          {#if step.cutter}<p class="stepLive">{t.program1}: <b>{cutterName({ tool: job.tool })}{job.tool.stickout ? ` · ${job.tool.stickout} mm` : ""}</b></p>{/if}
          {#if step.id === "place" && job?.stock && lang === "en"}<p class="stepLive">{t.zero}: <b>{zeroPlace(job.stock)}</b></p>{/if}
          {#if step.fields.length}
            <div class={["stepFields", { single: step.fields.length === 1 }]}>
              {#each step.fields as f, n (n)}
                <label>{f.label[i]}, {f.unit}<input autocomplete="off" inputmode="text" bind:value={texts[n]} /></label>
              {/each}
            </div>
          {/if}
          {#if earlier}<p class="stepAnswer">{t.last}</p>{/if}
          <p class="stepOk"><b>{t.ok}</b>{step[lang][2]}</p>
          <p class="dim"><b>{t.no}:</b> {step[lang][3]}</p>
          <p class="stepHint" role="alert">{problem}</p>
          <div class="stepActs">
            <button type="button" class="stepNo" disabled={busy} onclick={skip}>{t.skip}</button>
            <button class="stepYes" disabled={busy}>{step.fields.length ? t.next : t.yes}</button>
          </div>
        </div>
      </form>
    {:else}
      <div class="stepEnd" data-state={left ? "bad" : "ok"}>
        <h3 tabindex="-1">{left ? t.some(left) : t.all}</h3>
        <div class="stepRows">
          {#each steps as s, n (s.id)}
            <button type="button" data-state={s.has(kept) ? "ok" : s.optional ? "" : "bad"} onclick={() => go(n)}>
              <svg viewBox="0 0 400 240" aria-hidden="true">{@html MEASURE_ART[s.art](tr)}</svg>
              <span>{s[lang][0]}<br /><b>{s.has(kept) ? said(s) : t.left}</b></span>
            </button>
          {/each}
        </div>
        <p>{t.note}</p>
        <p class="stepHint" role="alert">{problem}</p>
        <div class="stepActs">
          <button type="button" disabled={busy || !kept} onclick={again}>{t.again}</button>
          <button type="button" class="primary" onclick={finish}>{session.result && session.result.archive == null && !(kind === "machine" && measures.from.machine === "standing") ? t.check : t.done}</button>
        </div>
      </div>
    {/if}
  {:else if problem}<p class="warn" role="alert">{problem}</p>{/if}
</div>

<style>
  #measure { max-width: 1040px; }
  h2 { margin-bottom: 10px; }
  #measure .stepFields { grid-template-columns: 1fr 1fr; }
  #measure .stepFields.single { grid-template-columns: minmax(0, 220px); }
  #measure .state button { margin-top: 8px; display: block; }
</style>
