import test from "node:test";
import assert from "node:assert/strict";
import { ago, callLine, clientConfig, clientState } from "../web/connect.mjs";

const url = "http://10.0.0.173:8765";

test("each client gets a config with this page as the target", () => {
  const cursor = JSON.parse(clientConfig("cursor", "/srv/cnc/", url)).mcpServers.millroom;
  assert.equal(cursor.command, "/srv/cnc/scripts/millroom");
  assert.deepEqual(cursor.args, ["mcp"]);
  assert.equal(cursor.env.MILLROOM_URL, url);
  for (const client of ["claude", "codex"]) {
    const line = clientConfig(client, "/srv/my cnc", url);
    assert.ok(line.startsWith(client + " mcp add"));
    assert.ok(line.includes("MILLROOM_URL=" + url));
    assert.ok(line.endsWith("-- '/srv/my cnc/scripts/millroom' mcp"));
  }
});

test("a client is connected only through a live session", () => {
  const session = { client: "claude-code", connected: false, seen: 40, calls: 2 };
  const data = { now: 100, sessions: [session] };
  assert.equal(clientState("codex", data).text, "Not detected");
  assert.deepEqual(clientState("claude", data), {
    connected: false,
    text: "Not connected · last seen 60 s ago",
  });
  session.connected = true;
  assert.equal(clientState("claude", data).text, "Connected · 2 calls");
});

test("activity lines show failures", () => {
  assert.equal(ago(600), "10 min ago");
  const row = { at: 99, client: "Codex", tool: "run_job", ok: false, status: null, title: null, detail: "No tool", ms: 1500 };
  assert.equal(callLine(row, 100), "just now · Codex · run_job · failed · No tool · 1.5 s");
});
