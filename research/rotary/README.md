# Rotary unit: CNCTOPBAOS K12-100 (4th axis, 6:1, MT2 tailstock)

Ordered as: "CNCTOPBAOS K12-100mm CNC Router Milling Machine Rotational Axis 4th Axis A axis Rotary Table, 100 mm 4 jaw chuck dividing head, MT2 65 mm Tailstock, Reducing ratio 6:1". The same unit is sold under other names (VEVOR K11 / K12 dividing heads, HLTNC, SKYSHALO and others, K11 = 3-jaw sibling).

**Most of these values were not measured on the installed unit.** On 2026-12-27 the owner measured a few (status owner-measured) and sent photos, from which the shapes and some sizes were read (status photo, good to about 1–2 mm). No manufacturer dimension drawing of the complete unit was found; the only drawing-style table is for the K12 chuck itself. Researched 2026-12-22, product dimensions only. No product images or CAD were downloaded or copied.

Single table of record: [dimensions.json](dimensions.json) → `scripts/rotary_model.mjs --sync` writes `web/rotarydims.mjs` → `web/rotaryunit.mjs` builds the parts, the 3D view and the collision bodies; `node scripts/rotary_model.mjs` writes the STL source to `out/parts/rotary/`.

Status: **owner-measured** = measured on the unit; **photo** = read from the owner's photos of 2026-12-27, scaled by known sizes; **drawing** = dimension table of the chuck maker or reseller; **listing** = seller text; **estimated** = my design assumption, no source (not read from a picture); **unknown**.

## Sources
Dimension drawings exist as listing images on the VXB product page (same unit as the CNCTOPBAOS K12-100): https://vxb.com/products/fourth-axis-rotary-table-for-cnc-milling-and-engra . They were viewed in the browser only to read numbers; nothing was saved or copied.
- D1 headstock dimension drawing (image `61xoNYqSqKL`): total length 208, width 167, height 115, center 65, bore Ø22, base plate 6.5 thick, 20 to the block bottom, base 109.5 wide, pedestal 42, toe notches 8.5 wide at 25 pitch (50 span), block 84 wide.
- T2 tailstock dimension drawing (image `71OEWx1rVbL`, in cm/inch): total length 210, body 120, body width 50, center height 65, total height 93, base 100 wide × 15 thick, neck 42, slot pitch 40, handwheel Ø70, live center Ø12.
- C5 chuck table "K12 Series 4-Jaw Self-centring" (image `716cN7arJPL`): D1 72, D2 84, D3 22, H 74.5, H1 55, h 3.5, 3-M8, 3500 r/min, 3.4 kg; clamping: internal 2–30, jamming 30–90, external 30–80.
- Spec image `71JLmCusJUL`: center 65, 6:1, motor 57HS76-3004A08-D34 (1.8 Nm, 3 A), chuck Sanou K12-100, centering precision 0.05.
- C1 Machinery House brochure (same table as C5), C2 Little Machine Shop 4" chuck (bolt circle 83, register 70, bore 20, jaws 23 above face), C3 Robotdigg K12 table, L1 CNCTOPBAOS listing, L3 VEVOR K11-100 page and eBay.de ad (motor 57×57×56 vs 76 mm), T1 VXB text (45 mm quill stroke, 50 reach).
- E design assumption, no source.

## Dimension table (mm)

Every value the model uses, from [dimensions.json](dimensions.json).

| Name | Value | Status | Source |
|---|---|---|---|
| baseT | 20 | photo | owner photos 2026-12-27 |
| beltTeeth | 70 | photo | printed on the belt: HTD 350-5M |
| beltW | 15 | photo | owner photos 2026-12-27 |
| centerDepth | 3 | estimated | E |
| centerHeight | 65 | listing | L1 |
| chuckBodyLen | 55 | drawing | C1 |
| chuckBoltCircle | 84 | drawing | C1 |
| chuckBore | 22 | drawing | C1 |
| chuckDia | 100 | drawing | C1 |
| chuckRegDepth | 3.5 | drawing | C5 |
| chuckRegDia | 72 | drawing | C1 |
| chuckTotalLen | 74.5 | drawing | C1 |
| collarRadius | 20 | photo | owner photos 2026-12-27 |
| flangeT | 11 | photo | owner photos 2026-12-27 |
| gearRatio | 6 | listing | L1 |
| gripLength | 10 | estimated | E |
| headBaseW | 109.5 | drawing | D1 |
| headTotalH | 115 | drawing | D1 |
| headTotalL | 208 | drawing | D1 |
| headTotalW | 167 | drawing | D1 |
| housingBottom | 20 | drawing | D1 |
| housingH | 84 | estimated | E |
| housingL | 80 | photo | owner photos 2026-12-27, square beside the foot |
| housingW | 84 | drawing | D1 |
| jawLength | 47 | photo | owner photos 2026-12-27 |
| jawMaxDia | 80 | listing | C3 |
| jawMinDia | 30 | listing | C3 |
| jawReach | 65 | owner-measured | jaws all the way out, 2026-12-27 |
| jawRoot | 13 | photo | owner photos 2026-12-27 |
| jawStep | 17 | photo | owner photos 2026-12-27 |
| jawWidth | 16 | photo | owner photos 2026-12-27 |
| liveBodyL | 31 | photo | owner photos 2026-12-27 |
| liveBodyRadius | 16.5 | photo | owner photos 2026-12-27 |
| liveConeL | 12 | photo | owner photos 2026-12-27 |
| liveTipDia | 12 | drawing | T2 |
| lockLen | 30 | photo | owner photos 2026-12-27 |
| lockRadius | 6 | estimated | E |
| motorFrame | 57 | listing | L3 |
| motorL | 76 | listing | L3 |
| motorPlateH | 71 | photo | owner photos 2026-12-27 |
| motorPlateT | 10 | photo | owner photos 2026-12-27 |
| motorPlateTop | 39 | photo | owner photos 2026-12-27 |
| motorPlateY | 117 | photo | owner photos 2026-12-27, and D1: 167 wide |
| motorPulleyRadius | 9.5 | photo | owner photos 2026-12-27 |
| motorPulleyTeeth | 10 | photo | belt HTD 350-5M and 6:1 |
| motorShaft | 8 | listing | L3 |
| motorY | 76.9 | photo | the belt HTD 350-5M over 60 and 10 teeth; 80 on the ruler |
| motorZ | 0 | photo | owner photos 2026-12-27 |
| noseLen | 22 | photo | owner photos 2026-12-27 |
| noseRadius | 48 | photo | owner photos 2026-12-27 |
| notchLen | 22 | estimated | E |
| notchPitch | 25 | drawing | D1 |
| notchW | 8.5 | drawing | D1 |
| pedestalW | 42 | drawing | D1 |
| pulleyGap | 5 | photo | owner photos 2026-12-27 |
| pulleyL | 19 | photo | owner photos 2026-12-27 |
| pulleyRadius | 49.5 | photo | owner photos 2026-12-27 |
| pulleyTeeth | 60 | photo | belt HTD 350-5M and 6:1 |
| quillExt | 20 | estimated | T1 |
| quillRadius | 12 | photo | owner photos 2026-12-27 |
| quillStroke | 45 | listing | T1 |
| shaftRadius | 6 | estimated | E |
| spindleRadius | 20 | estimated | E |
| tailBaseT | 15 | drawing | T2 |
| tailBaseW | 100 | drawing | T2 |
| tailBodyL | 120 | drawing | T2 |
| tailBodyW | 50 | drawing | T2 |
| tailNeckW | 42 | drawing | T2 |
| tailSlotLen | 22 | estimated | E |
| tailSlotPitch | 40 | drawing | T2 |
| tailSlotW | 8.5 | estimated | E |
| tailTop | 28 | drawing | T2 |
| tailTotalH | 93 | drawing | T2 |
| tailTotalL | 210 | drawing | T2 |
| tipToHousingRetracted | 62 | drawing | T2 |
| wheelRadius | 35 | drawing | T2 |
| wheelT | 8 | estimated | E |

## The drawn model
`web/rotaryview.mjs` draws the unit in detail: stepped jaws in open slots, sockets for the chuck key, flange with three screws, HTD 350-5M belt over 60 and 10 teeth, motor, wires, tailstock. The motor turns six times for one turn of A and the belt follows. The collision check uses the plain bodies of `web/rotaryunit.mjs` and its Rust copies, never the drawing.

The tailstock is drawn after photos from above with a rule (2026-12-27) and photos with a square from the front and above (2026-12-28), and after drawing T2 where the photos show nothing. The later ones give, to about 1 mm: foot 15 thick with a hollow of 42 x 4.8 along its underside, three slots a side 8.8 wide and 24 deep with their middles 20, 60 and 100 from the end, neck 42 wide up to 41.5 over the table, then a slant out to the full 50 at 45. Measured beats drawn, and drawn beats guessed. From the first photos, to about 2 mm: handwheel 82 across (T2 says 70) with its middle 32.5 behind the block, clamp 22.5 from the front of the block (the collision body has 18), collar 10 long. Those are in `TAIL` in `rotaryview.mjs` and only in the drawing. The collision bodies keep the older values until the owner has measured the handwheel and the clamp. That the wheel has three spokes, and its nut behind, are guesses: the photos do not show it from behind.

In the box (`"mount": "qcw_box"`) the drawing also shows what holds the tailstock: four carriage bolts M8 x 50 (DIN 603) from below and four clamping levers M8 with an arm of 63 (GN 300), `HOLD` in `rotaryview.mjs`. Through 23 of wood, the foot and the washers 8 mm of thread stand up, and the lever takes 11. On the side of the motor the levers belong in the middle and the rear slot: over the front one hangs the lever that locks the quill, and there they would meet. `tests/rotary-unit.test.mjs` measures the way to every part and to the walls of the box; the smallest is 6 mm.

The belt decides the centre distance: 70 teeth of 5 mm over 60 and 10 teeth give 76.9 mm. The owner's ruler gave about 80 and the photo about 76. The number of sockets for the chuck key (4) is assumed.

## Conflicts
- Chuck bore 22 (C5) vs 20 (C2); register 72 (C5) vs 70 (C2); bolt circle 84 vs 83; jaw height 19.5 (C5) vs 23 (C2). Model uses C5.
- External grip range Ø30–80 (C5) vs Ø22–63 for the K12-80 on the Robotdigg page vs "50 / 110" in a VEVOR Q&A. Model warns outside 30–80.
- Quill stroke 45 (T1) vs 40 (VEVOR K11 page).
- Jaws of the chuck table are 19.5 above the face at the highest step; the photos agree.
- Motor length 76 (eBay.de, matches 57HS76) vs 56 (VEVOR). Model uses 76.
- Listings sometimes say K11 (3-jaw) for the same body; the order says K12 (4-jaw), chuck label reads K12-100.
- "210 × 168 × 115" in text listings is the headstock envelope: D1 shows 208 × 167 × 115, not a base plate size.

## Z plate vs the rotary unit (owner measurement 2026-12-22, result not verified)
Source O1: `research/masso/controller-settings-2026-12-22.json`, `owner_confirmed_2026_12_22.z_plate_mm`. The lowest fixed Onefinity part is the bottom plate of the Z assembly: underside 64 mm above the table, 101 mm wide in X, 57 mm deep in Y, front edge 73.75 mm behind the cutter centre (centred in X is assumed; "behind" is taken as +Y). It does not move with Z but follows the cutter in X and Y. Its thickness is not given (20 mm estimated). The dust boot is handled by the operator and is not an open conflict here.

With 65 mm center height the plate is about level with the A axis. With the cutter over the axis it clears the chuck (R50) by 23.75 mm, the jaws (R up to 65, measured fully open) by 73.75 − R and an R36 blank by 37.75 mm; it touches once the cutter moves that far to the front of the axis. `heightConflict()` computes this from the table. The unit dimensions it is compared with are still from listings, so the result stays not verified. The view draws the plate (follows X and Y, not Z) and the collision scan checks it against the stock, jaws, chuck and fixed parts ("Z plate ... intersects").

## What the user should measure
Center height (table to A axis, with the unit clamped); chuck face to base edge; jaw projection beyond the face; tailstock center height above base; base length of headstock and tailstock; and the mounting hole spacing. Update `dimensions.json`, run `node scripts/rotary_model.mjs --sync`.

## Convention
A rotation uses the replay convention: `material()` in `rust/crates/geom/src/lib.rs` maps a machine point into stock coordinates by −A about +X, so a body fixed in the stock turns +A about +X (Y toward Z), the same as `work.rotation.x` in the viewer. Not verified on the machine (MASSO A axis has invert=true in the 2026-12-22 settings export).
