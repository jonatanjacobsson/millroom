# Validation of recorded values against maker sources · 2026-12-22

Machine: Onefinity Elite Journeyman 48 × 32, Gen 1, MASSO G3 Touch 12345, 5-Axis v5.09, Makita RT0700/RT0701. Sources and statuses are in `facts.json` (ids in brackets) and `library.json`. Nothing here is measured on the machine. Suggestions only, nothing is implemented.

## 1. Z assembly

The Z-20 manual drawing gives plate height 244.5 mm (A), 79.4 mm (B) and a hole pitch of 22.2 mm (C), with four mounting positions and four screws [z20-pitch, z20-plate, z20-positions]. The Z-20 has 5 holes in the lower row and 4 in the upper [z20-holes].

| Position (1 lowest slider … 4 highest) | Slider height vs position 1 | Nut height at Z top if now in position p |
|---|---|---|
| 1 | 0 | 164 − (p − 1) × 22.2 |
| 2 | +22.2 | 164 + (2 − p) × 22.2 |
| 3 | +44.5 | 164 + (3 − p) × 22.2 |
| 4 | +66.7 | 164 + (4 − p) × 22.2 |

Which position the owner's 164 mm belongs to is not recorded, so no absolute list is possible. The router rule is: Makita at the lowest slider position, spindle at the highest [z-router-pos].

| Item | Recorded | Source says | Result |
|---|---|---|---|
| Z range | 0 to −160 mm | Z-20 travel 158.75 mm; Z-16 133 mm | Agrees with a Z-20 (1.25 mm over) |
| Z plate underside above the table | 64 mm | not on the drawing; it is a height above the table, not a plate size | No conflict. Keep as measured. |
| Nut height at top | 164 mm | none | Cannot be checked. Needs a position record. |
| Gantry clearance | not stated | manual says 5 in (127 mm) | Conflict with Z-20 6-1/4 in; manual figure is the old Z-16 [z-clearance-manual] |
| Slider screws | "adjustable by screws" | four screws, 3 mm hex, 22.2 mm steps, no torque value | Agrees. No torque or depth published. |

## 2. Agreements

- Max feeds 10160 / 10160 / 7620 mm/min equal the maker's 400 / 400 / 300 in/min [elite-rapid].
- X 16 mm/rev, Y and Z 10 mm/rev equal the X-50 rail and 10 mm ball screw defaults [elite-dpr].
- Homing order Z, X, Y+B equals the reported Z up, X left, Y front [home-order].
- Tool setter input 11 equals the maker's setter input [atz-setup].
- ROUTER outlet is driven by the Spindle CW output, so M3 on and M5 off; VAC follows M8 and M9. This matches the owner's M3 ... M5 programs [router-outlet].
- Rotary 9600 pulses/rev inside MASSO's advised 8000–10000 and equal to 1600 × 6 [rot-masso].
- Soft limits on, hard limits off: owners advise exactly this because there is no far-end switch; MASSO text confirms homing sensors double as limits only when not disabled [hard-limits].
- Spindle control by VFD method is the documented method for an on/off router [makita-soft].

## 3. Conflicts

1. **X travel.** Setting 0 to 1250.0 mm; manual cutting area 48-1/8 in = 1222.4 mm. Setting is 27.6 mm larger. Y: 816.0 vs 819.2 mm (setting smaller by 3.2). Owner measured; with hard limits off the far end of X has no switch. The margin to the physical end of X must be known [elite-travel].
2. **Request home after E-stop.** Recorded off; MASSO recommends ticked because position is usually lost at E-stop [home-estop].
3. **Auto-stop on feed hold.** Recorded off. Maker video confirms Feed Hold leaves the router running (it stops only the vacuum) [feedhold-router]. Not an error, but Millroom text must not imply a hold stops the router.
4. **Motor switch 5.** Bulletin and FAQ say off for 2000 steps; the revised assembly video says on [dip-2000, dip-video].
5. **Motor pulses.** Datasheet 800, bulletin 400 (old) and 2000 (new). The 800 figure matches neither and is probably the drive's base value [motor-800].
6. **Firmware.** Onefinity's current defaults need 5.13+; the owner runs 5.09. The 2024 bulletin accepted 5.07+. No 5.09 defect for Elite found [fw-version-defaults].
7. **Gantry clearance 5 in** vs Z-20 6.25 in (above).
8. **Hole row wording.** Staff in 2022 say "top holes (slider lowest)"; the video says the router wants the top set, the spindle the lowest set; staff in 2026 say top-most position for spindles. All agree when "position" means slider height and "holes" means the row used.

## 4. Proposed new Millroom checks

Format: rule · limits · source · measure first.

1. **Z position record.** Rule: Z geometry is valid only with a recorded Z-20 position (1–4). Limits: position integer 1–4; nut height = base + (q − p) × 22.2. Source [z20-pitch]. Measure: nut-to-table at Z top, with a photo of the hole row, after every slider move.
2. **Z reach for the shortest tool.** Rule: lowest cutter tip at Z minimum must be at or below the wasteboard top; require shank in the collet ≥ 19 mm (owner report, provisional). Source [z-collet-gap]. Measure: collet nut to board at Z bottom, no bit.
3. **Z range plausibility.** Warn if Z travel is not 158.75 ± 2 mm (Z-20) or 133 ± 2 mm (Z-16). Source [z-travel-z20]. Measure: read the F1 axis range and compare; do not drive to a stop to find out.
4. **X far-end margin.** Rule: report X 1250.0 mm minus the manual 1222.4 mm = 27.6 mm of unverified travel; require a measured gap between gantry and the X motor end at X max before any program within 30 mm of X max. Source [elite-travel]. Measure: jog X in steps at a slow feed to a measured margin.
5. **Z-20 offset side effects.** Rule: after a Z-20 swap, re-derive X0 and Y0 and re-check the left Suckit arm at the front-left Y block; owners report ~12.7 mm in X and ~20 mm in Y shifts. Source [z20-offset]. Measure: gap boot-to-block at X0 Y0.
6. **Motor switch versus controller value.** Rule: record switches 1–6 per motor and the MASSO pulses; flag if the pair is not (400 with the old pattern) or (2000 with 1, 4, 5 off). Source [dip-2000, dip-400]. Measure: a 100 mm jog with a gauge per axis.
7. **E-stop re-home.** Warn when "request home after E-stop" is off. Source [home-estop]. Measure: read F1 Homing Settings.
8. **Outlet behaviour record.** Add a test record for ROUTER and VAC at M3, M5, M8, M9, feed hold, rewind, program end and E-stop (router unplugged first). Program end known to power both down [estop-router]. Measure: watch the front lamps and a meter.
9. **Router speed by dial only.** Rule: S words do not set the Makita speed; warn when a program's S word is the only speed record. Limits: dial 1–6 = 10000, 12000, 17000, 22000, 27000, 30000 rpm no-load. Source [makita-dial, makita-soft]. Measure: handheld tachometer at each dial step with no bit.
10. **Tool 0 dry-run.** Reject a program whose first tool is T0 while the dry-run feature is on. Source [dryrun-tool0].
11. **Firmware gaps.** Flag G41, G42 and G30 in programs when firmware is below 5.11 and 5.12. Block loading any settings file saved on 5.12 or earlier into 5.13+. Source [fw-after-509, fw-513-format].
12. **Setter and probe sanity.** Setter inside soft limits; setter input low at idle; probe tool number set; M3 is blocked while the probe is loaded. Source [atz-setup, probe-tool, hard-limits]. Measure: read the F1 inputs at rest.
13. **Z drop at power-up.** If Z is not braked, require E-stop released before power-up and Z raised by hand or by a prop. Source [motor-led]. Measure: confirm whether the Z motor has a brake (the Z-20 with brake motor cannot be turned by hand).
14. **Rotary lift.** If the rotary is fitted, require the riser or Z position record: the Onefinity Revolution kit needs 12.7 mm risers and Z highest; the K12-100 is a different unit so the numbers must be measured. Source [rot-onefinity].

## 5. Not found, measure first

Rail height above the table, clearance under the gantry without the Z assembly, router body diameter and collet nut height, the minimum shank insertion in the Makita collet (manual says all the way in), Z-20 distance from slider bottom to bed per position, torque for the slider screws, the router and vacuum sockets at E-stop.
