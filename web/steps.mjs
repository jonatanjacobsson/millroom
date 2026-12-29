// F7 as short tasks: one step at a time with a picture, what to do and how to see that it is right.
// Text per language: [title, what to do, done when, if it is not right]. The facts come from
// research/onefinity/guide.md and facts.json. A tick is the operator's own note and approves nothing.
import { ART, dialFor, skew } from "./stepart.mjs";
import { ROTARY_ART } from "./rotaryart.mjs";
import { ROTARY_TASKS } from "./rotarysteps.mjs";
import { loadEvidence, recorded, saveEvidence } from "./evidence.mjs";

/** All drawings by name. */
export const DRAW = { ...ART, ...ROTARY_ART };
const step = (id, art, sv, en, more = {}) => ({ id, art, sv, en, ...more });
export const TASKS = [
  { id: "cut", art: "watch", sv: ["Fräsa ett jobb", "Varje gång, innan du startar"], en: ["Cut a job", "Every time, before you start"], steps: [
    step("file", "file", ["Rätt fil är laddad", "Titta på maskinens skärm. Filnamnet ska vara jobbet du tänker köra.", "Namnet på skärmen är ditt jobb.", "Ladda rätt fil på F6 på maskinen."], ["The right file is loaded", "Look at the machine's screen. The file name must be the job you mean to run.", "The name on the screen is your job.", "Load the right file on F6 at the machine."], { live: "file" }),
    step("dial", "dial", ["Ställ varvtalet på routern", "Vrid ratten för hand och sätt i sladden. Programmet kan inte ändra varvet. Skriv S-talet från programmet så visar bilden rätt läge.", "Ratten står som på bilden.", "Tvinga inte ratten under 1 eller över 6."], ["Set the router speed", "Turn the dial by hand and plug the router in. The program cannot change the speed. Type the program's S number and the picture shows the position.", "The dial matches the picture.", "Do not force the dial below 1 or above 6."], { ask: { type: "number", label: ["S-tal i programmet", "S number in the program"], unit: "rpm", start: "19500", check: (v) => (dialFor(+v) ? null : ["Ratten klarar 10 000 till 30 000", "The dial covers 10,000 to 30,000"]) } }),
    step("clamps", "pathView", ["Skruvar och klämmor ur vägen", "Visa banan på MASSO-skärmen. Jämför med var skruvarna sitter på riktigt.", "Ingen skruv eller klämma nära banan, inte heller där fräsen flyttar sig.", "Flytta fästet. Kontrollera sedan att skivan ligger kvar."], ["Screws and clamps out of the way", "Show the path on the MASSO screen. Compare it with where the screws really are.", "No screw or clamp near the path, also where the cutter only moves across.", "Move the clamp. Then check that the board has not shifted."]),
    step("boot", "boot", ["Sätt ner dammborsten", "Borsten ska precis nudda träet. Se till att slangen kan följa med hela vägen.", "Borsten nuddar och slangen har slack.", "Borsten trycks ihop eller slangen stramar: justera."], ["Lower the dust brush", "The brush should just touch the wood. Make sure the hose can follow all the way.", "The brush touches and the hose has slack.", "Brush squashed or hose tight: adjust it."]),
    step("protect", "protect", ["Glasögon och hörselskydd", "Ta på dem nu, innan något snurrar.", "Båda sitter på.", "Starta inte utan."], ["Glasses and ear protection", "Put them on now, before anything spins.", "Both are on.", "Do not start without them."]),
    step("holdStop", "holdStop", ["Vet hur du stannar allt", "Feed Hold stannar rörelsen, men routern fortsätter snurra. Leta upp nödstoppet och routerns egen knapp.", "Du når båda utan att sträcka dig över fräsen.", "Ställ dig så att du når dem."], ["Know how to stop everything", "Feed Hold stops the movement, but the router keeps spinning. Find the emergency stop and the router's own switch.", "You reach both without leaning over the cutter.", "Stand where you can reach them."]),
    step("watch", "watch", ["Starta vid maskinen och titta på början", "Tryck Rewind på maskinen, starta där och håll handen nära stoppet tills den första banan ser rätt ut.", "Fräsen går dit du väntade dig och på rätt djup.", "Stoppa direkt. Kontrollera nollpunkten och filen."], ["Start at the machine and watch", "Press Rewind at the machine, start there, and keep your hand near the stop until the first cuts look right.", "The cutter goes where you expected, at the right depth.", "Stop at once. Check the zero point and the file."], { live: "run" }),
    step("measure", "measurePart", ["Mät den första biten", "Mät ett mått som du vet, innan du fräser fler.", "Måttet stämmer med ritningen.", "Fräs inte fler. Kontrollera fräsens bredd och nollpunkten."], ["Measure the first part", "Measure a size you know before you cut more.", "The size matches the drawing.", "Do not cut more. Check the cutter width and the zero point."]),
  ] },
  { id: "bit", art: "tighten", sv: ["Byta fräs", "Och mäta hur långt den sticker ut"], en: ["Change the cutter", "And measure how far it sticks out"], steps: [
    step("unplug", "unplug", ["Dra ur routerns sladd", "Dra ur kontakten, inte bara strömbrytaren.", "Sladden är ur.", "Rör inte fräsen förrän sladden är ur."], ["Unplug the router", "Pull the plug, not just the switch.", "The plug is out.", "Do not touch the cutter until it is unplugged."]),
    step("nut", "nutOff", ["Lossa muttern och ta ur fräsen", "Håll i fräsen så att den inte faller. Blås bort damm i spännhylsan.", "Fräsen är ute och hylsan är ren.", "Dra aldrig åt muttern utan fräs. Då kan hylsan gå sönder."], ["Loosen the nut and take the cutter out", "Hold the cutter so it does not drop. Blow dust out of the collet.", "The cutter is out and the collet is clean.", "Never tighten the nut without a cutter. The collet can break."]),
    step("shank", "shank", ["Sätt i den nya fräsen", "Skjut in det släta skaftet, minst 19 mm. Skären ska vara helt utanför.", "Minst 19 mm av skaftet sitter i hylsan.", "Når den inte ner till träet är fräsen för kort. Välj en längre."], ["Put the new cutter in", "Push the smooth shank in, at least 19 mm. The cutting edges stay fully outside.", "At least 19 mm of the shank is inside.", "If it does not reach the wood, the cutter is too short. Use a longer one."]),
    step("tighten", "tighten", ["Dra åt muttern", "Dra åt ordentligt och känn på fräsen.", "Fräsen går inte att rubba för hand.", "Lossa, rengör och dra åt igen."], ["Tighten the nut", "Tighten it firmly and feel the cutter.", "You cannot move the cutter by hand.", "Loosen, clean and tighten again."]),
    step("stickout", "stickout", ["Mät hur långt den sticker ut", "Mät från mutterns underkant till fräsens spets.", "Måttet är större än det djupaste snittet.", "Fräs inte djupare än så. Annars slår muttern i träet."], ["Measure how far it sticks out", "Measure from the bottom of the nut to the tip of the cutter.", "It is longer than the deepest cut.", "Do not cut deeper than that. The nut would hit the wood."], { ask: { type: "number", label: ["Mutter till spets", "Nut to tip"], unit: "mm", keep: true } }),
    step("rezero", "againZ", ["Kom ihåg: Z är fel nu", "Den nya fräsen är inte lika lång som den gamla.", "Du nollställer Z innan du fräser.", "Kör inget program förrän Z är nollat."], ["Remember: Z is wrong now", "The new cutter is not the same length as the old one.", "You zero Z before you cut.", "Run no program until Z is zeroed."], { next: "zero" }),
  ] },
  { id: "zero", art: "corner", sv: ["Nollställa", "Visa maskinen var träet ligger"], en: ["Set zero", "Show the machine where the wood is"], steps: [
    step("hold", "hold", ["Skivan ligger platt och sitter fast", "Borsta bort spån under. Tryck på hörnen och försök skjuta skivan åt sidan.", "Den varken gungar eller glider.", "Lägg om den eller sätt fler fästen."], ["The board is flat and held", "Brush away chips underneath. Press the corners and try to push the board sideways.", "It does not rock or slide.", "Lay it again or add more clamps."]),
    step("xy", "corner", ["Nollställ X och Y i hörnet", "Kör fräsens mitt till det främre vänstra hörnet. Nollställ X och Y på maskinen.", "Skärmen visar X 0 och Y 0 när fräsen är över hörnet.", "Säger programmet en annan nollpunkt? Använd den i stället."], ["Zero X and Y at the corner", "Move the centre of the cutter to the front left corner. Zero X and Y at the machine.", "The screen shows X 0 and Y 0 with the cutter over the corner.", "Does the program name another zero point? Use that one."], { place: true }),
    step("thick", "plateThick", ["Mät plattans tjocklek", "Mät med skjutmått, från undersidan till ytan där fräsen tar i. Skriv talet här. Det är bara din anteckning, maskinen får det i ett senare steg.", "Måttet är från din egen platta.", "Fel tal ger fel djup i hela jobbet. Mät en gång till."], ["Measure how thick the plate is", "Use calipers, from the underside to the face the cutter touches. Type it here. It is only your note, the machine gets it in a later step.", "The size is from your own plate.", "A wrong number makes the whole job the wrong depth. Measure again."], { ask: { type: "number", label: ["Plattans tjocklek", "Plate thickness"], unit: "mm", keep: true, check: (v) => (Number(String(v).replace(",", ".")) > 0 ? null : ["Skriv ett tal större än 0", "Type a number above 0"]) } }),
    step("magnet", "magnetOn", ["Sätt magneten på routern", "Dra ur routerns sladd. Sätt magneten på spännhylsans mutter, på ren metall.", "Magneten sitter fast och sladden hänger fritt.", "Larmar maskinen när magneten tar i? Ta bort den och mät inte. Kontrollera ingången först."], ["Put the magnet on the router", "Unplug the router. Put the magnet on the collet nut, on clean metal.", "The magnet holds and the lead hangs free.", "Alarm when the magnet touches? Take it off and do not probe. Check the input first."]),
    step("contact", "plateTest", ["Prova kontakten för hand", "Tryck F3 på MASSO och öppna Probing. Håll plattan mot fräsen och titta på lampan för proben högst upp på skärmen.", "Grön när plattan nuddar och släckt när du tar bort den. Varje gång.", "Mät inte. Då stannar inte maskinen. Rengör fräs, platta och magnet och prova igen."], ["Test the contact by hand", "Press F3 on the MASSO and open Probing. Hold the plate against the cutter and watch the probe light at the top of the screen.", "Green when the plate touches and off when you take it away. Every time.", "Do not probe. The machine would not stop. Clean cutter, plate and magnet and try again."]),
    step("under", "plateUnder", ["Lägg plattan under fräsen", "Platt på träet, eller på bordet om programmet har Z 0 där. Kör fräsen till strax ovanför plattan. Ändra inte nollpunkten för X och Y.", "Fräsen är rakt över plattan och rör den inte.", "Ligger det spån under? Borsta bort dem. Plattan får inte gunga."], ["Lay the plate under the cutter", "Flat on the wood, or on the table if the program has Z 0 there. Move the cutter to just above the plate. Do not change the zero of X and Y.", "The cutter is right above the plate and does not touch it.", "Chips underneath? Brush them away. The plate must not rock."], { place: true, low: {
      art: "plateUnderLow",
      sv: ["Lägg plattan på bordet", "Programmet har Z 0 på bordet, under träet. Lägg plattan platt på bordet bredvid skivan. Kör fräsen till strax ovanför. Ändra inte nollpunkten för X och Y.", "Plattan ligger på samma bord som skivan, inte på träet, och fräsen är rakt över.", "Ligger det en offerskiva under träet? Då ska plattan ligga på den."],
      en: ["Lay the plate on the table", "The program has Z 0 on the table, under the wood. Lay the plate flat on the table beside the board. Move the cutter to just above it. Leave X and Y zero alone.", "The plate lies on the same table as the board, not on the wood, with the cutter right above.", "Is there a spoilboard under the wood? Then the plate goes on that."],
    } }),
    step("fill", "probeFill", ["Fyll i måttet på MASSO", "Under Probing, mätning av ovansidan: Z Offset är plattans tjocklek, Z Position är 0. Tryck Save Settings.", "Z Offset är samma tal som du mätte, och rätt nollpunkt visas högst upp, oftast G54.", "Ändringar gäller först när de är sparade. Fyll i och spara igen."], ["Type the size into the MASSO", "Under Probing, top of part: Z Offset is the plate thickness, Z Position is 0. Press Save Settings.", "Z Offset is the number you measured, and the right work offset shows at the top, usually G54.", "Changes only count once they are saved. Type and save again."], { uses: "thick" }),
    step("z", "plateProbe", ["Låt maskinen hitta Z", "Håll handen vid Feed Hold. Tryck på rutan i mitten av mätbilden. Fräsen sänks själv mot plattan.", "Den nuddade plattan, gick upp igen och stannade.", "Stannar den inte vid plattan: Feed Hold direkt. Prova kontakten igen innan du gör om."], ["Let the machine find Z", "Keep a hand at Feed Hold. Press the square in the middle of the probing picture. The cutter goes down to the plate by itself.", "It touched the plate, went up again and stopped.", "Not stopping at the plate: Feed Hold at once. Test the contact again before you retry."], { low: { art: "plateProbeLow" } }),
    step("away", "plateOff", ["Ta bort platta, sladd och magnet", "Lägg undan alla tre. Magneten är lätt att glömma.", "Inget ligger kvar på träet eller sitter på routern.", "Plocka bort det innan du sätter i routerns sladd."], ["Take away plate, lead and magnet", "Put all three away. The magnet is easy to forget.", "Nothing is left on the wood or the router.", "Remove it before you plug the router in."]),
    step("proof", "lift15", ["Bevisa att Z stämmer", "Höj till Z 15 och mät avståndet mellan spetsen och träet.", "Du mäter ungefär 15 mm.", "Fel med plattans tjocklek? Kontrollera Z Offset och mät om. Starta inte."], ["Prove that Z is right", "Raise to Z 15 and measure from the tip to the wood.", "You measure about 15 mm.", "Off by the plate thickness? Check Z Offset and probe again. Do not start."], { low: {
      art: "lift15Low",
      sv: ["Bevisa att Z stämmer", "Programmet har Z 0 på bordet. Höj fräsen över träets höjd, kör ut bredvid skivan och ställ Z på ett tal du kan mäta. Mät från spetsen till bordet.", "Måttet är samma tal som Z på skärmen.", "Fel med plattans tjocklek? Kontrollera Z Offset och mät om. Starta inte."],
      en: ["Prove that Z is right", "The program has Z 0 on the table. Raise the cutter above the wood, move beside the board and set Z to a number you can measure. Measure from the tip to the table.", "The size is the same number as Z on the screen.", "Off by the plate thickness? Check Z Offset and probe again. Do not start."],
    } }),
  ] },
  { id: "on", art: "home", sv: ["Slå på maskinen", "Och låt den hitta hem"], en: ["Switch the machine on", "And let it find home"], steps: [
    step("estop", "estopOut", ["Dra ut nödstoppet först", "Gör det innan du slår på strömmen.", "Knappen står ute.", "Fick du larm på Z? Slå av strömmen och börja om med knappen utdragen."], ["Release the emergency stop first", "Do it before you switch the power on.", "The button stands out.", "Got a Z alarm? Power off and start again with the button released."]),
    step("clear", "clearTable", ["Töm bordet", "Ta bort verktyg och lösa saker från bordet och skenorna.", "Inget ligger i vägen.", "Flytta det nu. Maskinen känner inte av hinder."], ["Clear the table", "Take tools and loose things off the table and the rails.", "Nothing is in the way.", "Move it now. The machine cannot feel obstacles."]),
    step("lamps", "lampGreen", ["Slå på och titta på motorerna", "Varje motor har en liten lampa.", "Lampan lyser grönt på alla fyra.", "Rött betyder fel. Öppna uppgiften Larm eller stopp."], ["Switch on and look at the motors", "Each motor has a small lamp.", "The lamp is green on all four.", "Red means a fault. Open the task Alarm or stop."], { fix: "alarm" }),
    step("home", "home", ["Kör hem", "Tryck HOME på maskinen. Först upp (Z), sedan åt vänster (X), sist mot dig (Y).", "Alla tre stannade av sig själva, utan larm.", "Stoppa. Kör inte hem om och om igen."], ["Home it", "Press HOME at the machine. First up (Z), then left (X), then towards you (Y).", "All three stopped by themselves with no alarm.", "Stop. Do not home again and again."], { fix: "alarm" }),
  ] },
  { id: "after", art: "vacuum", sv: ["Efter jobbet", "Städa och smörj"], en: ["After the job", "Clean and oil"], steps: [
    step("off", "unplug", ["Vänta tills fräsen står still", "Dra sedan ur routerns sladd.", "Inget snurrar och sladden är ur.", "Rör inget förrän det står helt still."], ["Wait until the cutter stands still", "Then unplug the router.", "Nothing spins and the plug is out.", "Touch nothing until it stands still."]),
    step("vacuum", "vacuum", ["Dammsug", "Bordet, skenorna och runt spännhylsan. Efter varje jobb.", "Inga spån kvar på skenorna.", "Spån på skenorna ger ryckiga rörelser. Ta en gång till."], ["Vacuum", "The table, the rails and around the collet. After every job.", "No chips left on the rails.", "Chips on the rails make it jerk. Go over them again."]),
    step("air", "air", ["Blås rent skenor och skruvar", "Tryckluft längs skenorna och kulskruvarna, varannan till var tredje körtimme.", "Skenor och skruvar är blanka.", "Blås igen, från flera håll."], ["Blow the rails and screws clean", "Compressed air along the rails and ball screws, every 2 to 3 hours of running.", "Rails and screws are shiny.", "Blow again, from several sides."], { ask: { type: "date", label: ["Senast gjort", "Last done"], keep: true } }),
    step("oil", "oil", ["Olja kulskruvarna", "3-in-1-olja i oljehålen, var till var fjärde vecka. Kör sedan axlarna från ände till ände.", "Oljan är utspridd och droppar är avtorkade.", "Täck träet först. Olja ger fläckar."], ["Oil the ball screws", "3-in-1 oil in the oil ports, every 1 to 4 weeks. Then run the axes from end to end.", "The oil is spread and drips are wiped off.", "Cover the wood first. Oil leaves stains."], { ask: { type: "date", label: ["Senast gjort", "Last done"], keep: true } }),
  ] },
  { id: "alarm", tone: "bad", art: "hitStop", sv: ["Larm eller stopp", "Maskinen larmar eller hittar inte hem"], en: ["Alarm or stop", "The machine alarms or cannot home"], steps: [
    step("stop", "hitStop", ["Tryck på nödstoppet", "Vänta tills allt står still. Fotografera larmet på skärmen.", "Allt står still och du har en bild.", "Snurrar routern än? Stäng av den på dess egen knapp."], ["Press the emergency stop", "Wait until everything stands still. Take a photo of the alarm on the screen.", "Everything is still and you have a photo.", "Router still spinning? Use its own switch."]),
    step("lamp", "lamp", ["Vad visar motorlampan?", "Titta på alla fyra motorerna. Välj det du ser på den som avviker.", "Du har valt det du ser.", "Syns ingen lampa har motorn ingen ström. Kontrollera dess kontakt med strömmen av."], ["What does the motor lamp show?", "Look at all four motors. Choose what you see on the odd one.", "You have chosen what you see.", "No lamp means no power to that motor. Check its plug with the power off."], { ask: { type: "choice", options: [
      ["green", ["Grönt", "Green"], ["Motorn mår bra. Felet sitter någon annanstans, ofta i en givare.", "The motor is fine. The fault is elsewhere, often a sensor."]],
      ["both", ["Rött och grönt växlar", "Red and green alternate"], ["Motorn har tappat sitt läge. Slå av och på, och kör hem.", "The motor lost its position. Power off and on, then home."]],
      ["red", ["Rött hela tiden", "Steady red"], ["Motorn har tappat steg. Slå av och på, och kör hem.", "The motor lost steps. Power off and on, then home."]],
      ["flash", ["Blinkar rött", "Flashes red"], ["Räkna blinkningarna. 5 vid start betyder oftast att Z har sjunkit: slå av, dra ut nödstoppet, slå på. 1 till 4 är elfel: fotografera och kontakta supporten.", "Count the flashes. 5 at power-up usually means Z dropped: power off, release the stop, power on. 1 to 4 are electrical: take photos and contact support."]],
    ] } }),
    step("sensor", "sensor", ["Titta på givaren", "Strömmen av. Blås rent den lilla ljusgivaren på axeln och skydda den från solljus.", "Ren givare, rak flagga och hel kabel.", "Är något trasigt: fotografera och kontakta supporten. Koppla aldrig förbi en givare."], ["Look at the sensor", "Power off. Blow the small light sensor on the axis clean and keep sunlight off it.", "Clean sensor, straight flag and whole cable.", "Something broken: take photos and contact support. Never bypass a sensor."]),
    step("power", "powerCycle", ["Av, vänta 30 sekunder, på", "Dra ut nödstoppet innan du slår på.", "Lamporna lyser grönt.", "Samma larm igen? Sluta försöka och kontakta supporten med dina bilder."], ["Off, wait 30 seconds, on", "Release the emergency stop before you switch on.", "The lamps are green.", "Same alarm again? Stop trying and send your photos to support."]),
    step("home", "home", ["Kör hem igen", "Maskinen vet inte längre var den är.", "Alla tre axlar stannade utan larm.", "Fräs inget. Kontakta supporten."], ["Home it again", "The machine no longer knows where it is.", "All three axes stopped with no alarm.", "Do not cut. Contact support."], { next: "resume" }),
  ] },
  { id: "resume", tone: "bad", art: "boundary", sv: ["Fortsätta ett avbrutet jobb", "Efter stopp mitt i ett program"], en: ["Resume a stopped job", "After a stop in mid program"], steps: [
    step("moved", "moved", ["Sitter skivan exakt kvar?", "Känn på skivan och titta på kanterna.", "Den har inte rört sig alls.", "Fortsätt inte på den här biten. Börja om på en ny."], ["Is the board exactly in place?", "Feel the board and look at its edges.", "It has not moved at all.", "Do not go on with this piece. Start a new one."]),
    step("check", "corner", ["Kör hem och kontrollera hörnet", "Kör sedan till X 0 Y 0 med fräsen högt.", "Fräsen står rakt över samma hörn som förut.", "Nollpunkten är borta. Nollställ på nytt mot samma hörn."], ["Home it and check the corner", "Then move to X 0 Y 0 with the cutter high.", "The cutter is right above the same corner as before.", "The zero point is lost. Set it again at the same corner."], { fix: "zero" }),
    step("same", "file", ["Samma fil, inte en ny version", "Titta på filnamnet på maskinens skärm.", "Det är exakt samma fil.", "Ladda originalfilen igen."], ["The same file, not a new version", "Look at the file name on the machine's screen.", "It is exactly the same file.", "Load the original file again."], { live: "file" }),
    step("line", "boundary", ["Börja där en ny del börjar", "Välj en rad där fräsen är uppe och ska till nästa form. Välj aldrig en rad mitt i ett snitt.", "Raden är en förflyttning högt över träet.", "Backa till en tidigare rad."], ["Start where a new part begins", "Choose a line where the cutter is up and on its way to the next shape. Never a line in the middle of a cut.", "The line is a move high above the wood.", "Go back to an earlier line."]),
    step("go", "watch", ["Starta vid maskinen och titta", "Maskinen kör fram till startraden först. Kontrollera att inga fästen är i vägen.", "Routern snurrar innan fräsen går ner, och den hamnar i samma spår.", "Stoppa direkt."], ["Start at the machine and watch", "The machine first moves to the start line. Check that no clamp is in the way.", "The router spins before the cutter goes down, and it lands in the same groove.", "Stop at once."], { live: "run" }),
  ] },
  { id: "once", keep: true, art: "slider", sv: ["Engångskontroller", "Görs en gång, svaren sparas"], en: ["One-time checks", "Done once, answers are saved"], steps: [
    step("rod", "rod", ["Vilken Z-axel har du?", "Mät tjockleken på en av de blanka stängerna på Z.", "Du har valt 16 eller 20 mm.", "Mät igen på en ren del av stången."], ["Which Z axis do you have?", "Measure the thickness of one of the bright rods on Z.", "You have chosen 16 or 20 mm.", "Measure again on a clean part of the rod."], { ask: { type: "choice", keep: true, options: [["20", ["20 mm", "20 mm"], ["Z-20. Stämmer med din rörelse på 160 mm.", "Z-20. Matches your 160 mm of travel."]], ["16", ["16 mm", "16 mm"], ["Z-16. Den har bara 133 mm rörelse. Säg till, för Millroom räknar med 160.", "Z-16. It only has 133 mm of travel. Tell us, because Millroom counts on 160."]]] } }),
    step("slider", "slider", ["Vilka hål sitter Z i?", "Z-axelns plåt har en rad hål. Se vilka skruvarna sitter i, räknat uppifrån.", "Du har valt läge 1 till 4.", "Flytta inget nu. Notera bara hur det är."], ["Which holes hold Z?", "The plate of the Z axis has a column of holes. See which ones the screws use, counted from the top.", "You have chosen position 1 to 4.", "Move nothing now. Just note how it is."], { ask: { type: "choice", keep: true, options: [1, 2, 3, 4].map((n) => [String(n), [String(n), String(n)], n === 1 ? ["Hänger lägst. Tillverkaren rekommenderar det för Makita.", "Hangs lowest. The maker recommends it for a Makita."] : [`Hänger ${String(((n - 1) * 22.2).toFixed(1)).replace(".", ",")} mm högre än läge 1. En kort fräs kanske inte når ner.`, `Hangs ${((n - 1) * 22.2).toFixed(1)} mm higher than position 1. A short cutter may not reach.`]]) } }),
    step("arm", "armHit", ["Går dammborsten fri i hörnet?", "Kör långsamt till främre vänstra hörnet med borsten på.", "Armen går fri hela vägen.", "Stoppa innan den tar i. Flytta armen eller nollpunkten."], ["Does the dust brush clear the corner?", "Move slowly to the front left corner with the brush fitted.", "The arm is clear all the way.", "Stop before it touches. Move the arm or the zero point."]),
    step("hold", "outlets", ["Vad stannar vid Feed Hold?", "Ingen fräs i. Kör ett program i luften och tryck Feed Hold. Titta på uttagen.", "Du har valt det som stannade.", "Gör om och titta på ett uttag i taget."], ["What stops on Feed Hold?", "No cutter fitted. Run a program in the air and press Feed Hold. Watch the outlets.", "You have chosen what stopped.", "Repeat and watch one outlet at a time."], { ask: { type: "choice", keep: true, options: [["vac", ["Bara dammsugaren", "Only the vacuum"], ["Som tillverkaren beskriver. Routern måste du stänga av själv.", "As the maker describes. You must stop the router yourself."]], ["none", ["Inget av dem", "Neither"], ["Båda fortsätter. Räkna med att fräsen snurrar.", "Both keep on. Expect the cutter to spin."]], ["both", ["Båda", "Both"], ["Bra. Kontrollera att routern startar igen innan fräsen rör sig.", "Good. Check that the router starts again before the cutter moves."]]] } }),
    step("estop", "estopTest", ["Stänger nödstoppet av uttagen?", "Dra ur routern först. Starta ett program i luften, tryck nödstopp och titta på lamporna ROUTER och VAC.", "Du har valt det du såg.", "Prova aldrig med fräsen snurrande."], ["Does the emergency stop cut the outlets?", "Unplug the router first. Start a program in the air, press the stop and watch the ROUTER and VAC lamps.", "You have chosen what you saw.", "Never try it with the cutter spinning."], { ask: { type: "choice", keep: true, options: [["off", ["Lamporna slocknar", "The lamps go out"], ["Nödstoppet stannar routern också. Kör hem efteråt.", "The stop also stops the router. Home it afterwards."]], ["on", ["Lamporna lyser kvar", "The lamps stay on"], ["Viktigt: nödstoppet stannar inte routern. Använd routerns egen knapp.", "Important: the stop does not stop the router. Use its own switch."]]] } }),
    step("square", "diagonals", ["Är maskinen vinkelrät?", "Fräs en stor rektangel och mät båda diagonalerna. Skriv in dem så räknar guiden.", "Felet är så litet att det duger för dina jobb.", "Mät igen med ett längre mått innan du justerar något."], ["Is the machine square?", "Cut a large rectangle and measure both diagonals. Type them in and the guide does the maths.", "The error is small enough for your jobs.", "Measure again over a longer distance before you adjust anything."], { ask: { type: "square", keep: true } }),
    step("tram", "tram", ["Står routern rakt?", "Dra ur sladden. Fäst en arm i hylsan och vrid runt för hand. Känn avståndet till bordet på vänster sida, i mitten och på höger sida.", "Avståndet är lika runt om på alla tre ställen.", "Skiljer det bara på ett ställe är det bordet eller ramen, inte routern."], ["Is the router straight?", "Unplug it. Fix an arm in the collet and turn it by hand. Check the gap to the table at the left, middle and right.", "The gap is the same all round at all three places.", "Different in one place only means the table or frame, not the router."]),
    step("usb", "usb", ["Spara inställningarna", "Spara till USB från F1 på maskinen. Lägg filerna på datorn också.", "Båda filerna finns på USB-minnet.", "Uppdatera inget på maskinen förrän du har en kopia."], ["Save the settings", "Save to USB from F1 at the machine. Copy the files to your computer too.", "Both files are on the USB drive.", "Update nothing on the machine until you have a copy."], { ask: { type: "date", label: ["Senast sparat", "Last saved"], keep: true } }),
  ] },
  // MASSO V6, from the vendor's install page and release notes of 2026-12-21: sources mv6i, mv6r, mload in guide.md.
  { id: "fwprep", group: "firmware", keep: true, art: "usb", sv: ["1. Förbered V6", "Kopior och filer, inget ändras än"], en: ["1. Prepare for V6", "Copies and files, nothing changes yet"], steps: [
    step("beta", "fwReset", ["Är det läge att byta?", "V6 är en öppen beta med kända fel, och MASSO avråder för maskiner i produktion. Bytet nollställer alla inställningar.", "Inget jobb är på gång och du har tid att skriva in allt igen.", "Vänta på den färdiga versionen. Kopiorna i den här uppgiften är bra att ha ändå."], ["Is this the time to change?", "V6 is a public beta with known bugs, and MASSO advises against it on production machines. It resets every setting.", "No job is waiting and you have time to enter everything again.", "Wait for the finished version. The copies in this task are worth having anyway."], { ask: { type: "choice", keep: true, options: [["wait", ["Jag väntar", "I will wait"], ["Bra. Gör kopiorna i den här uppgiften och stanna där.", "Good. Make the copies in this task and stop there."]], ["beta", ["Jag kör betan", "I will run the beta"], ["Räkna med att saker kan bete sig fel. Provkör varje jobb i luften först.", "Expect things to misbehave. Run every job in the air first."]]] } }),
    step("about", "fwAbout", ["Skriv upp versionerna", "Öppna F1 och About på maskinen. Fotografera serienummer, mjukvara och kärna (kernel eller core).", "Du har en bild där alla tre syns.", "Hittar du ingen kernel står den troligen som Core. Kärnuppdateringen visar också numret."], ["Note the versions", "Open F1 and About at the machine. Photograph the serial number, software and kernel or core.", "You have a picture that shows all three.", "If there is no kernel line it is probably called Core. The kernel updater shows the number too."]),
    step("save", "usb", ["Spara inställningarna på nytt", "F1, Save and Load Calibration Settings. Tryck Save to file och sedan Save Printable File. En gammal kopia duger inte om du har ändrat något.", "Settings, Tools och textfilen finns på minnet med dagens datum.", "Fortsätt inte utan alla tre. Prova ett annat USB-minne."], ["Save the settings again", "F1, Save and Load Calibration Settings. Press Save to file, then Save Printable File. An old copy will not do if you changed anything since.", "Settings, Tools and the text file are on the drive with today's date.", "Do not go on without all three. Try another USB drive."], { ask: { type: "date", label: ["Senast sparat", "Last saved"], keep: true } }),
    step("photos", "fwPhotos", ["Fotografera alla sidor på F1", "Ta med varje axel, homing, spindel, in- och utgångar med Invert, verktygen och nollpunkterna på F4.", "Du kan läsa varje siffra på bilderna.", "Ta om de suddiga. Det är de här bilderna du skriver av."], ["Photograph every page on F1", "Include each axis, homing, spindle, inputs and outputs with Invert, the tools, and the offsets on F4.", "You can read every number in the pictures.", "Retake the blurred ones. You will copy from these."]),
    step("computer", "fwCopy", ["Lägg allt på datorn", "Kopiera hela USB-minnet. Ta också med din nuvarande v5-fil, den som slutar på .HTG och har ditt serienummer i namnet.", "Kopiorna och v5-filen ligger på datorn, inte bara på minnet.", "Saknas v5-filen? Hämta den på myWorkshop nu. Utan den kan du inte gå tillbaka."], ["Put it all on the computer", "Copy the whole USB drive. Include your present v5 file, the one ending in .HTG with your serial number in the name.", "The copies and the v5 file are on the computer, not only on the drive.", "No v5 file? Get it from myWorkshop now. Without it you cannot go back."]),
    step("download", "fwCopy", ["Hämta två filer", "Logga in på myWorkshop. Hämta kärnuppdateringen (kernel) och V6 för din styrning. Svenska finns inte, så välj vilket språkpaket som helst.", "Du har två filer för ditt serienummer.", "Hämta dem bara från myWorkshop. Hör av dig till MASSO om de saknas."], ["Download two files", "Log in to myWorkshop. Get the kernel update and V6 for your controller. Each package has English and one more language.", "You have two files for your serial number.", "Get them only from myWorkshop. Ask MASSO if they are missing."]),
    step("stick", "fwStick", ["Gör i ordning USB-minnet", "Märkesminne på högst 32 GB, formaterat FAT32 med MBR. Skapa mappen MASSO och lägg kärnfilen, V6 och v5-filen i den.", "Alla tre filerna ligger i mappen MASSO.", "Formatera först när kopiorna finns på datorn. Formatering tömmer minnet."], ["Prepare the USB drive", "A branded drive of 32 GB at most, FAT32 with MBR. Make a folder named MASSO and put the kernel file, V6 and the v5 file in it.", "All three files are in the MASSO folder.", "Format only when the copies are on the computer. Formatting empties the drive."]),
    step("power", "fwPower", ["Ordna säker ström", "Ha en UPS till styrningen om du kan. Ta fram ett USB-tangentbord och en mus, skärmen kan vridas under bytet.", "Strömmen är säker, och tangentbord och mus finns framme.", "Åska eller risk för strömavbrott? Gör det en annan dag."], ["Arrange safe power", "Run the controller from a UPS if you can. Get out a USB keyboard and mouse, the screen can rotate during the change.", "The power is safe, and the keyboard and mouse are ready.", "Storm or risk of a power cut? Do it another day."], { next: "fwinstall" }),
  ] },
  { id: "fwinstall", group: "firmware", keep: true, art: "fwKernel", sv: ["2. Installera V6", "Kärnan, V6 och inställningarna"], en: ["2. Install V6", "The kernel, V6 and the settings"], steps: [
    step("ready", "unplug", ["Kopiorna klara, routern urdragen", "Gå igenom uppgift 1 först. Dra ur routerns sladd och ta ur fräsen.", "Kopiorna är från i dag och routern är urdragen.", "Gör klart uppgift 1. Ett avbrott utan kopior kostar dig alla inställningar."], ["Copies made, router unplugged", "Do task 1 first. Unplug the router and take the cutter out.", "The copies are from today and the router is unplugged.", "Finish task 1. Without copies you lose every setting."], { fix: "fwprep" }),
    step("loader", "fwLoader", ["Öppna laddningsskärmen", "Dra ur USB-minnet. Slå på styrningen och knacka på skärmen direkt, om och om igen. Sätt i minnet först när laddningsskärmen syns.", "Du ser en lista med filerna.", "Slå av och försök igen. Minnet ska vara urdraget när du slår på."], ["Open the loading screen", "Unplug the USB drive. Switch the controller on and tap the screen at once, again and again. Plug the drive in when the loading screen shows.", "You see a list with the files.", "Power off and try again. The drive must be out when you switch on."]),
    step("kernel", "fwKernel", ["Uppdatera kärnan", "Välj kärnfilen och tryck Enter, sedan Update kernel. RÖR INTE ström, nödstopp eller USB-minne förrän det står klart.", "Det står Kernel updated, 3.20. Tryck Exit.", "Kod 50 eller 60: låt strömmen vara på och kontakta MASSO. Kod 10, 20, 30: gamla kärnan är kvar, starta om och prova igen."], ["Update the kernel", "Select the kernel file and press Enter, then Update kernel. DO NOT TOUCH the power, emergency stop or USB drive until it is finished.", "It says Kernel updated, 3.20. Tap Exit.", "Code 50 or 60: keep the power on and contact MASSO. Code 10, 20 or 30: the old kernel is intact, restart and try again."]),
    step("load", "fwLoader", ["Ladda V6", "Dra ur minnet och öppna laddningsskärmen igen, som i steg 2. Välj V6-filen och tryck Enter.", "Styrningen startar om och visar V6.", "Startar den inte? Öppna laddningsskärmen och ladda v5, se uppgift 3."], ["Load V6", "Unplug the drive and open the loading screen again, as in step 2. Select the V6 file and press Enter.", "The controller restarts and shows V6.", "It does not start? Open the loading screen and load v5, see task 3."], { fix: "fwback" }),
    step("enter", "fwReset", ["Skriv in inställningarna för hand", "F1, Settings. Lås upp med hänglåset, koden är HTG från början. Skriv av textfilen och spara varje sida. Ladda aldrig v5-filen i V6.", "Varje sida stämmer med textfilen och bilderna.", "Kör inte maskinen med en sida ogjord."], ["Enter the settings by hand", "F1, Settings. Unlock with the padlock, the code is HTG at first. Copy the text file and save every page. Never load the v5 file into V6.", "Every page matches the text file and the pictures.", "Do not move the machine with a page left undone."]),
    step("gantry", "fwGantry", ["Kontrollera Y och B extra noga", "Portalen har två motorer. B ska vara slavad till Y, ha samma Invert som förut och köra hem i samma steg som Y.", "Slavning, Invert och homing är exakt som på bilderna.", "Rör ingen axel. Fel här kan dra portalen sned."], ["Check Y and B with extra care", "The gantry has two motors. B must be slaved to Y, keep its old Invert and home in the same step as Y.", "Slaving, Invert and homing are exactly as in the pictures.", "Move no axis. A mistake here can twist the gantry."]),
    step("inputs", "sensor", ["Prova givarna för hand", "Öppna Inputs & outputs. För en metallbit mot varje hemgivare. Prova också nödstoppet, proben och verktygsmätaren.", "Rätt rad ändras varje gång, och bara den.", "Rätta ingången eller Invert. Kör inte hem förrän alla svarar."], ["Try the sensors by hand", "Open Inputs & outputs. Hold a piece of metal at each home sensor. Try the emergency stop, probe and tool setter too.", "The right line changes each time, and only that one.", "Correct the input or its Invert. Do not home until all respond."]),
    step("home", "home", ["Jogga lite och kör sedan hem", "Jogga varje axel några millimeter, långsamt. Kör sedan hem med handen på nödstoppet.", "Rätt håll, båda sidor av portalen följs åt, och den hittar hem.", "Tryck nödstopp. Jämför axelns sida med bilden."], ["Jog a little, then home", "Jog each axis a few millimetres, slowly. Then home with your hand on the emergency stop.", "Right direction, both gantry sides move together, and it finds home.", "Press the emergency stop. Compare the axis page with the picture."], { fix: "alarm" }),
    step("measure", "measurePart", ["Mät att 100 mm blir 100 mm", "Jogga 100 mm i X, Y och Z och mät. Har du rotaryn på, vrid A ett varv och se att märket kommer tillbaka.", "Alla mått stämmer.", "Jämför sträcka och pulser per varv med textfilen."], ["Check that 100 mm is 100 mm", "Jog 100 mm in X, Y and Z and measure. With the rotary fitted, turn A once and see that the mark comes back.", "All sizes are right.", "Compare distance and pulses per revolution with the text file."]),
    step("save6", "usb", ["Spara V6-inställningarna", "F1, Settings, Save and load settings. Tryck Save settings och Save a readable copy. Lägg dem i en egen mapp på datorn.", "V6-kopian ligger för sig, skild från v5.", "Blanda inte ihop dem. En v5-fil ska aldrig laddas i V6."], ["Save the V6 settings", "F1, Settings, Save and load settings. Press Save settings and Save a readable copy. Put them in their own folder on the computer.", "The V6 copy is separate from the v5 one.", "Do not mix them up. A v5 file must never be loaded into V6."]),
    step("air", "airRun", ["Provkör ett jobb i luften", "Nollställ om X, Y och Z. Kör ett känt jobb högt över träet. Låt matningen stå på 100 %: i V6 ändrar den även snabbflyttarna.", "Banan är som förut och inget rör sig oväntat.", "Stoppa. Fräs inte i trä förrän du vet varför."], ["Run a job in the air", "Zero X, Y and Z again. Run a known job high above the wood. Keep the feed at 100 %: in V6 it changes the rapid moves too.", "The path is as before and nothing moves unexpectedly.", "Stop. Do not cut wood until you know why."]),
    step("app", "file", ["Kontrollera appen", "Titta om Millroom ser maskinen. Med V6 går det genom MASSO Link 3 på servern, med åtkomstkoden från F1, Network.", "Appen visar maskinen, eller så vet du att USB gäller tills vidare.", "Lägg filen på USB-minnet och ladda den på F6."], ["Check the app", "See whether Millroom finds the machine. With V6 it goes through MASSO Link 3 on the server, with the access code from F1, Network.", "The app shows the machine, or you know to use USB for now.", "Put the file on the USB drive and load it on F6."], { live: "file" }),
  ] },
  { id: "fwback", group: "firmware", art: "powerCycle", sv: ["3. Gå tillbaka till v5", "Om V6 inte fungerar"], en: ["3. Go back to v5", "If V6 does not work"], steps: [
    step("load", "fwLoader", ["Ladda v5-filen", "Dra ur USB-minnet, slå på och knacka på skärmen. Sätt i minnet, välj v5-filen och tryck Enter. Kärnan ska vara kvar som den är.", "Styrningen startar med v5.", "Ligger filen i mappen MASSO? Annars hämta den på myWorkshop."], ["Load the v5 file", "Unplug the drive, switch on and tap the screen. Plug it in, select the v5 file and press Enter. Leave the kernel as it is.", "The controller starts with v5.", "Is the file in the MASSO folder? Otherwise get it from myWorkshop."]),
    step("restore", "usb", ["Läs in v5-kopian", "F1, Save and Load Calibration Settings, Load from file. Använd kopian du sparade i v5. Starta sedan om styrningen.", "Inställningarna är tillbaka efter omstarten.", "Får du fel om skadade inställningar, skriv in dem från textfilen."], ["Load the v5 copy", "F1, Save and Load Calibration Settings, Load from file. Use the copy you saved in v5. Then restart the controller.", "The settings are back after the restart.", "If it says the settings are corrupted, enter them from the text file."]),
    step("compare", "fwPhotos", ["Jämför innan du kör", "Gå igenom varje sida på F1 mot textfilen. Titta extra på Y, B och Invert.", "Allt stämmer.", "Rätta det först. Rör ingen axel innan."], ["Compare before you run", "Check every page on F1 against the text file. Look closely at Y, B and Invert.", "Everything matches.", "Correct it first. Move no axis before that."], { next: "on" }),
  ] },
  ...ROTARY_TASKS,
];

const KEY = "millroom.steps", LANG = "millroom.lang", STALE_MS = 12 * 3600e3;
const UI = {
  sv: { ask: "Vad ska du göra?", firmware: "Uppdatera MASSO till V6", firmwareNote: "Gör 1 redan nu. V6 är en beta, så vänta gärna med 2.", rotary: "Rotary-axeln", rotaryNote: "Montera i ordning, 1 till 5. Använd sedan 6 och 7 varje gång.", back: "Alla uppgifter", done: "Rätt när", fix: "Om inte", yes: "Ja, klart", yesNext: "Ja, nästa", skip: "Hoppa till", skipRest: "Hoppa över resten", task: "Uppgift", left1: "Gå till steg", backTo: "Tillbaka till", following: "Nästa", program: "Det här programmet har noll",  no: "Stämmer inte", again: "Nu stämmer det", start: "Börja om", finished: "Allt klart", left: (n) => `${n} steg stämmer inte än`, rest: (n) => `${n} steg kvar`, steps: "steg", of: "av", next: "Fortsätt med", open: "Öppna", today: "Gjort i dag", never: "Aldrig noterat", days: (n) => (n ? `${n} dagar sedan` : "i dag"), now: "På maskinen nu", off: "Appen är inte ansluten till maskinen. Läs på maskinens skärm.", none: "ingen fil", run: "Kör", idle: "Står still", first: "Svara först", note: "Dina svar är egna anteckningar. Guiden startar inget och godkänner inget program." },
  en: { ask: "What do you want to do?", firmware: "Update MASSO to V6", firmwareNote: "Do 1 now. V6 is a beta, so 2 can wait.", rotary: "The rotary axis", rotaryNote: "Fit it in order, 1 to 5. Then use 6 and 7 every time.", back: "All tasks", done: "Right when", fix: "If not", yes: "Yes, done", yesNext: "Yes, next", skip: "Skip to", skipRest: "Skip the rest", task: "Task", left1: "Go to step", backTo: "Back to", following: "Next", program: "This program has its zero",  no: "Not right", again: "It is right now", start: "Start over", finished: "All done", left: (n) => (n === 1 ? "1 step is not right yet" : `${n} steps are not right yet`), rest: (n) => `${n} step${n === 1 ? "" : "s"} left`, steps: "steps", of: "of", next: "Go on with", open: "Open", today: "Done today", never: "Never noted", days: (n) => (n ? `${n} days ago` : "today"), now: "At the machine now", off: "The app is not connected to the machine. Read the machine's screen.", none: "no file", run: "Running", idle: "Standing still", first: "Answer first", note: "Your answers are your own notes. The guide starts nothing and approves no program." },
};
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const store = (key, value) => {
  try {
    if (value === undefined) return localStorage.getItem(key);
    localStorage.setItem(key, value);
  } catch {
    /* The guide works without storage; progress is then lost on reload. */
  }
  return null;
};

/** Progress that is too old is dropped: yesterday's tick says nothing about today's setup. */
export function fresh(saved, tasks, now) {
  const out = {};
  for (const t of tasks) {
    const s = saved?.[t.id];
    if (s && s.marks && (t.keep || now - s.at < STALE_MS)) out[t.id] = { at: s.at, marks: s.marks };
  }
  return out;
}

/**
 * Mounts the guide and returns { open, home }. open(id, flow) leads through several tasks in order, without the
 * list of all tasks: flow is { tasks: [ids], back: { text: [sv, en], go }, end: { text: [sv, en], go }, moved(id), place, low }.
 * place says where the open program has its zero. low: its Z 0 is on the table, so the steps with `low` change.
 */
export async function mountSteps(root) {
  if (!root || root.dataset.ready) return;
  root.dataset.ready = "1";
  let lang = store(LANG) || (navigator.language?.startsWith("sv") ? "sv" : "en");
  let saved = {}, task = null, at = 0, live = null, timer = 0;
  let flow = null, from = ""; // from: the task of the flow that a helping task was opened from
  try {
    saved = JSON.parse(store(KEY) || "{}");
  } catch {
    saved = {};
  }
  saved = fresh(saved, TASKS, Date.now());
  const notes = await loadEvidence("f7");
  const values = {};
  const u = () => UI[lang], i = () => (lang === "sv" ? 0 : 1), tr = (sv, en) => (lang === "sv" ? sv : en);
  const noteKey = (s, more = "") => `step · ${task.id}.${s.id}${more}`;
  const get = (s, more = "") => values[noteKey(s, more)] ?? (s.ask?.keep ? recorded(notes, noteKey(s, more)) : "") ?? "";
  const set = (s, value, more = "") => {
    values[noteKey(s, more)] = value;
    if (s.ask.keep) saveEvidence("f7", noteKey(s, more), value, notes);
  };
  const marks = (t) => saved[t.id]?.marks ?? {};
  const count = (t, m) => t.steps.filter((s) => marks(t)[s.id] === m).length;
  function mark(s, m) {
    saved[task.id] = { at: Date.now(), marks: { ...marks(task), [s.id]: m } };
    store(KEY, JSON.stringify(saved));
  }
  const drawing = (name, v, label = "") => `<svg viewBox="0 0 400 240" role="img" aria-label="${esc(label)}">${DRAW[name](tr, v ? esc(v) : "")}</svg>`;
  const artValue = (s) => (s.live === "file" ? live?.status?.file : s.live === "run" ? live?.connected && live.status?.active === 2 && u().run : s.uses ? get(task.steps.find((x) => x.id === s.uses)) : s.ask ? get(s) || s.ask.start : "") || "";

  function home() {
    task = flow = null;
    from = "";
    clearInterval(timer);
    const tiles = (list) => `<div class="stepTiles">${list.map((t) => {
      const ok = count(t, "ok"), bad = count(t, "bad"), n = t.steps.length;
      const state = bad ? u().left(bad) : ok === n ? u().finished : ok ? `${ok} ${u().of} ${n}` : `${n} ${u().steps}`;
      return `<button type="button" data-task="${t.id}" class="stepTile" data-tone="${t.tone ?? ""}" data-state="${bad ? "bad" : ok === n ? "ok" : ""}">${drawing(t.art, "")}<b>${t[lang][0]}</b><span>${t[lang][1]}</span><i><em style="width:${(100 * ok) / n}%"></em></i><small>${state}</small></button>`;
    }).join("")}</div>`;
    root.innerHTML = `<div class="stepsTop"><h3>${u().ask}</h3><button type="button" data-lang>${lang === "sv" ? "English" : "Svenska"}</button></div>${tiles(TASKS.filter((t) => !t.group))}${["rotary", "firmware"].map((g) => `<h3 class="stepsGroup">${u()[g]}</h3><p class="stepsNote">${u()[g + "Note"]}</p>${tiles(TASKS.filter((t) => t.group === g))}`).join("")}<p class="stepsNote">${u().note}</p>`;
  }
  const byId = (id) => TASKS.find((t) => t.id === id);
  function open(id) {
    if (flow?.tasks.includes(id)) {
      from = "";
      flow.moved?.(id);
    } else if (flow && !from) from = task?.id ?? flow.tasks[0];
    task = byId(id);
    const first = task.steps.findIndex((s) => marks(task)[s.id] !== "ok");
    at = first < 0 ? task.steps.length : first;
    show();
  }
  // What comes after this task in the flow: { id, text }, where no id is the end of it.
  function after() {
    const next = byId(flow.tasks[flow.tasks.indexOf(task.id) + 1]);
    return next ? { id: next.id, text: next[lang][0] } : { id: "", text: flow.end.text[i()] };
  }
  function askBox(s) {
    const a = s.ask, v = get(s);
    if (!a) return "";
    if (a.type === "choice") {
      const hit = a.options.find(([key]) => key === v);
      return `<div class="stepChoices">${a.options.map(([key, label]) => `<button type="button" data-choice="${key}" aria-pressed="${key === v}">${label[i()]}</button>`).join("")}</div><p class="stepAnswer" role="status">${hit ? hit[2][i()] : ""}</p>`;
    }
    if (a.type === "date") {
      const days = v ? Math.round((new Date(new Date().toDateString()) - new Date(v + "T00:00")) / 864e5) : null;
      return `<div class="stepDate"><span>${a.label[i()]}: <b>${v ? `${v} · ${u().days(days)}` : u().never}</b></span><button type="button" data-today>${u().today}</button></div>`;
    }
    if (a.type === "square") {
      const field = (k, label, start) => `<label>${label}<input data-more=".${k}" inputmode="decimal" value="${esc(get(s, "." + k) || start)}" /></label>`;
      return `<div class="stepFields">${field("a", tr("Diagonal A, mm", "Diagonal A, mm"), "")}${field("b", tr("Diagonal B, mm", "Diagonal B, mm"), "")}${field("w", tr("Bredd i X, mm", "Width in X, mm"), "")}</div><p class="stepAnswer" role="status"></p>`;
    }
    if (a.type === "calc") return `<div class="stepFields">${a.fields.map(([k, label, start]) => `<label>${label[i()]}<input data-more=".${k}" inputmode="decimal" value="${esc(get(s, "." + k) || start)}" /></label>`).join("")}</div><p class="stepAnswer" role="status"></p>`;
    return `<label class="stepNumber">${a.label[i()]}<span><input data-more="" inputmode="decimal" value="${esc(v || a.start || "")}" /> ${a.unit}</span></label><p class="stepAnswer" role="status"></p>`;
  }
  function answer(s) {
    const box = root.querySelector(".stepAnswer");
    if (!box || s.ask.type === "choice") return;
    const num = (k) => Number(String(get(s, k)).replace(",", "."));
    if (s.ask.type === "calc") {
      box.textContent = s.ask.calc(...s.ask.fields.map(([k, , start]) => num("." + k) || Number(start)))?.[i()] ?? "";
    } else if (s.ask.type === "square") {
      const [a, b, w] = [num(".a"), num(".b"), num(".w")];
      const e = a > 0 && b > 0 && w > 0 ? Math.abs(skew(a, b, w)) : null;
      const shown = e?.toFixed(2);
      box.textContent = e === null ? "" : tr(`Snett med ${shown.replace(".", ",")} mm från framkant till bakkant.`, `Out of square by ${shown} mm from front to back.`);
    } else {
      const v = get(s) || s.ask.start;
      box.textContent = (v && s.ask.check?.(v)?.[i()]) || "";
    }
  }
  function liveBox(s) {
    if (!s.live) return "";
    if (!live?.connected) return u().off;
    const running = live.status?.active === 2;
    return s.live === "file" ? `${u().now}: <b>${esc(live.status?.file || u().none)}</b>` : `${u().now}: <b>${running ? u().run : u().idle}</b>`;
  }
  async function pull() {
    if (document.hidden || !root.offsetParent) return;
    try {
      live = await (await fetch("/api/controller")).json();
    } catch {
      live = null;
    }
    const s = task?.steps[at], box = root.querySelector(".stepLive");
    if (!s?.live || !box) return;
    box.innerHTML = liveBox(s);
    root.querySelector(".stepArt").innerHTML = drawing(s.art, artValue(s), s[lang][0]);
  }
  // The step as it is for the open program.
  const fit = (s) => (s?.low && flow?.low ? { ...s, ...s.low } : s);
  function show(scroll = true) {
    clearInterval(timer);
    const n = task.steps.length, s = fit(task.steps[at]);
    const leading = flow && !from, next = leading && after();
    const top = !flow ? `<div class="stepsTop"><button type="button" data-home>‹ ${u().back}</button><b>${task[lang][0]}</b></div>`
      : `<div class="stepsTop"><button type="button" ${from ? `data-task="${from}"` : "data-leave"}>‹ ${from ? byId(from)[lang][0] : flow.back.text[i()]}</button><button type="button" data-lang>${lang === "sv" ? "English" : "Svenska"}</button></div><p class="stepsFlow">${leading && flow.tasks.length > 1 ? `${u().task} ${flow.tasks.indexOf(task.id) + 1} ${u().of} ${flow.tasks.length}: ` : ""}<b>${task[lang][0]}</b></p>`;
    const bar = `${top}<div class="stepDots">${task.steps.map((x, k) => `<button type="button" data-go="${k}" data-state="${marks(task)[x.id] ?? ""}" aria-current="${k === at}" aria-label="${k + 1}. ${esc(x[lang][0])}">${{ ok: "✓", bad: "!" }[marks(task)[x.id]] ?? k + 1}</button>`).join("")}</div>`;
    if (!s) {
      const bad = count(task, "bad"), rest = n - bad - count(task, "ok"), follow = byId(task.steps[n - 1].next);
      const todo = task.steps.findIndex((x) => marks(task)[x.id] === (bad ? "bad" : undefined)), onward = follow && !bad && !rest;
      const acts = !flow ? "" : `<div class="stepActs stepStack">${leading ? `<button type="button" class="${bad ? "" : "primary"}" data-next>${next.id ? `${u().following}: ` : ""}${next.text}</button>` : `<button type="button" class="primary" data-task="${from}">${u().backTo}: ${byId(from)[lang][0]}</button>`}${bad || rest ? `<button type="button" class="${bad ? "primary" : ""}" data-go="${todo}">${u().left1} ${todo + 1}: ${fit(task.steps[todo])[lang][0]}</button>` : ""}</div>`;
      root.innerHTML = bar + `<div class="stepEnd" data-state="${bad || rest ? "bad" : "ok"}"><h3>${bad ? u().left(bad) : rest ? u().rest(rest) : u().finished}</h3>${acts}<div class="stepRows">${task.steps.map(fit).map((x, k) => `<button type="button" data-go="${k}" data-state="${marks(task)[x.id] ?? ""}">${drawing(x.art, x.ask?.keep ? get(x) : x.ask?.start)}<span>${x[lang][0]}</span></button>`).join("")}</div><div class="stepActs">${onward && !leading ? `<button type="button" class="${flow ? "" : "primary"}" data-task="${follow.id}">${u().next}: ${follow[lang][0]}</button>` : ""}<button type="button" data-reset>${u().start}</button></div></div>`;
    } else {
      const [title, what, ok, no] = s[lang], bad = marks(task)[s.id] === "bad", fix = byId(s.fix);
      root.innerHTML = bar + `<div class="stepCard"><div class="stepArt">${drawing(s.art, artValue(s), title)}</div><div class="stepText"><small>${at + 1} ${u().of} ${n}</small><h3 tabindex="-1">${title}</h3><p>${what}</p>${s.place && flow?.place ? `<p class="stepLive">${u().program}: <b>${esc(flow.place)}</b></p>` : ""}${s.live ? `<p class="stepLive">${liveBox(s)}</p>` : ""}${askBox(s)}<p class="stepOk"><b>${u().done}</b>${ok}</p><div class="stepBad" ${bad ? "" : "hidden"}><b>${u().fix}</b>${no}${fix ? `<button type="button" data-task="${fix.id}">${u().open}: ${fix[lang][0]}</button>` : ""}</div><p class="stepHint" role="status"></p><div class="stepActs"><button type="button" class="stepNo" data-no ${bad ? "hidden" : ""}>${u().no}</button><button type="button" class="stepYes" data-yes>${bad ? u().again : at === n - 1 ? u().yes : u().yesNext}</button></div>${leading ? `<button type="button" class="stepSkip" data-next>${next.id ? u().skip : u().skipRest}: ${next.text}</button>` : ""}</div></div>`;
      answer(s);
      if (s.live) {
        pull();
        timer = setInterval(pull, 2000);
      }
    }
    if (scroll) {
      root.scrollIntoView?.({ block: "start" });
      root.querySelector("h3")?.focus({ preventScroll: true });
    }
  }
  root.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    const d = b.dataset, s = task?.steps[at];
    if ("lang" in d) {
      lang = lang === "sv" ? "en" : "sv";
      store(LANG, lang);
      if (task) show(false);
      else home();
    } else if ("home" in d) home();
    else if ("leave" in d) flow.back.go();
    else if ("next" in d) {
      const { id } = after();
      if (id) open(id);
      else flow.end.go();
    } else if (d.task) open(d.task);
    else if (d.go) {
      at = Number(d.go);
      show();
    } else if ("reset" in d) {
      delete saved[task.id];
      store(KEY, JSON.stringify(saved));
      at = 0;
      show();
    } else if (d.choice) {
      set(s, d.choice);
      show(false);
    } else if ("today" in d) {
      const t = new Date();
      set(s, `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, "0")}-${String(t.getDate()).padStart(2, "0")}`);
      show(false);
    } else if ("no" in d) {
      mark(s, "bad");
      show(false);
    } else if ("yes" in d) {
      const wrong = s.ask?.type === "number" && s.ask.keep && s.ask.check?.(get(s)), empty = wrong ? true : s.ask?.type === "calc" ? s.ask.fields.some(([k, , start]) => !get(s, "." + k) && !start) : ["choice", "number"].includes(s.ask?.type) && !get(s) && !s.ask.start;
      if (empty) {
        root.querySelector(".stepHint").textContent = u().first;
        return;
      }
      mark(s, "ok");
      // Past the steps that are ticked already.
      const more = task.steps.findIndex((x, k) => k > at && marks(task)[x.id] !== "ok");
      at = more < 0 ? task.steps.length : more;
      show();
    }
  });
  root.addEventListener("input", (e) => {
    const s = task?.steps[at];
    if (!s?.ask || e.target.dataset.more === undefined) return;
    set(s, e.target.value.trim(), e.target.dataset.more);
    root.querySelector(".stepArt").innerHTML = drawing(s.art, artValue(s), s[lang][0]);
    answer(s);
  });
  home();
  return {
    home,
    open(id, lead = null) {
      flow = lead;
      task = null;
      from = "";
      open(id);
    },
  };
}
