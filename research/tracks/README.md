# BRIO-compatible wooden track set (own workshop use)

The Python scripts named here were removed on 2026-12-24. They are in git under the tag `python-backend`.

Ten piece types, 23 pieces, plus a one-program calibration plate (long 2, medium 2, short 2, large curve 8, small curve 4, left and right switch, crossing,
adapter peg-peg, adapter socket-socket), 12 mm stock (material unknown), milled flat with the Ø6 CMT 191.060.11.
"BRIO-compatible": no logo, no copied model, dimensions only. Nothing here authorizes machining; every program is BLOCKED
or MANUAL REVIEW because tool stickout, holder, rpm limit, center-cut, material, work holding and G54 are not recorded.

Regenerate: `python3 scripts/track_models.py build` (FreeCAD), `python3 scripts/track_job.py`, `.venv/bin/python scripts/track_check.py`
(about 3 minutes, writes proof.json, proof.md and the PNG renders), `.venv/bin/python -m unittest tests.test_track_set`.
Outputs: `out/parts/tracks/` (STEP, binary STL, nc/, review/, proof.*, set.png, loop.png, nest.png).

## Sources and conflicts

- S1: woodenrailway.info, "BRIO track guide" (https://woodenrailway.info/track/brio-track-guide). Piece lengths, radii as inner radii, peg and socket sizes, groove.
- S2: Wikipedia, "Wooden toy train" (width, thickness, groove, 45 degree curves).
- S3: Wikipedia connector table for other makers (pin neck 4.9-6.8 mm, hole 12.5-13 mm). Used only as a sanity range.
- Not readable: a Printables model page (403) and an opentrack `config.scad` (anti-bot page). No model was downloaded.

Conflicts and how they were settled:
- Socket head: BRIO 15-17 mm (S1) against 12.5-13 mm for other makers (S3). Chose 16, inside S1.
- "Neck 7": S1 gives it as a length. Neck width is unpublished; chose 6 (S3 range 4.9-6.8).
- Large curve: catalogue diameter does not match the track. Used S1 inner radius 182 (centre line 202); the small curve inner radius 90 is flagged unconfirmed.
- Switches F/G are 150 mm in S1, "match A (144)" elsewhere. Used 144.
- Double-track 46 mm statement is inconsistent; not used.
- Groove spacing wording is ambiguous. Read as 20 mm wall to wall (26 centre to centre).

## Dimensions (one table)

Status: sourced, community-measured, chosen. Peg and socket **clearance is stated separately**: nominal sizes are the head
diameters in the table; the clearance that follows is socket head 16 minus peg head 11.5, 2.25 mm radial, and 2.0 mm lateral
between neck (6) and throat (8). Real joints stretch 2-3 mm and bend a few degrees (S1); that is not modelled (axial gap 0).

| Group | Dimension | Value | Status | Source | Note |
|---|---|---|---|---|---|
| profile | width | 40.0 | community-measured | S1,S2 | 40 mm wide (S2 imperial 1.5 in is a rounding) |
| profile | thickness | 12.0 | community-measured | S1,S2 |  |
| groove | width | 6.0 | community-measured | S1,S2 | wheel groove on both faces |
| groove | depth | 3.0 | community-measured | S1,S2 | each face |
| groove | gap | 20.0 | community-measured | S1,S2 | wall to wall between the two grooves; centre to centre is gap+width = 26 |
| peg | head_diameter | 11.5 | community-measured | S1 |  |
| peg | neck_length | 7.0 | community-measured | S1 | end face to the back of the head |
| peg | neck_width | 6.0 | chosen |  | S3 lists 4.9-6.8 for other makers; BRIO value unpublished |
| socket | head_diameter | 16.0 | chosen | S1 | S1 range 15-17 mm |
| socket | throat_width | 8.0 | chosen |  | unpublished; must exceed the neck width |
| socket | center_depth | 12.75 | chosen |  | end face to head centre; chosen equal to the peg head centre (neck_length + head_diameter/2) so butted ends are concentric. S1 gives a 5 mm throat, this gives 5.8 |
| straights | long | 216.0 | sourced | S1 | BRIO D |
| straights | medium | 144.0 | sourced | S1 | BRIO A |
| straights | short | 108.0 | sourced | S1 | BRIO A1 |
| straights | adapter | 54.0 | chosen | S1 | BRIO A2 length, used for the gender adapters |
| curves | angle | 45.0 | sourced | S1,S2 | eight make a circle |
| curves | large_inner_radius | 182.0 | sourced | S1 | BRIO E; outer 222 per S1, so centre line radius 202 |
| curves | small_inner_radius | 90.0 | sourced | S1 | BRIO E1 as inner radius. S1 lists radii as inner radii but also says catalogue diameters do not match; unconfirmed, measure it |
| switch | straight_length | 144.0 | sourced | S1 | BRIO L/M and I/J: A straight plus E curve. S1 gives 150 for F/G, not used |
| switch | toe_end | socket | chosen |  | the common end is a socket, both branch ends are pegs |
| crossing | arm_length | 108.0 | sourced | S1 | BRIO H: two A1 pieces crossing at 90 degrees |
| joint | axial_gap | 0.0 | chosen | S1 | nominal butt joint. Real joints stretch 2-3 mm and bend a few degrees (S1); that play is not modelled |
| joint | gender | straight/curve: socket at the start, peg at the end | chosen |  | pieces are reversible because both faces are grooved |
| calibration | plate_x | 100.0 | chosen |  | calibration plate, socket-end face to peg-end face, peg excluded; the known X distance to measure |
| calibration | plate_y | 100.0 | chosen |  | calibration plate edge to edge; the known Y distance to measure |
| calibration | grooves | face A only, two, 6 wide, 3 deep, 20 apart, along X | chosen |  | same groove pair as the track pieces; face B and the flip are not tested by this plate |
| design_changes | fillet_radius | 3.0 | chosen | tool | every concave corner is rounded to the 6 mm cutter radius so the model equals what is cut |

## Calibration plate (cut this first)

`out/parts/tracks/nc/track_calib.nc` (model `calib.step` / `calib.stl`): one short program, face A only, on a 150 x 130 x 12 mm
sheet. A 100 x 100 mm body with the track peg on the +X side, the track socket on the -X side, and the groove pair (6 wide, 3 deep, 20 apart,
along X). 4 tabs, same tool and synthetic values as the set.
What to measure with calipers after cutting and removing the tabs:
- X: socket-side face to peg-side face of the body, peg excluded: 100.00 calculated. Y: edge to edge, 100.00 calculated. Compare to see the scale of each axis.
- Peg head, neck, socket head and throat against the table above, groove width, depth and spacing, and the fit of a real BRIO piece in the plate's peg and socket.
- 100 mm is an exact multiple of both step sizes (0.04 and 0.025), so the plate shows scale, not step rounding. Peg and socket sizes, which are not multiples, show it.
It does not test face B, the flip, the dowels or the remaining-stock volume.

## Router and clearance (owner confirmed 2026-12-22, corrected)

The Makita (RT0700 / RT0701 family) is in the Onefinity ROUTER outlet, dial at 3.5 (about 19500 rpm by interpolation, not measured), switched by the controller.
`S` does not set the speed, the dial does, so no rpm is programmed. Every program (set setup 1, setup 2, calibration plate) has:
- `M3 S19500` before the first plunge. S is nominal for dial 3.5 and only has to be above 0 for the outlet to switch (Onefinity users; the owner's earlier programs write S on the M3 line). The dial sets the real speed. The controller waits 6 s after M3 by itself; `G4 P3000` adds 3 s. MASSO's [G04 documentation](https://docs.masso.com.au/supported-g-codes/g04-dwell) gives P in milliseconds (`G04 P2000` is 2 s), so `P6` would have been 6 ms.
- Dust collector in the VAC outlet (owner confirmed; Onefinity FAQ 29352): ROUTER follows the spindle output (`M3` on, `M5` off), VAC follows flood coolant (`M8` on, `M9` off). `M8` comes right after `M3` and `M9` right before the final `M5`; `SYNTHETIC["vacuum_m8"]` switches it off. **Feed hold is reported to stop the vacuum but not the router**, so a feed hold leaves the router spinning without dust extraction. Untested here.
- `M9` then `M5` at the end, with a comment to wait for the router to stop. Setup 2 is a separate program, so the flip happens with the router off.
- A tool-change stop (`M6`, manual changer) with a comment: unplug, change the tool, set Z by hand, plug in. The post also writes its own `T5 M6` and `M5` lines around the program (posted text is never edited).
- Outlet behaviour at feed hold and E-stop is untested. No manual start stop is needed.
Stock plus clamps must stay below about 64 mm minus a margin (the lowest fixed Onefinity part; which part and where is unknown). The 12 mm sheet is far under it; clamp height is unknown.

## Controller facts used (settings export 2026-12-22, not measured)

- Steps: X 0.04, Y 0.025, Z 0.025 mm. Positions round to these. The 0.01 mm check is NC against model and does not include this; the rounding is reported
  apart in `proof.md`: at most 0.02 (X), 0.0125 (Y) per position, 0.04 / 0.025 per distance, and 0.024 mm worst contour deviation over all
  pieces at five G54 phases. Clearance is kept at radial 2.25 and lateral 1.0 per side, about 25 to 40 times the rounding.
- **1:1 means the calculated geometry** (posted moves against the STEP). Step rounding, screw scale, backlash, tool deflection, runout and wood movement are not in it; the plate measures the first of these.
- Travel X 0 to 1250, Y 0 to 816, Z -160 to 0 (machine coordinates; physical travel unverified). Soft limits are now on (export 10:47), hard limits off. Soft limits do not protect against clamps, stock or the fixed 64 mm plate.
  G54 is unknown, so the extents are not turned into bounds: each program header states its own extents in the program frame
  (set setup 1 and 2 and the plate; see `layout.json` and `calib_layout.json`). Check them against the travel after G54 is known.
- Tool table: T1 Planfras, T2 3.5 mm, T3 3.175 mm, T4 6.35 mm, T11 90 degree V, no 6 mm cutter. **Conflict:** the programs do not use T1. They call T5, an unused slot,
  as a proposal; the user must enter the cutter in the tool table.
- Auto tool zero is disabled and all tool Z offsets are 0, so `G43 H5` corrects nothing: set Z by hand after the tool change. All programs use the one 6 mm cutter,
  so there is one tool change at the start and no second Z zero; the headers say so. The post also writes a duplicate `T5 M6` / `G43 H5` pair (its own preamble plus ours).

## Changes forced by the tools (design_changes)

A round Ø6 cutter cannot make a sharp inside corner, so the models themselves have R3 fillets (the cutter radius) at every
concave vertex: peg neck/head, socket throat, switch notch, crossing arm corners and the piece ends. Convex corners are
cut with a path arc of radius r around the vertex. The 35 degree engraving cutter, the Ø3.5 and the tapered ball cutter are
unused: Ø3.5 has flute 12, equal to the thickness, so it cannot beat the Ø6 for a through cut, and no chamfer exists in
the design (listed tools could not cut edge chamfers on a 12 mm edge without a flip). Grooves are 6 wide and 3 deep: the
Ø6 flat endmill cuts them in one pass width (width 6.0006 measured). Groove floors are flat, not round-bottomed.

## NC

- Sheet 760 x 600 x 12 mm (chosen, travel unverified), shelf nest, 16 mm piece gap, 28 mm margin.
- Setup 1, face A up: two Ø8 dowel holes (x 230 and 530, y 14) and the face A grooves. `track_setup1_faceA.nc`.
- Setup 2, face B up: flip the sheet about the vertical line x = 380 (x' = 760 - x) onto the same two dowels,
  then face B grooves, socket-island clearing, and the through contours with tabs. `track_setup2_faceB.nc`.
  All through cutting is in setup 2, so pieces never move free before the last pass. **Locating accuracy of the flip is
  unverified**: this depends on the dowel hole fit and the spoilboard pins, and the groove alignment between faces rests on it.
- Tabs: 4 per piece (switches 5), each 10 mm wide, 3 mm high (lifted to z -9), on straight or R >= 60 spans only. They are **extra material**: 95.2 mm³
  each, counted in the remaining-stock expectation, and must be cut off and sanded by hand.
- Posted with FreeCAD CAM post `refactored_masso_g3`, 4 decimals, real G2/G3 arcs, posted text never edited.
- Synthetic values live only in `SYNTHETIC` in `scripts/track_job.py` and in `layout.json` / `missing.json`:
  feed 300, plunge 90, max stepdown 4, clearance 5, breakthrough 0.4, tab size, island radius, dowel size.
  They are invented for simulation, not recommendations. Missing: material and its thickness tolerance; stock sheet size the mill can take (travel unverified); work holding, clamps, spoilboard and fixtures; G54 origin and offsets; tool stickout, holder, rpm limit, center-cut capability, flute hand (up or down cut); feeds, speeds, stepdown, stepover (the values in SYNTHETIC are invented); clearance height and breakthrough into the spoilboard; flip axis and locating: two dowel holes are programmed, their accuracy and the spoilboard pins are unverified; holding tab size and how they are cut off afterwards (extra material, 3 mm high); vertical plunge and helical entry capability of the cutter.
- The post emits `G43 H5` and `G49`; the review lists G49/G43 as unlisted in the local snapshot.

## Proof of 1:1 and its limits

The checker (`scripts/track_check.py`) has its own parser, arc sampling and model extraction and does not reuse the generator's
offset code. It compares the posted moves (not the plan) with the STEP. Results are in `out/parts/tracks/proof.md`; the table
there is the measured error per piece. Summary:
- Contours: path offset by 3.000 to model edge, both directions, size and units: worst about 0.0003 mm (limit 0.01).
- Grooves on both faces: wall, width (6.000 to 6.001), depth (0.000), gap (20.000) and position within 0.0005 mm.
- Peg in socket: radial clearance 2.2499 (nominal 2.25), grooves aligned across the joint within 0.00002 mm.
- Eight large curves close within 0.046 mm. The oval with the switch (12 pieces) closes within 0.069 mm: **over the 0.05 target**, with 0.0046 degree heading error. Per joint error is about 0.006 mm, so 0.05 is about the noise level of the accumulated 4-decimal NC arcs; not tuned away.
- Negative test: a 1 % scale error (7.4 mm) and a 0.05 mm offset (0.0501 mm) are both flagged; unchanged is 0.0002.
- Remaining volume from `millroom-core`, three separate runs per piece (face A grooves, face B grooves, islands plus contour),
  compared to model volume + stock outside the offset region + tabs. Straights and adapters agree within 0.002 mm edge-equivalent. Curves, switches and the crossing differ up to 0.017 mm (99 mm³ on large curves).
  Cause isolated: a plain single-lap curve contour is exact in the engine (35236.639 against analytic 35236.642 mm³, planar method), while
  tab lifts and multi-floor laps on arcs switch the engine to its heightfield method (0.19 mm grid) or lose about 8 mm³ when an arc is split at one z.
  So this volume check is engine-limited on curved pieces. It does not contradict the geometric check (path to model 0.0003 mm).
  The frozen core cuts flat endmills only, which is all this set uses.

## Measure these on a real piece

Peg head diameter and neck width; socket head diameter and throat width; end face to head centre depth for both; groove width,
depth and wall-to-wall spacing on both faces; thickness; large and small curve inner and outer radius; straight lengths
A, A1, D; the switch branch geometry and length (144 or 150); crossing arm length. Then edit
`research/tracks/dimensions.json` and rebuild.

## 6 mm down-cut programs

`scripts/millroom make track_fit --thickness 12 --out out/tagrals` writes two one-sided programs from the same outlines: a fit plate with one peg and one socket, then one long straight, one short straight and one large curve. The cutter is mounted by hand and there is no tool change in the program. It enters on ramps of 0.1 because the cutter is not confirmed as centre cutting, takes 2 mm per pass at 1000 mm/min and leaves 0.3 mm under the parts, plus tabs.

`tests/test_track_fit.py` measures the outline distance, the ramps and the depth from the NC text with exact arcs. Not known: the cutter's model, cutting length and stickout, and the board. The review stays NEEDS INPUT until they are stated. The feed is a careful start, not a measured value for this cutter.

`track_fit.single` makes one straight along Y in a thicker board: it planes the part down to its height, cuts it out and leaves one small tab on each long side. The last move cuts the right tab away, so the left one alone holds the part. Values stated by the operator on 2026-12-22 for the first piece: board 19 mm, height 11 mm, socket 12.8 mm (the 16 mm in dimensions.json was too wide), tabs 5 x 2 mm. dimensions.json and the full set still have the old socket and a 12 mm thickness.

Corrected by the operator on 2026-12-22 after holding a piece against the original track: height 12 mm (not 11), and the opening into the socket 6.30 mm long from the end of the track to where the round hole begins (it was 7.75 mm with the 12.8 mm hole). That puts the socket centre 11.30 mm from the end. The peg is unchanged, so its head centre is still 12.75 mm out: two of our own pieces would stop about 0.8 mm apart (1.45 mm less the 0.65 mm of play in the hole).

Speed test on 2026-12-22, same piece and about 2.8 mm per pass on the outline in 19 mm pine: the operator found 4000 mm/min clearly worse than 2500. Track programs stay at 2500 or below in XY.
