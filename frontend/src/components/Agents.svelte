<script>
  import { ago, callLine, clientConfig, CLIENTS, clientState, DEFAULT_ROOT, projectCommand } from "$web/connect.mjs";
  import { api } from "../lib/api.js";
  import { nav } from "../lib/nav.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import CopyBlock from "./CopyBlock.svelte";
  import Field from "./Field.svelte";

  const EXAMPLES = [
    "Use Millroom to make a plate 100 x 70 x 10 mm with a centered pocket 40 x 30 mm, 4 mm deep, and four 6 mm holes, 8 mm from the edges. Ask me for anything missing.",
    "Use Millroom to make an example toolbox 300 x 150 x 100 mm and show it to me.",
    "Use Millroom to cut the word OAK, 40 mm high and 3 mm deep, in a board of 200 x 80 x 18 mm. Ask me which cutter I have.",
  ];
  const FILES = { cursor: "Put this in the file .cursor/mcp.json in your home folder.", "claude-desktop": "In the Claude app: Settings, Developer, Edit Config. Put this in the file, then quit the app and open it again." };
  let data = $state.raw(null);
  let problem = $state("");
  let setup = $state.raw(null); // how this copy of Millroom is reached, from /api/connect
  let failed = $state("");
  let adding = $state("");
  let typed = $state(null);
  let root = $derived(typed ?? data?.sessions.find((s) => s.connected && s.root)?.root ?? DEFAULT_ROOT);
  let command = $derived(setup?.command ?? projectCommand(root.trim() || DEFAULT_ROOT, location.origin));
  let here = $derived(setup?.clients.filter((c) => c.found) ?? []);
  let others = $derived((data?.sessions ?? []).filter((s) => s.connected && !CLIENTS.some(([id]) => s.client.toLowerCase().includes(id))));
  let clients = $derived([...(setup?.command ? [["claude-desktop", "Claude app"]] : []), ...CLIENTS].map(([id, name]) => ({
    id, name,
    state: id === "claude-desktop" ? null : data ? clientState(id, data) : { connected: false, text: problem ? "Unknown" : "Checking…" },
    config: clientConfig(id, command),
  })));
  let job = $derived(data?.job);

  async function add(client) {
    [adding, failed] = [client.id, ""];
    try {
      setup = await api("connect", { client: client.id });
    } catch (e) {
      failed = e.message;
    }
    adding = "";
  }

  api("connect").then((answer) => (setup = answer), (e) => (failed = e.message));

  $effect(() => {
    let timer, current = true;
    async function poll() {
      if (!document.hidden)
        try {
          const answer = await api("mcp", undefined, AbortSignal.timeout(10000));
          if (current) [data, problem] = [answer, ""];
        } catch (e) {
          if (current) [data, problem] = [null, e.message];
        }
      if (current) timer = setTimeout(poll, 2000);
    }
    poll();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  });
</script>

<h2>Make a part with Claude</h2>
<p>Describe the part in Claude, Cursor or Codex. The program is drafted and checked through Millroom, and opens here by itself.</p>
{#if setup?.own_computer}
  <h3>1. Connect</h3>
  {#each here as c (c.id)}
    <div class="card client">
      <b>{c.name}</b>
      {#if c.added}<span class="on">Millroom is added. Quit {c.name} completely and open it again.</span>
      {:else}<button type="button" class="go" disabled={!!adding} onclick={() => add(c)}>{adding === c.id ? "One moment" : "Add Millroom to " + c.name}</button>{/if}
    </div>
  {:else}<p>No Claude app, Cursor or Codex was found on this computer. Install one of them and open this page again, or connect by hand below.</p>{/each}
  {#if failed}<p class="warn" role="alert">{failed}</p>{/if}
  {#if here.length}<p class="dim">Adds one entry to the settings of that program and keeps a copy of the file as it was.</p>{/if}
  <h3>2. Ask for a part</h3>
  <p>Start a new chat and write what you want, with sizes in mm. For example:</p>
  {#each EXAMPLES as text (text)}<CopyBlock {text} label="prompt" />{/each}
{/if}
<p role="status" class={{ on: data?.connected, warn: problem }}>
  {problem ? "Connection state unknown · " + problem : !data ? "Looking for connected programs…" : data.connected ? data.connected + (data.connected === 1 ? " AI program is" : " AI programs are") + " connected now" : "No AI program is connected right now"}
</p>

<h3>Latest part from an agent {#if job}<small>Shown {ago(data.now - job.updated)}</small>{/if}</h3>
{#if job}
  {#if job.synthetic}<p class="warn">SYNTHETIC EXAMPLE · Not your measured setup.</p>{/if}
  <b>{job.title || "Untitled job"}</b>
  <p class="warn">{job.status || "Not reviewed"} · not approved to run</p>
  <p class="dim">{job.sha256 ? "SHA-256 " + job.sha256 : "No digest"}</p>
  <button type="button" onclick={() => session.go("live")}>Open preview</button>
  <button type="button" onclick={() => (location.hash = nav.href("playbook", "live"))}>Open playbook</button>
{:else if data}<p>No part from an agent since this app started.</p>{/if}

<h3>{setup?.own_computer ? "Connect by hand" : "Connect"}</h3>
{#each clients as c (c.id)}
  <details class="card">
    <summary>{c.name} {#if c.state}<span class={{ on: c.state.connected }}>{c.state.text}</span>{/if}</summary>
    <p>{FILES[c.id] ?? "Run once in a terminal, then start a new " + c.name + " session."}</p>
    <CopyBlock text={c.config} label={c.name + " config"} />
    {#if setup && !setup.command}<p>Opened in the Millroom project folder, {c.name} finds the project's own config. Approve millroom when asked.</p>{/if}
  </details>
{/each}
{#if others.length}<p>Also connected · {others.map((s) => s.client).join(", ")}</p>{/if}
{#if setup && !setup.command}
  <details class="card">
    <summary>Paths used in the config</summary>
    <Field label="Millroom project folder on the computer that runs the client" spellcheck="false" bind:value={() => root, (v) => (typed = v)} />
    <p>Previews go to this page's address · {location.origin}</p>
  </details>
{/if}
{#if setup && !setup.own_computer}
  <details class="card">
    <summary>Prompts to try</summary>
    {#each EXAMPLES as text (text)}<CopyBlock {text} label="prompt" />{/each}
  </details>
{/if}

<h3>What the agents did</h3>
<ol>
  {#each data?.activity ?? [] as row, i (i)}<li class={{ warn: !row.ok }}>{callLine(row, data.now)}</li>{:else}<li>No tool calls since this app started.</li>{/each}
</ol>

<style>
  .on { color: var(--ok); }
  .card { margin: 8px 0; padding: 4px 12px; border: 1px solid var(--line); }
  .card > summary span { margin-left: 8px; font-weight: 400; font-size: 14px; }
  .client { display: flex; flex-wrap: wrap; gap: 8px 14px; align-items: center; padding: 12px; }
  p, li { overflow-wrap: anywhere; line-height: 1.45; }
</style>
