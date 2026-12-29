// How agents connect over MCP, and what their sessions report.
export const DEFAULT_ROOT = "/path/to/millroom";
export const CLIENTS = [
  ["cursor", "Cursor"],
  ["claude", "Claude Code"],
  ["codex", "Codex"],
];
// Windows paths go between double quotes, which both of its shells read.
const quote = (text) =>
  /^[\w@%+=:,./-]+$/.test(text) ? text
    : /^[A-Za-z]:\\/.test(text) ? '"' + text + '"'
    : "'" + text.replaceAll("'", "'\\''") + "'";

// command: {command, args, env} from the app that says how it is started, or the program in a project folder.
export function clientConfig(client, command) {
  const env = Object.entries(command.env ?? {});
  if (client === "cursor" || client === "claude-desktop")
    return JSON.stringify({ mcpServers: { millroom: command } }, null, 2);
  const flag = client === "codex" ? " --env " : " -e ";
  return (client === "codex" ? "codex mcp add millroom" : "claude mcp add --scope user millroom") +
    env.map(([key, value]) => flag + quote(key + "=" + value)).join("") +
    " -- " + [command.command, ...command.args].map(quote).join(" ");
}

export const projectCommand = (root, url) => ({
  command: root.replace(/\/+$/, "") + "/scripts/millroom",
  args: ["mcp"],
  env: { MILLROOM_URL: url },
});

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
