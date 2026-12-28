<script>
  // The side view of a cutter with its measures. A measure and its field are one thing: point at either and both light up.
  import { dimensions, VIEW } from "../lib/cutterart.js";
  let { shape, half, values, terms, active = $bindable(""), example = false, onpick } = $props();
  let d = $derived(dimensions(shape, half, values));
  const known = (key) => values[key] != null && values[key] !== "" && !example;
  const text = (m) => {
    const t = terms[m.key], unit = t?.unit === "deg" ? "°" : "";
    return (t?.code ?? (m.kind === "wide" ? "Bearing" : "")) + " " + (known(m.key) ? (m.sign && !t?.code ? m.sign : "") + values[m.key] + unit : "?");
  };
  const say = (m) => (terms[m.key]?.name ?? m.key) + ", " + (known(m.key) ? values[m.key] : "not known") + ". Go to its field";
  const place = (m) =>
    m.kind === "wide" ? { x: (m.x1 + m.x2) / 2, y: m.y + (m.y > d.floor ? 15 : -6), "text-anchor": "middle" }
    : m.kind === "tall" ? { x: m.x, y: Math.min((m.y1 + m.y2) / 2 + 4, m.key === "stickout" ? d.edge - 8 : Infinity), "text-anchor": "middle" }
    : { x: m.lx, y: m.ly - 5, "text-anchor": "middle" };
  const steel = $props.id();
</script>

<svg viewBox="0 {d.nut - 26} {VIEW.w} {VIEW.h - d.nut + 26}" role="group" aria-label="Side view of the cutter with its measures">
  <defs>
    <linearGradient id="{steel}s"><stop offset="0" stop-color="#7d9096" /><stop offset="0.35" stop-color="#dfe8ea" /><stop offset="1" stop-color="#83969c" /></linearGradient>
    <linearGradient id="{steel}e"><stop offset="0" stop-color="#9c7124" /><stop offset="0.35" stop-color="#eec673" /><stop offset="1" stop-color="#a67829" /></linearGradient>
  </defs>
  <g opacity={example ? 0.45 : 1}>
    <rect {...d.shank} fill="url(#{steel}s)" />
    {#if d.broken}<path d="M{d.shank.x - 5} {d.broken + 6} l{(d.shank.width + 10) / 3} -12 l{(d.shank.width + 10) / 3} 12 l{(d.shank.width + 10) / 3} -12" fill="none" stroke="var(--bg)" stroke-width="5" />{/if}
    {#if d.holder}<rect x={d.middle - d.holder} y={d.nut - 20} width={2 * d.holder} height="20" rx="3" fill="#25636b" />{/if}
    <polygon points={d.cut} transform="translate({d.middle} {d.edge})" fill="url(#{steel}e)" stroke="#5f430e" />
    {#if d.bearing}<rect {...d.bearing} rx="3" fill="url(#{steel}s)" stroke="#4f6166" />{/if}
  </g>
  {#each d.marks as m (m.key)}
    <!-- svelte-ignore a11y_mouse_events_have_key_events -->
    <g
      class={{ on: active === m.key, unknown: !known(m.key) }} role="button" tabindex="0" aria-label={say(m)}
      onmouseover={() => (active = m.key)} onfocus={() => (active = m.key)} onclick={() => onpick?.(m.key)}
      onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onpick?.(m.key); } }}
    >
      {#if m.kind === "wide"}
        {#if m.y !== m.from}<path class="thin" d="M{m.x1} {m.from}V{m.y + 4}M{m.x2} {m.from}V{m.y + 4}" />{/if}
        <path d="M{m.x1} {m.y}H{m.x2}M{m.x1} {m.y - 5}v10M{m.x2} {m.y - 5}v10" />
      {:else if m.kind === "tall"}
        <path class="thin" d="M{d.middle} {m.y1}H{m.x + 4}M{m.from} {m.y2}H{m.x + 4}" />
        <path d="M{m.x} {m.y1}V{m.y2}M{m.x - 5} {m.y1}h10M{m.x - 5} {m.y2}h10" />
      {:else}
        <path d="M{m.lx} {m.ly}L{m.px} {m.py}" /><circle cx={m.px} cy={m.py} r="3.5" />
      {/if}
      <text {...place(m)}>{text(m)}</text>
    </g>
  {/each}
</svg>

<style>
  svg { display: block; width: 100%; height: auto; max-height: 480px; font: 600 13px system-ui, sans-serif; }
  g[role="button"] { cursor: pointer; outline: none; }
  path { fill: none; stroke: var(--dim); stroke-width: 1.5; pointer-events: bounding-box; }
  .thin { stroke-width: 0.8; stroke-dasharray: 3 3; pointer-events: none; }
  circle { fill: var(--dim); }
  text { fill: var(--ink); paint-order: stroke; stroke: var(--bg); stroke-width: 5px; stroke-linejoin: round; }
  .unknown text { fill: var(--warn); }
  .on path { stroke: var(--focus); stroke-width: 2.5; }
  .on .thin { stroke-width: 1; }
  .on circle { fill: var(--focus); }
  .on text { fill: var(--focus); font-size: 16px; }
</style>
