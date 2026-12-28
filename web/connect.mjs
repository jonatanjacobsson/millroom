// F5: how agents connect over MCP, and what their sessions report.
const $ = (id) => document.getElementById(id);

export const DEFAULT_ROOT = "/path/to/millroom";
export const CLIENTS = [
  ["cursor", "Cursor"],
  ["claude", "Claude"],
  ["codex", "Codex"],
];
const EXAMPLES = [
  "Use the millroom MCP server to make an example toolbox 300x150x100 and show it in Millroom.",
  "Use the millroom MCP server. 100x70x10 mm aluminium plate, centered 40x30 pocket 4 mm deep, four 6 mm through holes 8 mm from the edges. Ask me for anything missing.",
  "Use the millroom MCP server to draft a Lua script for action button 16 and check its syntax.",
];

const quote = (text) =>
  /^[\w@%+=:,./-]+$/.test(text) ? text : "'" + text.replaceAll("'", "'\\''") + "'";

export function clientConfig(client, root, url) {
  const script = root.replace(/\/+$/, "") + "/scripts/millroom";
  if (client === "claude")
    return "claude mcp add --scope user millroom -e " + quote("MILLROOM_URL=" + url) +
      " -- " + quote(script) + " mcp";
  if (client === "codex")
    return "codex mcp add millroom --env " + quote("MILLROOM_URL=" + url) +
      " -- " + quote(script) + " mcp";
  return JSON.stringify(
    { mcpServers: { millroom: { command: script, args: ["mcp"], env: { MILLROOM_URL: url } } } },
    null,
    2,
  );
}

export function ago(seconds) {
  if (seconds < 5) return "just now";
  if (seconds < 90) return Math.round(seconds) + " s ago";
  if (seconds < 5400) return Math.round(seconds / 60) + " min ago";
  return Math.round(seconds / 3600) + " h ago";
}

// "Connected" comes only from a session whose server process is still reporting.
export function clientState(client, data) {
  const mine = data.sessions.filter((s) => s.client.toLowerCase().includes(client));
  const live = mine.filter((s) => s.connected);
  if (live.length) {
    const calls = live.reduce((n, s) => n + s.calls, 0);
    return {
      connected: true,
      text: "Connected" + (live.length > 1 ? " · " + live.length + " sessions" : "") +
        " · " + calls + (calls === 1 ? " call" : " calls"),
    };
  }
  return {
    connected: false,
    text: mine.length ? "Not connected · last seen " + ago(data.now - mine[0].seen) : "Not detected",
  };
}

export function callLine(row, now) {
  return [
    ago(now - row.at),
    row.client,
    row.tool,
    row.ok ? row.status || "done" : "failed",
    row.title,
    row.detail,
    row.ms === null ? null : (row.ms / 1000).toFixed(1) + " s",
  ].filter(Boolean).join(" · ");
}

function node(tag, text, className) {
  const e = document.createElement(tag);
  if (text) e.textContent = text;
  if (className) e.className = className;
  return e;
}

// The LAN address is plain HTTP, where navigator.clipboard does not exist.
async function copy(text) {
  if (navigator.clipboard) return navigator.clipboard.writeText(text);
  const area = node("textarea");
  area.value = text;
  area.style.cssText = "position:fixed;opacity:0";
  document.body.append(area);
  area.select();
  const done = document.execCommand("copy");
  area.remove();
  if (!done) throw Error("Copy was refused. Select the text instead.");
}

function copyBlock(read, label) {
  const row = node("div", "", "mcpCopy");
  const code = node("pre", read());
  const button = node("button", "Copy");
  button.type = "button";
  button.setAttribute("aria-label", "Copy " + label);
  button.onclick = async () => {
    try {
      await copy(code.textContent);
      button.textContent = "Copied";
    } catch (e) {
      $("notice").textContent = e.message;
    }
    setTimeout(() => (button.textContent = "Copy"), 1500);
  };
  row.append(code, button);
  return { row, refresh: () => (code.textContent = read()) };
}

export function mountConnect({ api, go }) {
  const url = location.origin;
  let edited = false,
    busy = false,
    jobKey = "";
  const blocks = [];
  const states = {};
  $("mcpUrl").textContent = url;
  $("mcpRoot").value = DEFAULT_ROOT;
  for (const [id, name] of CLIENTS) {
    const box = node("details", "", "mcpClient"),
      head = node("summary"),
      state = node("span", "Checking…", "mcpState");
    head.append(node("b", name), state);
    const block = copyBlock(
      () => clientConfig(id, $("mcpRoot").value.trim() || DEFAULT_ROOT, url),
      name + " config",
    );
    blocks.push(block);
    box.append(
      head,
      node("p", id === "cursor"
        ? "Put this in ~/.cursor/mcp.json for every project, then enable millroom in Cursor's MCP settings."
        : "Run once in a terminal, then start a new " + name + " session."),
      block.row,
      node("p", "Opened in the Millroom project folder, " + name +
        " finds the project's own config. Approve millroom when asked."),
    );
    states[id] = state;
    $("mcpClients").append(box);
  }
  $("mcpRoot").oninput = () => {
    edited = true;
    blocks.forEach((b) => b.refresh());
  };
  $("mcpExamples").append(...EXAMPLES.map((text) => copyBlock(() => text, "prompt").row));

  function showJob(job, now) {
    const key = JSON.stringify(job);
    $("mcpJobAge").textContent = job ? "Shown " + ago(now - job.updated) : "";
    if (key === jobKey) return;
    jobKey = key;
    const box = $("mcpJob");
    if (!job) {
      box.replaceChildren(node("p", "No job from MCP since this app started."));
      return;
    }
    const row = node("div", "", "row");
    for (const [n, text] of [[2, "Open preview · F2"], [8, "Open playbook · F8"]]) {
      const b = node("button", text);
      b.type = "button";
      b.onclick = () => go(n);
      row.append(b);
    }
    box.replaceChildren(
      ...(job.synthetic ? [node("p", "SYNTHETIC EXAMPLE · Not your measured setup.", "synthetic")] : []),
      node("b", job.title || "Untitled job"),
      node("p", (job.status || "Not reviewed") + " · not approved to run", "warn"),
      node("p", job.sha256 ? "SHA-256 " + job.sha256 : "No digest"),
      row,
    );
  }

  async function refresh() {
    if (busy || $("harness").hidden || document.hidden) return;
    busy = true;
    try {
      const data = await api("mcp");
      $("mcpStatus").textContent = data.connected
        ? data.connected + (data.connected === 1 ? " MCP session" : " MCP sessions") + " connected to this page"
        : "No MCP client connected right now";
      $("mcpStatus").classList.toggle("on", data.connected > 0);
      for (const [id] of CLIENTS) {
        const s = clientState(id, data);
        states[id].textContent = s.text;
        states[id].classList.toggle("on", s.connected);
      }
      const others = data.sessions.filter(
        (s) => s.connected && !CLIENTS.some(([id]) => s.client.toLowerCase().includes(id)),
      );
      $("mcpOthers").textContent = others.length
        ? "Also connected · " + others.map((s) => s.client).join(", ")
        : "";
      const root = data.sessions.find((s) => s.connected && s.root)?.root;
      if (!edited && root && $("mcpRoot").value !== root) {
        $("mcpRoot").value = root;
        blocks.forEach((b) => b.refresh());
      }
      showJob(data.job, data.now);
      $("mcpFeed").replaceChildren(
        ...(data.activity.length
          ? data.activity.map((r) => node("li", callLine(r, data.now), r.ok ? "" : "warn"))
          : [node("li", "No tool calls since this app started.")]),
      );
    } catch (e) {
      $("mcpStatus").textContent = "Connection state unknown · " + e.message;
      $("mcpStatus").classList.remove("on");
      for (const [id] of CLIENTS) {
        states[id].textContent = "Unknown";
        states[id].classList.remove("on");
      }
    } finally {
      busy = false;
    }
  }
  setInterval(refresh, 2000);
  refresh();
  return refresh;
}
