<script>
  // One small picture for each shape: edge in gold, shaft in steel, flutes as they turn.
  import { ICONS, outlineOf, SHANK } from "../lib/cutterart.js";
  let { shape = "straight", size = 44 } = $props();
  const id = $props.id();
  const TOP = 36;
  let icon = $derived(ICONS[shape] ?? ICONS.straight);
  let end = $derived(icon.half.at(-1)[1]);
  // Lines across the cutting part. Seen from the side a right hand spiral climbs to the right.
  const slants = (from, to, rise) => {
    const out = [];
    for (let z = from - 12; z < to + 12; z += 7) out.push([-12, TOP - z, 12, TOP - z - rise]);
    return out;
  };
  let lines = $derived.by(() => {
    const [low, high] = [icon.half[0][1], end];
    if (icon.flutes === "up") return slants(low, high, 14);
    if (icon.flutes === "steep") return slants(low, high, 24);
    if (icon.flutes === "down") return slants(low, high, -14);
    if (icon.flutes === "upright") return [[0, TOP - high, 0, TOP - low]];
    if (icon.flutes === "blades") return [-5, 0, 5].map((x) => [x, TOP - high, x, TOP - low]);
    return [];
  });
</script>

<svg viewBox="-12 0 24 38" width={(size * 24) / 38} height={size} aria-hidden="true">
  <clipPath {id}><polygon points={outlineOf(icon.half, TOP)} /></clipPath>
  <rect x={-SHANK} y="1" width={2 * SHANK} height={TOP - end - 0.5} fill="#aebdc2" />
  <rect x={-SHANK} y="1" width="2" height={TOP - end - 0.5} fill="#d5dfe2" />
  <polygon points={outlineOf(icon.half, TOP)} fill="#d8a648" />
  <g clip-path="url(#{id})" stroke="#7a5312" stroke-width="1.7">
    {#each lines as [x1, y1, x2, y2], i (i)}<line {x1} {y1} {x2} {y2} />{/each}
    {#if icon.flutes === "both"}
      <path d="M-12 {TOP} L0 {TOP - 5} L12 {TOP - 10} M-12 {TOP - 5} L12 {TOP - 15} M-12 {TOP - 21} L12 {TOP - 11} M-12 {TOP - 26} L12 {TOP - 16} M-12 {TOP - 31} L12 {TOP - 21}" fill="none" />
    {:else if icon.flutes === "half"}
      <rect x="0" y="0" width="12" height={TOP} fill="#7a5312" stroke="none" />
    {/if}
  </g>
  {#if icon.bearing}
    <rect x={-icon.bearing} y={TOP - 5} width={2 * icon.bearing} height="5" rx="1" fill="#8fa3a9" />
    <path d="M{-icon.bearing} {TOP - 2.5}h{2 * icon.bearing}" stroke="#4f6166" stroke-width="0.9" />
  {/if}
</svg>

<style>
  svg { flex: none; }
</style>
