<script>
  // Over the 3D view while a program is on its way to it.
  import { loading } from "../lib/loading.svelte.js";
  import Milling from "./Milling.svelte";
  let { text } = $props();
  let known = $derived(loading.lines != null);
</script>

<div class="loading">
  <div class="mill"><Milling picture={loading.picture} /></div>
  <div class="words"><b role="status">{text}</b><span>{loading.eta}</span></div>
  <div class="bar" role="progressbar" aria-label={text} aria-valuemin="0" aria-valuemax="100" aria-valuenow={known ? Math.round(loading.part * 100) : undefined}>
    <i class={{ unknown: !known }} style:transform={known ? "scaleX(" + loading.part + ")" : undefined}></i>
  </div>
</div>

<style>
  /* A program that is there at once does not flash this. */
  .loading { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; padding: 14px 20px; color: #fff; background: rgb(6 13 16 / 0.94); animation: come 0.2s 0.15s both; }
  @keyframes come { from { opacity: 0; } }
  .mill { flex: 0 1 340px; min-height: 0; width: 100%; }
  .words { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 0 16px; width: min(100%, 560px); }
  .words span { color: #a5b8bd; font-variant-numeric: tabular-nums; }
  .bar { flex: none; width: min(100%, 560px); height: 10px; overflow: hidden; border-radius: 5px; background: #22343a; }
  /* transform only: that goes on while the page is held up. */
  i { display: block; height: 100%; border-radius: 5px; background: #63cdd8; transform-origin: left; transition: transform 0.3s linear; }
  .unknown { width: 30%; transition: none; animation: seek 1.4s ease-in-out infinite alternate; }
  @keyframes seek { to { transform: translateX(233%); } }
</style>
