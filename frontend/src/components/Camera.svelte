<script>
  import { api } from "../lib/api.js";

  const KEY = "millroom.cameraUrl";
  const saved = localStorage.getItem(KEY) || "";
  const allowed = (text) => {
    try {
      return ["http:", "https:"].includes(new URL(text).protocol);
    } catch {
      return false;
    }
  };
  let url = $state(saved);
  let shown = $state(allowed(saved) ? saved : "");
  let streams = $state.raw([]);
  let busy = $state(false);
  let status = $state("Paste a go2rtc or Home Assistant streaming link, or search the local network.");

  function show(text) {
    url = text.trim();
    shown = allowed(url) ? url : "";
    status = shown ? "Inspection only · not machine control" : "Enter an http(s) streaming address.";
    if (shown) localStorage.setItem(KEY, shown);
  }
  async function discover() {
    busy = true;
    status = "Searching for go2rtc and Home Assistant…";
    try {
      const report = await api("cameras", { scan: true });
      streams = (report.go2rtc ?? []).flatMap((s) => (s.streams ?? []).map((x) => ({ name: x.name, label: s.host + " · " + x.name, url: x.stream_url })));
      const cnc = streams.find((s) => s.name === "CNC");
      if (cnc) show(cnc.url);
      status = "Home Assistant: " + ((report.ha ?? []).map((h) => h.url).join(", ") || "none") + " · streams: " + (streams.map((s) => s.name).join(", ") || "none") + " · inspection only";
    } catch (e) {
      status = e.message;
    } finally {
      busy = false;
    }
  }
</script>

<section aria-label="Camera">
  <b>Inspection camera · not machine control</b>
  {#if shown}<iframe src={shown} title="Inspection camera, not machine control" referrerpolicy="no-referrer"></iframe>{/if}
  <details open={!shown}>
    <summary>Camera address</summary>
    <div class="row">
      <input aria-label="Stream address" placeholder="http://homeassistant.local:1984/stream.html?src=CNC" autocomplete="off" bind:value={url} />
      <button type="button" onclick={() => show(url)}>Show</button>
      <button type="button" disabled={busy} onclick={discover}>{busy ? "Searching…" : "Find cameras"}</button>
    </div>
    {#if streams.length}
      <select aria-label="Camera streams" value={shown} onchange={(e) => e.currentTarget.value && show(e.currentTarget.value)}>
        <option value="">No stream selected</option>
        {#each streams as s (s.url)}<option value={s.url}>{s.label}</option>{/each}
      </select>
    {/if}
  </details>
  <p class="dim" role="status">{status}</p>
</section>

<style>
  section { margin: 6px 10px; padding: 8px 10px; border: 1px solid var(--line); }
  iframe { display: block; width: 100%; height: min(42dvh, 360px); margin-top: 6px; border: 0; background: #000; }
  .row { display: flex; flex-wrap: wrap; gap: 6px; }
  .row input { flex: 1 1 200px; width: auto; }
  p { margin: 4px 0 0; overflow-wrap: anywhere; }
</style>
