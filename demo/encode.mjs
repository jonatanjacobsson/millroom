#!/usr/bin/env node
// Encode recorded frames into the final files. Run by demo/render.sh, or by hand on kept frames:
//   node demo/encode.mjs --lang sv --frames DIR --timeline DIR/timeline-sv.json --out out/demo [--sound]
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const arg = (n, d) => { const i = process.argv.indexOf("--" + n); return i < 0 ? d : process.argv[i + 1] ?? true; };
const LANG = arg("lang", "sv");
const FRAMES = arg("frames");
const OUT = arg("out", "out/demo");
const FPS = Number(arg("fps", 30));
const SOUND = process.argv.includes("--sound");
const sb = JSON.parse(fs.readFileSync(arg("storyboard", path.join(HERE, "storyboard.json")), "utf8"));
const tl = JSON.parse(fs.readFileSync(arg("timeline"), "utf8"));
fs.mkdirSync(OUT, { recursive: true });

const run = (args) => {
  const r = spawnSync("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", ...args], { stdio: ["ignore", "inherit", "inherit"] });
  if (r.status !== 0) throw new Error("ffmpeg failed: " + args.join(" "));
};
const RANGE = "scale=in_range=pc:out_range=tv,format=yuv420p"; // JPEG frames are full range; deliver limited-range yuv420p
const x264 = ["-c:v", "libx264", "-preset", "slow", "-crf", "17", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-r", String(FPS)];
// A very quiet pad made only from three sine waves with ffmpeg (no samples, so no rights to clear).
const padInput = (d) => ["-f", "lavfi", "-t", String(d), "-i", `aevalsrc='0.05*sin(2*PI*110*t)+0.035*sin(2*PI*164.8*t)+0.025*sin(2*PI*220*t)*(1+0.4*sin(2*PI*0.2*t))':s=44100`];

const dur = tl.frames / FPS;
const main = path.join(OUT, `millroom-demo-${LANG}.mp4`);
const inputs = ["-framerate", String(FPS), "-i", path.join(FRAMES, "%06d.jpg")];
if (SOUND) {
  run([...inputs, ...padInput(dur), "-vf", RANGE, "-af", `afade=t=in:d=2,afade=t=out:st=${dur - 2}:d=2`, ...x264, "-c:a", "aac", "-b:a", "128k", "-shortest", main]);
} else run([...inputs, "-vf", RANGE, ...x264, "-an", main]);
console.error(`[encode ${LANG}] ${main} ${dur.toFixed(1)} s`);

// poster
if (sb.poster) {
  const sc = tl.scenes.find((s) => s.id === sb.poster.scene);
  const n = Math.round((sc.start + sb.poster.t) * FPS);
  run(["-i", path.join(FRAMES, String(n).padStart(6, "0") + ".jpg"), "-frames:v", "1", path.join(OUT, `millroom-demo-poster-${LANG}.png`)]);
}

// short version: segments of the same frames, short cross-fades through black
if (sb.short?.length) {
  const segs = sb.short.map((s) => {
    const sc = tl.scenes.find((x) => x.id === s.scene);
    return { start: Math.round((sc.start + s.from) * FPS), d: s.to - s.from };
  });
  const args = [];
  segs.forEach((s) => args.push("-framerate", String(FPS), "-start_number", String(s.start), "-t", String(s.d), "-i", path.join(FRAMES, "%06d.jpg")));
  const F = 0.2;
  const parts = segs.map((s, i) => `[${i}:v]${RANGE},fade=t=in:st=0:d=${F},fade=t=out:st=${(s.d - F).toFixed(2)}:d=${F}[v${i}]`);
  const total = segs.reduce((a, s) => a + s.d, 0);
  const filter = parts.join(";") + ";" + segs.map((_, i) => `[v${i}]`).join("") + `concat=n=${segs.length}:v=1:a=0[v]`;
  const out = path.join(OUT, `millroom-demo-short-${LANG}.mp4`);
  if (SOUND) run([...args, ...padInput(total), "-filter_complex", filter, "-map", "[v]", "-map", `${segs.length}:a`, "-af", `afade=t=in:d=1,afade=t=out:st=${total - 1.5}:d=1.5`, ...x264, "-c:a", "aac", "-b:a", "128k", "-shortest", out]);
  else run([...args, "-filter_complex", filter, "-map", "[v]", ...x264, "-an", out]);
  console.error(`[encode ${LANG}] ${out} ${total.toFixed(1)} s`);
}

// the GIF of the README: the same frames, fewer and smaller, with one palette for the whole film
if (sb.gif) {
  const { width, fps, segments } = sb.gif;
  const pick = segments.map(({ scene, from, to }) => {
    const { start } = tl.scenes.find((x) => x.id === scene);
    return `between(t,${start + from},${start + to})`;
  }).join("+");
  const out = path.join(OUT, `millroom-demo-${LANG}.gif`);
  run([...inputs, "-vf", `fps=${fps},select='${pick}',setpts=N/${fps}/TB,scale=${width}:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=256:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle`, "-r", String(fps), out]);
  console.error(`[encode ${LANG}] ${out}`);
}
