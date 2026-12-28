<script>
  // The router that cuts while you wait. Only a picture, see lib/milling.js.
  import { untrack } from "svelte";
  import { run } from "../lib/millingart.js";
  import { sectionsOf } from "../lib/milling.js";

  let { picture } = $props(); // { material, sections }, or null as long as the job is not known
  const PLAIN = { material: "", sections: sectionsOf(null) };
  let send = null;

  const start = (canvas) => {
    const { clientWidth: width, clientHeight: height } = canvas;
    const first = untrack(() => $state.snapshot(picture)) ?? PLAIN;
    const setup = { ...first, size: { width, height, ratio: Math.min(2, devicePixelRatio || 1) }, still: matchMedia("(prefers-reduced-motion: reduce)").matches };
    if (!canvas.transferControlToOffscreen) {
      const mill = run(canvas, setup);
      send = mill.job;
      return () => mill.stop();
    }
    const worker = new Worker(new URL("../lib/milling.worker.js", import.meta.url), { type: "module" });
    const off = canvas.transferControlToOffscreen();
    worker.postMessage({ canvas: off, ...setup }, [off]);
    send = (job) => worker.postMessage(job);
    return () => worker.terminate();
  };
  let shown = untrack(() => picture);
  $effect(() => {
    if (picture && picture !== shown) send?.($state.snapshot((shown = picture)));
  });
</script>

<canvas {@attach start} aria-hidden="true"></canvas>

<style>
  canvas { display: block; width: 100%; height: 100%; mask: linear-gradient(transparent, #000 18%); }
</style>
