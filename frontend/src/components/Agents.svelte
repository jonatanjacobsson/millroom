<script>
  import { ago, callLine, clientConfig, CLIENTS, clientState, DEFAULT_ROOT } from "$web/connect.mjs";
  import { api } from "../lib/api.js";
  import { nav } from "../lib/nav.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import CopyBlock from "./CopyBlock.svelte";
  import Field from "./Field.svelte";

  const EXAMPLES = [
    "Use the millroom MCP server to make an example toolbox 300x150x100 and show it in Millroom.",
    "Use the millroom MCP server. 100x70x10 mm aluminium plate, centered 40x30 pocket 4 mm deep, four 6 mm through holes 8 mm from the edges. Ask me for anything missing.",
    "Use the millroom MCP server to draft a Lua script for action button 16 and check its syntax.",
  ];
  let data = $state.raw(null);
  let problem = $state("");
  let typed = $state(null);
  let root = $derived(typed ?? data?.sessions.find((s) => s.connected && s.root)?.root ?? DEFAULT_ROOT);
  let others = $derived((data?.sessions ?? []).filter((s) => s.connected && !CLIENTS.some(([id]) => s.client.toLowerCase().includes(id))));
  let clients = $derived(CLIENTS.map(([id, name]) => ({
    id, name,
    state: data ? clientState(id, data) : { connected: false, text: problem ? "Unknown" : "Checking…" },
    config: clientConfig(id, root.trim() || DEFAULT_ROOT, location.origin),
  })));
  let job = $derived(data?.job);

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

<h2>Agents</h2>
<p role="status" class={{ on: data?.connected, warn: problem }}>
  {problem ? "Connection state unknown · " + problem : !data ? "Checking MCP sessions…" : data.connected ? data.connected + (data.connected === 1 ? " MCP session" : " MCP sessions") + " connected to this page" : "No MCP client connected right now"}
</p>

<h3>Current job from MCP {#if job}<small>Shown {ago(data.now - job.updated)}</small>{/if}</h3>
{#if job}
  {#if job.synthetic}<p class="warn">SYNTHETIC EXAMPLE · Not your measured setup.</p>{/if}
  <b>{job.title || "Untitled job"}</b>
  <p class="warn">{job.status || "Not reviewed"} · not approved to run</p>
  <p class="dim">{job.sha256 ? "SHA-256 " + job.sha256 : "No digest"}</p>
  <button type="button" onclick={() => session.go("live")}>Open preview</button>
  <button type="button" onclick={() => (location.hash = nav.href("playbook", "live"))}>Open playbook</button>
{:else if data}<p>No job from MCP since this app started.</p>{/if}

<h3>Connect a client</h3>
<p>Describe the part in Cursor, Claude or Codex. The agent drafts and reviews through Millroom's MCP server, and the result opens here.</p>
{#each clients as c (c.id)}
  <details class="card">
    <summary>{c.name} <span class={{ on: c.state.connected }}>{c.state.text}</span></summary>
    <p>{c.id === "cursor" ? "Put this in ~/.cursor/mcp.json for every project, then enable millroom in Cursor's MCP settings." : "Run once in a terminal, then start a new " + c.name + " session."}</p>
    <CopyBlock text={c.config} label={c.name + " config"} />
    <p>Opened in the Millroom project folder, {c.name} finds the project's own config. Approve millroom when asked.</p>
  </details>
{/each}
{#if others.length}<p>Also connected · {others.map((s) => s.client).join(", ")}</p>{/if}
<details class="card">
  <summary>Paths used in the config</summary>
  <Field label="Millroom project folder on the computer that runs the client" spellcheck="false" bind:value={() => root, (v) => (typed = v)} />
  <p>Previews go to this page's address · {location.origin}</p>
</details>
<details class="card">
  <summary>Prompts to try</summary>
  {#each EXAMPLES as text (text)}<CopyBlock {text} label="prompt" />{/each}
</details>

<h3>MCP activity</h3>
<ol>
  {#each data?.activity ?? [] as row, i (i)}<li class={{ warn: !row.ok }}>{callLine(row, data.now)}</li>{:else}<li>No tool calls since this app started.</li>{/each}
</ol>

<style>
  .on { color: var(--ok); }
  .card { margin: 8px 0; padding: 4px 12px; border: 1px solid var(--line); }
  .card > summary span { margin-left: 8px; font-weight: 400; font-size: 14px; }
  p, li { overflow-wrap: anywhere; line-height: 1.45; }
</style>
