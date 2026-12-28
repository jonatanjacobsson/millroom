# Sculpted parts

Goal: hard parts, such as a skull on the rotary axis, cut with several tools, with a measured error against the design. Nothing here authorizes machining. Every program stays BLOCKED or MANUAL REVIEW and is a synthetic simulation until the setup is verified.

    model (STL) -> millroom-core carve -> path -> FreeCAD masso post -> NC -> mill-review -> millroom-core stock -> part_check

The path is judged from the posted NC, never from the generator's own numbers. `part_check` shares no code with the generator or the stock engine.

## Frames

Units are mm and degrees. The part frame is the work frame at A = 0. For rotary parts the A axis is the X axis (Y = Z = 0) and the tool points along -Z. At angle A the machine point p touches the part at `millroom_geom::material(p, A)`. For planar parts Z 0 is the top of the stock.

A model is a closed mesh with outward winding: `{positions: [x, y, z, ...], indices: [...]}`, inside the stock. On disk it is a binary STL.

## Cutter

`{number, sku, tip, diameter, tip_radius, corner_radius, angle_deg, flute, shank, length, stickout}`. `tip` is `flat`, `ball`, `bull`, `tapered_ball` or `vee`. `diameter` is the largest cutting diameter, so a 1.6 mm tapered ball on a 6 mm shank has `diameter` 6 and `tip_radius` 0.8. `angle_deg` is per side from the axis. The catalog does not say if its 4.5 degrees is per side; keep that assumption in the limitations. Unused fields are null. `millroom_geom::Cutter` is the shape.

## millroom-core carve

Request: `{mode: "rotary"|"planar", model, stock, tools: [cutter], options}`. `stock` has the same six numbers as `job.stock`. `tools` are in cutting order. `options` has `tolerance_mm` (surface error of the path), `scallop_mm`, `allowance_mm` (one per tool), `stepdown_mm` (one per tool), `feed_mm_min`, `plunge_mm_min`, `spindle_rpm` (one per tool) and `clearance_mm`. A missing or unusable value is an error, never a guess.

### When X, Y, Z and A move together

Not by default. `crates/carve/src/follow.rs` looks at how the sides of the part lie, slice by slice along X. Only a part whose sides turn at least 10 degrees along X gets a third plan: rows along X where A turns with the part, so the side being cut stays level, and Y goes with it where that side is not in the middle. `plan::run` then takes the fastest of rings, rows at fixed angles and these rows, by the time under the axis limits. The new rows must save more than a tenth of the time and leave no more wood (half a percent of the surface). Without a limit for A in `max_feed` they are never chosen. `options.follow` is `auto` (default), `off` or `always`. `stats.four_axis` gives the choice, the reason and both times, for every part that twists.

| Part | Motion | Why |
|---|---|---|
| Round, turned shapes, vases | X, Z, A | the surface faces out from the axis, Y has nothing to do |
| Flat sides, pockets and holes that do not turn along X | X, Y, Z at fixed A | A is locked, which is also stiffer |
| Twisted or spiral sides, flat cutter | X, Z, A, with Y when the side lies beside the middle | the flat end lies on the side, so rows are millimetres apart instead of tenths |
| The same sides, ball cutter | often as the first two | a ball cuts as well at any angle, so there may be nothing to gain |

Calculated with F as the controller reads it (a degree counts as a millimetre, timed on 2026-12-26), a 6 mm flat cutter, 0.2 mm scallop, A at most 1000 deg/min (the limit then; 6000 since 2026-12-27, which shortens the rings most), minutes of motion:

| Part | Rings | Fixed angles | Turning rows |
|---|---|---|---|
| Table leg, square, 400 mm, 180 degrees | 433 | 540 | 185 |
| Square 18 mm bar that winds 6 mm beside the axis, 300 mm, 180 degrees | 588 | 416 | 85 |
| Straight square bar, 300 mm | 265 | 91 | not tried |

So a straight part is cut faster with `strategy: "rows"`, but rings stay the default there. A twist of 6 degrees per mm or more is not recognised, and the usual way is used. `tests/test_four_axis_choice.py` checks the choice, and the path against the mesh.

Response: `{path, ops, stats, limitations}`. Each `path` row is `[tool, rapid, x, y, z, a, feed]` with every pose complete. `a` is continuous, not wrapped. `feed` is null for rapids. `ops` is `[{tool, name, start, end}]` as path row ranges. `limitations` names every area the tools cannot reach (undercuts, corners smaller than the tip, holder or shank contact), with its size in mm and mm².

## Tools in remaining stock

The `stock` and `rotary` requests accept `job.tools` (a list of cutters) and `moves[i].tool` (a cutter number). A move without `tool` uses today's flat cutter, and a request without `job.tools` must give byte-identical output to today.

## Checking a part

`scripts/part_check.py` compares the remaining mesh with the design: signed distance (positive is excess, negative is gouge) with RMS, 95th percentile, maximum, area outside tolerance, and the same split into reachable and unreachable surface.
