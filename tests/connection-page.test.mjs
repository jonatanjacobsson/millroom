// The Connection part drawn without a browser, for every state of MASSO Link. Needs the packages in frontend/.
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { after, before, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const frontend = fileURLToPath(new URL("../frontend/", import.meta.url));
const skip = !existsSync(frontend + "node_modules/vite") && "npm --prefix frontend ci first";
const offer = { version: "3.00", bytes: 14094001, from: "www.masso.com.au", terms: "https://www.masso.com.au/terms-and-conditions/" };
let vite, draw, link, machine;

before(async () => {
  if (skip) return;
  globalThis.location = new URL("http://127.0.0.1:8765/");
  const need = createRequire(frontend + "package.json");
  const { createServer } = await import(pathToFileURL(need.resolve("vite")));
  vite = await createServer({ root: frontend, configFile: frontend + "vite.config.js", server: { middlewareMode: true, watch: null, hmr: false, ws: false }, appType: "custom", logLevel: "error" });
  const load = (path) => vite.ssrLoadModule(path);
  const { render } = await load("svelte/server");
  const page = (await load("/src/components/Connection.svelte")).default;
  ({ link } = await load("/src/lib/link.svelte.js"));
  ({ machine } = await load("/src/lib/machine.svelte.js"));
  draw = (now, session, lang = "en") => {
    link.now = { software: "v6", own: true, fixed: false, phase: "running", trouble: null, percent: null, offer, installed: null, system: "linux x86_64", ...now };
    link.lang = lang;
    machine.link = { connected: false, auto: true, backend: "link3", host: "192.168.1.50", ...session };
    return render(page, { props: {} }).body.replace(/<!--.*?-->/gs, "");
  };
});
after(() => vite?.close());

test("a new user first says which software the machine has, and sees no other fields", { skip }, () => {
  const html = draw({ software: null, own: false, phase: "off" }, { backend: undefined });
  assert.match(html, /Which software does your MASSO have\?/);
  assert.match(html, /Version 5<\/button>[^]*Version 6<\/button>/);
  assert.doesNotMatch(html, /Address of the machine/);
  assert.match(draw({ software: null, own: false, phase: "off" }, {}, "sv"), /<section lang="sv"[^]*Vilken programvara har din MASSO\?/);
});

test("the fetch button names source and size, with the terms beside it and an installed copy as the other way", { skip }, () => {
  const html = draw({ phase: "none", installed: "/opt/masso-link" });
  assert.match(html, /<button[^>]*>Fetch MASSO Link 3\.00 from www\.masso\.com\.au \(14 MB\)<\/button>/);
  assert.match(html, /href="https:\/\/www\.masso\.com\.au\/terms-and-conditions\/"/);
  assert.match(html, /value="\/opt\/masso-link"/);
  assert.match(draw({ phase: "fetching", percent: 42 }), /<progress max="100" value="42"[^]*Stop<\/button>/);
});

test("address and code are asked for when MASSO Link runs, and the code field starts empty", { skip }, () => {
  for (const session of [{ error: "not known", machine: null }, { error: "wrong", machine: { connection: "pin_required" } }]) {
    const html = draw({}, session);
    assert.match(html, /Address of the machine/);
    assert.match(html, /<span>Access code<\/span>\s*<input[^>]*autocomplete="off"[^>]*value=""/);
    assert.equal(html.match(/<span>Access code/g).length, 1);
  }
  assert.doesNotMatch(draw({}, { error: "x", machine: null }), /not encrypted/);
});

test("software v5 keeps its address field, and has none of MASSO Link", { skip }, () => {
  const html = draw({ software: "v5", own: false, phase: "off" }, { backend: undefined });
  assert.match(html, /Connect to this address/);
  assert.doesNotMatch(html, /Access code|Fetch MASSO/);
});

test("arm64 is told plainly", { skip }, () => {
  const html = draw({ phase: "unsupported", offer: null, system: "linux aarch64" });
  assert.match(html, /There is no MASSO Link for this computer[^]*linux aarch64/);
  assert.doesNotMatch(html, /Fetch MASSO/);
});

test("a server whose settings decided does not offer the choice", { skip }, () => {
  const html = draw({ fixed: true }, { connected: true, status: { active: 0, prompt: 1 }, machine: { state: "ready", connection: "connected" } });
  assert.match(html, /The settings of the server say that the machine has V6/);
  assert.doesNotMatch(html, /Version 5<\/button>/);
});
