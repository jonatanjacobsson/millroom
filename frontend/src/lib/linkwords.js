// What the Connection part says about MASSO Link, in Swedish and English. Pure, so that node can test it.
// `link` is the answer of /api/link, `session` that of /api/controller.
const mb = (bytes, lang) => (bytes / 1e6).toLocaleString(lang, { maximumFractionDigits: 0 });

const TROUBLE = {
  no_download: ["Filen gick inte att hämta. Har datorn som kör Millroom internet?", "The file could not be fetched. Does the computer that runs Millroom have internet?"],
  cut_short: ["Hämtningen bröts innan hela filen var här. Försök igen.", "The download broke off before the whole file was here. Try again."],
  wrong_file: ["Filen är inte den som Millroom känner till, så den kastades. MASSO kan ha bytt den. Försök igen, eller vänta på en ny Millroom.", "The file is not the one Millroom knows, so it was thrown away. MASSO may have changed it. Try again, or wait for a new Millroom."],
  disk: ["Det gick inte att skriva på disken. Är den full?", "The disk could not be written. Is it full?"],
  missing: ["Programmet finns inte där det låg. Hämta det igen.", "The program is not where it was. Fetch it again."],
  changed: ["Programmet är ändrat sedan det hämtades, så Millroom startar det inte. Hämta det igen.", "The program was changed after it was fetched, so Millroom does not start it. Fetch it again."],
  system: ["Den här datorns system kan inte köra MASSO Link. På Linux behövs glibc 2.34 eller nyare.", "The system of this computer cannot run MASSO Link. On Linux it needs glibc 2.34 or newer."],
  start: ["MASSO Link startade inte.", "MASSO Link did not start."],
  keychain: ["MASSO Link svarade inte. Det sparar en nyckel i Macens nyckelring. Frågar macOS efter lösenordet till nyckelringen, så svara på det och försök igen.", "MASSO Link did not answer. It keeps a key in the keychain of the Mac. If macOS asks for the password of the keychain, answer it and try again."],
  ended: ["MASSO Link stannade flera gånger.", "MASSO Link stopped several times."],
};
const AGAIN = ["missing", "changed"]; // only a new copy helps

// { key, title, text, more, calm, act }. act: what the person can do now: choose, fetch, cancel, start, again, connect,
// machine (type the address and the code), or "" when there is nothing to do.
export function linkView(link, session, lang) {
  const say = (sv, en) => (lang === "sv" ? sv : en);
  const view = (key, act, title, text, rest) => ({ key, act, title, text, calm: false, more: "", ...rest });
  if (!link.software) {
    return view("choose", "choose", say("Vilken programvara har din MASSO?", "Which software does your MASSO have?"),
      say("Tryck F1 på maskinen och öppna About. Där står versionen.", "Press F1 at the machine and open About. It shows the version."), { calm: true });
  }
  if (!link.own) return null;
  const offer = link.offer, trouble = link.trouble;
  const wrong = trouble && (TROUBLE[trouble.code] ?? TROUBLE.start)[lang === "sv" ? 0 : 1];
  switch (link.phase) {
    case "unsupported":
      return view("unsupported", "", say("MASSO Link finns inte för den här datorn", "There is no MASSO Link for this computer"),
        say(`MASSO gör det för Windows, Mac och Linux på Intel eller AMD. Millroom körs nu på ${link.system}. Kör Millroom på en sådan dator, eller flytta filerna med ett USB-minne.`,
          `MASSO makes it for Windows, Mac, and Linux on Intel or AMD. Millroom now runs on ${link.system}. Run Millroom on such a computer, or carry the files on a USB stick.`));
    case "none":
      return view("none", "fetch", wrong ? say("Hämtningen lyckades inte", "The download did not work") : say("MASSO Link behövs", "MASSO Link is needed"),
        wrong ?? say("Maskiner med V6 nås genom MASSO:s eget program, MASSO Link. Millroom hämtar det från MASSO och sköter det sedan åt dig.",
          "Machines with V6 are reached through MASSO's own program, MASSO Link. Millroom fetches it from MASSO and then looks after it for you."),
        { calm: !wrong, more: wrong ? trouble.text : "", button: say(`Hämta MASSO Link ${offer.version} från ${offer.from} (${mb(offer.bytes, lang)} MB)`, `Fetch MASSO Link ${offer.version} from ${offer.from} (${mb(offer.bytes, lang)} MB)`) });
    case "fetching":
      return view("fetching", "cancel", say("Hämtar MASSO Link…", "Fetching MASSO Link…"),
        say(`${link.percent ?? 0} % av ${mb(offer.bytes, lang)} MB från ${offer.from}`, `${link.percent ?? 0}% of ${mb(offer.bytes, lang)} MB from ${offer.from}`), { calm: true });
    case "starting":
      return view("starting", "", say("Startar MASSO Link…", "Starting MASSO Link…"), wrong ? say("Det stannade. Millroom försöker igen.", "It stopped. Millroom tries again.") : say("Det tar några sekunder.", "This takes a few seconds."),
        { calm: !wrong, more: wrong ? trouble.text : "" });
    case "paused":
      return view("paused", "connect", say("Frånkopplad", "Disconnected"), say("MASSO Link är avstängt här, så andra program kan nå maskinen. Tryck Anslut när Millroom ska ta över igen.", "MASSO Link is off here, so other programs can reach the machine. Press Connect when Millroom should take over again."), { calm: true });
    case "failed":
      return view("failed", trouble?.code === "system" ? "" : AGAIN.includes(trouble?.code) ? "again" : "start", say("MASSO Link är inte igång", "MASSO Link is not running"), wrong ?? "", { more: trouble?.text ?? "" });
  }
  if (session?.connected) return null;
  const machine = session?.backend === "link3" ? session.machine : null;
  const wait = machine?.code_wait_s > 0 ? say(` Maskinen tar emot en ny kod om ${machine.code_wait_s} s.`, ` The machine takes a new code in ${machine.code_wait_s} s.`) : "";
  switch (machine?.connection) {
    case "pin_required":
      return view("wrong_code", "machine", say("Fel åtkomstkod", "Wrong access code"), say("Läs koden på maskinens skärm igen: F1 och sedan Network. Stora och små bokstäver är olika.", "Read the code on the machine's screen again: F1, then Network. Capital and small letters are different.") + wait);
    case "no_pin":
      return view("no_code", "machine", say("Åtkomstkoden saknas", "The access code is missing"), say("Den står på maskinens skärm: F1 och sedan Network.", "It is on the machine's screen: F1, then Network."));
    case "other_client":
      return view("held", "", say("Ett annat program är anslutet till maskinen", "Another program is connected to the machine"),
        say(`Bara ett i taget kan vara det. Stäng MASSO Link ${machine.held_by ? "på " + machine.held_by : "på den andra datorn"}, så ansluter Millroom av sig självt.`, `Only one at a time can be. Close MASSO Link ${machine.held_by ? "at " + machine.held_by : "on the other computer"}, and Millroom connects by itself.`));
    case "offline":
      return view("offline", "", say("Maskinen svarar inte", "The machine does not answer"),
        say(`Är den på, och på samma nät? Adressen här är ${session.host}. Millroom försöker hela tiden.`, `Is it on, and on the same network? The address here is ${session.host}. Millroom keeps trying.`));
    case "connecting":
      return view("connecting", "", say("Ansluter till maskinen…", "Connecting to the machine…"), say(`Adressen är ${session.host}.`, `The address is ${session.host}.`), { calm: true });
  }
  if (machine || !session?.error) return view("looking", "", say("Letar efter maskinen…", "Looking for the machine…"), "", { calm: true });
  return view("machine", "machine", say("Vilken maskin?", "Which machine?"), say("Adressen och åtkomstkoden står på maskinens skärm: F1 och sedan Network.", "The address and the access code are on the machine's screen: F1, then Network."), { calm: true });
}
