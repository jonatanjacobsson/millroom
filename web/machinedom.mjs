// Ties the 3D viewer to the controls in index.html. The Svelte app has its own version of this.
import { connect, LAYERS, VIEWS } from "./viewhost.mjs";
const $ = (id) => document.getElementById(id);
const TEXT = { status: "machineStatus", pose: "pose", footprint: "footprint", tool: "toolName" };

function noteBox() {
  const box = document.createElement("div");
  box.id = "rotaryNote";
  box.hidden = true;
  box.style.cssText =
    "position:absolute;left:8px;bottom:8px;max-width:min(340px,70%);max-height:55%;overflow:auto;padding:6px 8px;font:11px/1.35 system-ui,sans-serif;color:#d7e3e8;background:rgba(6,13,16,.78);border:1px solid #3a4a50;border-radius:4px;pointer-events:auto";
  $("stage").appendChild(box);
  return box;
}
export function noteHtml(n) {
  return (
    "<details><summary>K12-100 rotary unit · from photos and drawings, partly measured" +
    (n.conflict ? " · height conflict, not verified" : "") + "</summary>" +
    (n.conflict ? "<b>" + n.conflict + "</b><br>" : "") +
    n.notice + " Jaws Ø" + n.jaws.toFixed(1) + " mm" + (n.inRange ? "" : " (outside listed range)") +
    ", " + n.grip + " mm grip assumed. Illustrative, never authorizes machining.<br>Measure: " +
    n.measure.join("; ") + ".</details>"
  );
}
async function mount() {
  const note = noteBox();
  const checked = () => Object.fromEntries(Object.keys(LAYERS).map((id) => [id, $(id).checked]));
  const show = {
    playing: (on) => ($("play").textContent = on ? "Running" : "Play"),
    time: (t) => ($("timeline").value = t),
    length: (n) => ($("timeline").max = n),
    layers: (on) => {
      for (const [id, value] of Object.entries(on)) $(id).checked = value;
    },
    view: (id) => {
      const reference = id === "compare";
      $("layers").style.display = reference ? "none" : "flex";
      $("play").disabled = $("timeline").disabled = reference;
      $("pose").hidden = reference;
      for (const b of $("views").querySelectorAll("button"))
        if (b.id !== "follow") b.classList.toggle("primary", b.id === id);
    },
    rotaryNote: (n) => {
      note.hidden = !n;
      if (n) note.innerHTML = noteHtml(n);
    },
    motion: (detail) => document.dispatchEvent(new CustomEvent("motion", { detail })),
    simulation: (detail) => document.dispatchEvent(new CustomEvent("simulation", { detail })),
  };
  connect({
    canvas: $("machineCanvas"),
    layers: checked(),
    emit: (name, value) => (TEXT[name] ? ($(TEXT[name]).textContent = value) : show[name]?.(value)),
  });
  const viewer = await import("./machine.mjs");
  for (const id of Object.keys(LAYERS)) {
    // A switch may have been changed while the machine model was loading.
    viewer.setLayer(id, $(id).checked);
    $(id).onchange = () => viewer.setLayer(id, $(id).checked);
  }
  for (const id of VIEWS) $(id).onclick = () => viewer.setView(id);
  $("play").onclick = viewer.play;
  $("finished").onclick = viewer.finishedPart;
  $("timeline").oninput = (e) => viewer.scrub(+e.target.value);
  $("rate").onchange = () => viewer.setRate(Number($("rate").value));
  viewer.setRate(Number($("rate").value));
  $("compare").onclick = async () => {
    $("compare").disabled = true;
    try {
      await viewer.compare();
    } finally {
      $("compare").disabled = false;
    }
  };
  return viewer;
}
let mounted = null;
export const mountMachine = () => (mounted ??= mount());
