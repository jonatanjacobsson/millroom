// Draws lib/milling.js on a canvas, in a worker where the browser allows it: reading and drawing a long program
// holds up the page, and this goes on.
import { BOARD, Mill, STEP } from "./milling.js";

const STUFF = [ // side, top, back, grain
  [/alu|brass|mässing|steel|stål/i, ["#9aa8ad", "#cfd9dc", "#6d7b80", null]],
  [/hdpe|acryl|plexi|plast/i, ["#5f9fb3", "#a5d5e3", "#3e7385", null]],
  [/mdf/i, ["#a98a63", "#c9ab82", "#7b6243", null]],
  [/walnut|valnöt|oak|\bek\b|cherry|mahogany/i, ["#855733", "#ad7a4d", "#5a391f", "#6b4325"]],
  [/./, ["#d0a262", "#edca8f", "#98703a", "#b98849"]],
];
const colours = (material) => STUFF.find(([words]) => words.test(material || "wood"))[1];
const DEPTH = 9; // how far the board goes back in the picture, in mm

function cutterPicture(g, mill, time) {
  const { half, radius, high, flutes, bearing } = mill.cutter;
  const shank = Math.min(4, Math.max(half.at(-1)[0], 2)), nut = high + 12;
  const steel = g.createLinearGradient(-shank, 0, shank, 0);
  for (const [at, c] of [[0, "#7d9096"], [0.35, "#dfe8ea"], [1, "#83969c"]]) steel.addColorStop(at, c);
  g.fillStyle = steel;
  g.fillRect(-shank, high - 0.2, 2 * shank, 14);
  // Nut and router.
  const body = g.createLinearGradient(-18, 0, 18, 0);
  for (const [at, c] of [[0, "#143f46"], [0.35, "#3a8d98"], [1, "#123a40"]]) body.addColorStop(at, c);
  g.fillStyle = "#4c5d63";
  g.fillRect(-7, nut, 14, 7);
  g.fillStyle = "#6f8288";
  g.fillRect(-7 + 9 * ((time * 5) % 1), nut, 2.5, 7);
  g.fillStyle = body;
  g.beginPath();
  g.moveTo(-10, nut + 7);
  g.lineTo(10, nut + 7);
  g.lineTo(18, nut + 14);
  g.lineTo(18, nut + 90);
  g.lineTo(-18, nut + 90);
  g.lineTo(-18, nut + 14);
  g.fill();
  // The edge, with flutes that run as it turns.
  g.save();
  g.beginPath();
  for (const [r, z] of half) g.lineTo(r, z);
  for (const [r, z] of half.toReversed()) g.lineTo(-r, z);
  g.closePath();
  const gold = g.createLinearGradient(-radius, 0, radius, 0);
  for (const [at, c] of [[0, "#9c7124"], [0.35, "#f0ca7a"], [1, "#a67829"]]) gold.addColorStop(at, c);
  g.fillStyle = gold;
  g.fill();
  g.clip();
  g.strokeStyle = "#6b4710";
  g.lineWidth = Math.max(0.5, radius * 0.22);
  g.beginPath();
  const turn = (time * 2.2) % 1, gap = Math.max(3, radius * 1.4);
  if (["up", "down", "steep", "both"].includes(flutes)) {
    const rise = radius * (flutes === "steep" ? 3 : 1.6);
    for (let z = -gap * 3; z < high + gap * 3; z += gap) {
      const down = flutes === "down" || (flutes === "both" && z > high / 2);
      const y = z + (down ? -turn : turn) * gap;
      g.moveTo(-radius, down ? y + rise : y);
      g.lineTo(radius, down ? y : y + rise);
    }
  } else for (const side of [0, 0.5]) {
    const x = radius * Math.cos(Math.PI * ((turn + side) % 1));
    g.moveTo(x, 0);
    g.lineTo(x, high);
  }
  g.stroke();
  g.restore();
  if (bearing) {
    g.fillStyle = "#8fa3a9";
    g.fillRect(-bearing, 0, 2 * bearing, half[0][1]);
  }
}

function boardPicture(g, mill, [side, top, back, grain], part, slices = 1) {
  const { wood } = mill, n = wood.length;
  const face = (dx, dz) => {
    g.beginPath();
    g.moveTo(dx, -BOARD.t + dz);
    for (let i = 0; i < n; i++) g.lineTo((i + 0.5) * STEP + dx, wood[i] + dz);
    g.lineTo(BOARD.w + dx, wood[n - 1] + dz);
    g.lineTo(BOARD.w + dx, -BOARD.t + dz);
    g.closePath();
  };
  if (part === "back") {
    // Slices from the back to the front make the top and the walls of the cut.
    for (let k = slices; k >= 1; k--) {
      g.fillStyle = k === slices ? back : top;
      face((DEPTH * k) / slices, (DEPTH * 0.55 * k) / slices);
      g.fill();
    }
    return;
  }
  g.fillStyle = side;
  face(0, 0);
  g.fill();
  if (grain) {
    g.save();
    g.clip();
    g.strokeStyle = grain;
    g.globalAlpha = 0.55;
    g.lineWidth = 0.35;
    for (let k = 0; k < 7; k++) {
      g.beginPath();
      for (let x = 0; x <= BOARD.w; x += 4) g.lineTo(x, -1.5 - k * 2.9 + Math.sin(x * 0.045 + k * 0.7) * 1.1);
      g.stroke();
    }
    g.restore();
  }
}

function draw(g, mill, look, { width, height, ratio }, time) {
  const free = height - 24; // the name of the cutter is below
  const scale = Math.min((width * ratio) / (BOARD.w + 40), (free * ratio) / 74);
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.clearRect(0, 0, width * ratio, height * ratio);
  // z goes up; the board is in the middle, a little above the lower edge.
  g.setTransform(scale, 0, 0, -scale, (width * ratio - (BOARD.w + DEPTH) * scale) / 2, free * ratio - (BOARD.t + 5) * scale);
  g.fillStyle = "#1d2c31";
  g.fillRect(-16, -BOARD.t - 4, BOARD.w + 32 + DEPTH, 4);
  g.save();
  g.translate(mill.shift, 0);
  boardPicture(g, mill, look, "back", Math.ceil(DEPTH * scale)); // one for each pixel
  g.restore();
  g.save();
  g.translate(mill.x + DEPTH / 6, mill.z);
  cutterPicture(g, mill, time);
  g.restore();
  g.save();
  g.translate(mill.shift, 0);
  boardPicture(g, mill, look, "front");
  g.restore();
  g.fillStyle = look[1];
  for (const c of mill.chips) {
    g.save();
    g.globalAlpha = Math.min(1, 3.2 - 2 * c.age);
    g.translate(c.x, c.z);
    g.rotate(c.turn);
    g.fillRect(-c.size / 2, -c.size / 5, c.size, c.size / 2.5);
    g.restore();
  }
  const name = mill.sections[mill.fitted].name;
  if (name) {
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.globalAlpha = 1;
    g.textAlign = "center";
    g.font = "600 13px system-ui, sans-serif";
    g.fillStyle = "#a5b8bd";
    g.fillText(name.length > 34 ? name.slice(0, 33) + "…" : name, width / 2, height - 7, width - 16);
  }
}

// size: { width, height, ratio } in CSS pixels. still: one picture of a half cut board, for people who asked for
// less motion. Returns what takes a new job, and what stops it.
export function run(canvas, { material, sections, size, still }) {
  canvas.width = Math.round(size.width * size.ratio);
  canvas.height = Math.round(size.height * size.ratio);
  const g = canvas.getContext("2d");
  let mill, look, frame = 0, last = null, time = 0;
  const job = (next) => {
    mill = new Mill(next.sections);
    look = colours(next.material);
    if (!still) return;
    for (let k = 0; k < 90; k++) mill.step(1 / 30);
    draw(g, mill, look, size, 0);
  };
  const tick = (now) => {
    const passed = Math.min(0.05, (now - (last ?? now)) / 1000);
    last = now;
    time += passed;
    mill.step(passed);
    draw(g, mill, look, size, time);
    frame = requestAnimationFrame(tick);
  };
  job({ material, sections });
  if (!still) frame = requestAnimationFrame(tick);
  return { job, stop: () => cancelAnimationFrame(frame) };
}
