#!/usr/bin/env node
// Frame-by-frame recorder for the Millroom demo video.
//
//   node demo/record.mjs --workshop http://127.0.0.1:PORT --root TEMPCOPY --lang sv --out FRAMES_DIR
//
// It serves demo/stage next to the (proxied) workshop app on one origin, drives
// Chromium over the DevTools protocol with Node's built-in WebSocket, replaces the page clock
// with a fake one (performance.now, Date, requestAnimationFrame) and steps it by exactly 1/fps
// per frame. Every frame is then a pure function of the storyboard time, so the output is smooth
// and identical on a slow or a busy computer. Nothing here talks to a controller.
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { startProxy } from "./proxy.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const arg = (name, def) => {
  const i = process.argv.indexOf("--" + name);
  return i < 0 ? def : process.argv[i + 1] ?? true;
};
const LANG = arg("lang", "sv");
const WORKSHOP = arg("workshop");
const ROOT = arg("root");
const OUT = arg("out");
const FPS = Number(arg("fps", 30));
const STORY = arg("storyboard", path.join(HERE, "storyboard.json"));
const FROM = Number(arg("from", 0));
const TO = Number(arg("to", 1e9));
const EVERY = Number(arg("every", 1));
const QUALITY = Number(arg("quality", 92));
const SCALE = Number(arg("scale", 1));
if (!WORKSHOP || !ROOT || !OUT) {
  console.error("usage: record.mjs --workshop URL --root DIR --out DIR [--lang sv|en] [--fps 30] [--from S --to S]");
  process.exit(2);
}
const log = (...a) => console.error(`[record ${LANG}]`, ...a);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const sb = JSON.parse(fs.readFileSync(STORY, "utf8"));
const strings = JSON.parse(fs.readFileSync(path.join(HERE, "lang", LANG + ".json"), "utf8"));
const W = sb.size?.[0] ?? 1920, H = sb.size?.[1] ?? 1080;

// ---------------------------------------------------------------- proxy
let videoTime = 0;
const proxy = await startProxy(WORKSHOP, path.join(HERE, "stage"), () => videoTime);

// ---------------------------------------------------------------- browser
const chromium = ["chromium", "chromium-browser", "google-chrome"].find((b) => {
  try { execFileSync("which", [b], { stdio: "ignore" }); return true; } catch { return false; }
});
if (!chromium) { console.error("No chromium found"); process.exit(2); }
const dbgPort = 20000 + Math.floor(Math.random() * 20000);
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "millroom-demo-"));
const child = spawn(chromium, [
  "--headless=new", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--mute-audio",
  "--user-data-dir=" + profile, "--remote-debugging-port=" + dbgPort, `--window-size=${W},${H}`,
  "--force-device-scale-factor=1", "--enable-webgl", "--ignore-gpu-blocklist", "--use-gl=angle",
  "--use-angle=" + (process.env.DEMO_GL || "gl-egl"), "--enable-unsafe-swiftshader", "--disable-background-timer-throttling",
  "--disable-renderer-backgrounding", "--disable-backgrounding-occluded-windows", "--disable-features=Translate",
  "about:blank",
], { stdio: "ignore" });
const cleanup = () => { try { child.kill("SIGKILL"); } catch {} try { proxy.close(); } catch {} try { fs.rmSync(profile, { recursive: true, force: true }); } catch {} };
process.on("exit", cleanup);
for (const s of ["SIGINT", "SIGTERM"]) process.on(s, () => { cleanup(); process.exit(130); });

let pages;
for (let i = 0; i < 100; i++) {
  try { pages = await (await fetch(`http://127.0.0.1:${dbgPort}/json/list`)).json(); if (pages.find((p) => p.type === "page")) break; } catch {}
  await sleep(200);
}
const ws = new WebSocket(pages.find((p) => p.type === "page").webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
let mid = 0;
const pend = new Map();
ws.onmessage = (e) => {
  const m = JSON.parse(e.data);
  if (m.id && pend.has(m.id)) { const [ok, bad] = pend.get(m.id); pend.delete(m.id); m.error ? bad(new Error(m.error.message)) : ok(m.result); }
  else if (m.method === "Runtime.consoleAPICalled" && process.env.DEMO_DEBUG) console.error("[page]", m.params.args.map((a) => a.value ?? a.description).join(" "));
  else if (m.method === "Runtime.exceptionThrown") console.error("[page error]", m.params.exceptionDetails?.exception?.description || m.params.exceptionDetails?.text);
};
const cdp = (method, params = {}) => new Promise((ok, bad) => { const id = ++mid; pend.set(id, [ok, bad]); ws.send(JSON.stringify({ id, method, params })); });
const evaluate = async (expression) => {
  const r = await cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
  return r.result.value;
};

const CLOCK = `(() => {
  const top = window.top;
  if (window === top) {
    window.__clock = { t: 0, id: 0, q: new Map(), step(dt) {
      this.t += dt;
      const list = [...this.q]; this.q.clear();
      for (const [, [cb]] of list) { try { cb(this.t); } catch (e) { console.error(e && e.stack || e); } }
    } };
  }
  const C = top.__clock; if (!C) return;
  const BASE = Date.UTC(2026, 11, 22, 9, 0, 0);
  const RD = Date;
  class FD extends RD { constructor(...a) { if (a.length === 0) super(BASE + C.t); else super(...a); } static now() { return BASE + C.t; } }
  window.Date = FD;
  Performance.prototype.now = function () { return C.t; };
  window.requestAnimationFrame = (cb) => { const id = ++C.id; C.q.set(id, [cb]); return id; };
  window.cancelAnimationFrame = (id) => { C.q.delete(id); };
  window.confirm = () => true; // a dialog would stop the recording
  try { localStorage.setItem('millroom.lang', ${JSON.stringify(LANG)}); } catch {}
})();`;

async function post(where, job) {
  const r = await fetch(WORKSHOP + where, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ job: loadJob(job), replace: true }) });
  if (!r.ok) throw new Error("post failed " + where + " " + (await r.text()).slice(0, 200));
}
const JOBS = {};
function loadJob(name) {
  JOBS[name] ??= JSON.parse(fs.readFileSync(path.join(HERE, "jobs", name + ".json"), "utf8"));
  return structuredClone(JOBS[name]);
}
for (const name of sb.series || []) await post("/api/series", name);

await cdp("Page.enable");
await cdp("Runtime.enable");
await cdp("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: false });
await cdp("Page.addScriptToEvaluateOnNewDocument", { source: CLOCK });
await cdp("Page.navigate", { url: proxy.url + "/__demo/stage.html" });

const step = (ms) => evaluate(`window.__clock.step(${ms})`);
const frameEval = (frame, js) => evaluate(`__stage.eval(${JSON.stringify(frame)}, ${JSON.stringify(js)})`);
async function until(label, fn, maxSeconds = 60) {
  const t0 = Date.now();
  while (Date.now() - t0 < maxSeconds * 1000) {
    let ok = false;
    try { ok = await fn(); } catch {}
    if (ok) return true;
    await step(1000 / FPS);
    await sleep(120);
  }
  log("WARNING: timed out waiting for", label);
  return false;
}

await until("stage", () => evaluate("!!window.__stage && !!window.__clock && document.getElementById('f-app').contentDocument?.readyState === 'complete'"), 30);
const info = await evaluate(`__stage.init(${JSON.stringify(sb)}, ${JSON.stringify(strings)})`);
log("timeline", info.total.toFixed(1), "s", info.scenes.map((s) => `${s.id}@${s.start.toFixed(1)}`).join(" "));
if (sb.open) await frameEval("app", `location.hash = ${JSON.stringify(sb.open)}`);
for (const [frame, js] of Object.entries(sb.ready || {})) {
  await until("ready " + frame, () => frameEval(frame, js), 90);
}
// let both pages settle a few frames
for (let i = 0; i < 20; i++) { await step(1000 / FPS); await sleep(30); }

// ---------------------------------------------------------------- real MCP call
function runMcp(name, args) {
  return new Promise((resolve, reject) => {
    const t0 = Date.now();
    const p = spawn("scripts/millroom", ["mcp"], { cwd: ROOT, env: { ...process.env, MILLROOM_URL: WORKSHOP }, stdio: ["pipe", "pipe", "pipe"] });
    let buf = "";
    const waiting = new Map();
    p.stdout.on("data", (d) => {
      buf += d;
      let i;
      while ((i = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, i); buf = buf.slice(i + 1);
        try { const m = JSON.parse(line); waiting.get(m.id)?.(m); } catch {}
      }
    });
    const rpc = (m) => new Promise((r) => { if (m.id) waiting.set(m.id, r); p.stdin.write(JSON.stringify(m) + "\n"); if (!m.id) r(); });
    (async () => {
      await rpc({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2024-11-05", capabilities: {}, clientInfo: { name: "demo-recorder", version: "1" } } });
      await rpc({ jsonrpc: "2.0", method: "notifications/initialized" });
      const t1 = Date.now();
      const r = await rpc({ jsonrpc: "2.0", id: 2, method: "tools/call", params: { name, arguments: args } });
      p.stdin.end(); p.kill();
      resolve({ response: r, ms: Date.now() - t1, total: Date.now() - t0 });
    })().catch(reject);
  });
}
// The card shows the real arguments, with long values replaced by a marked ellipsis.
function shortArgs(args) {
  const a = structuredClone(args);
  const j = a.job;
  if (j) {
    if (Array.isArray(j.operations)) j.operations = `… ${j.operations.length} operations …`;
    if (j.tool && typeof j.tool === "object") j.tool = "… " + (j.tool.name || "tool") + " …";
  }
  return JSON.stringify(a, null, 2);
}
async function liveSource() {
  try { return (await (await fetch(WORKSHOP + "/api/live")).json()).source || ""; } catch { return ""; }
}
function lineDiff(before, after, at) {
  const a = before.split("\n"), b = after.split("\n");
  if (a.length !== b.length) return null;
  const changed = a.map((x, i) => (x !== b[i] ? i : -1)).filter((i) => i >= 0);
  if (!changed.length) return null;
  const n = at ? at - 1 : changed[changed.length - 1];
  const i = [...changed].reverse().find((k) => k <= n) ?? changed[0];
  const L = (k) => "L" + (k + 1) + "  ";
  const rows = [["del", L(i) + a[i]], ["add", L(i) + b[i]]];
  if (n !== i) rows.push(["ctx", L(n) + a[n]]);
  rows.push(["ctx", `… ${changed.length} lines changed in all`]);
  return rows;
}
function buildCapture(name, args, res, extra = {}) {
  const r = res.response.result;
  const body = r.structuredContent || JSON.parse(r.content[0].text);
  const review = body.mill_review || {};
  const rep = body.report || {};
  const missing = body.missing_profile || review.missing || [];
  const loop = body.validation_loop;
  const finds = (rep.findings || review.findings || []).filter((f) => f.lines).map((f) => ({ message: f.message, lines: String(f.lines).split(/[ ,]+/)[0] }));
  const rows = [["status", String(body.status), /BLOCKED/.test(body.status) ? "blk" : ""]];
  if (name === "preview_live") {
    rows.push(["previewed", `${body.previewed} · seq ${body.seq}`]);
    rows.push(["note", String(body.note || "")]);
  } else if (name === "draft_nc") {
    for (const f of finds) rows.push(["finding", `${f.lines} ${f.message}`, "blk"]);
    rows.push(["mill_review", `${review.status} · authorized: ${review.authorized}`]);
    rows.push([`missing_profile (${missing.length})`, missing.join(", ")]);
  } else {
    rows.push(["validation_loop", String(loop.result), loop.result === "NO COLLISIONS FOUND" ? "ok" : "blk"]);
    for (const x of loop.rounds) rows.push(["round " + x.round, `${x.findings} findings` + (x.change ? " · " + x.change : "")]);
    rows.push(["mill_review", `${review.status} · authorized: ${review.authorized}`]);
    rows.push([`missing_profile (${missing.length})`, missing.join(", ")]);
    rows.push(["next", String(loop.next)]);
  }
  const lines = finds.length ? Number(finds[0].lines.slice(1)) : 0;
  const vars = {
    ops: String((body.job?.operations || []).length), moves: String(review.moves ?? rep.moves ?? ""), status: String(body.status),
    nmissing: String(missing.length), nfind: String(loop ? loop.rounds[0].findings : finds.length),
    line: String(lines || ""), finding: finds[0]?.message || "", change: loop?.rounds?.find((x) => x.change)?.change || "",
    nrounds: String(loop ? loop.rounds.length : ""), result: loop ? loop.result : "",
  };
  const m = /from ([\d.]+) to ([\d.]+) mm/.exec(vars.change);
  vars.clearFrom = m ? m[1] : ""; vars.clearTo = m ? m[2] : "";
  return { rows, vars, name, argsText: shortArgs(args), argsNote: Object.values(args).some((v) => v && v.operations) ? "shortened" : "", isError: !!r.isError, status: body.status, sha256: review.sha256, line: lines, ...extra };
}

// ---------------------------------------------------------------- frame loop
const total = info.total;
const nFrames = Math.round(total * FPS);
fs.mkdirSync(OUT, { recursive: true });
for (const f of fs.readdirSync(OUT)) if (f.endsWith(".jpg")) fs.rmSync(path.join(OUT, f));
const hostActions = [];
for (const s of info.scenes) {
  const def = sb.scenes.find((x) => x.id === s.id);
  (def.actions || []).forEach((a, i) => { if (a.host) hostActions.push({ ...a, cid: a.id, abs: s.start + a.t, scene: def, start: s.start, id: s.id + ":h" + i, done: false }); });
}
hostActions.sort((a, b) => a.abs - b.abs);
const mcps = []; // {id, tool, promise, tReady, args, before}
let lastFinding = 0;
let orbit = null;
let wheel = null;

async function mouse(type, x, y, buttons = 0, button = "left") {
  await cdp("Input.dispatchMouseEvent", { type, x, y, button: type === "mouseMoved" && !buttons ? "none" : button, buttons, clickCount: type === "mouseMoved" ? 0 : 1 });
}

const t0 = Date.now();
let saved = 0;
for (let f = 0; f < nFrames; f++) {
  const t = f / FPS;
  videoTime = t;
  // host actions
  for (const a of hostActions) {
    if (a.done || t + 1e-9 < a.abs) continue;
    a.done = true;
    if (a.do === "mcp") {
      const job = loadJob(a.job);
      if (a.jobBrief) job.brief = strings[a.jobBrief];
      const syn = a.synthetic === false ? {} : { synthetic: true };
      const args = a.tool === "run_job" ? { job, ...syn, preview: true } : { job, ...syn };
      const cap = { ready: false, t: a.start + a.readyAt, name: a.tool, argsText: shortArgs(args), argsNote: "shortened", rows: [], vars: {} };
      await evaluate(`__stage.setCapture(${JSON.stringify(a.cid)}, ${JSON.stringify(cap)})`);
      const before = await liveSource();
      const m = { id: a.cid, tool: a.tool, tReady: a.start + a.readyAt, args, before };
      m.promise = runMcp(a.tool, args);
      m.promise.then((res) => { m.res = res; }, (e) => { m.err = e; });
      mcps.push(m);
      log("MCP", a.tool, "started at", t.toFixed(2));
    } else if (a.do === "post") {
      await post(a.path, a.job);
    } else if (a.do === "machine") {
      Object.assign(proxy.machine, a.set, a.set.run && { run: { since: t, ...a.set.run } });
    } else if (a.do === "wait") {
      const ok = await until("wait " + a.js, () => frameEval(a.frame || a.scene.frame, a.js), a.max ?? 60);
      if (!ok && a.required) throw new Error("required wait failed: " + a.js);
    } else if (a.do === "wheel") {
      const p = await evaluate(`__stage.where(${JSON.stringify(a.frame || a.scene.frame)}, ${JSON.stringify({ sel: a.sel })})`);
      wheel = { ...a, t0: a.abs, p, sent: 0 };
      await mouse("mouseMoved", p.x, p.y);
    } else if (a.do === "orbit") {
      orbit = { ...a, t0: a.abs };
      const p = await evaluate(`__stage.where(${JSON.stringify(a.frame || a.scene.frame)}, ${JSON.stringify({ sel: a.sel })})`);
      orbit.p = p;
      await mouse("mouseMoved", p.x, p.y);
      await mouse("mousePressed", p.x, p.y, 1);
    }
  }
  if (wheel) {
    const u = Math.min(1, (t - wheel.t0) / wheel.dur);
    const e = u < 0.5 ? 4 * u * u * u : 1 - Math.pow(-2 * u + 2, 3) / 2;
    const d = wheel.dy * e - wheel.sent;
    if (Math.abs(d) >= 1) { await cdp("Input.dispatchMouseEvent", { type: "mouseWheel", x: wheel.p.x, y: wheel.p.y, deltaX: 0, deltaY: d }); wheel.sent += d; }
    if (u >= 1) wheel = null;
  }
  if (orbit) {
    const u = (t - orbit.t0) / orbit.dur;
    if (u >= 1) { await mouse("mouseReleased", orbit.p.x + orbit.dx, orbit.p.y, 0); orbit = null; }
    else {
      const e = u < 0.15 ? (u * u) / (2 * 0.15) / (1 - 0.15 / 2) : (u - 0.15 / 2) / (1 - 0.15 / 2);
      await mouse("mouseMoved", orbit.p.x + orbit.dx * Math.min(1, e), orbit.p.y + (orbit.dy || 0) * Math.min(1, e), 1);
    }
  }
  for (const m of mcps) {
    if (m.finished || t + 1e-9 < m.tReady) continue;
    await m.promise.catch(() => {});
    if (m.err) throw m.err;
    const cap = { ...buildCapture(m.tool, m.args, m.res), ready: true, t: m.tReady };
    if (m.tool === "run_job") cap.diff = lineDiff(m.before, await liveSource(), lastFinding);
    if (cap.line) lastFinding = cap.line;
    m.finished = true;
    m.captured = cap;
    await evaluate(`__stage.setCapture(${JSON.stringify(m.id)}, ${JSON.stringify(cap)})`);
    log("MCP result", m.tool, cap.status, "in", m.res.ms, "ms");
    if (cap.isError) throw new Error("MCP call failed: " + JSON.stringify(m.res.response.result));
  }
  await step(1000 / FPS);
  await evaluate(`__stage.frame(${t})`);
  await step(0);
  if (t >= FROM && t <= TO && f % EVERY === 0) {
    const shot = await cdp("Page.captureScreenshot", { format: "jpeg", quality: QUALITY, optimizeForSpeed: true, ...(SCALE !== 1 ? { clip: { x: 0, y: 0, width: W, height: H, scale: SCALE } } : {}) });
    fs.writeFileSync(path.join(OUT, String(f).padStart(6, "0") + ".jpg"), Buffer.from(shot.data, "base64"));
    saved++;
  }
  if (f % 60 === 0) log(`frame ${f}/${nFrames} t=${t.toFixed(1)}s · ${((Date.now() - t0) / 1000).toFixed(0)}s elapsed`);
}
if (mcps.some((m) => m.captured)) {
  fs.writeFileSync(path.join(OUT, "..", `mcp-capture-${LANG}.json`), JSON.stringify({
    note: "Real MCP calls and answers recorded for the demo. Synthetic job. Arguments are shown in full here.",
    calls: mcps.filter((m) => m.captured).map((m) => ({ id: m.id, tool: m.tool, arguments: m.args, status: m.captured.status, sha256: m.captured.sha256, rows: m.captured.rows, diff: m.captured.diff || null, response: sanitize(m.res.response.result) })),
  }, null, 2));
}
function sanitize(r) {
  const text = JSON.stringify(r).replace(/http:\/\/127\.0\.0\.1:\d+/g, "http://127.0.0.1:PORT");
  return JSON.parse(text);
}
fs.writeFileSync(path.join(OUT, "..", `timeline-${LANG}.json`), JSON.stringify({ fps: FPS, total, scenes: info.scenes, frames: nFrames }, null, 2));
log(`done: ${saved} frames saved in ${((Date.now() - t0) / 1000).toFixed(0)} s`);
cleanup();
process.exit(0);
