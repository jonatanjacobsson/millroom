# `millroom-core validate`: response format (published first, filled in step by step)

The Python files named here were removed on 2026-12-23. They are in git under the tag `python-backend`.

Owner: the `validate` crate session. Contract: `research/validate/CONTRACT.md` section 1. This file fixes the
exact keys so that `scripts/validate_service.py`, the app and `scripts/model_loop.py` can be built now.
`research/validate/example-response.json` is a real response of the stub. `"stub": true` is present until
step 1 lands; a stub answers `INCOMPLETE` and never `CLEAN`.

## Request (as in the contract, plus what the bridge fills in)

    {"nc": "...", "job": {stock, fixtures, tool | tools, breakthrough_allowance_mm, plate_height_mm,
                          tools: {"1": {diameter, flute, shank, stickout, holder, center_cut, tip, ...}}},
     "rotary": null | {"unit": {...}},      "geometry": {...web/setup-geometry.json...},
     "limits": {"feed": {"X": mm_min, ...}, "travel": {"X": [min, max], ..., "A": [min, max]}},
     "machine": {...machine.json cfg for the review...},       // the review profile; optional
     "index": {...},       // the review's G/M code tables; scripts/validate.py fills it (masso_trace._index())
     "options": {"margin_mm": 1.0, "cell_mm": null, "max_groups": 200, "threads": 0, "time_limit_s": null}}

`job.start` [x, y, z] is the position the program starts from (optional). Without it the moves before X, Y and Z are all known are listed in `not_checked`, so the result is INCOMPLETE. `job.tool` is tool 1 when `job.tools` is absent; a program that selects no tool uses tool 1. A tool number in the program without a definition is a
`process` group (`define_tool`).

## Response

    {"result": "CLEAN" | "FINDINGS" | "INCOMPLETE",
     "groups": [Group...],                      // sorted: collision, margin, limit, process; then first line
     "checked": [Checked...],                   // what was tested, for every move
     "not_checked": [{"what", "why"}],          // anything in the contract table not tested for every move
     "error_mm": {"cell": c, "arc_sag": s, "sampling": p, "total": t},   // stated; null when no grid was used
     "stats": {"moves", "poses", "seconds", "peak_mb", "cell_mm", "threads", "phases": {name: seconds}},
     "review": {"status", "errors": [...], "missing": [...]},   // the program review, unchanged
     "authorizes_machining": false,
     "core": {"name": "millroom-validate", "version": "...", "stub": bool}}

`result` is `INCOMPLETE` whenever `not_checked` is not empty, `FINDINGS` when `groups` is not empty and
everything was checked, otherwise `CLEAN`. Neither lifts BLOCKED or MANUAL REVIEW. The groups are never
truncated except by `options.max_groups`; then `groups_omitted` counts them and `result` is `INCOMPLETE`.
`count` and `lines` always cover the whole program.

### Group

    {"id": "g12",                              // stable for the same program, job and core version
     "kind": "collision" | "margin" | "limit" | "process",   // equals severity
     "code": "flute_rapid_stock" | "shank_stock" | "collet_nut_fixture" | ...,   // see the list below
     "severity": "collision" | "margin" | "limit" | "process",
     "part": "flute" | "shank" | "collet_nut" | "router_body" | "clamp" | "z_plate" | "holder" | null,
     "target": "stock" | "fixture 2" | "table" | "chuck" | "jaws" | "tailstock" | "rotary base" | ... | null,
     "estimated": true | false,                // a body or target size that is estimated, not measured
     "count": 1234,                            // poses or moves; `unit` says which
     "unit": "moves",
     "lines": [[from, to], ...],               // merged line ranges, ascending, covering every counted line
     "tool": 1,
     "worst": {"line", "nc", "point": [x, y, z, a], "depth_mm"},   // deepest overlap; depth is a distance
     "first": {"line", "nc", "point": [x, y, z, a]},
     "fix": {"action", "value", "unit", "needs_user": bool, "text"}}

`point` is the tool tip in work coordinates (X, Y, Z, A in degrees; A is 0 for planar jobs). `depth_mm` is how
far the parts overlap (collision), how far inside the margin (margin), or by how much a limit is exceeded
(limit, process, when it has a size). `fix.value` is a suggested number with its `unit` or null.

### `code` values

    collision / margin:  <part>_<target>   part in flute, shank, collet_nut, router_body, clamp, z_plate
                         target in stock, fixture, table, chuck, jaws, tailstock, rotary_base, protected
                         and flute_stock_rapid for a flute rapid into remaining stock
    limit:   z_travel_top, z_travel_bottom, x_limit, y_limit, z_limit, a_limit, g54_missing
    process: plunge_too_deep, engagement_over_flute, feed_over_limit, spindle_off_in_cut,
             tool_undefined, a_over_one_turn, breakthrough_not_allowed

### `checked` / `not_checked`

`checked` entries: `{"what", "moves": n}`. `not_checked`: `{"what", "why"}` with a `why` a person can act on
(for example "limits.travel not given" or "rotary unit dimension 'tailstock' unknown").

### Progress

stderr lines `progress <done> <total> <phase>`; the phases are `trace`, `index`, `walk`, `report`.

### Errors

A request that cannot be run answers `{"error": "..."}` and exit code 1, like the other commands.

## Rotary

`request.rotary = {"unit": <research/rotary/dimensions.json>}` (scripts/validate.py `rotary_unit()`); the stock is
round: x from stock[0] to stock[3], radius stock[4], A axis at y = z = 0, table (floor) at -centerHeight.
`options.return_bodies: true` echoes the unit bodies (`bodies`) for the app's markers. The bodies are the
collision bodies of `rotaryUnitBodies()` in web/setupunit.mjs; `research/validate/unit-bodies-reference.json`
was written from it with `node` for stock [0,-36,-36,200,36,36] and tests/test_validate.py compares the numbers.
Rotating bodies (chuck, jaws, pulley, live center cone) turn with A; fixed ones (headstock, tailstock, quill)
do not. The groups use `rotary_base`, `chuck`, `jaws` and `tailstock` as target classes in `code`; `target` is the
body name (for example "jaw 2").

## Limits and process checks

`limits = {"feed": {"X","Y","Z": mm/min, "A": deg/min}, "travel": {"X": [min, max], ..., "A": [min, max]}, "g54": {"X","Y","Z","A"}}`
(`scripts/validate.py controller_limits(g54=None)` fills feed and travel from the controller settings). Travel is in
machine coordinates; work coordinates plus `g54` give machine coordinates. Without `g54` the travel limits are
`not_checked` ("the G54 work offset is not given"), never guessed. Codes:

- limit: `z_travel_top` / `z_travel_bottom` (the tip against the reach of Z at the stated stickout: table + `geometry.z.nut_to_table_at_top` - stickout, plate_height_mm shifts it; needs no g54), `x_limit`, `y_limit`, `z_limit`, `a_limit` (`depth_mm` = how far past the limit).
- process: `engagement_over_flute` (stock above the flute top under the cutter, planar), `plunge_too_deep` (a feed move going down into uncut material: any depth when `tool.center_cut` is false, deeper than `tool.max_plunge_mm` otherwise; with neither given the plunges are listed in `not_checked`), `feed_over_limit` (`depth_mm` = feed minus the allowed feed for the move direction, `fix.value` = allowed), `spindle_off_in_cut` (a feed move that removes material while no M3/M4 is in force), `a_over_one_turn` (one move turning A by more than 360), `tool_undefined`.

## Rules matched to workshop.analyze and web/collide.mjs (2026-12-22)

- Non-centre-cutting tool (`tool.center_cut: false`): `plunge_too_deep` only when a feed move goes down into uncut stock with drop > 0.125 x XY run (RAMP_SLOPE, about 7 degrees). Touching Z = stock top, or descending inside an already cut groove, is clean. `center_cut: true` has no plunge finding (an optional `tool.max_plunge_mm` still applies to vertical plunges); with neither given the steep descents are listed in `not_checked`.
- Vertical rapid: clean when it goes up, or down at the same X Y to a depth a vertical feed move already reached there (G83 pecking). Deeper than that, or with any X Y offset, it is `flute_stock_rapid`. Rotary: the same, per X Y A.
- A shank no wider than the flute: on a straight plunge or retract the flute has already removed the column, so `shank_stock` and `engagement_over_flute` are not reported for it (error: a sub-cell ring of stock). A wider shank is still reported.
- Contact within the sampling error (gap between -sampling and 0) against a fixture is a `margin`, not a `collision`.
- `tool_undefined`: `lines` and `first` include the T word line that selects the tool.
- Limits (`limits.source` is echoed as `limits_source`): without `limits.g54` positions are `not_checked`, but the total span of the program per axis is judged (`x_span`, ..., against the travel). `limits.manual` (X 1222 from the manual against 1250 set in the controller) gives `x_manual_limit` / `x_span_manual` (severity limit; the owner decides which is true). A over one turn is a note, not a finding. Combined A moves: F is read as the feed along the linear path, the A rate that follows is checked against the A limit (stated in `notes`). Unstated fixtures are never a finding or a `not_checked` item.
- `notes: [{text, needs_owner}]`: the Z plate is modelled on the +Y side (behind the cutter), the geometry file gives no sign, so `needs_owner` is true.
- Rotary stock is exact: X lines (research: src/dexel.rs) hold the remaining stock and every cut is taken out of them, so undercuts and cuts off the axis are modelled; line spacing min(cell, 0.5) mm (`stats.exact_line_mm`, `error_mm.exact_lines`). The radial map stays as a superset for culling; a finding against the stock is reported only when the exact lines confirm it (`stats.map_findings_not_confirmed` counts the ones dropped). A confirmed collision that only holds within the margin is reported as a margin.
- `stats.removed_mm3`: volume taken out of the map. Against the existing engines: planar (`stock` command) test-plate programs 3, 4, 6: -6.1 %, -5.4 %, -4.1 % (cells only partly inside the cutter are kept: stock left too large, edge band of about the cell size); rotary (dexel, grid 0.05) `sector`: -29 % at cell 0.75, -12 % at 0.3, -7 % at 0.15, -3.6 % at 0.08; `indexed`: -44 % ... -13.6 % (the 2 undercut moves are in `not_checked`). The sign is always less removed than the engine, the safe side.
