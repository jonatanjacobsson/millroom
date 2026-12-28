# Onefinity × MASSO G3 field guide
Research snapshot 2026-12-22. Controller G3 Touch 12345, Advanced, mill. Owner confirmed Onefinity Elite Journeyman 48 × 32 inches, Gen 1, with a Makita RT0700 / RT0701 family router. Ordered accessories include the Elite Series Tool Setter, Suckit Dust Boot Pro and QCW fixed stand. The owner's 160 mm Z range fits the Z-20 slider (the Z-16 had 133 mm), but which Z-20 mounting position is installed is not recorded. Background and sources are in facts.json and validation.md. Running firmware 5-Axis v5.09 is recorded in research/masso/controller-link.md from the protocol discovery reply. These checklists combine cited references with local precautions. No validated cutting recipe or motion permission is implied. On a phone, open Millroom F7, record the observed controller identity, and tick the checks against F1, F6 and the MASSO screen.

## Before cutting | First article and daily preflight
Sources: rules4 tool2 work1 atz0
Begin with the machine stopped. Any unexplained movement, alarm, lost position or loose work ends this checklist. Keep the operator at the machine with the stop controls accessible.
- [ ] Match drawing, stock and program
  Confirm drawing revision, stock grade and size, program digest, units, CAM origin, tool number and physical cutter. Name the stock top or spoilboard as the Z datum.
- [ ] Check guards, PPE and extraction
  Confirm emergency-stop readiness and a clear work area. Remove keys, loose objects and probing accessories before running.
- [ ] Confirm homing, offset and tooling
  Check the selected work offset, tool length, actual protrusion, collet fit, spindle direction and rated speed limits. Resolve unknowns first.
- [ ] Inspect clamps and the full path
  Check clamps, screw heads, stops, setter and dust boot across approach, cutting, tool changes and final retract. Recheck support when the part breaks free.
- [ ] Review the posted file
  Check the first rapid, deepest point, last move and any machine-coordinate moves. Review all Millroom blockers and unmodeled sections.
- [ ] Prove a changed setup locally
  Follow the approved local proving procedure. Select the intended file on F6 and use Rewind after loading. Keep Cycle Start under local control.
- [ ] Inspect the first part
  Measure against the drawing before repeating. Record measurements, tool wear, edge quality, job revision and any overrides.

## Setup | Controller identity on the phone
Sources: sw0 lua0 lvl0 mw0 ma0
Recorded values stay provisional until the live controller, Millroom F1 and F6 agree. Type the observed serial, firmware, software level and Lua entitlement in Record observed values on this card. Those notes stay in this browser and do not update F1 or machine.json. Checking a box or saving a note never installs software, buys Professional, or clears a machine blocker.
- [ ] Open F7 on the phone
  Millroom stays on the workshop host at 127.0.0.1:8765. On a phone, use the existing local tunnel. Do not expose the app to the LAN. Open Field guide · F7 and work this checklist first.
- [ ] Read live firmware on F6
  Connect on F6. Record serial and firmware from the controller panel. Compare with F1 Machine profile. Recorded values are G3-12345 and 5-Axis v5.09 until rematched. A mismatch stays unverified.
- [ ] Match the controller About screen
  On the MASSO, open F1 Setup and read serial, software name and version. The USB printable export headed v5.03 is older evidence. Do not treat it as current firmware.
- [ ] Record the software level
  Read Core, Advanced or Professional from the MASSO dashboard or About screen. F1 currently records Advanced. Advanced can run mill software 5.13. Professional is required only for Lua.
- [ ] Check Lua entitlement on the mill
  Look for Custom Scripts on the controller. Editor access in myWorkshop does not prove entitlement. Leave lua_enabled unverified until the controller shows Professional and software 5.13 or later.
- [ ] Keep firmware changes off this run
  Do not download or install 5.13 from the phone checklist. First save current settings and a printable file. Checking a box never clears a machine blocker.

## Setup | Identify the machine before applying defaults
Sources: of0 fw0 fw1
Onefinity separates Gen 1 MASSO defaults by machine and firmware. The FAQ lists Foreman, Journeyman and distinct Woodworker X35 and X50 files for 5.13 and above. Nominal size cannot establish usable travel.
- [ ] Photograph the machine identity
  Capture the identification plate, X rail, Z slider, controller version and spindle plate. Record upgrades and any replacement motor assemblies.
- [ ] Match generation and firmware
  Match generation, controller type, frame, firmware branch and accessories to the actual configuration file. Exclude Buildbotics and Redline instructions from MASSO configuration work.
- [ ] Check the motor bulletin
  Onefinity reports 2,000 pulses per revolution preconfigured for affected Elite MASSO machines and motorized IPP rails shipped after 24 October 2024. Treat this as a history clue only. Do not apply a setting from date alone.
- [ ] Compare drivers, calibration and travel
  Compare physical driver resolution with controller calibration for every motor, including the second gantry side. Verify measured travel and setter alignment before relying on old jobs. Stop on mismatch.

## Setup | Back up and compare settings
Sources: ma0 of0
A printable export helps a reviewer read settings. Restoring needs the original machine files. Factory configurations can overwrite custom tool and setter data.
- [ ] Save settings and tools to USB
  From F1 save calibration and tool data. Preserve both files with their original names. MASSO documents MASSO_Settings.htg and MASSO_Tools.htg. Names can vary by version.
- [ ] Export readable settings
  Capture screens and record firmware, machine identifier and date with each snapshot. Keep originals private and immutable.
- [ ] Compare motion settings
  Compare axis mapping, direction, pulses per revolution, distance per revolution, acceleration, maximum feed, homing sequence, pull-off, travel bounds and paired axes.
- [ ] Compare spindle, I/O and probing
  Compare spindle control and scaling, I/O assignments and polarity, probe type, plate dimensions, tool setter position, tool table and safe heights. Document each difference before restoring.
- [ ] Keep the previous working config
  Revalidate physical travel, homing, probe, offsets and tool change after any change. Never load a printable report as a backup.

## Setup | Machine travel and work coordinates
Sources: tool2 codes
Soft limits use machine coordinates. A job that fits within a nominal bed can exceed travel when placed in G54. Limits do not encode stock, clamps, collets or the spindle body.
- [ ] Record machine and work XYZ
  After verified homing, record both frames at the same stationary point, with active offset, compensation state and tool ID. Repeat at a second known position.
- [ ] Calculate the work-frame shift
  For an unrotated translation-only setup, the observed shift is machine minus work. Subtract that shift from machine limits. Check both positions and do not add tool length twice.
- [ ] Recalculate when the setup changes
  Reject the simple transform for rotation, scaling, changing offsets or uncertain tool compensation. Separate G53 moves from work coordinates.
- [ ] Compare the full path to limits
  Include parking, entry and tool changes, with measured margins. Investigate a limit alarm before changing any boundary.

## Setup | Z slider position and reach
Sources: z20m vasm fraise fz16 elm0 fminz fwb
The Gen 1 Z-20 bolts to the X gantry block with four screws in one of four positions, 22.2 mm apart. The maker says the lowest slider position suits a Makita and the highest a spindle. The Elite manual still lists 5 in of Z clearance, which is the older Z-16.
- [ ] Confirm Z-20 and the mounted position
  Easiest test: caliper across one steel rod of the slider, 20 mm is a Z-20 and 16 mm a Z-16. Or measure the Z motor body: 75 mm Z-20, 55 mm Z-16. Z-20 plates also have more holes per column (5 lower, 4 upper) than a Z-16 (3 and 3). Then photograph the holes in use and record which of the four positions this is.
- [ ] Use the lowest position for a Makita
  Holes means the column of holes in the Z slider's side plates, which take the four screws into the X gantry block. Using the top holes of that column lets the slider hang lowest (router position). Each step to a lower hole lifts the slider 22.2 mm, which the maker recommends for a spindle. Maker video, provisional until measured here. A thin spoilboard may need extra layers.
- [ ] Move it with the top screws first
  A Z-20 with brake motor cannot be turned by hand. Fit the top two screws, power up, jog Z to expose the rest, then fit the lower two. Square it to the table before tightening.
- [ ] Redo Z zero and Millroom heights
  Moving the slider changes nut-to-table height by 22.2 mm per step. The recorded 64 mm plate and 164 mm nut height belong to one position. Remeasure and update geometry after any move.
- [ ] Check the shortest bit reaches the board
  With no bit fitted, jog Z down slowly and stop before the nut meets the board. From the recorded 164 mm nut height and 160 mm travel, expect about 4 mm left at the bottom on a bare table, less on a spoilboard. Keep about 19 mm of shank in the collet. Never run a short stickout by lowering into clamps.

## Setup | Dust boot with the Z-20
Sources: z20m vsuck vsuck2 fz20s
The Z-20 sticks out about 19 mm further than the Z-16, so the Suckit arms need the supplied spacers and longer thumb screws.
- [ ] Fit the spacers and height locks
  Magnets face the router, thumb screws into the height adjusting lock behind the slider. Do not overtighten the acrylic.
- [ ] Check the left arm at the front-left rail
  Owners report an X shift of about 12.7 mm and Y about 20 mm after fitting a Z-20, and the left arm can hit the front-left Y block. Jog slowly to X0 Y0 with the boot fitted.
- [ ] Set the bristles just on the material
  Lightly touching gives suction. Use a shield that suits the cutter, and slide the boot out of the arms before a tool change if it blocks the collet.
- [ ] Recheck after moving Z or the router
  Raising the slider or lowering the router changes bristle height. Remeasure the boot box in Millroom.

## Setup | Motor switches and steps per revolution
Sources: fw0 of0 fdip vasm
Onefinity's 2024 bulletin changed Elite motors from 400 to 2000 steps per revolution. The recorded MASSO setting is 400. The motor switches must agree with the controller or every move is wrong by a fixed factor.
- [ ] Power off and open each motor cap
  Two screws. Note where the wires sit. X, Y, the second Y motor (B) and Z. Photograph the six switches.
- [ ] Record switches 1 to 6 on every motor
  Bulletin and FAQ: for 2000 switches 1, 4 and 5 are off and 2, 3 and 6 on; the old setting had 1, 4 and 5 on. The revised assembly video says 5 on. Record what you see, do not change it.
- [ ] Match switches to the MASSO value
  Switches for 2000 with a controller value of 400 would move axes 5 times too far. If they disagree, stop and fix one side.
- [ ] Prove it with a short measured move
  Jog 100 mm with a gauge on each axis. Record the result as the calibration check.

## Spindle | Makita on the ROUTER outlet
Sources: frelay fcw vrelay vfirst mkm mspin vbrush mspinc fvac festdrop
The ROUTER socket switches on with M3 and off with M5. The VAC socket switches on with M8 and off with M9. The Makita dial sets speed, not the S word.
- [ ] Know the two outlets
  ROUTER follows the Spindle CW output: M3 on, M5 off, and the owner's earlier programs end with M5 and M2 or M30 without M9. The FAQ's M9 for the router is loose wording. VAC follows Coolant Flood: M8 on, M9 off, 12 A or less. Both fuses 10 A slow-blow. Never plug a VFD into ROUTER. Unplug the router before touching the cutter, whatever the lamps show.
- [ ] Keep the router switch on and set the dial
  Dial 1 to 6 is 10000, 12000, 17000, 22000, 27000, 30000 rpm no-load. Do not force past the ends and avoid long low-speed running.
- [ ] Test feed hold with no bit fitted
  The maker video says Feed Hold stops the vacuum but not the router. MASSO's setting Spindle Auto Stop/Resume on Feed Hold was off in the 2026-12-22 export. With it off, start the router again before Cycle Start if you stopped it. Know how to stop the router by hand. Also check that M5 alone stops it mid-program, lower priority. Note whether the vacuum comes back on after Cycle Start: no source says, and one owner reports the vacuum sometimes not starting. The spin-up delay recorded is 6 s, but no source says it is used on a resume.
- [ ] Test E-stop and program end, unplugged
  The maker video says both sockets power down when the program ends. No source says what the sockets do at E-stop; MASSO leaves cutting spindle power at E-stop to the installer's wiring. Owners report that E-stop cuts axis power and Z can drop. Watch the front lamps and note the result.
- [ ] Seat the bit fully before tightening
  An empty collet nut breaks the collet cone. Capacity is 1/4 and 3/8 in. Brushes: change on weak power, smell or sparks.

## Setup | Homing, limits and power-up
Sources: mhome mgen tool2 fzhome fsoft
Homing runs Z up, then X left, then Y front. Elite homes to one infrared sensor per axis, so the far end has soft limits only.
- [ ] Release E-stop before powering up
  A Z axis that drops at power-up alarms with five flashes and only a power cycle clears it.
- [ ] Home with the path clear
  Z first, then X, then Y with the second Y motor. Watch all three. Stop on any alarm.
- [ ] Re-home after every E-stop
  MASSO recommends requiring it because position is usually lost. The recorded setting has it off, so you must do it by hand.
- [ ] Treat the far end as unprotected
  Hard limits are off and the recorded X range of 1250 mm is 28 mm more than the manual's 1222 mm. Keep soft limits on. Never extend travel to clear an alarm.
- [ ] Ignore soft alarms until zeroed
  Home, place stock, load the file, zero X Y and Z. Z down alarm means stickout too short, Z up too long, X or Y stock outside travel.

## Firmware | What 5.09 lacks
Sources: mrel9 mrel10 mrel11 mrel12 sw0 of0
Recorded firmware is 5.09. Later releases change behaviour that Millroom programs may rely on.
- [ ] Keep G41 and G42 out of programs
  Cutter compensation arrives in 5.11. On 5.09 handle tool diameter in CAM.
- [ ] Avoid G30 as a safe retract
  5.12 fixes G30 returning to the parking position. Use a Z move in machine coordinates if G53 is reviewed.
- [ ] Expect spindle timing fixes after 5.09
  5.10 corrects start, stop and direction-change delays and acceleration in PWM and STEP modes. Allow time after M3.
- [ ] Never load an old settings file into 5.13
  The settings format changes in 5.13 and old files corrupt it. Save and print settings first. Onefinity's current defaults need 5.13 or later and replace tools and setter data.

## Firmware | Moving to MASSO V6 (public beta)
Sources: mv6i mv6r mload ma0
Read 2026-12-28. V6.00.04b was released as a public beta on 21 December 2026. MASSO says not to install it on production machines. It needs kernel 3.20 and resets every setting. The picture guide above leads through the work. Nothing here has been tried on this controller.
- [ ] Decide between waiting and the beta
  Waiting for the released version is the safer choice for a machine in use. Preparing the copies now costs nothing and is needed either way.
- [ ] Take a fresh v5 backup
  Save to file writes the settings and tools files. Save Printable File writes the text to copy from. Photograph all F1 pages, the inputs and outputs with Invert, tools and offsets. Copies made before the last settings change are out of date.
- [ ] Keep the v5 software file
  Going back needs the v5 HTG file for this serial number and the v5 backup. Both must be on a computer.
- [ ] Secure the power for the kernel update
  An interrupted kernel update can permanently damage the controller, outside the warranty. Use a UPS if possible. Do not touch power, E-stop or USB while it runs. Codes 50 and 60 mean keep the power on and contact MASSO.
- [ ] Enter all settings by hand
  Never load a v5 settings file into V6. Check that B is slaved to Y with its old direction and homes together with Y before any axis moves.
- [ ] Expect the known beta bugs
  Feed override also changes G0 speed. The rapids override bar has no effect. Outside corner probing cannot take move distances. The probing window has no Cancel, so use Feedhold or the E-stop.
- [ ] Prove the machine again
  Try every input, jog slowly, home, measure 100 mm on each axis, set new work zeros and run a known job in the air. The Millroom link is tested only with v5.09. Update the machine profile after the change.

## Setup | Squareness, tram and spoilboard ridges
Sources: tr0 work1
Owners report different tram readings at opposite ends of a gantry. Treat this as a testable symptom. A flat-looking center patch alone cannot establish geometry.
- [ ] Check frame and gantry first
  Check diagonals, coplanarity, support, gantry alignment and mechanical play before adjusting spindle angle.
- [ ] Measure tram at three stations
  Measure both directions at left, center and right against a suitable reference. Record sweep diameter and signed readings. Recheck after tightening.
- [ ] Investigate location-dependent tram
  If readings vary with location, check twist and support before changing the mount. Compare results with a shallow witness cut under an approved setup.
- [ ] Check the surfacing cutter
  Before surfacing with CMT 178.702.11, check insert seating, verified RPM rating, mount clearance and the full 34.9 mm swept diameter. Millroom does not model this cutter.

## Probing | Work zero with a touch plate
Sources: zero0 probe0 tool2 vprobe mprobe mprobing mtop fplate
A touch plate establishes the work datum. A fixed tool setter measures length. An owner reported an alarm as soon as the magnet contacted the collet. Reproduce the input state safely before diagnosing wiring.
- [ ] Identify the probe and datum
  Confirm the selected work offset, intended datum, units, actual plate thickness and orientation. For a top plate, use its measured thickness as the probing offset.
- [ ] Test idle, contact and release
  With the spindle stopped and motion inhibited, verify the expected states using the manufacturer procedure. Stop if already triggered, intermittent or unchanged.
- [ ] Check contact path and clearance
  Verify a conductive contact path when needed, plus clear approach and overtravel margin. Do not copy another machine’s polarity or swap wiring based on a forum reply.
- [ ] Load the probe as its own tool
  MASSO blocks M3 and M4 and skips tool-length measuring while the configured probe tool is loaded. Maker video: top-right corner, probe offsets are per probe, measure and save them. Owner's probe tool number is not recorded.
- [ ] Probe Z with Top of Part
  MASSO documents F3 Jog, Probing: Z Offset is the plate thickness, Z Position the value set at contact, Save Settings, then the centre square starts. Results go to the work offset shown at the top. Test the probe indicator before every cycle. Pressing the button again, Feed Hold or ESC stops it.
- [ ] Attach the magnet to the collet
  An owner reply names the router collet as the place for the magnet. The maker says some cutters, such as V bits and surfacing bits, cannot probe XY. The owner's plate thickness is not recorded.
- [ ] Recheck work zero after probing
  Remove the plate and lead. Independently check the resulting work coordinates against a known gauge or reference before cutting.

## Probing | Tool setter and M06 sequence
Sources: atz0 atz1 cm2 vtset matz fdry
In automatic mode the tool measured during homing becomes the reference. A later M06 measures the replacement. Manual-only mode uses stored F4 lengths until a measurement is requested. Determine which mode is actually active.
- [ ] Verify setter position and travel
  Check setter XY in machine coordinates, safe Z, approach path, input operation and room for both the shortest and longest mounted tools.
- [ ] Confirm reference tool and M06 mode
  Confirm the reference tool and active tool number. With automatic measurement enabled, use the documented M06 workflow after homing. Avoid silent hand swaps.
- [ ] Match setter input and entered position
  Maker video: setter input 11 set to low, setter X and Y typed as machine coordinates read at the setter, Z safe distance and feed set, setter inside soft limits. A QCW-mounted setter needs only X. Recorded: input 11 and Auto Tool Zero off.
- [ ] Keep tool number 0 out of CAM
  A program that selects tool 0 runs only as a dry run on the factory setting. Use tool 1 or higher.
- [ ] Exclude a 3D probe from the setter
  Check the configured exclusion for a dedicated 3D probe. Measuring the probe as a cutter can damage it.
- [ ] Recheck Z after a tool change
  Verify the new tip against a known datum. If Z shifts, inspect tool seating, reference history, tool table, plate offset and work offset before changing the program.

## CAM | Choose a post and audit the output
Sources: post1 codes rules4
The Vectric discussion distinguishes Elite MASSO posts by units. Confirm the exact post revision against the installed controller. A familiar filename or preview does not establish dialect compatibility.
- [ ] Record CAM, post and setup
  Record CAM version, post name and digest, stock orientation, work offset, units and tool numbering. Compare against a proven small program from this machine.
- [ ] Audit the posted program
  Inspect initialization, plane, distance and feed modes, M06 behavior, spindle control, arc centers, retracts and end sequence. Flag G28, G30, G53, temporary offsets and compensation for explicit review.
- [ ] Run mill-review
  Millroom currently traces only a linear subset. An unsupported block invalidates coverage beyond it. Never remove a command merely to pass review.
- [ ] Simulate stock and fixtures
  Independently simulate actual stock and fixtures. Verify the controller preview separately. Keep the exact reviewed program and its digest together.

## CAM | Workholding and break-through
Sources: work1 tool2
An owner describes locating repeat jobs against two fences with opposing clamps. Location repeatability and resistance to cutting force are separate questions.
- [ ] Describe how the work is held
  Restrain the work in X, Y and Z. Check for bowing, debris under the stock and loss of restraint after outside profiling.
- [ ] Measure fixtures in the program frame
  Measure clamp, screw, fence and stop extents. Include every protrusion and the dust shoe. Enter conservative boxes in Millroom.
- [ ] Plan retention before break-through
  Cut pockets and interior features while the blank is rigid. Verify tabs or other retention for each freed island and final part. Check the underside for fasteners and sacrificial depth.
- [ ] Recheck after any setup change
  Repositioning a clamp or flipping stock invalidates the previous collision review.

## Tooling | Establish a cutting recipe
Sources: feed0 chip0
Nominal feed per tooth in mm equals feed in mm/min divided by actual RPM and active cutting edges. This is a consistency check. Engagement, runout and tool shape affect actual chip thickness.
- [ ] Match manufacturer data to this job
  Match the exact SKU, material grade, cutter shape, operation and engagement. Intersect tool, collet, spindle and machine limits. Never transfer router dial positions from a different spindle.
- [ ] Record the full cutting recipe
  Record cutting feed, plunge feed, spindle speed, axial depth, radial engagement, flute count, stickout, workholding and extraction. Keep plunge and lateral feed separate.
- [ ] Check the actual cutter inventory
  The 3.5 mm spiral has a 6 mm shank. The 1.6 mm tapered ball nose widens above its tip. The 35° engraver changes cut width with depth. A tip-only clearance model can miss contact.
- [ ] Cut a controlled coupon
  Use an approved setup. Change one variable at a time and inspect chips, heat, noise, dimensions and edge finish. Stop on smoke, chatter, movement or abnormal load.

## Faults | X alarm or failure to home
Sources: cm0 cm6 tool2 falarm malm festop
Onefinity documents a Gen 1 X alarm caused by a missing or misaligned flag on the upper gantry plate. Other faults can look similar.
- [ ] Stop repeated homing
  Record the exact alarm, axis, direction, position and whether a sensor changed state.
- [ ] Inspect the homing hardware
  With motion prevented, check for obstruction, debris, flag alignment and cable damage. Compare against the correct sensor assembly for the machine generation.
- [ ] Read the motor LED first
  Green is power, red is alarm, alternating red and green is lost position. Flashing red counts 1 to 5 name the fault. All four motors need power and ground for E-stop to work.
- [ ] Test the sensor input
  Use the official sensor test. If the indicator and controller disagree, stop and escalate with photos. Do not defeat a sensor or enlarge travel to clear the alarm.

## Faults | Interrupted cut and Jump to Line
Sources: rec0 cm2
A saved line is a recovery clue. MASSO can reposition before the selected block. Treat that approach as a new collision risk.
- [ ] Record the stop
  Record the file digest, stop cause, line, tool, offsets and remaining stock. Stop if the stock moved or the reference cannot be reconstructed.
- [ ] Restore references
  Correct the cause. Re-home after power loss, E-stop or lost position as MASSO directs. Re-establish tool and part references and verify the clamping state.
- [ ] Restart from a safe boundary
  Choose a known operation boundary with a safe lead-in. Avoid starting inside cutter compensation. Check previous tool state, spindle, feed, offsets, clearance and the approach through remaining stock.
- [ ] Inspect the restart state
  Inspect the controller’s calculated restart state before any repositioning. If uncertain, regenerate and independently review the remaining operations.

## Faults | Intermittent resets or lost zero
Sources: dust1 cm2
Onefinity discussions identify electrical interference and static as possible causes. Also investigate mechanical slip, loose tools, controller alarms and reference errors.
- [ ] Stop and capture the fault
  Record timing, axis, alarm, spindle state, extraction state and the last known good measurement. Treat position as unknown.
- [ ] Isolate power before inspection
  Inspect cable damage, routing, connectors, tooling and workholding. Avoid live rewiring or unapproved grounding changes.
- [ ] Escalate power and interference
  Ask qualified support to investigate. Never reproduce a fault by cutting without required extraction or guarding. Verify references again after repair.

## Maintenance | End of shift and service log
Sources: mt1 mt2 mt0 elm0
The Gen 1 Elite manual says: air on rails and ball screws every 2 to 3 hours, 3-in-1 oil in the ball screw oil ports every 1 to 4 weeks while jogging to all limits, rail service every 50 to 100 hours. The Gen 2 guide's 50 hours is a different machine. Intervals are not yet confirmed for this workshop.
- [ ] Isolate power and clean
  Unplug the router and mains. Vacuum, then blow out rails and screws every 2 to 3 hours. Inspect covers, screws, collet, cables and extraction. Cover the board before oiling, wipe off drips.
- [ ] Identify generation before service
  Identify generation and component revision before choosing lubricant, port or disassembly procedure. Do not remove fasteners based on a similar-looking forum photo.
- [ ] Log the service
  Log machine hours, service performed, product used, symptoms and next due date. After mechanical changes, verify homing repeatability and alignment before production.

## Rotary | K12-100 and MT2 setup review
Sources: rotary tool2 atz0 vrot
Owner notes describe rotation about X in Fusion. The controller assignment and installed hardware remain unverified. Millroom cannot simulate rotary motion. See the project research file workshop-notes.md for historical evidence.
- [ ] Verify drive ratio and switches
  Check the DM542T label and switch positions. Resolve the note’s pulses per minute versus the label’s pulses per revolution before comparing controller settings.
- [ ] Check pulses against the MASSO range
  MASSO: degrees per revolution 360, pulses = motor steps × ratio × microsteps, 8000 to 10000 is plenty, no calibration wizard, no hard limit on A. Recorded 9600 = 1600 × 6 agrees. No A homing sensor means leave A unticked in homing.
- [ ] Raise the rail and Z for rotary height
  The Onefinity Revolution kit uses 1/2 in riser blocks under the X rail feet on a Journeyman and Z in its highest position. That is the maker's kit, not the K12-100. Re-measure reach, boot and probe offsets after any change.
- [ ] Measure chuck and tailstock
  Measure centerlines from their installed bases. Check jaw extension, stock retention, tailstock clearance, boot sweep and tool reach at every orientation.
- [ ] Compare posted rotary motion
  Compare the posted axis word, rotation direction, datum and G53 retracts with the physical setup. Do not assume that a radius offset applies to X, Y and Z alike.
- [ ] Verify tool-change measurement
  Check manual tool changes against the installed setter mode. The historical Fusion screenshot has M6 output disabled. Check the actual posted NC sequence before relying on remeasurement.
