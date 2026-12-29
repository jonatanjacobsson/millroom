// The drawn machine: router, Z slider, rails, gantry, chains, QCW frame, screen and control box. machine.mjs hangs the
// groups on its axes and calls move(). These drawings are for the eye: the collision check uses the plain bodies of
// setupunit.mjs, frameunit.mjs and elite.bin. Illustrative, never authorizes machining.
import { dims, machineMaterials } from "./machineparts.mjs";
import { buildHeadDrawing, buildSliderDrawing } from "./headview.mjs";
import { buildGantryDrawing } from "./gantryview.mjs";
import { buildFrameDrawing } from "./qcwview.mjs";
import { buildTable } from "./frameunit.mjs";
import { buildConsoleDrawing } from "./consoleview.mjs";

// `home` is where the cutter stands in the drawing: [x, y] in the scene.
export function buildMachine(T, home, d = dims) {
  const materials = machineMaterials(T), rails = buildGantryDrawing(T, d, materials, home), slider = buildSliderDrawing(T, d, materials);
  const fixed = new T.Group();
  fixed.name = "machine drawing · fixed";
  fixed.userData.drawing = true;
  fixed.add(rails.fixed, buildConsoleDrawing(T, d, materials));
  const head = buildHeadDrawing(T, d, materials);
  return {
    fixed, gantry: rails.gantry, carriage: rails.carriage, slider: slider.group, head,
    // What the machine stands on: the QCW frame with its stand, or a plain table when `framed` is false.
    frame(sunk, framed = true) {
      const group = framed || sunk ? buildFrameDrawing(T, d, materials, sunk) : buildTable(T, false, false);
      group.userData.drawing = true;
      return group;
    },
    // Plate, rods and motor sit higher when the slider is bolted higher on the carriage.
    setPlate(height) { slider.group.position.z = height - d.plateZ; },
    // Cutter dx, dy from home, and the underside of the nut above the table.
    move(dx, dy, nut) { rails.move(dx, dy); slider.move(nut - slider.group.position.z); },
    screws: { ...rails.screws, z: slider.screw }, chains: rails.chains,
  };
}
