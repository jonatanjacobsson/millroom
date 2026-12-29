<script>
  // Everything about MASSO Link for a machine with V6: the choice, fetching, its state, and the address and code.
  import { link } from "../lib/link.svelte.js";
  import { linkView } from "../lib/linkwords.js";
  import { machine } from "../lib/machine.svelte.js";
  import Field from "./Field.svelte";

  $effect(() => link.watch());
  let now = $derived(link.now);
  let say = $derived((sv, en) => (link.lang === "sv" ? sv : en));
  let view = $derived(now && linkView(now, machine.link, link.lang));
  let typed = $state(null);
  let host = $derived(typed ?? (machine.link3 && machine.link.machine ? machine.link.host : "") ?? "");
  let code = $state("");
  let path = $state(null);
  let ready = $derived(now?.own && now.phase === "running");
  // On plain http the code can be read by others on the same network. On this very computer it goes nowhere else.
  const open = location.protocol === "http:" && !["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);

  async function give(event) {
    event.preventDefault();
    const sent = code;
    code = "";
    if (await link.giveCode(host.trim(), sent)) typed = null;
  }
  function choose(software) {
    const leaves = now.software === "v6" && software === "v5" && machine.connected;
    if (!leaves || confirm(say("Då stängs MASSO Link och anslutningen till maskinen. Vill du det?", "This closes MASSO Link and the connection to the machine. Do you want that?"))) link.do("choose", { software });
  }
</script>

{#snippet versions()}
  <div class="row">
    <button type="button" aria-pressed={now.software === "v5"} disabled={link.busy} onclick={() => choose("v5")}>{say("Version 5", "Version 5")}</button>
    <button type="button" aria-pressed={now.software === "v6"} disabled={link.busy} onclick={() => choose("v6")}>{say("Version 6", "Version 6")}</button>
  </div>
{/snippet}
{#snippet form()}
  <form class="fields" onsubmit={give}>
    <Field label={say("Maskinens adress", "Address of the machine")} placeholder="192.168.1.50" inputmode="decimal" bind:value={() => host, (v) => (typed = v)} />
    <Field label={say("Åtkomstkod", "Access code")} autocapitalize="off" spellcheck="false" bind:value={code} />
    <button class="go" disabled={link.busy || !host.trim() || !code}>{link.busy ? say("Ansluter…", "Connecting…") : say("Anslut", "Connect")}</button>
    <p class="dim">{say("Koden går till MASSO Link på datorn som kör Millroom. Millroom sparar den inte.", "The code goes to MASSO Link on the computer that runs Millroom. Millroom does not keep it.")}
      {#if open}{say("Sidan är inte krypterad, så skriv koden bara på ditt eget nät.", "This page is not encrypted, so type the code only on your own network.")}{/if}</p>
  </form>
{/snippet}

{#if now}
  <section lang={link.lang} aria-label="MASSO Link">
    {#if view}
      <div class={["state", { calm: view.calm }]} role="status">
        <b>{view.title}</b>
        {view.text}
        {#if view.key === "fetching"}<progress max="100" value={now.percent ?? 0} aria-label={view.title}></progress>{/if}
        {#if view.act === "choose"}{@render versions()}
        {:else if view.act === "fetch"}
          <div class="row"><button type="button" class="go" disabled={link.busy} onclick={() => link.do("fetch")}>{view.button}</button></div>
          <p class="dim">{say("Det är MASSO:s program, med deras villkor:", "It is MASSO's program, under their terms:")} <a href={now.offer.terms} target="_blank" rel="noreferrer">{say("läs dem", "read them")}</a>. {say("Millroom kontrollerar att filen är rätt innan den används.", "Millroom checks that the file is the right one before it is used.")}</p>
        {:else if view.act === "cancel"}<div class="row"><button type="button" disabled={link.busy} onclick={() => link.do("cancel")}>{say("Avbryt", "Stop")}</button></div>
        {:else if view.act === "again"}<div class="row"><button type="button" class="go" disabled={link.busy} onclick={() => link.do("fetch", { again: true })}>{say("Hämta igen", "Fetch it again")}</button></div>
        {:else if view.act === "start"}<div class="row"><button type="button" class="go" disabled={link.busy} onclick={() => link.do("start")}>{say("Försök igen", "Try again")}</button></div>
        {:else if view.act === "connect"}<div class="row"><button type="button" class="go" disabled={!!machine.busy} onclick={() => machine.connect("").catch((e) => (link.problem = e.message))}>{say("Anslut", "Connect")}</button></div>
        {:else if view.act === "machine"}{@render form()}{/if}
        {#if view.more}<p class="dim">{view.more}</p>{/if}
      </div>
    {/if}
    {#if link.problem}<p class="warn" role="alert">{link.problem}</p>{/if}
    {#if view?.key === "none"}
      <details>
        <summary>{say("Jag har redan MASSO Link på datorn", "I already have MASSO Link on the computer")}</summary>
        <form class="fields" onsubmit={(e) => { e.preventDefault(); link.do("use", { path: path ?? now.installed ?? "" }); }}>
          <Field label={say("Mappen där det ligger", "The folder where it is")} bind:value={() => path ?? now.installed ?? "", (v) => (path = v)} />
          <button disabled={link.busy || !(path ?? now.installed)}>{say("Använd det", "Use it")}</button>
          <p class="dim">{say(`Det måste vara version ${now.offer.version}. Stäng det först om det är öppet: bara ett program kan vara anslutet till maskinen.`, `It must be version ${now.offer.version}. Close it first if it is open: only one program can be connected to the machine.`)}</p>
        </form>
      </details>
    {/if}
    {#if ready && view?.act !== "machine"}
      <details><summary>{say("Byt adress eller åtkomstkod", "Change the address or the access code")}</summary>{@render form()}</details>
    {/if}
    {#if now.fixed}
      <p class="dim">{now.software === "v6" ? say("Serverns inställningar säger att maskinen har V6.", "The settings of the server say that the machine has V6.") : say("Serverns inställningar säger att maskinen har version 5.", "The settings of the server say that the machine has version 5.")}</p>
    {:else if now.software}
      <details><summary>{say("Maskinens programvara", "Software of the machine")}: {now.software === "v6" ? "6" : "5"}</summary>
        <p>{say("Tryck F1 på maskinen och öppna About. Där står versionen.", "Press F1 at the machine and open About. It shows the version.")}</p>{@render versions()}
      </details>
    {/if}
    <button type="button" class="plain" lang={link.lang === "sv" ? "en" : "sv"} onclick={() => link.speak(link.lang === "sv" ? "en" : "sv")}>{link.lang === "sv" ? "In English" : "På svenska"}</button>
  </section>
{/if}
