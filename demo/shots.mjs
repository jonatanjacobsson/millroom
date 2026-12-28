#!/usr/bin/env node
// Pictures of the app for the README, made from the demo jobs on a local server with empty data.
//   demo/render.sh --shots   all pictures -> docs/images/
//   node demo/shots.mjs --workshop http://127.0.0.1:PORT --out DIR [--only NAME,NAME]
// Each entry of demo/shots.json is one picture: a job to publish or save first, an address, JS steps and a wait.
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { startProxy } from "./proxy.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const arg = (n, d) => { const i = process.argv.indexOf("--" + n); return i < 0 ? d : process.argv[i + 1]; };
const APP = arg("workshop"), OUT = arg("out", "docs/images"), ONLY = arg("only", "").split(",").filter(Boolean);
const LIST = JSON.parse(fs.readFileSync(arg("list", path.join(HERE, "shots.json")), "utf8"));
if (!APP) { console.error("usage: shots.mjs --workshop URL [--out DIR] [--only NAME]"); process.exit(2); }
const { url: VIEW, machine } = await startProxy(APP, path.join(HERE, "stage"));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const chromium = ["chromium", "chromium-browser", "google-chrome-stable"].find((b) => { try { execFileSync("which", [b], { stdio: "ignore" }); return true; } catch { return false; } });
const port = 20000 + Math.floor(Math.random() * 20000), profile = fs.mkdtempSync(path.join(os.tmpdir(), "millroom-shots-"));
const child = spawn(chromium, ["--headless=new", "--hide-scrollbars", "--no-first-run", "--user-data-dir=" + profile, "--remote-debugging-port=" + port, "--enable-webgl", "--ignore-gpu-blocklist", "--use-gl=angle", "--use-angle=" + (process.env.DEMO_GL || "gl-egl"), "--enable-unsafe-swiftshader", "about:blank"], { stdio: "ignore" });
process.on("exit", () => { child.kill("SIGKILL"); fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5 }); });
let page;
for (let i = 0; i < 100 && !page; i++) { try { page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((p) => p.type === "page"); } catch {} await sleep(100); }
const ws = new WebSocket(page.webSocketDebuggerUrl), waiting = new Map(); let n = 0;
await new Promise((r) => (ws.onopen = r));
ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.method === "Runtime.exceptionThrown") console.error("[page error]", m.params.exceptionDetails.exception?.description); waiting.get(m.id)?.(m); waiting.delete(m.id); };
const cdp = (method, params = {}) => new Promise((ok, bad) => { waiting.set(++n, (m) => (m.error ? bad(new Error(m.error.message)) : ok(m.result))); ws.send(JSON.stringify({ id: n, method, params })); });
const run = async (js) => { const r = await cdp("Runtime.evaluate", { expression: js, awaitPromise: true, returnByValue: true, userGesture: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
const until = async (js, name) => { for (let i = 0; i < 300; i++) { if (await run(js).catch(() => false)) return; await sleep(200); } throw new Error(name + ": waited too long for " + js); };
const post = async (where, body) => { const r = await fetch(APP + where, { method: "POST", headers: { "content-type": "application/json", origin: APP }, body: JSON.stringify(body) }); if (!r.ok) throw new Error(where + " " + r.status + " " + (await r.text()).slice(0, 300)); return r.json(); };

// In the page: press the button or link with this text, choose a view, move the slider (0 to 1).
const HELP = `window.press=(t,q="button,a,summary,label")=>{const e=[...document.querySelectorAll(q)].find((x)=>x.offsetParent&&x.textContent.trim().startsWith(t));if(!e)throw new Error("nothing to press: "+t);e.click()};
window.view=(v)=>{const s=document.querySelector(".view select");s.value=v;s.dispatchEvent(new Event("change",{bubbles:true}))};
window.confirm=()=>true;
window.slide=(u)=>{const s=document.querySelector(".track input[type=range]");s.value=u*s.max;s.dispatchEvent(new Event("input",{bubbles:true}))};`;
await cdp("Page.enable"); await cdp("Runtime.enable");
fs.mkdirSync(OUT, { recursive: true });
const job = (name) => JSON.parse(fs.readFileSync(path.join(HERE, "jobs", name + ".json"), "utf8"));
for (const s of LIST) {
  for (const name of s.series || []) await post("/api/series", { job: job(name), replace: true });
  if (ONLY.length && !ONLY.includes(s.name)) continue;
  if (s.live) await post("/api/live", { job: job(s.live) });
  machine.connected = !!s.run; // simulated, see proxy.mjs
  await cdp("Emulation.setDeviceMetricsOverride", { width: s.width || 1440, height: s.height || 900, deviceScaleFactor: s.scale || 1, mobile: !!s.mobile });
  await cdp("Page.navigate", { url: "about:blank" });
  await cdp("Page.navigate", { url: VIEW + "/" + (s.at || "") });
  await until(`document.querySelector("footer")?.dataset.ready === "true"`, s.name);
  await run(HELP); await sleep(1200);
  for (const js of s.do || []) { await run(js); await sleep(s.pause || 700); }
  if (s.run) { machine.run = { since: Date.now() / 1000, ...s.run }; await run("press('Follow the cut')"); }
  if (s.wait) await until(s.wait, s.name);
  await sleep(1200);
  const shot = await cdp("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(path.join(OUT, s.name + ".png"), Buffer.from(shot.data, "base64"));
  console.log(s.name);
}
process.exit(0);
