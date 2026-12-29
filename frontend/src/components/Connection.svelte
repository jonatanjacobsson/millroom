<script>
  import { machine } from "../lib/machine.svelte.js";
  import { stayOpen } from "../lib/remember.js";
  import { healthLines } from "../lib/words.js";
  import Field from "./Field.svelte";
  import MassoScreen from "./MassoScreen.svelte";

  let typed = $state(null);
  let host = $derived(typed ?? machine.link?.host ?? "");
  let tools = $state.raw(null);
  let looking = $state(false);
  let open = $state(false);
  let health = $state.raw(null);
  // The signal and the hours, once a minute while this is open.
  $effect(() => {
    if (!open || !machine.link3 || !machine.connected) return;
    const ask = () => document.hidden || machine.health().then((h) => (health = h), () => (health = null));
    ask();
    const timer = setInterval(ask, 60000);
    return () => clearInterval(timer);
  });
  let spindle = $derived(machine.more?.tool_in_spindle);
  let about = (tool) => [tool.index, tool.name, tool.type, tool.diameter > 0 && tool.diameter + " mm", tool.worn_out && "worn out"].filter(Boolean).join(" · ");
  let problem = $state("");
  async function run(work) {
    problem = "";
    try {
      await work();
    } catch (e) {
      problem = e.message;
    }
  }
</script>

{#if !machine.connected}
  <div class="state">
    <b>{machine.title}</b>
    {machine.problem || (machine.looking ? (machine.link3 && machine.link.error) || "Is it switched on and on the network? Millroom keeps trying by itself." : machine.link?.error || "Switch the machine on, then press Connect.")}
    {#if !machine.looking}
      <div class="row"><button type="button" disabled={!!machine.busy} onclick={() => run(() => machine.connect(host.trim()))}>{machine.busy === "Connecting" ? "Connecting…" : "Connect"}</button></div>
    {/if}
  </div>
{:else if machine.alarm || machine.toolChange}
  <p class={machine.alarm ? "warn" : "state"} role="status"><b>{machine.title}</b> {machine.alarm ? machine.alarmHelp + " Millroom cannot clear it." : "Change it at the machine and press Cycle Start there."}</p>
{/if}
{#if problem}<p class="warn" role="alert">{problem}</p>{/if}
<details {@attach stayOpen("connection")} ontoggle={(e) => (open = e.currentTarget.open)}>
  <summary>Connection</summary>
  <div class="fields"><Field label="Address of the machine" placeholder="192.168.1.50" bind:value={() => host, (v) => (typed = v)} /></div>
  <div class="row">
    <button type="button" disabled={machine.connected || !!machine.busy} onclick={() => run(() => machine.connect(host.trim()))}>Connect to this address</button>
    <button type="button" disabled={(!machine.connected && !machine.link?.auto) || !!machine.busy} onclick={() => run(() => machine.disconnect())}>Disconnect</button>
    <button type="button" disabled={!machine.connected || machine.running || !!machine.busy} onclick={() => run(async () => (tools = await machine.tools()))}>Read the machine's list of cutters</button>
  </div>
  {#if machine.link3}
    <p class="dim">Millroom asks MASSO Link on the server, which holds the connection and the access code. It connects by itself while a page is open. Disconnect turns that off for every open page until someone presses Connect.</p>
  {:else}<p class="dim">On the workshop server it connects by itself while a page is open, and sets the machine's clock. Disconnect turns that off for every open page until someone presses Connect. Close MASSO Link first: only one program can be connected.</p>{/if}
  {#if machine.connected}<p class="dim">{[machine.link.firmware, machine.link.serial, machine.link.host].filter(Boolean).join(" · ")}</p>{/if}
  {#if spindle}<p>Cutter in the spindle: number {spindle}</p>{/if}
  {#if machine.link3}
    {#if machine.connected && health}
      {#each healthLines(health) as [name, text, bad] (name)}<p class={{ warn: bad }}>{name}: {text}</p>{/each}
    {/if}
    <button type="button" aria-expanded={looking} disabled={!machine.connected && !looking} onclick={() => (looking = !looking)}>{looking ? "Close the MASSO screen" : "Look at the MASSO screen"}</button>
    {#if open && looking}<MassoScreen />{/if}
  {/if}
  {#if tools}{#each tools as tool (tool.index)}<p>{about(tool)}</p>{:else}<p>No cutters with a name</p>{/each}{/if}
</details>
