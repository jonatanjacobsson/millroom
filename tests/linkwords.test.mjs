import assert from "node:assert/strict";
import test from "node:test";
import { linkView } from "../frontend/src/lib/linkwords.js";

const offer = { version: "3.00", bytes: 14094001, from: "www.masso.com.au" };
const link = (phase, rest) => ({ software: "v6", own: true, phase, offer, system: "linux aarch64", trouble: null, ...rest });
const asks = (connection, rest) => ({ connected: false, backend: "link3", host: "192.168.1.50", error: "x", machine: { connection, ...rest } });
const see = (l, s = null) => ["sv", "en"].map((lang) => linkView(l, s, lang));

test("every state has a title and a text in both languages, and what to do", () => {
  const all = [
    [link("off", { software: null, own: false }), null, "choose", "choose"],
    [link("unsupported", { offer: null }), null, "unsupported", ""],
    [link("none"), null, "none", "fetch"],
    [link("none", { trouble: { code: "wrong_file", text: "exact" } }), null, "none", "fetch"],
    [link("fetching", { percent: 42 }), null, "fetching", "cancel"],
    [link("starting"), null, "starting", ""],
    [link("paused"), null, "paused", "connect"],
    [link("failed", { trouble: { code: "ended", text: "exact" } }), null, "failed", "start"],
    [link("failed", { trouble: { code: "changed", text: "exact" } }), null, "failed", "again"],
    [link("failed", { trouble: { code: "system", text: "exact" } }), null, "failed", ""],
    [link("running"), { connected: false, backend: "link3", error: "not known", machine: null }, "machine", "machine"],
    [link("running"), asks("pin_required", { code_wait_s: 30 }), "wrong_code", "machine"],
    [link("running"), asks("no_pin"), "no_code", "machine"],
    [link("running"), asks("other_client", { held_by: "192.168.1.9" }), "held", ""],
    [link("running"), asks("offline"), "offline", ""],
    [link("running"), asks("connecting"), "connecting", ""],
  ];
  for (const [l, s, key, act] of all) {
    const [sv, en] = see(l, s);
    assert.deepEqual([sv.key, sv.act, en.key, en.act], [key, act, key, act]);
    for (const v of [sv, en]) assert.ok(v.title && v.text && !/undefined|null|NaN/.test(v.title + v.text + (v.button ?? "")), JSON.stringify(v));
    assert.notEqual(sv.title, en.title);
    assert.notEqual(sv.text, en.text);
  }
});

test("the button names the source and the size", () => {
  const [sv, en] = see(link("none"));
  assert.equal(sv.button, "Hämta MASSO Link 3.00 från www.masso.com.au (14 MB)");
  assert.equal(en.button, "Fetch MASSO Link 3.00 from www.masso.com.au (14 MB)");
});

test("a wait after wrong codes, and who holds the machine, are told", () => {
  assert.match(see(link("running"), asks("pin_required", { code_wait_s: 30 }))[1].text, /in 30 s/);
  assert.match(see(link("running"), asks("other_client", { held_by: "192.168.1.9" }))[0].text, /192\.168\.1\.9/);
});

test("nothing is said when all is well, nor for software v5", () => {
  assert.deepEqual(see(link("running"), { connected: true, backend: "link3" }), [null, null]);
  assert.deepEqual(see(link("off", { software: "v5", own: false })), [null, null]);
});
