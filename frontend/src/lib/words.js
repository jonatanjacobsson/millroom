// Plain words for what the review says. The exact text always stays within reach under Details, and a text
// that is not known here is shown as it is: nothing is dropped, and nothing is ever called safe.

// Settings that are empty in machine.json. They are the same for every program.
const MACHINE = {
  setup_source: "Who measured the machine, and when",
  firmware: "Which controller and software you have",
  installed_tool: "Which cutter is fitted right now",
  g54_tool_center_bounds_mm: "How far the cutter can go from your zero in each direction",
  clearance_z_mm: "The height where moving sideways is allowed",
  lowest_tip_z_mm: "How low the cutter may go",
  max_feed_mm_min: "The highest cutting speed you allow",
  max_plunge_mm_min: "The highest speed straight down you allow",
  max_a_feed_deg_min: "The fastest the rotary axis may turn while it cuts",
  rpm_range: "The lowest and highest speed of the router",
};

// Those that hold only while the zero and the cutter are as they are: they are measured for each program.
const NOW = ["installed_tool", "g54_tool_center_bounds_mm", "clearance_z_mm", "lowest_tip_z_mm"].map((k) => MACHINE[k]);
export const holdsNow = (item) => NOW.includes(item.title);

// [pattern, group, title, what to do]. group: "fix" in the program, "look" at the machine, "machine" setting, "setup" not said yet.
const FINDINGS = [
  [/trace stops|unsupported|unparsed syntax/i, "fix", "Millroom cannot read the program past this line", "Nothing after it is checked. Use the MASSO post in your CAM program, or remove what it does not need."],
  [/^Cutter T(\d+) has no sizes/, "fix", "Cutter number $1 is not known", "Add its sizes. Until then its cuts are not really checked."],
  [/^Rapid intersects stock/, "fix", "The cutter moves at full speed through the wood", "Raise the travel height, so the cutter lifts clear before it moves sideways."],
  [/^Tip at or below stock bottom beyond/, "fix", "It cuts further below the board than you allowed", "Cut less deep, or change how far it may go below the board."],
  [/^Tip at or below stock bottom/, "fix", "It cuts right through the board", "If you want that, say how far below the board the cutter may go. If not, cut less deep."],
  [/^Holder reaches stock/, "fix", "The router's nut would hit the wood", "Cut less deep, or use a longer cutter."],
  [/^Unfluted shank reaches stock/, "fix", "The smooth part of the cutter would rub against the wood", "The cut is deeper than the cutting edge is long. Cut less deep, or use a cutter with a longer edge."],
  [/^Descending cut with non-center/, "fix", "This cutter cannot go straight down into wood", "Let it slope down into the cut, or use a cutter that cuts in the centre."],
  [/^Cutter or shank intersects fixture (\d+)/, "fix", "The cutter would hit clamp $1", "Move the clamp, or raise the travel height."],
  [/^Holder intersects fixture (\d+)/, "fix", "The router's nut would hit clamp $1", "Move the clamp, or use a longer cutter."],
  [/^(Collet nut|Router body|Z plate) reaches (stock|fixture \d+)/, "fix", (part, what) => `${{ "Collet nut": "The router's nut", "Router body": "The router", "Z plate": "The plate that holds the router" }[part]} would hit ${thing(what)}`, "Cut less deep, use a longer cutter, or move what is in the way."],
  [/^Tip above the top of Z travel/, "fix", "The cutter would have to go higher than the machine reaches", "Lower the travel height, or let the cutter stick out less."],
  [/^Tip below the reach of Z travel/, "fix", "The cutter would have to go lower than the machine reaches", "Cut less deep, or let the cutter stick out more if it is long enough."],
  [/Tool RPM limit exceeded/, "fix", "The program asks for more speed than this cutter takes", "Lower the router speed in the program."],
  [/^A in an inch program/, "fix", "A program in inches would turn the rotary axis wrong", "Make the program in mm. It must start with G21."],
  [/^A (-?[\d.]+) is outside the A travel/, "fix", "The rotary axis would turn farther than the machine allows", "Keep A between -36000 and 36000 degrees, which is 100 turns each way."],
  [/^units unset/, "fix", "The program does not say if it is in mm or inches", "Use the MASSO post in your CAM program. It writes G21 for mm."],
  [/^(G90\/G91|G17\/G18\/G19) unset/, "fix", "The program depends on what the machine did before", "Use the MASSO post in your CAM program. It sets everything at the start."],
  [/^feed requires M3/, "fix", "It cuts before the router is started, or without a cutting speed", "The program needs M3 and a feed before the first cut."],
  [/^M30 missing or trace incomplete/, "fix", "The end of the program was not reached", "The file may be cut short. Save it again from your CAM program."],
  [/XYZ path$/, "fix", "The path of the cutter is not complete", "The file may be cut short, or written for another machine."],
  [/^final clearance missing/, "fix", "The program ends without lifting the cutter clear", "Add a lift at the end, before M30."],
  [/^RPM outside setup/, "fix", "The program asks for a speed your router does not have", "Change the router speed in the program to one between its lowest and highest."],
  [/^max_feed_mm_min exceeded/, "fix", "The program cuts faster than you allow", "Lower the cutting speed in the program."],
  [/^max_a_feed_deg_min exceeded/, "fix", "The rotary axis turns faster than you allow", "Lower the speed of the moves that turn A in the program."],
  [/^max_plunge_mm_min exceeded/, "fix", "The program goes down into the wood faster than you allow", "Lower the speed straight down in the program."],
  [/^([XYZ]) outside tool-center bounds/, "fix", "The cutter would go further in $1 than the machine reaches", "Move the board and set zero again, then tell how the machine stands. Or make the part smaller."],
  [/^too deep/, "fix", "The cutter goes deeper than you allow", "Cut less deep. Or measure again how deep it may go."],
  [/^rapid below clearance/, "fix", "The cutter moves fast below the height you allow", "Raise the travel height."],
  [/^too deep/, "fix", "It goes lower than you allow for this machine", "Cut less deep."],
  [/outside stock/, "fix", "A cut lies outside the board", "Move the cut, or check the size of the board and where zero is."],
  [/crosses the cut path and tabs|comes after .* but cuts inside|^.* overlaps /, "fix", "Two cuts get in each other's way", "Change their places or their order."],
  [/^M06 tool change to T([\d.]+)/, "look", "The program asks for cutter number $1", "At the machine, check that number $1 is the right cutter and that its length is measured."],
  [/^G93 inverse time/, "look", "The program sets a time for each move, not a speed", "The machine kept such a time in the test on 26 December. Still try the program in the air before you cut."],
  [/^work offset unset/, "look", "The program does not say which zero it uses", "It uses the one that is active at the machine, normally G54. Check that on the MASSO screen."],
  [/pause recorded/, "look", "The program stops and waits for you here", "Know why before you start again."],
  [/^Illustrative machine mesh · (.*)$/, "fix", (what) => "In the 3D picture: " + what.replace(" intersects ", " goes into the ").replace(" bed", " table"), "The machine in the picture is drawn, not measured in every part. Look closely at this place."],
  // Not said about this program yet. Nothing is wrong in the file.
  [/^Board not stated/, "setup", "Millroom does not know your board", "Without it nobody can tell if a cut goes too deep, or through the table."],
  [/^Cutter not stated/, "setup", "Millroom does not know your cutter", "Without it nobody can tell if the cutter, its shaft or the router hits something."],
  [/^Z plate may reach (stock|fixture \d+)/, "fix", (what) => `The plate that holds the router may hit ${thing(what)}`, "It is as high as that plate, or higher. Use something lower, or see that the plate never comes over it."],
  [/^Selected tool not confirmed/, "machine", MACHINE.installed_tool, ""],
];
const thing = (what) => (what === "stock" ? "the wood" : what.replace("fixture", "clamp"));

export function plain(text) {
  for (const [pattern, group, title, help] of FINDINGS) {
    const m = text.match(pattern);
    if (!m) continue;
    const fill = (t) => t.replace(/\$(\d)/g, (_, i) => m[i].replace(/\.0$/, ""));
    return { group, title: typeof title === "function" ? title(m[1], m[2]) : fill(title), help: fill(help), exact: text };
  }
  return { group: "fix", title: text, help: "", exact: "" };
}

const firstLine = (lines) => Number(String(lines ?? "").match(/\d+/)?.[0]) || null;

// The review of one program, sorted by who can do something about it.
export function sortFindings(report, extra = []) {
  const out = { fix: [], look: [], machine: [], setup: [] };
  if (!report) return out;
  const rows = report.findings ?? (report.errors ?? []).map((text) => {
    const m = text.match(/^L(\d+) (.*)$/s);
    return m ? { message: m[2], count: 1, lines: "L" + m[1] } : { message: text, count: 1, lines: "" };
  });
  // The picture gives one text for each line: "L12 what it saw".
  const seen = new Map();
  for (const text of extra) {
    const [, line, message] = text.match(/^L(\d+) (.*)$/s) ?? [null, "", text];
    const row = seen.get(message) ?? { message, count: 0, lines: [] };
    row.count++;
    if (line) row.lines.push("L" + line);
    seen.set(message, row);
  }
  for (const row of [...rows, ...[...seen.values()].map((r) => ({ ...r, lines: r.lines.join(", ") }))]) {
    const p = plain(row.message);
    out[p.group].push({ ...p, count: row.count ?? 1, lines: row.lines ?? "", line: firstLine(row.lines) });
  }
  const known = new Set(out.machine.map((m) => m.title));
  for (const key of report.missing ?? []) {
    const title = MACHINE[key] ?? key;
    if (!known.has(title)) out.machine.push({ group: "machine", title, help: "", exact: key, count: 1, lines: "", line: null });
    known.add(title);
  }
  return out;
}

const things = (n) => n + (n === 1 ? " thing" : " things");

// check: the collision answer of web/validateui.mjs. status is BLOCKED or MANUAL REVIEW and is always shown.
export function verdict(status, found, check) {
  if (found.setup?.length) return {
    fix: 0, title: "Tell Millroom about the board and the cutter", text: "Only the path of the cutter was read. Nothing is checked yet.", short: status + " · board and cutter not known, not checked",
  };
  const fix = problems(found.fix, check?.sections).length;
  const undecided = check?.busy ? "Still looking for collisions." : check?.retry || check?.tone === "idle" ? "The collision check is not done." : "";
  const title = fix ? things(fix) + " to fix" : undecided ? "Not fully checked yet" : "Nothing to fix found in the program";
  const text = fix ? "The program needs a change before it goes to the machine."
    : undecided ? undecided
      : status === "MANUAL REVIEW" ? "This is not an approval. You decide at the machine."
        : found.look.length || found.machine.length ? "Millroom does not approve it: some things are not known, or need your eyes at the machine." : "Read the exact text under Details.";
  return { fix, title, text, short: status + " · " + (fix ? things(fix) + " to fix" : undecided ? "not fully checked" : "nothing to fix found, not an approval") };
}

const NOT_CHECKED = [
  [/^Z travel at the stated stickout · the height/, "If the cutter reaches down to the work. Only how far the program goes up and down in all is compared with your Z travel"],
  [/^Z travel at the stated stickout/, "If Z reaches far enough up and down. You can give the Z travel under More, Your machine"],
  [/^Z plate · only its height/, "Exactly where the plate that holds the router is, because only its height is known. Everything as high as the plate is pointed out"],
  [/^Z plate/, "The plate that holds the router. You can give its height under More, Your machine"],
  [/^collet nut, router body, clamp and Z plate/, "The router and the plate that holds it. You can choose your router and give the height of the plate under More, Your machine"],
  [/^collet nut, router body and clamp/, "The router. You can choose yours under More, Your machine"],
  [/^feed against the axis limits/, "If the program asks for more speed than the machine has"],
  [/^X, Y, Z and A travel limits/, "If the job fits inside the machine's reach. You can give the working area under More, Your machine"],
  [/What lies under the table's surface/, "What is under the table top, because Millroom only knows the QCW frame of the Journeyman 48 × 32"],
  [/against the travel limits/, "If the job fits inside the machine's reach, because Millroom does not know where your zero is"],
  [/moves? before X, Y and Z were all known/, "The very first move, because Millroom does not know where the cutter starts"],
];
export const plainNotChecked = (text) => NOT_CHECKED.find(([p]) => p.test(text))?.[1] ?? text;

// "Cutter number 2", and by its name when it is known.
// What to do about an alarm of the machine. Only what is known; the MASSO screen always has the whole text.
const ALARMS = [
  [/e-?stop|emergency/i, "The emergency stop is pressed. See that everything stands still, then release the button."],
  [/door/i, "The machine believes a door or guard is open. Close it, or look at its switch."],
  [/tool setter|tool zero|tool length/i, "The length of the cutter was not measured. Look at the cutter, the tool setter and its cable, then measure again."],
  [/prob/i, "The measuring did not work. Look at the probe, its clip and its cable, then measure again."],
  [/limit|travel/i, "An axis would go further than the machine reaches. Look at the zero and the place of the board. Do not change the limits."],
  [/motor|drive|servo/i, "A motor reports a fault. Look at the lamp on that motor before you switch anything off."],
  [/hom(e|ing)/i, "The machine did not find home. See that nothing is in the way, then home it again."],
];
export const alarmHelp = (text) => ALARMS.find(([find]) => find.test(text))?.[1] ?? "Read the whole text on the MASSO screen before you clear it.";
const SIGNAL = { excellent: "very good", good: "good", fair: "just enough", weak: "weak. The machine may lose contact" };
// The Wi-Fi and the hours of use, one line each. What the machine did not tell is left out.
export function healthLines({ wifi, spindle_hours: spindle, lubrication }) {
  const hours = (n) => (Number.isFinite(n) ? Math.round(n) + " h" : "");
  const oil = hours(lubrication?.hours), remind = lubrication?.remind_hours > 0 ? hours(lubrication.remind_hours) : "";
  return [
    wifi?.quality && ["Wi-Fi", (SIGNAL[wifi.quality] ?? wifi.quality) + (Number.isFinite(wifi.dbm) ? " (" + wifi.dbm + " dBm)" : ""), wifi.quality === "weak"],
    spindle > 0 && ["Spindle has run", hours(spindle), false],
    oil && ["Since it was lubricated", oil + (remind ? " of " + remind : "") + (lubrication.due ? ". Time to lubricate" : ""), !!lubrication.due],
  ].filter(Boolean);
}

export const cutterName = ({ n, tool }) => (n ? "Number " + n + ": " : "") + (tool?.name ?? "not known");

const PARTS = { "Cutter flutes": "The cutter", "Cutter shank": "The smooth part of the cutter", "Collet nut": "The router's nut", "Router body": "The router", "Z plate": "The plate that holds the router", "Tool holder": "The router's nut", Clamp: "The router clamp" };
const CODES = {
  "engagement over flute": ["The cut is deeper than the cutting edge is long", "Cut less deep, or use a cutter with a longer edge."],
  "plunge too deep": ["This cutter cannot go straight down into wood", "Let it slope down into the cut, or use a cutter that cuts in the centre."],
  "spindle off in cut": ["It cuts before the router is started", "Start the router before the first cut."],
  "tool undefined": ["The program uses a cutter Millroom does not know", "Add the sizes of that cutter."],
  "x span": ["The program goes wider than your machine reaches", "Make the part smaller, or turn it. Check the working area under More, Your machine."],
  "y span": ["The program goes deeper from front to back than your machine reaches", "Make the part smaller, or turn it. Check the working area under More, Your machine."],
  "z span": ["The program goes further up and down than your Z travel", "Lower the travel height, or cut less deep. Check the Z travel under More, Your machine."],
  "feed over limit": ["It moves faster than the machine can", "Lower the cutting speed."],
};
// A group of the collision check, "Collet nut · stock", in words. The exact words stay in Details.
export function plainCollision(g) {
  if (!["collision", "margin"].includes(g.severity)) {
    const [title, help] = CODES[g.title.replace(" (estimated size)", "")] ?? [g.title, g.fix];
    return { title, help };
  }
  const [name, rest = ""] = g.title.split(" · "), guess = rest.endsWith(" (estimated size)");
  const what = rest.replace(" (estimated size)", ""), wood = what === "stock", table = what === "table";
  const flutes = name === "Cutter flutes";
  const help = table ? "If you want to cut through, say how far below the board the cutter may go. If not, cut less deep."
    : !wood ? "Move the clamp, use a longer cutter, or keep the cut away from it."
      : flutes ? "Raise the travel height, so the cutter lifts clear before it moves sideways."
        : name === "Z plate" ? "Use a thinner board, or raise the plate and write its new height under More settings." : "Cut less deep, or use a cutter that sticks out more.";
  return {
    title: (PARTS[name] ?? name) + (g.severity === "margin" ? " comes very close to " : " hits ") + (table ? "the table" : what ? thing(what) : "something") + (guess ? " (its size is estimated)" : ""),
    help,
  };
}

// The review and the collision check often see the same thing. It is one problem for the reader: the
// finding is put with the group it belongs to, with its own lines, and nothing is left out.
const SAME = [
  [/^Descending cut with non-center/, /^plunge too deep/],
  [/^Rapid intersects stock/, /^Cutter flutes · stock/],
  [/^Tip at or below stock bottom|cutter intersects bed$/, /^Cutter flutes · table/],
  [/^Unfluted shank reaches stock/, /^(Cutter shank · stock|engagement over flute)/],
  [/^Holder reaches stock/, /^(Collet nut|Tool holder|Router body) · stock/],
];
const spans = (lines) => [...lines.matchAll(/L?(\d+)(?:[-–](\d+))?/g)].map((m) => [+m[1], +(m[2] ?? m[1])]);
// Does the finding name lines that the group does not?
export const beyond = (item, group) => spans(item.lines).some(([a, b]) => !group.lines.some(([c, d]) => c <= a && b <= d));
export function problems(fix, sections = []) {
  const out = sections.flatMap((s) => s.groups).map((group) => ({ group, items: [] }));
  for (const item of fix) {
    const rule = SAME.find(([finding]) => finding.test(item.exact)), at = spans(item.lines);
    const home = rule && out.find((o) => o.group && rule[1].test(o.group.title) && o.group.lines.some(([a, b]) => at.some(([c, d]) => a <= d && c <= b)));
    if (home) home.items.push(item);
    else out.push({ group: null, items: [item] });
  }
  return out;
}

// Where zero is on the board, from the board the user stated: [x0, y0, z0, x1, y1, z1].
export function zeroPlace(stock) {
  if (!Array.isArray(stock) || stock.length !== 6) return "";
  const bar = readBar(stock.join());
  if (bar) return "Middle of the bar" + (bar.end === "left" ? ", at the end in the chuck" : bar.end === "right" ? ", at the end away from the chuck" : `, X ${-stock[0]} mm from the end in the chuck`);
  const [x0, y0, z0, x1, y1, z1] = stock, near = (a, b) => Math.abs(a - b) < 1e-3;
  const side = (a, b, low, high) => (near(a, 0) ? low : near(b, 0) ? high : near(a, -b) ? "middle" : "");
  const x = side(x0, x1, "left", "right"), y = side(y0, y1, "front", "back");
  const flat = !x || !y ? `X ${-x0} and Y ${-y0} mm from the front left corner`
    : x === "middle" && y === "middle" ? "Middle of the board"
      : x === "middle" ? `Middle of the ${y} edge` : y === "middle" ? `Middle of the ${x} edge` : `${y === "front" ? "Front" : "Back"} ${x} corner`;
  return flat + (near(z1, 0) ? ", on top of the board" : near(z0, 0) ? ", on the table under the board" : `, ${z1} mm below the top of the board`);
}

// A bar on the rotary axis turns around Y0 Z0, so its box is as far below and in front of zero as above and behind.
// end: the end where X0 is, the left one is in the chuck, "" when it is somewhere else. Null for a board.
export function readBar(text) {
  const box = String(text ?? "").split(",").map((v) => (v.trim() ? Number(v) : NaN));
  if (box.length !== 6 || !box.every(Number.isFinite)) return null;
  const [x0, y0, z0, x1, y1, z1] = box;
  if (!(z1 > 0) || y1 !== z1 || y0 !== -y1 || z0 !== -z1) return null;
  return { length: String(round(x1 - x0)), across: String(round(2 * z1)), end: x0 === 0 ? "left" : x1 === 0 ? "right" : "" };
}
export function writeBar({ length, across, end }) {
  const [L, D] = [length, across].map((v) => (String(v).trim() ? Number(v) : NaN)), r = round(D / 2);
  if (!(L > 0 && D > 0) || !["left", "right"].includes(end)) return "";
  return [end === "left" ? 0 : -L, -r, -r, end === "left" ? L : 0, r, r].map(round).join(",");
}
export const boardSize = (stock, section) => {
  const bar = readBar(stock?.join()), b = readBoard(stock?.join());
  // A square bar or a pipe: the box only says how far out the corners go.
  if (bar && section) return `${bar.length} mm long, ${section.width ? section.width + " × " + section.height + " mm" : bar.across + " mm across"}${section.wall ? ", " + section.wall + " mm thick walls" : ""}`;
  return bar ? `${bar.length} mm long, ${bar.across} mm across` : b.w && [b.w, b.d, b.t].join(" × ") + " mm";
};
// The program turns the bar: it has an A word outside its comments.
export const turnsBar = (source) => String(source ?? "").split("\n").some((l) => /A\s*[-+]?\.?\d/i.test(l.replace(/\([^()]*\)|;.*/g, " ")));

// The board as people say it. zero: which corner, "" when the box fits none of them. top: where Z0 is.
export const CORNERS = { fl: "Front left corner", fr: "Front right corner", bl: "Back left corner", br: "Back right corner", c: "Middle of the board" };
const round = (n) => Math.round(n * 1e4) / 1e4;
export function readBoard(text) {
  const box = String(text ?? "").split(",").map((v) => (v.trim() ? Number(v) : NaN));
  if (box.length !== 6 || !box.every(Number.isFinite)) return { w: "", d: "", t: "", zero: "", top: "", odd: !!String(text ?? "").trim() };
  const [x0, y0, z0, x1, y1, z1] = box, size = { w: round(x1 - x0), d: round(y1 - y0), t: round(z1 - z0) };
  const top = z1 === 0 ? "board" : z0 === 0 ? "table" : "";
  const zero = Object.keys(CORNERS).find((c) => String(corner(c, size.w, size.d)) === String([x0, y0])) ?? "";
  return { w: String(size.w), d: String(size.d), t: String(size.t), zero, top, odd: !zero || !top };
}
const corner = (c, w, d) => (c === "c" ? [round(-w / 2) + 0, round(-d / 2) + 0] : [c[1] === "r" ? -w : 0, c[0] === "b" ? -d : 0]);
export function writeBoard({ w, d, t, zero, top }) {
  const [W, D, T] = [w, d, t].map((v) => (String(v).trim() ? Number(v) : NaN));
  if (![W, D, T].every((n) => n > 0) || !(zero in CORNERS) || !["board", "table"].includes(top)) return "";
  const [x, y] = corner(zero, W, D), z = top === "board" ? -T : 0;
  return [x, y, z, x + W, y + D, z + T].map(round).join(",");
}

export const KINDS = { rect: "Groove around a rectangle", pocket: "Pocket", circle: "Round pocket or hole", profile: "Cut out a rectangle", 
  surface: "Flatten the whole board", contour: "Cut along an outline", area: "Clear out a shape",
  vcarve: "Carve letters or a drawing with a V cutter", engrave: "Engrave thin lines", edge: "Shape an edge", groove: "Dovetail or T-slot groove",
  keyhole: "Keyhole, to hang it on a screw", drill: "Drill holes", inlay: "Inlay: a pocket and a plug of other wood", other: "Drafted by an agent",
};

// How hard the cuts work the cutter: what the server says about them, and the numbers. Advice, never a finding.
export function loadRows(advice) {
  const of = (own, rule, unit) => own + unit + (rule == null ? "" : " (start rule " + rule + ")");
  return (advice?.cuts ?? []).map(({ at, name, kind, says = [], load }) => {
    const n = load.first_pass ?? load, parts = [of(load.chip_mm, load.chip_rule_mm, " mm for each cutting edge") + (load.assumed_edges ? ", if it has " + load.assumed_edges : "")];
    if (load.depth_mm != null) parts.push(of(load.depth_mm, load.depth_rule_mm, " mm deep"), n.width_mm + " mm wide" + (load.first_pass ? " at first, then " + load.width_mm : ""), of(n.removed_cm3_min, load.removed_rule_cm3_min, " cm³ of wood a minute"));
    if (load.finish) parts.push("last lap " + load.finish.width_mm + " mm wide and " + load.finish.depth_mm + " deep");
    const title = (name || KINDS[kind === "rectangle" ? "rect" : kind] || "Cut out several parts") + (at.length > 1 ? ", and " + (at.length - 1) + " more like it" : "");
    return { title, says: says.map((t) => t.replace("tool.teeth is not stated", "how many it has is not known: add it to the sizes of the cutter")), numbers: parts.join(", ") };
  });
}
// What is worth a word, once for all cuts that it holds for.
export function loadTips(rows) {
  const tips = new Map();
  for (const { title, says } of rows) if (says.length) tips.set(says.join("\n"), { says, titles: [...(tips.get(says.join("\n"))?.titles ?? []), title] });
  return [...tips.values()].map(({ says, titles }) => ({ says, title: titles.join("; ") }));
}

export const FIELDS = {
  x: "Start X, from zero (mm)", y: "Start Y, from zero (mm)", width: "Width, X (mm)", height: "Depth on the table, Y (mm)", diameter: "Finished diameter (mm)",
  depth: "How deep into the wood (mm)", stepdown: "Depth of each pass (mm)", stepover: "Width of each pass (mm)", clearance: "Travel height above zero (mm)",
  rpm: "Router speed (rpm)", feed: "Cutting speed (mm/min)", plunge: "Speed straight down (mm/min)",
  radius: "Corner radius (mm, empty = 0)", tabs: "Tabs that hold the part", tab_width: "Tab length (mm, empty = 10)", tab_height: "Tab thickness (mm, empty = 3)",
  outline: "What to cut", text: "The words", letters: "Height of the capital letters (mm)", font: "Letters", svg: "Drawing, as an SVG file or its path", svg_width: "Width of the drawing (mm, empty = as drawn)",
  dxf: "Drawing, as the text of a DXF file", layer: "Layer in the drawing (empty = all)", part: "Which of the two pieces",
  strategy: "Way of clearing", lead: "Come in beside the outline, radius (mm, empty = no)", finish: "Finishing pass: wood left for one last lap along the wall (mm, empty = no)", glue_gap: "Room for glue under the plug (mm, empty = 0.5)", fit: "Play around the plug (mm, empty = 0.1 for a flat cutter, 0 for a V cutter)",
  proud: "How far the plug stands up (mm, empty = 1.5, V cutter only)", vee_angle: "Angle of the V cutter that follows (degrees, only for a flat cutter)", cleared_by: "Flat cutter that went before (mm across, only for a V cutter)",
  points: "Points, one per line: X, Y (mm)", side: "Which side of the outline", size: "Width of the bevel (mm, only for a V cutter)", groove_width: "Width at the bottom (mm, empty = the cutter)",
  length: "Length of the slot (mm)", angle: "Direction (degrees, empty = 90, straight back)",
};
export const PLACE = ["outline", "text", "letters", "font", "svg", "dxf", "layer", "svg_width", "points", "part", "side", "x", "y", "width", "height", "radius", "diameter", "length", "angle", "groove_width", "size", "depth"]; // the part itself; the rest is how it is cut

// Fields that are a choice: [value, words]. The empty value keeps what Millroom does by itself.
export const PICKS = {
  tabs: [["", "Yes"], ["false", "No, the part comes loose"]],
  side: [["", "Outside it"], ["inside", "Inside it"], ["on", "On the line"]],
  font: [["", "Plain, bold"], ["sans", "Plain"], ["serif-bold", "With serifs, bold"]],
  outline: [["rect", "A rectangle"], ["circle", "A circle"], ["text", "Words"], ["line", "Straight lines between points"], ["svg", "A drawing (SVG)"], ["dxf", "A drawing (DXF)"]],
  strategy: [["", "Rings, in shallow passes"], ["adaptive", "Narrow cuts of even width, in deep passes"]],
  part: [["pocket", "The pocket in the board"], ["plug", "The plug of the other wood"]],
};
export const LONG = ["text", "svg", "dxf", "points"]; // written on several lines
export const ABOUT = {
  rect: "The middle of the cutter follows the rectangle.",
  profile: "Cuts outside the rectangle. Start X and Y are its front left corner. Tabs must be longer than the cutter is wide.",
  circle: "Start X and Y are the middle of the hole.",
  surface: "Cuts a thin layer off the whole board, with a wide flat cutter.",
  contour: "Follows the outline down through the wood. Tabs hold the part until you cut them yourself.",
  area: "Clears everything inside the outline down to one depth. Letters keep their holes. Narrow, deep passes need a flat cutter and a pass of at most half its width.",
  vcarve: "The V cutter goes deeper where the shape is wide. Leave the depth empty for sharp edges all the way.",
  engrave: "A thin line of one depth. Words become single lines.",
  edge: "The tip of the cutter follows the edge of the part. State the outline of the part itself. The wood outside it must be gone, or the outline is the edge of the board.",
  groove: "The cutter is wider at the bottom, so it must come in from the edge of the board. Start at an edge. A T-slot needs a straight groove first, as an earlier program on the same board.",
  keyhole: "Goes straight down, along the slot, and back up through the same hole.",
  drill: "Goes down in steps and lifts to clear the chips.",
  inlay: "Cut the pocket in one board and the plug in another, as two programs with the same outline and depth. With a V cutter the plug is cut as in a mirror, turned over and glued in. What stands up is sawn or planed off.",
  other: "An agent drafted this cut. It is kept as it is.",
};
export const DEPTHS = { inlay: "How deep the pocket is (mm, the same for both)", vcarve: "Deepest (mm, empty = as deep as the shape needs)", edge: "How deep into the wood (mm, empty = the whole profile)" };

// labels: LABELS of web/draft.mjs, whose names the list of gaps uses.
export function plainGap(gap, labels) {
  if (gap === "stock box (six numbers)") return "size of the board and zero";
  if (gap === "tool") return "cutter";
  if (gap.startsWith("cutter number")) return gap;
  const [, cut = "", rest] = gap.match(/^(operation \d+: )?(.*)$/s);
  const name = (label) => {
    const key = Object.keys(labels).find((k) => labels[k] === label);
    return key ? FIELDS[key].replace(/ \(.*| *, .*/, "").toLowerCase() : label.replace(/^fixture (\d+) \(six numbers\)$/, "clamp $1");
  };
  return cut.replace("operation", "cut") + rest.split(", ").map(name).join(", ");
}

// Sizes the review refuses to be without.
export function cutterGaps(tool) {
  const names = { stickout: "how far it sticks out", holder: "width of the nut", rpm_limit: "highest speed", center_cut: "if it cuts in the centre" };
  return tool ? Object.keys(names).filter((k) => tool[k] == null).map((k) => names[k]) : [];
}

// Three.js says "Error creating WebGL context." when the system draws no 3D at all, as on most virtual Macs.
export const noPicture = (e) => /webgl/i.test(e.message)
  ? "No 3D view: this computer gives the app no 3D graphics. That is common on a virtual computer or over remote desktop. The checks and everything else work."
  : "No 3D view: " + e.message;
