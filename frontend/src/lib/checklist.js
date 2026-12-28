// The checklist of one program in plain words. The server (rust/crates/playbook) sends checks by their name; here each
// gets a time to do it and words for a person at the machine. Its own text stays under Details, and a check that is
// not known here is shown as it is.
import { zeroPlace } from "./words.js";

const cutterText = (c) => (c.n ? "number " + c.n + ", " : "") + (c.tool?.name ?? "not known") + (c.tool?.stickout ? ", sticking out " + c.tool.stickout + " mm" : "");
const size = (n) => Math.round(n * 100) / 100;

// [title, what to do]. What to do may use the job: { job, cutters }.
const READY = {
  "Match drawing, stock and program": ["The board is the right one", ({ job }) => (job?.stock ? `It should be ${size(job.stock[3] - job.stock[0])} × ${size(job.stock[4] - job.stock[1])} × ${size(job.stock[5] - job.stock[2])} mm${job.material ? ", " + job.material : ""}. Measure it.` : "Measure it.")],
  "Confirm homing, offset and tooling": ["The machine has found home, and the right cutter is in", ({ cutters }) => (cutters?.length ? "Cutter: " + cutters.map(cutterText).join("; then ") + ". " : "") + "Its length must be measured at the machine."],
  "Describe how the work is held": ["The board cannot move", "Not sideways and not up. Look for chips under it."],
  "Inspect clamps and the full path": ["Nothing is in the way of the cutter", "Look at clamps, screws and the dust boot along the whole path, also where the cutter is changed."],
  "Plan retention before break-through": ["Parts that are cut free stay in place", "Use tabs or another way to hold them. Look for screws and other metal under the board."],
  "Recheck work zero after probing": ["Zero is where the program expects it", ({ job }) => (job?.stock ? zeroPlace(job.stock) + ". " : "") + "Take the touch plate and its cable away, then check zero once more."],
  "Check guards, PPE and extraction": ["The stop button is within reach, and the table is clear", "Glasses and hearing protection on, dust extraction ready, no keys or loose things on the table."],
};
const START = {
  "Review the posted file": ["You have watched the whole cut in the picture", "Look closely at the first move, the deepest cut and the last move."],
  "Select the intended file": ["The right file is loaded", "Choose it on the MASSO screen, and press Rewind after loading."],
  "Match the reviewed digest": ["It is the same file that was checked here", "If it has been changed since, open it here and check it again."],
  "Keep USB load separate": ["A sent file is not a loaded file", "Sending only stores it at the machine. You load it yourself on the MASSO screen."],
  "Prove a changed setup locally": ["A new setup is tried out carefully first", "Do it the way you normally try a new program."],
  "Stop on any mismatch": ["If something differs from this list, you stop", "The board, the cutter, zero or the file. Find out why before you go on."],
  "Leave Cycle Start local": ["You start and stop at the machine", "Millroom cannot do it, and this list does not say that you should."],
};
const AFTER = {
  "Inspect the first part": ["Measure the first part before you make another", "Look at the edges and at the cutter too. Write down what you changed on the way."],
  "Leave the machine stopped": ["Stay until the machine stands still", "Millroom does not know that the cut is finished."],
  "Save the job revision": ["Save the program with its board and cutter", "Then you have the same setup the next time."],
};
const CHANGED = {
  "Record machine and work XYZ": ["Write down where zero is in the machine", "Note the machine position and the work position at the same place, at two places."],
  "Calculate the work-frame shift": ["Work out how far zero is moved", "Machine position minus work position. Check it at both places."],
  "Recalculate when the setup changes": ["Do it again when something has moved", "It is not valid if the work is turned, scaled or has another zero."],
  "Compare the full path to limits": ["The whole path is inside what the machine reaches", "Also the way in, the way out and the cutter changes. If the machine alarms at an end, find out why first."],
  "Identify the probe and datum": ["The touch plate is the one the machine is set for", "Measure how thick it is, and know which way it should lie."],
  "Test idle, contact and release": ["The touch plate gives a signal", "With the router stopped, see that the signal comes on when it touches and goes off after. If not, stop."],
  "Check contact path and clearance": ["The touch plate has contact and room around it", "Do not change the wiring because of advice for another machine."],
  "Load the probe as its own tool": ["The probe has its own tool number", "MASSO does not start the router or measure length while the probe is the tool."],
  "Probe Z with Top of Part": ["Z is found with the touch plate", "F3, Probing, top of part. Z Offset is how thick the plate is. Save Settings, and see that the probe light works before each time."],
  "Attach the magnet to the collet": ["The magnet sits on the router's nut", "Router unplugged. V bits and surfacing bits cannot find X and Y with the plate."],
  "Record CAM, post and setup": ["Write down how the file was made", "The CAM program, the post, how the board lies, zero and the cutter numbers."],
  "Audit the posted program": ["Look through the start and the end of the file", "Millroom reads it too, but codes it does not know must be looked up."],
  "Run mill-review": ["The file is checked in Millroom", "What comes after a line it cannot read is not checked. Never remove a line only to get past the check."],
  "Simulate stock and fixtures": ["Look at the cut in one more program", "And at the preview on the MASSO screen."],
  "Measure fixtures in the program frame": ["Clamps that Millroom should check have been measured", "Only if you want them checked. You can also place them after seeing the path at the machine."],
  "Recheck after any setup change": ["Check again when a clamp or the board has moved", "The old check does not count for the new setup."],
  "Match manufacturer data to this job": ["Speeds come from the maker of the cutter", "For this cutter and this material. Do not go above what the cutter and the router take."],
  "Record the full cutting recipe": ["Write down the speeds that work", "Speed sideways, speed down, router speed, depth and how the board was held."],
  "Check the actual cutter inventory": ["Know the shape of your cutter", "The shaft can be wider than the tip, and an engraver cuts wider the deeper it goes."],
  "Cut a controlled coupon": ["Cut a test piece in the same wood", "Change one thing at a time. Stop if it smokes, chatters or moves."],
  "Read live firmware first": ["The software in the MASSO is the one written down here", "Look at the About screen."],
};
const PHASES = [["ready", "Get ready", READY], ["start", "Right before the cut", START], ["after", "After the cut", AFTER], ["changed", "When something is new or has changed", CHANGED]];
export const KNOWN = new Set(PHASES.flatMap(([, , words]) => Object.keys(words)));

// sections: from the server, each check with its id. Returns { phases: [{ id, title, checks }], rest } where rest holds
// what belongs under Details: facts, the words of the review and the limits of the check.
export function checklist(sections, about = {}) {
  const phases = PHASES.map(([id, title]) => ({ id, title, checks: [] })), others = { id: "other", title: "Also check", checks: [] }, rest = [];
  // "Inspect the first part" comes twice; the one after the cut is the one to do.
  const late = new Set(sections.find((s) => s.id === "after")?.checks?.map((c) => c.action));
  for (const section of sections) {
    if (section.facts || section.id === "blockers") {
      rest.push(section);
      continue;
    }
    const again = [];
    for (const c of section.checks ?? []) {
      if (section.id !== "after" && late.has(c.action)) {
        again.push(c);
        continue;
      }
      const at = PHASES.findIndex(([, , words]) => c.action in words);
      if (at < 0) {
        others.checks.push({ ...c, title: c.action, help: c.detail });
        continue;
      }
      const [title, help] = PHASES[at][2][c.action];
      phases[at].checks.push({ ...c, title, help: typeof help === "function" ? help(about) : help });
    }
    if (again.length) rest.push({ ...section, id: section.id + "-again", title: "Said twice", checks: again });
  }
  for (const p of phases) {
    const order = Object.keys(PHASES.find(([id]) => id === p.id)[2]);
    p.checks.sort((a, b) => order.indexOf(a.action) - order.indexOf(b.action));
  }
  return { phases: [...phases, others].filter((p) => p.checks.length), rest };
}
