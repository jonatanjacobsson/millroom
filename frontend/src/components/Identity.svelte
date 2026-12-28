<script>
  import { machine } from "../lib/machine.svelte.js";
  import { api } from "../lib/api.js";
  import Field from "./Field.svelte";

  // The operator's own notes, kept in this browser under the same name as in the old app.
  const KEY = "millroom.controllerObservation";
  const LEVELS = ["", "Core", "Advanced", "Professional"];
  const LUA = [["", "Unverified"], ["not-shown", "Custom Scripts not shown"], ["scripts-visible", "Custom Scripts visible"], ["professional-513", "Professional and software 5.13 or later"]];
  const BLANK = { serial: "", firmware: "", software_level: "", lua_entitlement: "", recorded_at: "" };
  const clip = (v, max = 80) => String(v ?? "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, max);
  const shown = (v) => (v == null || v === "" ? "Unverified" : String(v));

  function read() {
    try {
      const raw = JSON.parse(localStorage.getItem(KEY)) ?? {};
      return {
        serial: clip(raw.serial),
        firmware: clip(raw.firmware),
        software_level: LEVELS.includes(raw.software_level) ? raw.software_level : "",
        lua_entitlement: LUA.some(([id]) => id === raw.lua_entitlement) ? raw.lua_entitlement : "",
        recorded_at: clip(raw.recorded_at, 40),
      };
    } catch {
      return { ...BLANK };
    }
  }
  let form = $state(read());
  let note = $state("");
  let profile = $state.raw(null);
  api("profile").then((p) => (profile = p), () => {});

  function save() {
    form.recorded_at = new Date().toISOString();
    try {
      localStorage.setItem(KEY, JSON.stringify({ ...form, serial: clip(form.serial), firmware: clip(form.firmware) }));
      note = "";
    } catch {
      note = "Could not save in this browser. The typed values stay on screen only.";
    }
  }
  function clear() {
    form = { ...BLANK };
    note = "";
    try {
      localStorage.removeItem(KEY);
    } catch {
      /* Nothing was stored. */
    }
  }
  function copy() {
    form.serial = clip(machine.link.serial) || form.serial;
    form.firmware = clip(String(machine.link.firmware ?? "").replace(/^@/, "")) || form.firmware;
    save();
  }
</script>

<section>
  <h3>Record observed values</h3>
  <p>Type what you see in the Machine tab and on the MASSO About screen. The notes stay in this browser. They do not update the machine profile and never clear a machine blocker.</p>
  <p class="dim">
    {profile ? "Recorded profile · " + [profile.controller, profile.dashboard_level, profile.firmware].map(shown).join(" · ") + " · Lua " + shown(profile.lua_enabled) : "Recorded profile unavailable"}.
    {machine.connected ? "Live · " + shown(machine.link.serial) + " · " + shown(machine.link.firmware) : "Live · disconnected"}.
  </p>
  <div class="grid" oninput={save} onchange={save}>
    <Field label="Observed serial" placeholder="As shown on the About screen" bind:value={form.serial} />
    <Field label="Observed firmware" placeholder="As shown on the About screen" bind:value={form.firmware} />
    <label>Software level
      <select bind:value={form.software_level}>{#each LEVELS as level (level)}<option value={level}>{level || "Unverified"}</option>{/each}</select>
    </label>
    <label>Lua entitlement
      <select bind:value={form.lua_entitlement}>{#each LUA as [id, name] (id)}<option value={id}>{name}</option>{/each}</select>
    </label>
  </div>
  <button type="button" disabled={!machine.connected} onclick={copy}>Copy live serial and firmware</button>
  <button type="button" onclick={clear}>Clear notes</button>
  <p class="dim" role="status">{note || (form.recorded_at ? "Saved in this browser · " + form.recorded_at.replace("T", " ").replace(/\.\d+Z$/, " UTC") : "No observation saved in this browser yet.")}</p>
</section>

<style>
  section { margin: 10px 0; padding: 10px; border: 1px solid var(--line); }
  h3 { margin-top: 0; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 8px; margin-bottom: 8px; font-size: 13px; }
  select { display: block; width: 100%; }
</style>
