<script>
  import { tick } from "svelte";
  import { stem } from "$web/series.mjs";
  import Agents from "./components/Agents.svelte";
  import Camera from "./components/Camera.svelte";
  import Checks from "./components/Checks.svelte";
  import Connection from "./components/Connection.svelte";
  import DraftPanel from "./components/DraftPanel.svelte";
  import FollowPanel from "./components/FollowPanel.svelte";
  import Guide from "./components/Guide.svelte";
  import Machine from "./components/Machine.svelte";
  import Measure from "./components/Measure.svelte";
  import LoadingSteps from "./components/LoadingSteps.svelte";
  import Look from "./components/Look.svelte";
  import Playback from "./components/Playback.svelte";
  import Playbook from "./components/Playbook.svelte";
  import Ready from "./components/Ready.svelte";
  import SendPanel from "./components/SendPanel.svelte";
  import SeriesStrip from "./components/SeriesStrip.svelte";
  import Start from "./components/Start.svelte";
  import ToolsPanel from "./components/ToolsPanel.svelte";
  import Viewer from "./components/Viewer.svelte";
  import { draft } from "./lib/draft.svelte.js";
  import { follow } from "./lib/follow.svelte.js";
  import { live } from "./lib/live.svelte.js";
  import { machine } from "./lib/machine.svelte.js";
  import { own } from "./lib/own.svelte.js";
  import { FLOWS, nav, PAGES } from "./lib/nav.svelte.js";
  import { session } from "./lib/session.svelte.js";
  import { ALONE, stepOf, STEPS } from "./lib/steps.svelte.js";
  import { validation } from "./lib/validation.svelte.js";
  import { theme } from "./lib/theme.svelte.js";
  import { viewer } from "./lib/viewer.svelte.js";
  import { verdict } from "./lib/words.js";

  // The address holds the open program, so a reload or a link comes back to it.
  // #follow keeps following after a reload.
  function route() {
    const asked = nav.read();
    if (nav.page) viewer.stop();
    if (nav.page === "guide") guideSeen = true;
    if (asked === "follow") return follow.start();
    if (asked && asked !== session.key) session.open(asked);
  }
  let guideSeen = $state(false); // then it stays, with its ticks
  let camera = $state(false);
  let more = $state(false);
  let panel = $state(null);
  let screen = $derived(follow.on ? "follow" : session.tab);
  let step = $derived(nav.flow ? stepOf(FLOWS[nav.flow].back[0]) : nav.page ? "" : stepOf(screen));
  let at = $derived(STEPS.findIndex(([id]) => id === step));
  let alone = $derived(ALONE.includes(screen));
  let status = $derived(session.report ? verdict(session.report.status, session.found, validation.shown).short : session.busy || session.error || "No program open");
  let badge = $derived({ running: "Machine running" + (machine.status ? ", " + machine.status.progress + " %" : ""), operator: "Machine is waiting for you", idle: "Machine connected", off: machine.looking ? "Looking for the machine" : "Machine not connected" }[machine.state]);
  let pageName = $derived(nav.page && !nav.flow ? PAGES.find(([id]) => id === nav.page)[1] : STEPS.find(([id]) => id === step)?.[1]);

  // Every way between the screens goes through here.
  function show(tab) {
    if (tab === "follow") {
      if (location.hash === "#follow") follow.start();
      else location.hash = "follow";
      return;
    }
    if (follow.on) follow.stop();
    session.tab = tab;
    const address = nav.href("");
    if (nav.page) location.hash = address;
    // The program on screen may be the one the machine had, not the one in the address.
    else if (location.hash !== address) history.replaceState(null, "", session.key ? address : location.pathname);
  }
  // A new screen starts at its top, with the focus on its heading, for the keyboard and for screen readers.
  let before = "";
  $effect(() => {
    const now = nav.page || screen;
    if (before && before !== now) tick().then(() => {
      if (panel) panel.scrollTop = 0;
      scrollTo(0, 0);
      if (!nav.page) panel?.querySelector("h2")?.focus({ preventScroll: true });
    });
    before = now;
  });
  function keys(e) {
    if (e.key === "Escape") more = false;
    if (nav.page || alone) return;
    if (e.key === "Escape") return viewer.stop();
    if (e.ctrlKey || e.altKey || e.metaKey || e.repeat || e.target.closest?.("input:not([type=range]):not([type=checkbox]),select,textarea")) return;
    if (e.key.toLowerCase() === "s") viewer.play();
    else if (e.key.toLowerCase() === "r") viewer.seek(0);
    else return;
    e.preventDefault();
  }
  machine.start();
  live.start(location.hash.length > 1);
  route();
  // The first start of a downloaded copy begins with the machine, unless the address asks for something.
  own.load().then(() => own.installed && !own.setup && location.hash.length < 2 && !session.key && show("machine"), () => {});
  draft.loadTools().catch((e) => (session.notice = "Your cutters could not be read: " + e.message));
</script>

<svelte:window onhashchange={() => { more = false; route(); }} onkeydown={keys} />
<svelte:head><title>{[pageName, session.title && stem(session.title), "Millroom"].filter(Boolean).join(" · ")}</title></svelte:head>

<header>
  <button type="button" class="name" onclick={() => show("open")}>Millroom</button>
  <button type="button" class="badge" data-state={machine.state} onclick={() => show(machine.running ? "follow" : "send")}>{badge}</button>
  <a class="button" href={nav.href("guide")} aria-current={nav.page === "guide" && !nav.flow ? "page" : undefined}>Help</a>
  <div class="more">
    <button type="button" aria-expanded={more} onclick={() => (more = !more)}>More</button>
    {#if more}
      <nav aria-label="More">
        <a href={nav.href("playbook")}>Checklist for this program</a>
        <button type="button" onclick={() => { more = false; show("machine"); }}>Your machine</button>
        <button type="button" onclick={() => { more = false; show("tools"); }}>Your cutters</button>
        <a href={nav.href("agents")}>Make a part with Claude</a>
        <button type="button" onclick={() => { more = false; theme.set(!theme.light); }}>{theme.light ? "Dark colours" : "Light colours"}</button>
        <a href="/bench.html">Test parts</a>
      </nav>
    {/if}
  </div>
</header>
<nav class="steps" aria-label="Steps">
  {#each STEPS as [id, name], i (id)}
    <button type="button" class={{ was: i < at }} aria-current={step === id ? "step" : undefined} onclick={() => show(id)}>{name}</button>
  {/each}
</nav>
{#if session.notice}<p class="notice" role="status">{session.notice}</p>{/if}
{#if live.waiting}
  <p class="notice" role="status">
    An agent has drafted a new part: {live.waiting.title}
    <button type="button" onclick={() => live.open()}>Open it</button>
    <button type="button" onclick={() => live.dismiss()}>Not now</button>
  </p>
{/if}
<main hidden={!!nav.page} class={{ alone }}>
  <section class={{ picture: true, aside: ["ready", "send"].includes(screen) }} hidden={alone} aria-label="The part in 3D">
    <SeriesStrip />
    <Viewer />
    {#if camera}<Camera />{/if}
    <Playback bind:camera />
  </section>
  <div class="panel" bind:this={panel}>
    {#if screen === "open"}<Start {show} />
    {:else if screen === "make"}<DraftPanel {show} />
    {:else if screen === "machine"}{#key own.installed}<Machine {show} />{/key}
    {:else if screen === "limits"}<Measure kind="machine" {show} />
    {:else if screen === "standing" && session.report && !session.bare}<Measure kind="program" {show} />
    {:else if screen === "tools"}<ToolsPanel {show} />
    {:else if screen === "follow"}<FollowPanel {show} bind:camera />
    {:else if screen === "ready"}<Ready {show} />
    {:else if !session.report}
      <h2 tabindex="-1">{session.busy ? "One moment" : session.error ? "This could not be opened" : "Open a program first"}</h2>
      {#if session.busy}<LoadingSteps />
      {:else}
        <p role="status">{session.error || "Then you can look at it, check it and send it."}</p>
        <div class="row">
          {#if session.key === "draft"}<button type="button" class="go" onclick={() => show("make")}>Go back to the part</button>{/if}
          <button type="button" class={{ go: session.key !== "draft" }} onclick={() => show("open")}>Open a program</button>
        </div>
        <!-- The machine's state at the top leads here, also before there is a program. -->
        {#if screen === "send"}<Connection />{/if}
      {/if}
    {:else if screen === "look"}<Look {show} />
    {:else if screen === "check"}<Checks {show} />
    {:else}<SendPanel {show} />{/if}
  </div>
</main>
{#if guideSeen}<article hidden={nav.page !== "guide"}><Guide {show} /></article>{/if}
{#if nav.page === "playbook"}<article><Playbook {show} /></article>{/if}
{#if nav.page === "agents"}<article><Agents /></article>{/if}
<!-- The MCP tool screenshot_preview reads these to know when a screenshot can be taken. -->
<footer data-title={session.result?.job.brief || session.title || "Millroom"} data-ready={!session.busy && (session.key ? viewer.loaded : live.asked)}>
  <button type="button" class="plain" onclick={() => show(session.report ? "check" : "open")}>{session.title ? session.title + ": " : ""}{status}</button>
  <span>Millroom cannot start, stop or move the machine.</span>
</footer>

<style>
  header { display: flex; align-items: center; gap: 8px; padding: 8px 16px; background: var(--bg); }
  .name { margin-right: auto; padding: 0; border: 0; background: none; font-size: 21px; font-weight: 700; }
  .badge { border-color: transparent; background: none; font-size: 15px; }
  .badge::before { content: ""; display: inline-block; width: 10px; height: 10px; margin-right: 7px; border: 2px solid var(--dim); border-radius: 50%; }
  .badge:not([data-state="off"])::before { border-color: var(--main); background: var(--main); }
  .badge[data-state="operator"] { background: var(--warn-bg); color: var(--warn); }
  header a[aria-current] { background: var(--tint); border-color: var(--main); }
  .more { position: relative; }
  .more nav { position: absolute; z-index: 20; right: 0; top: 50px; width: 260px; padding: 6px; border: 1px solid var(--edge); border-radius: 12px; background: var(--bg); box-shadow: 0 8px 26px var(--shadow); }
  .more nav > * { display: block; width: 100%; min-height: 44px; padding: 10px 12px; border: 0; background: none; color: var(--ink); font-weight: 600; text-align: left; text-decoration: none; }
  .more nav > :hover { background: var(--tint); }
  .steps { display: flex; gap: 4px; padding: 0 12px; border-bottom: 1px solid var(--line); background: var(--bg); }
  .steps button { flex: 1; min-width: 0; padding: 6px 2px; border: 0; border-bottom: 4px solid var(--line); border-radius: 0; background: none; color: var(--dim); }
  .steps .was { border-color: var(--was); }
  .steps [aria-current] { border-color: var(--main); color: var(--ink); }
  .steps button:hover { color: var(--ink); }
  main { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(380px, 1fr); }
  main.alone { display: block; overflow: auto; }
  .picture { display: flex; flex-direction: column; min-width: 0; min-height: 0; overflow: auto; border-right: 1px solid var(--line); background: var(--bg); }
  .panel { min-width: 0; overflow: auto; padding: 22px 24px; background: var(--bg); }
  .alone .panel { max-width: 860px; margin: 28px auto; padding: 28px; border: 1px solid var(--line); border-radius: 16px; overflow: visible; }
  article { flex: 1; min-height: 0; overflow: auto; padding: 20px max(14px, calc((100% - 1050px) / 2)); background: var(--bg); }
  .notice { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0; padding: 6px 16px; background: var(--warn-bg); }
  footer { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0 20px; padding: 0 16px; border-top: 1px solid var(--line); background: var(--bg); font-size: 14px; }
  footer button { flex: 0 1 auto; min-width: 0; overflow-wrap: anywhere; font-weight: 400; }
  footer span { color: var(--dim); }
  @media (max-width: 900px) {
    header { padding: 6px 12px; gap: 6px; }
    header .button, .more > button { padding: 9px 11px; }
    .badge { flex: 0 1 auto; padding: 4px 2px; font-size: 14px; line-height: 1.2; }
    .steps { position: sticky; z-index: 10; top: 0; padding: 0 4px; gap: 2px; }
    .steps button { font-size: 14px; line-height: 1.15; }
    main { display: flex; flex-direction: column; }
    .picture { flex: none; border-right: 0; overflow: visible; }
    .picture.aside { display: none; }
    .picture > :global(.stage) { flex: none; height: 38dvh; }
    .panel { flex: 1; overflow: visible; padding: 16px; }
    .alone .panel { margin: 0; padding: 18px 16px; border: 0; border-radius: 0; }
    footer { padding: 6px 16px; }
  }
</style>
