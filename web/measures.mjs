// The measuring steps: what the checks need to know of the machine, and of how it stands for one program. Written like
// the steps of the guide (steps.mjs): title, what to do, right when, if not. The server keeps the answers
// (/api/measures). A step may be left out; the check then says so. No number is ever suggested.
const step = (id, art, sv, en, more = {}) => ({ id, art, sv, en, ...more });
const field = (sv, en, unit, more = {}) => ({ label: [sv, en], unit, ...more });
const num = (text) => (String(text ?? "").trim() ? Number(String(text).trim().replace(",", ".").replace("−", "-")) : NaN);
const round = (n) => Math.round(n * 1000) / 1000 + 0;
const show = (n) => (n == null ? "" : String(round(n)));

// How the fields of a step become the answer the server keeps, and back. put gives the changed answers.
const one = (key, of = (n) => n) => ({ get: (a) => [a?.[key] == null ? "" : show(of(a[key]))], put: (a, [n]) => ({ ...a, [key]: round(of(n)) }), drop: (a) => ({ ...a, [key]: null }), has: (a) => a?.[key] != null });
const two = (key) => ({ get: (a) => [0, 1].map((i) => show(a?.[key]?.[i])), put: (a, v) => ({ ...a, [key]: v.map(round) }), drop: (a) => ({ ...a, [key]: null }), has: (a) => a?.[key] != null });
const part = (key, axes, get, put) => ({
  get: (a) => get(a?.[key] ?? {}), put: (a, v) => ({ ...a, [key]: { ...a?.[key], ...put(v) } }),
  drop: (a) => ({ ...a, [key]: Object.fromEntries(Object.entries(a?.[key] ?? {}).filter(([k]) => !axes.includes(k))) }),
  has: (a) => axes.every((k) => a?.[key]?.[k] != null),
});
const LOW_FIRST = ["Det lägsta talet ska stå först, och det högsta sist.", "The lowest number goes first and the highest last."];
const above = (...[[a, b]]) => (a < b ? null : LOW_FIRST);
const positive = ([n]) => (n > 0 ? null : ["Talet ska vara större än 0.", "The number must be more than 0."]);
const endsOf = (axis) => step("ends" + axis, "ends" + axis,
  [`Hur långt når ${axis}?`, `Öppna F1 på maskinen och sidan för axel ${axis}. Läs av gränserna för hur långt den får gå (soft limits). Ett av talen kan vara minus. Kör ingen axel till stoppet.`, "Båda talen är avskrivna precis som de står, med minus där det finns.", "Står talen i tum? Gånga med 25,4. Hittar du dem inte, hoppa över."],
  [`How far does ${axis} go?`, `Open F1 at the machine and the page for axis ${axis}. Read the limits for how far it may go (soft limits). One may be minus. Do not drive an axis to its stop.`, "Both numbers are copied just as they are, with the minus where there is one.", "Are they in inches? Multiply by 25.4. If you cannot find them, leave this out."],
  { reach: true, fields: [field("Lägst", "Lowest", "mm"), field("Högst", "Highest", "mm")], check: above, ...part("ends_mm", [axis], (m) => [0, 1].map((i) => show(m[axis]?.[i])), (v) => ({ [axis]: v.map(round) })) });

export const MACHINE_STEPS = [
  endsOf("X"), endsOf("Y"), endsOf("Z"),
  step("feed", "speedXY",
    ["Högsta fart för X och Y", "Läs av den högsta farten (max feed) på F1, på sidorna för X och Y. Skriv den lägre av de två. Vill du aldrig fräsa så fort, skriv en lägre fart.", "Farten är den högsta du vill tillåta när den fräser.", "Står farten i tum per minut? Gånga med 25,4."],
    ["The highest speed of X and Y", "Read the highest speed (max feed) on F1, on the pages for X and Y. Write the lower of the two. If you never want to cut that fast, write a lower speed.", "It is the highest speed you want to allow while cutting.", "Is it in inches per minute? Multiply by 25.4."],
    { fields: [field("Högsta fart", "Highest speed", "mm/min")], check: positive, ...one("max_feed_mm_min") }),
  step("plunge", "speedZ",
    ["Högsta fart rakt ner", "Läs av den högsta farten (max feed) på F1, på sidan för Z. Vill du aldrig gå ner så fort i trä, skriv en lägre fart.", "Farten är den högsta du vill tillåta rakt ner.", "Står farten i tum per minut? Gånga med 25,4."],
    ["The highest speed straight down", "Read the highest speed (max feed) on F1, on the page for Z. If you never want to go down into wood that fast, write a lower speed.", "It is the highest speed you want to allow straight down.", "Is it in inches per minute? Multiply by 25.4."],
    { fields: [field("Högsta fart", "Highest speed", "mm/min")], check: positive, ...one("max_plunge_mm_min") }),
  step("turn", "speedA",
    ["Högsta fart för rotationsaxeln", "Skriv hur fort axel A får vridas när den fräser, i grader per minut. Den får inte vara högre än farten (max feed) på F1, på sidan för A.", "Farten är den högsta du vill tillåta när den vrider och fräser.", "Har du ingen rotationsaxel? Hoppa över."],
    ["The highest speed of the rotary axis", "Write how fast axis A may turn while it cuts, in degrees per minute. It must not be higher than the speed (max feed) on F1, on the page for A.", "It is the highest speed you want to allow while it turns and cuts.", "No rotary axis? Leave this out."],
    { optional: true, fields: [field("Högsta fart", "Highest speed", "°/min")], check: positive, ...one("max_a_feed_deg_min") }),
  step("rpm", "dialEnds",
    ["Routerns lägsta och högsta varvtal", "Läs på skylten på routern eller i dess manual. Där står hur många varv i minuten den går på lägsta och högsta läget (rpm).", "Du har båda talen, från just din router.", "Slitet märke? Sök på modellnumret hos tillverkaren."],
    ["The router's lowest and highest speed", "Read the label on the router or its manual. It says how many turns per minute it makes at the lowest and the highest setting (rpm).", "You have both numbers, for your very router.", "Is the label worn? Look up the model number at the maker."],
    { fields: [field("Lägst", "Lowest", "rpm"), field("Högst", "Highest", "rpm")], check: (v) => (v[0] < 0 ? positive([-1]) : above(v)), ...two("rpm_range") }),
  step("nut", "nutHeight",
    ["Mutterns höjd över bordet", "Kör hem, så står Z högst upp. Dra ur routerns sladd. Mät med linjal rakt upp från bordet till undersidan av muttern som håller fräsen.", "Z står högst upp och linjalen står på bordet, inte på en skiva.", "Är routern flyttad i sin hållare efter mätningen? Mät igen."],
    ["The height of the nut above the table", "Home the machine, so Z is at the top. Unplug the router. Measure with a ruler straight up from the table to the underside of the nut that holds the cutter.", "Z is at the top and the ruler stands on the table, not on a board.", "Has the router been moved in its mount since? Measure again."],
    { reach: true, fields: [field("Höjd", "Height", "mm")], check: positive, ...one("nut_height_mm") }),
];

export const PROGRAM_STEPS = [
  step("cutter", "rightCutter",
    ["Rätt fräs sitter i", "Jämför fräsen i routern med den som programmet är gjort för. Dra ur routerns sladd innan du tar i den.", "Typ, bredd och hur långt den sticker ut stämmer.", "Byt fräs, och nollställ Z igen. Eller ändra fräsen i programmet."],
    ["The right cutter is fitted", "Compare the cutter in the router with the one the program is made for. Unplug the router before you touch it.", "The kind, the width and how far it sticks out all match.", "Change the cutter, and zero Z again. Or change the cutter of the program."],
    { fields: [], cutter: true, get: () => [], put: (a, _, tool) => ({ ...a, installed_tool: tool }), drop: (a) => ({ ...a, installed_tool: null }), has: (a) => a?.installed_tool != null }),
  step("place", "atZero",
    ["Var på maskinen är nollan?", "Lyft fräsen högt. Kör till X 0 och Y 0, så som du nollställde. Läs av X och Y i den lilla rutan för maskinens egna mått (Machine).", "De stora siffrorna visar 0 och du har skrivit av de små.", "Visar rutan sträckan som är kvar? Byt till maskinens läge."],
    ["Where on the machine is the zero?", "Lift the cutter high. Go to X 0 and Y 0, as you zeroed it. Read X and Y in the small panel with the machine's own position (Machine).", "The big digits show 0 and you have copied the small ones.", "Does the panel show the distance to go? Switch it to the machine position."],
    { fields: [field("Machine X", "Machine X", "mm"), field("Machine Y", "Machine Y", "mm")], ...part("zero_mm", ["X", "Y"], (m) => [show(m.X), show(m.Y)], ([X, Y]) => ({ X: round(X), Y: round(Y) })) }),
  step("height", "twoHeights",
    ["Läs av Z på två ställen", "Låt maskinen stå still. Läs av Z i de stora siffrorna och Z i den lilla rutan (Machine). Skillnaden visar hur högt nollan ligger.", "Båda är avlästa utan att Z rörts emellan, med minus där det finns.", "Rörde sig Z? Läs av båda igen."],
    ["Read Z in two places", "Leave the machine still. Read Z in the big digits, and Z in the small panel (Machine). The difference tells how high the zero is.", "Both were read without Z moving in between, with the minus where there is one.", "Did Z move? Read both again."],
    { fields: [field("Stora Z", "Big Z", "mm"), field("Machine Z", "Machine Z", "mm")], ...part("zero_mm", ["Z"], (m) => (m.Z == null ? ["", ""] : ["0", show(m.Z)]), ([work, own]) => ({ Z: round(own - work) })) }),
  step("high", "highest",
    ["Hur högt måste den lyfta?", "Mät från Z-nollan upp till det högsta på bordet: skruv, klämma eller skiva. Lägg till några millimeter. Under den höjden får den inte flytta sig fort.", "Fräsen går fri över allt på den höjden.", "Sänk eller flytta klämman om programmet inte lyfter så högt."],
    ["How high must it lift?", "Measure from the Z zero up to the highest thing on the table: screw, clamp or board. Add a few millimetres. Below that height it may not move fast.", "The cutter goes clear over everything at that height.", "Lower or move the clamp if the program does not lift that high."],
    { low: { art: "highestLow" }, fields: [field("Höjd över nollan", "Height above the zero", "mm")], check: positive, ...one("clearance_z_mm") }),
  step("deep", "deepest",
    ["Hur djupt får den gå?", "Mät från Z-nollan ner till det djupaste fräsen får nå. Oftast är det skivans tjocklek, och lite till om du fräser igenom ner i en offerskiva.", "Djupare än så finns inget som får skadas, som skruv eller bord.", "Ingen offerskiva? Då får den inte gå djupare än skivan."],
    ["How deep may it go?", "Measure from the Z zero down to the deepest place the cutter may reach. Mostly that is the thickness of the board, and a little more if you cut through into a spoilboard.", "Nothing below that may be harmed, like a screw or the table.", "No spoilboard? Then it may not go deeper than the board."],
    { low: { art: "deepestLow",
      sv: ["Hur djupt får den gå?", "Programmet har Z 0 på bordet. Skriv hur djupt under nollan fräsen får nå. Skriv 0 om den aldrig får gå ner i det skivan ligger på.", "Djupare än så finns inget som får skadas, som skruv eller bord.", "Ingen offerskiva? Skriv 0."],
      en: ["How deep may it go?", "The program has Z 0 on the table. Write how far below the zero the cutter may reach. Write 0 if it may never go into what the board lies on.", "Nothing below that may be harmed, like a screw or the table.", "No spoilboard? Write 0."] },
      fields: [field("Djup under nollan", "Depth below the zero", "mm")], check: ([n]) => (n >= 0 ? null : ["Skriv djupet utan minus.", "Write the depth without a minus."]), ...one("lowest_tip_z_mm", (n) => -n) }),
];

/** The steps to go through. reach: the ends of the axes are not known already. low: the program has Z 0 on the table. */
export const stepsFor = (kind, { reach = true, low = false } = {}) =>
  (kind === "machine" ? MACHINE_STEPS.filter((s) => reach || !s.reach) : PROGRAM_STEPS.map((s) => (low && s.low ? { ...s, ...s.low } : s)));

/** The numbers in the fields, or { problem: [sv, en] } when they cannot be right. */
export function readFields(s, texts) {
  const v = s.fields.map((_, i) => num(texts[i]));
  if (!v.every(Number.isFinite)) return { problem: s.fields.length > 1 ? ["Skriv båda talen, eller hoppa över steget.", "Write both numbers, or leave the step out."] : ["Skriv ett tal, eller hoppa över steget.", "Write a number, or leave the step out."] };
  const problem = s.check?.(v);
  return problem ? { problem } : { v };
}

/** Only the measures of this very program that are not too old count. The others are shown to start from. */
export const holds = (program, sha, now) => !!program && program.sha256 === sha && now - program.at < 12 * 3600;
/** An optional step is not missed: not every machine has a rotary axis. */
export const missingOf = (steps, answers) => steps.filter((s) => !s.optional && !s.has(answers));
