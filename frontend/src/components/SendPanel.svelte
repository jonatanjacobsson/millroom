<script>
  import { stem } from "$web/series.mjs";
  import { follow } from "../lib/follow.svelte.js";
  import { handoff } from "../lib/handoff.svelte.js";
  import { nav } from "../lib/nav.svelte.js";
  import { machine, suggestRemoteName } from "../lib/machine.svelte.js";
  import { stayOpen } from "../lib/remember.js";
  import { session } from "../lib/session.svelte.js";
  import { validation } from "../lib/validation.svelte.js";
  import { verdict } from "../lib/words.js";
  import Connection from "./Connection.svelte";
  import Field from "./Field.svelte";
  import Handoff from "./Handoff.svelte";

  let { show } = $props();
  let other = $state.raw(null); // { name, content }: another file than the open program
  let typed = $state(null);
  let sent = $state("");
  let problem = $state("");
  let says = $derived(verdict(session.report.status, session.found, validation.shown));
  let content = $derived(other ? other.content : handoff.replay ? "" : session.result.source);
  let remote = $derived(typed ?? suggestRemoteName(other ? other.name : stem(session.title) + ".nc"));
  let blocked = $derived(
    !other && session.result.job.synthetic ? "This is the example, with made up sizes. It cannot be sent. Open your own program first."
      : !other && session.bare ? "This program is not checked. Tell Millroom about the board and the cutter first."
      : !machine.connected ? "Connect to the machine first."
      : machine.running ? "The machine is running a program. Wait until it is done."
        : !content ? "An earlier program is only to look at. Choose another file below." : "",
  );
  let now = $derived(handoff.now);

  async function choose(e) {
    const file = e.currentTarget.files[0];
    sent = problem = "";
    typed = null;
    try {
      other = file ? { name: file.name, content: await file.text() } : null;
    } catch (error) {
      problem = "Could not read the file: " + error.message;
    }
  }
  async function send() {
    sent = problem = "";
    const state = other ? "This file is not checked here." : "The check says " + says.short + ".";
    const missing = await machine.missingCutters(remote.trim(), content);
    const cutters = missing.length ? "\n\nThe machine's list of cutters has no name for number " + missing.join(", ") + "." : "";
    if (!confirm("Store " + remote + " on the machine?\n\n" + state + cutters + " A file with the same name is replaced. Nothing is started.")) return;
    try {
      const { name } = await machine.send(remote.trim(), content);
      follow.again(name);
      sent = name;
    } catch (e) {
      problem = "Not sent: " + e.message;
    }
  }
</script>

<h2 tabindex="-1">{sent ? "The file is on the machine" : "Send it to the machine"}</h2>
{#if sent}
  <p>Load <b>{sent}</b> on the MASSO screen and start it there.</p>
{:else}
  {#if !other}<p class={{ state: true, calm: !says.fix && session.report.status !== "BLOCKED" }}><b>{session.report.status}</b>{says.title}. {says.text}</p>{/if}
  <div class="fields"><Field label={other ? "Name on the machine for " + other.name : "Name on the machine"} bind:value={() => remote, (v) => (typed = v)} /></div>
{/if}
<p>Sending only stores the file. You load, start, pause and stop at the machine. Millroom cannot do that.</p>
<div class="row">
  {#if sent}
    <button type="button" class="go" onclick={() => nav.help("start")}>Next: last look before the cut</button>
    <button type="button" onclick={() => show("follow")}>Follow the cut</button>
    <button type="button" onclick={() => (sent = "")}>Send again</button>
  {:else}
    <button type="button" class="go" disabled={!!blocked || !!machine.busy} onclick={send}>{machine.busy === "Sending" ? "Sending…" + (machine.percent == null ? "" : " " + machine.percent + " %") : "Send the file"}</button>
  {/if}
  {#if !other}<button type="button" disabled={handoff.replay || session.bare || !!now.busy} onclick={() => handoff.download()}>{now.busy === "download" ? "Preparing…" : "Save it for a USB stick"}</button>{/if}
</div>
{#if blocked && !sent}<p class="dim">{blocked}</p>{/if}
{#if session.bare && !other}<button type="button" onclick={() => show("make")}>Give the board and the cutter</button>{/if}
{#if problem}<p class="warn" role="alert">{problem}</p>{/if}
<div aria-live="polite">
  {#if now.downloadError}<p class="warn">Could not save the file: {now.downloadError}</p>{/if}
  {#if now.download}
    <p>Saved as {now.download.filename}. Its status is {now.download.status}, not approved to run.</p>
    <p class="dim">SHA-256 {now.download.sha256}. {now.download.verified ? "This browser checked the text against it." : "This browser could not check the text against it."}</p>
    <button type="button" onclick={() => nav.help("start")}>Next: last look before the cut</button>
  {/if}
</div>
<Connection />
<details {@attach stayOpen("other")}>
  <summary>Send another file</summary>
  <p>For a file that is not open here. It is not checked, and you can follow it in 3D only if you open it first.</p>
  <label class="button pick"><span>{other ? "Choose another file" : "Choose a file"}</span><input type="file" accept=".nc,.txt,.tap,.cnc,.eia,.gcode" onchange={choose} /></label>
  {#if other}<button type="button" onclick={() => { other = typed = null; problem = ""; }}>Go back to the open program</button>{/if}
</details>
{#if !session.bare}
  <details {@attach stayOpen("compare")}>
    <summary>Compare with the part before sending</summary>
    <Handoff />
  </details>
{/if}
