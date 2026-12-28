# Clearance: can the tool travel next to existing material without touching it?

The Python files named here were removed on 2026-12-23. They are in git under the tag `python-backend`.

The question (Swedish, paraphrased): toolpaths must not collide with parts of the stock, so a tool can
travel against existing parts without touching them, for example engraving inside a shallow round cup.

Everything here is synthetic geometry and a calculation on stated sizes. **A clear result never
authorizes machining.** Status stays BLOCKED or MANUAL REVIEW. The installed router or spindle, collet
nut, router body and stickout are not measured; the numbers used in the cup test are labelled
illustrative. Nothing was sent to a controller, nothing was deployed.

Files: crate `rust/crates/clearance` (command `millroom-core clearance`), `scripts/clearance_check.py`,
`tests/test_clearance.py`, this folder (`demo_existing.py`, `measure_error.py`, `make_pictures.py`) and
`out/parts/cup/` (cup programs, results, pictures, measured error).

## Part 1. What the existing checks cover and miss

| check | geometry it knows | what it does with motion | not covered |
|---|---|---|---|
| `masso_trace.review` (mill-review, Rust `review`) | no stock, no tool shape. Travel limits, clearance Z and lowest tip Z only when the profile has them (`machine.json` has none: all `null`) | modal state, feeds, extents, arcs, unknown codes | any collision with material. Returns the same findings for a program that crashes and one that does not |
| `workshop.analyze` static boxes (`scripts/workshop.py`, `hit()`) | stock = one box with its top at Z0, fixtures = boxes, tool = cutter radius over flute, shank over the stickout, **one** holder diameter above the stickout | straight segment against slabs, square (not round) radial expansion, zero margin | see the list below |
| `web/collide.mjs` (three-mesh-bvh, 3D viewer) | the same, as meshes. Cutter is a flute-length **cylinder** (no vee, ball or taper). `ILLUSTRATIVE` defaults fill missing size: stickout 30, holder 32, holder length 40 | samples 0.8 mm / 4 degrees, stock is the start stock and never changes; "illustrative geometry only" | cut material, cutter shape, margin, protected surfaces |
| `cad_stock` / Rust `stock`, `rotary`, carve | remaining stock after the cuts, shank contact is reported in `limitations` | cutting only. It answers "what is left", not "what did the non-cutting parts touch" | rapids, nut, body, fixtures |
| `part_check` reach | estimate with tip shape and a voxel test; "ignores holders, fixtures, stock and the stems" | surface vs design | any machine collision |
| `camotics-compare` | independent three-axis stock simulation | cuts | not a collision checker, not MASSO authority |

What `workshop.analyze` does with the cases below was run, not assumed (`demo_existing.py`, saved as
`out/parts/cup/existing-vs-new.json`). Programs are small; tool and holder sizes are synthetic.

| case | static boxes (analyze) | new check |
|---|---|---|
| 1a. `G1` slot, then `G0 Y40` across uncut stock | "Rapid intersects stock" | FINDINGS, flute collision on the rapid |
| 1b. slot, then `G0` back along the **same slot** | "Rapid intersects stock": **false alarm**. The box is the start stock and never loses material | no finding (the tool leaves its own cut) |
| 2. rapid stops 0.2 mm over the stock | nothing. Zero margin | CONTACT NOT EXCLUDED at 1 mm margin, 0.5 mm cell |
| 3. diagonal `G0 X20 Y25 Z20 -> X60 Z8` past a 5 mm wall that is 10 mm high | **nothing** (straight line only) | straight: no finding; **Z-first dog-leg: collision** with the wall. MASSO's G0 axis behaviour is unverified, so this is reported with the path model that causes it |
| 4. plunge, 12 mm shank over a 5 mm flute | "Unfluted shank reaches stock" (but it says the same for any plunge deeper than the flute, harmless or not) | shank collision with the stock |
| 5. body (70) wider than the nut (32) reaches a tall post | **nothing**. One holder diameter | body collision with the post |
| 6. cup, good program | 152 "Unfluted shank reaches stock", 3 "Rapid intersects stock": **false alarms**, the box is the whole cup including the empty cavity | NO FINDINGS |
| 6. cup, rapid through the rim | the same noise plus one more "Rapid intersects stock" line (L158), hidden among the false alarms | FINDINGS at L158 |
| 6. cup, engraving at r 38.5 (into the wall) | **identical to the good program**. No wall in the model | FINDINGS |
| 6. cup, Z zero 2 mm off | **identical to the good program** | WITHIN MARGIN at the rapid to the floor |
| 6. cup, stickout 12 | adds "Holder reaches stock envelope", but only because the box covers the cavity; the same flag appears for a harmless nut over the middle of the cup | FINDINGS, collet nut on the rim |

Gaps in the old model, one by one (the asked-for list):

1. **Rapids through material left in the stock.** The box is the start stock. Cut away material is still
   "stock" (false alarms, 1b), and uncut material outside a block is not representable. The new check keeps
   an occupancy of the stock and removes what the flutes cut, in program order.
2. **A rapid below the rim of a cup.** Only by luck: the bounding box of the cup is the stock, so every move
   in the cavity is flagged and the rim rapid is one more line among them. A start stock cannot be anything
   but a box with its top at Z0 (`stock[5] == 0` is enforced).
3. **Shank, collet nut or router body hitting the rim while the tip is inside.** `analyze` has a cutter, a
   shank and one holder diameter. Nut and body are one cylinder (case 5). With a cup the holder flag is
   raised when the holder is below the cup top, wherever it is.
4. **Plunges with the non-cutting part.** Detected only as "shank reaches the stock box". Nothing says
   which part, how deep, or whether the shank is in open air above a cut pocket.
5. **Diagonal rapids and axis arrival.** Straight line only (case 3). `collide.mjs` samples a straight
   line as well. MASSO's G0 behaviour is not verified in this repo (docs say unknown rapid rate), so the new
   check evaluates a straight envelope **and** the dog-legs: Z first, Z last, X then Y, Y then X, and
   every axis at its own maximum rate (`independent`, from the photographed controller settings: X 10160,
   Y 10160, Z 7620 mm/min, A 1000 deg/min then, 6000 since 2026-12-27). Those are max feeds, not a measured G0 rate. A finding names
   the path model that causes it. Each model is a hypothesis, not a fact about the machine.
6. **Start stock that is not a block.** Not representable (case 6). The new check takes a box, a cylinder
   about X (the rotary blank) or a closed mesh (the cup, any existing part).

Also missing in all of them: a margin; protected finished surfaces (cup wall and rim); a nut or body
that is not a single diameter; the shape of a vee or ball tip; the controller's rotary A with the stock
turning under the tool (the old rotary path uses fixed illustrative chuck and jaw meshes).

## Part 2. The check

`millroom-core clearance`, one JSON request on stdin and one JSON result on stdout like the other
commands. `scripts/clearance_check.py` reviews the NC with `masso_trace.review`, takes the moves (and
arc paths) from that review, finds the tool in force per line from the T words, joins the tool
assemblies and calls the core through `scripts/rust_core.py`.

### Model

* **Tool assembly**, tip upward, as solids of revolution (convex polygons in radius and height): the
  cutting part (flat, ball, bull, tapered ball or vee, up to the flute length, arcs as 24 chords per 90
  degrees with the chord sag kept and subtracted), the shank cylinder from the flute to `stickout`, the
  collet nut and the router body as cylinders stacked above. `stickout` is the length from the tip to the
  collet nut face. Cutter fields are those of `rust/CARVE.md`.
* **Missing sizes.** Missing cutter size, shank or stickout: an error. A missing nut or body: an entry in
  `not_checked` and the verdict can then at best be `NO FINDINGS IN CHECKED PARTS (INCOMPLETE)`. Without a
  nut size the body height is unknown too, so the body is not checked either. No default is ever used.
* **Stock** as a conservative occupancy grid: a cell is occupied when any real stock may be in it (a box,
  a cylinder about X, or a closed mesh by triangle-box overlap plus even-odd parity; an open mesh is
  refused). Counts per 2x2x2 block are kept in a pyramid so a query visits only cells near the tool.
  Cutting removes only cells that lie **entirely** inside the flute envelope, so the stock stays a
  superset of the real material. The grid is coarsened to `max_cells` (default 40 million) and the result
  says so.
* **Protected bodies**: box, vertical tube (hollow cylinder, used for the cup wall and rim) or closed
  mesh. No part, cutting part included, may come within the margin of them, ever.
* **Order.** Poses are sampled along every move (spacing `sample_step_mm`, default the cell size; for
  A the arc of the furthest part counts). At each pose every part is checked against the material left
  at that moment, then flutes cut on feed moves. Arcs use the review's path points.
* **A about X.** The stock is in the material frame; the tool pose at angle A is `millroom_geom::material`
  (the same frame as `rust/CARVE.md`). Tests: a square bar turned 45 degrees puts its corner into a tool
  that is 1 mm clear at A 0.

### Rules for findings

Gaps are signed distances from a part to the occupied cells. `gap_lower_bound` is the centre distance
minus the cell half diagonal minus the arc sag minus half the sample spacing: it never exceeds the true
gap (measured below). `gap_estimate` is the distance to the nearest occupied cell centre.

* `collision`: a whole occupied cell is inside a part (`estimate + half diagonal < 0`): certain overlap.
* `contact_not_excluded`: the lower bound is below zero. The model cannot say the part is clear. It is
  never reported as clear.
* `within_margin`: lower bound at or above zero but below the margin.
* Feed moves: the cutting part meets material by design and is not a finding against the stock. Every
  other part is a finding below the margin. All parts, cutting included, against protected bodies.
* Rapids: every part, cutting included, against the stock, below the margin. **A rapid that gets no more
  than half a cell closer than where it started is exempt** (the tool leaving or travelling in its own cut,
  such as the `G0 Z` retract out of a groove). Without that every retract would be a finding. It also
  means a rapid that begins inside material and slides along equal depth is not reported: the previous
  move that put the tool there is the finding.
* `verdict`: `FINDINGS` (any collision), `CONTACT NOT EXCLUDED`, `WITHIN MARGIN`, or `NO FINDINGS (stated
  geometry, stated error)`; the incomplete form when something is `not_checked`. `authorizes_machining`
  is always false.
* Output per finding: line, tool, part (`flute`, `shank`, `collet_nut`, `body`), target (`stock` or the
  protected name), move type, path model, tool position (X Y Z A), the material point (material frame),
  gap lower bound and estimate, depth when overlapping. Also `closest[Tn]`: smallest clearance per tool
  with the line, part, position and move type (rapids that get closer than they started, and feed
  moves for the non-cutting parts).
* **Error, added to the margin.** `error_mm` gives `cell_half_diagonal + arc_sag + sampling` and the
  total; `margin_with_error_mm` is margin plus total, which a nominal gap must exceed to count as clear.
  With the default cell of 0.25 mm on the cup the total is 0.34 mm.

### Known simplifications (do not hide these)

* Removal is on grid cells and only whole cells inside the flute envelope are removed. A tool sitting in
  its own cut with a shank of the same diameter has no gap to the wall and is reported as contact not
  excluded or within margin. That is a limitation of the grid, not a measured rub; refine the cell or
  widen the shank allowance.
* Sampling bounds the error between poses to half the spacing for every part including A arcs. Cut
  poses closer than half a cell are skipped (the flutes would remove the same cells).
* No tool deflection, runout, collet taper, spindle tilt, axis resolution (0.025 mm on Y and Z, 0.04 on
  X, from the controller photos), backlash or acceleration. Tool-length offset and the G54 origin are
  taken as exact: a wrong Z zero is the main real risk (case z) and is modelled only by moving the stock.
* Heights and fixtures are in work coordinates (G54). G92, G10 and tool-length offsets are not applied.
* The cup, the tip radius 0.17 mm of the vee (the catalog gives none; 0.17 makes the 9 mm flute exact at
  17.5 degrees per side, the included-angle reading), the nut (36 x 20) and the body (70 x 90) are
  **assumptions**, listed in `vee35()`.

## The test case: a shallow round cup, engraved on its curved floor

`scripts/clearance_check.py` (`CUP`): outer diameter 90, **inner diameter 80**, rim 5 mm wide, straight
inner wall from the rim (Z 0) down to Z -10, spherical floor 15 mm below the rim at the centre
(sphere radius R = (40² + 5²) / (2 · 5) = 162.5 mm, centre at Z +147.5), flat bottom at Z -18. Floor height at
radius r: `147.5 - sqrt(162.5² - r²)` (-13.055 at r 25, -14.56 at r 12). The cutter is the 35 degree
engraving cutter (CMT 758.002.11, diameter 6, flute 9, 6 mm shank), the good program engraves two
circles (r 25 and r 12) 0.3 mm under the floor, rapids go 2.5 mm over the floor, tool change Z 40.
Margin 1.0 mm, cell 0.25 mm. The protected body is the wall and rim (tube r 40 to 45, Z -10 to 0).

| case | verdict | findings | closest (lower bound / estimate, mm) |
|---|---|---|---|
| good | NO FINDINGS (stated geometry, stated error) | 0 | 1.98 / 2.32, L6 flute vs floor, rapid |
| rapid through the rim (`G0 Z-3`, `G0 X-60`) | FINDINGS | collision L158 flute vs rim and stock | -1.23 / -0.96 |
| stickout 12 (collet nut on the rim) | FINDINGS | collet_nut collision from L7 | -1.58 / -1.24 |
| engraving at r 36.5, 0.5 mm from the wall | CONTACT NOT EXCLUDED | shank and flute within margin, shank at 0 | -0.00 / 0.34 |
| engraving at r 38.5 | FINDINGS | flute collision with wall from the rapid down at L6 | -1.89 / -1.55 |
| Z zero 2 mm off (cup 2 mm high) | WITHIN MARGIN | rapid to the floor at L6 | 0.04 / 0.38 |
| Z zero 3 mm off | CONTACT NOT EXCLUDED | rapid at L6 | -0.47 / -0.13 |

Closed forms used in `tests/test_clearance.py`, independent of the checker:

* The good rapid ends with the tip at floor(25) + 2.5 = -10.565. The tip disc (radius 0.17) is 2.456 mm
  from the sphere (`R - |P - C|` with P the disc edge, the formula in the test); brute force over the
  whole tool surface gives 2.443 because the cone flank is a hair nearer. Measured lower bound 1.98 and
  estimate 2.32: 1.98 <= 2.443 <= 2.32 + 0.22 (estimate plus half diagonal).
* Short stickout: the nut (radius 18) at r 25 reaches 43 > 40 and its underside is at tip + 12 =
  -13.35 + 12 = -1.35 under the rim top, so it overlaps the 5 mm rim by 1.35 mm; reported lower bound -1.58
  with a stated error of 0.34.
* r 36.5: the shank (radius 3) reaches 39.5, 0.5 mm from the wall at 40.
* Z error 2 mm: the tip stops at 2.5 - 2 = 0.5 mm over the floor (0.468 mm from the sphere by brute force);
  with 3 mm the tip is 0.5 mm inside the floor (-0.52).

Pictures: `out/parts/cup/cup-cases.png` (all cases in one sheet), `cup-good.png`, `cup-rim.png`,
`cup-stickout.png`, `cup-wall.png`, `cup-wall_hit.png`, `cup-z.png`, `cup-z3.png` (half-plane through the cup axis, tool and
assembly at the first finding or the closest point) and `cup-top.png` (circles against the wall).

### Measured error and time

`measure_error.py`, a rapid to 1.5 and 3 mm over the floor at r 0, 10, 25 and 35 (at 35 the cone is
nearest the wall); truth by brute force over the tool surface against sphere, wall and rim edge.
`out/parts/cup/error-measured.json`:

| cell | cells | stated error | truth - lower bound (max) | abs(truth - estimate) (max) | lower bound above truth | call |
|---|---|---|---|---|---|---|
| 1.0 mm | 0.15 M | 1.37 | 1.82 | 0.45 | never | 0.12 s |
| 0.5 mm | 1.2 M | 0.68 | 0.94 | 0.26 | never | 0.28 s |
| 0.25 mm | 9.3 M | 0.34 | 0.47 | 0.13 | never | 0.8 s |
| 0.125 mm | 74.6 M | 0.17 | 0.23 | 0.06 | never | 3.1 s |

The lower bound is conservative by up to twice the stated cell error (it assumes the worst cell corner
and sampling); the estimate is within one cell of the truth. Speed: a 30,000-move spiral on the cup
(0.5 mm cell) takes 3.8 s in the core (4.3 s with the review), about 125 µs per pose, with 0 findings.
The Rust core runs in one thread. Memory is one byte
per cell plus 1/7 for the count pyramid (9 MB at 0.25 mm on the cup, 75 MB at 0.125 mm).

## Part 3. Safe travel for the toolpath generator

`World` (crate `millroom_clearance`) holds the stock as it is at that moment. The generator keeps one `World`
for the whole job, which avoids rebuilding the grid (0.5 s for the cup at 0.25 mm).

```rust
use millroom_clearance::{build, World, Pose};
let mut built = millroom_clearance::build(&request)?;          // stock, tools, protected, margin, cell
let w: &mut World = &mut built.world;

// 1. Cut as you plan: apply a feed polyline so later queries see the material that is gone.
w.cut_move(tool_number, &[Pose{x:25.0,y:0.0,z:-13.3,a:0.0}, /* ... */])?;

// 2. Lowest tip height for travelling from p to q (X, Y, A of the poses; their Z is ignored):
let z = w.safe_height(tool_number, p, q, z_min, z_max)?;       // Err when not clear even at z_max

// 3. Or a route (list of poses, rapid links): straight if clear, otherwise up/down to the safe height,
//    across, and down. Every leg is checked with every rapid path model.
let waypoints = w.route(tool_number, from, to, z_max)?;         // Err names the blocked leg
```

How the carve crate can call it (not edited here): add `millroom-clearance` as a dependency, build the
`World` from the same `stock`/`tools` that `carve` already has plus the assembly dimensions (nut, body,
stickout, margin), call `cut_move` for each machining pass as it emits it, and use `route`/`safe_height`
for every link instead of a fixed `clearance_mm`. The same two operations are available over JSON as
`{"op": "safe_height" | "route", ... "tool", "from", "to", "z_min", "z_max"}` with an optional `moves`
list that is applied to the stock first (`scripts/clearance_check.call`).

* The answer keeps the margin **plus** the stated grid and sampling error, for the straight line and for
  every dog-leg model, so a link inside a cup is typically a little higher than a straight-line "floor
  plus margin" (cup: link r 25 to r 12 at Z -11.53, 1.5 mm over the floor at r 25 which is 1.0 + 0.34 plus
  the floor slope; over the rim Z 1.24 for a margin of 1 and an error of 0.34).
* `safe_height` bisects on a height, then checks the heights above it at a pitch of four cells (1 mm at
  least), so a roof is not missed up to `z_max`. It assumes nothing about monotonicity beyond that check:
  a tool that must travel *under* an overhang is not covered and returns an error or the height above.
* Over the cup rim: a 120 mm link takes 2.7 s including the 0.5 s build at 0.25 mm. Use a 0.5 mm cell for
  routing (and `sample_step_mm` 1.0) when many links are needed.
* A route may begin inside the margin only with a straight lift (the tool leaving its own cut). Every
  other leg must keep the margin everywhere.

## Proposal: how the app should show findings, and what the user must measure

Show a **Clearance** card next to the review, with the same BLOCKED / MANUAL REVIEW status and never a
green "OK". Verdict text exactly as returned, with the grid and sampling error in mm ("error 0.34 mm,
margin 1.0 + 0.34 = 1.34 mm needed"). Under it:

1. A list of findings grouped by line: line, tool, part, kind, target, move type and path model, gap lower
   bound. A path model other than `straight` gets the note "only if MASSO moves the axes this way".
2. Click a finding: scrub the viewer to that line and pose, draw the assembly in four colours (flute, shank,
   nut, body), mark the material point in red and the protected bodies with the margin as a dotted shell.
   The cut stock at that moment is the mesh the viewer already has.
3. A per-tool row "closest approach": gap, part, line, position.
4. A separate "not checked" box listing every missing size (nut, body, stickout, start pose, independent
   rapid rates). An incomplete result is labelled incomplete.
5. Protected bodies are a list the user edits: fixture boxes (as today), cup wall and rim as a tube, or an
   uploaded mesh. A cup is a start-stock mesh.
6. Offer the safe travel height for a link as a suggestion that edits the NC; it stays a draft.

**Dimensions the user must measure on the real machine** (nothing is assumed; each is listed as missing
otherwise):

* Tool tip radius and the included/per-side angle of the vee cutter (catalog gives 35 degrees only), flute
  length and the diameter at the top of the flute, and the shank diameter.
* **Stickout:** from the tip to the lower face of the collet nut, with the cutter fully seated.
* **Collet nut:** outer diameter and length; the taper or flange if it is not a cylinder (a cylinder of
  the largest diameter is used, which is conservative).
* **Router body** (Makita RT0700/RT0701 family is confirmed, the assembly dimensions are not): diameter and
  height of the lowest part that is wider than the nut, measured from the nut face, plus whether the base
  plate is fitted.
* **Z zero**: the touch-off face and its height above the stock top; the true stock top (the cup rim, not
  the table) and its tolerance. A touch-off 2 mm off is the case `z` above.
* The cup (or any start part): real outline, wall thickness, floor shape, where it sits in X Y and
  whether it is held in a fixture that is not in the model.
* **Rapid behaviour of the G0 axes on this MASSO**: whether the axes arrive together (straight), at their
  own rates, or one at a time, and the real G0 rates. Until then the straight and dog-leg envelopes are all
  checked.
* Fixture geometry that is not a box (a round clamp ring, a vise jaw with a lip).

## Owner measurements (2026-12-22) and bodies that follow X and Y

From `owner_confirmed_2026_12_22` in the controller settings JSON. `clearance_check.workshop_holder(stickout,
body_length, body_start)` gives the workshop holder: collet nut 25 mm wide (taken as width over corners),
then the wide body 65 mm diameter (nominal, not measured). The body starts 27 mm above the nut
underside by default (photo estimate, cautious) or 35 mm (owner, `body_start="measured"`). Stickout and
body length stay required inputs; there is no default.

The bottom plate of the Z assembly (64 mm above the table, approximate, fixed in height) travels with the
cutter in X and Y, so it is not part of the tool assembly. `attached_bodies_check` takes the plate (and an
optional dust boot with its own constant height) with its offset from the cutter centre and size, and
the stock, clamps and rotary parts with their top height above the table. Result per body and item:
`UNKNOWN` while the offset, size or boot height is missing (an item at or above height minus margin is
named, since it cannot pass under the body somewhere), otherwise `COLLISION` at the first line where the footprint
overlaps, `WITHIN MARGIN` or `NO FINDING`. The offset and plate width are not measured, and the Z-zero
height above the table (nut to table 164 mm was given at Z 0 after homing, the position was not
restated) is supplied by the caller. This check is Python only and is not in the Rust crate.

## Not done

* No real-machine measurement of any of the above. No controller was contacted; nothing was deployed.
* No integration into the web UI, the F5 MCP tools or `scripts/job_hook.py`; the cup programs were run
  through `scripts/job_hook.py` only (`out/parts/cup/hook-*`, all BLOCKED for missing setup).
* No change to `rust/crates/carve`.
* The grid is conservative but crude for thin features: a cutter groove narrower than a cell removes no
  cells. That keeps a clear result safe and makes the checker noisy around its own cuts.
