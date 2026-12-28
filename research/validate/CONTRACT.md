# Validation: one backend check, one correction loop

The Python files named here were removed on 2026-12-23. They are in git under the tag `python-backend`.

Purpose: Claude makes or receives a 3D model, Millroom makes the NC program, checks it for collisions and
errors, corrects it and checks again until nothing is left or the user has to decide. The same check runs
for a 12-line pocket and a 500,000-line skull, in the backend, and the app shows its result. The browser
does not have its own opinion about collisions.

A clean result means no known collision in the stated geometry. It never lifts BLOCKED or MANUAL REVIEW and
never authorizes machining.

## 1. `millroom-core validate`

Request (JSON on stdin):

    {"nc": "<exact program text>",            // or "nc_path"
     "job": {...},                            // stock, fixtures, tool or tools, breakthrough_allowance_mm, plate_height_mm
     "rotary": null | {"unit": {...}},        // unit bodies from research/rotary/dimensions.json
     "geometry": {...},                       // web/setup-geometry.json
     "limits": {"feed": {...}, "travel": {...}},   // controller settings, optional
     "options": {"margin_mm": 1.0, "cell_mm": null, "max_groups": 200, "threads": 0, "time_limit_s": null}}

The program is traced once by the review crate. The check walks the moves in order and removes material as it
goes, so every test is against the stock as it is at that moment:

| Moving part | Against remaining stock | Against fixtures, chuck, jaws, tailstock, protected parts | Against table |
|---|---|---|---|
| Flutes, feed move | allowed; depth of cut recorded | finding | allowed inside the stock footprint down to the stated allowance |
| Flutes, rapid move | finding, except straight back out of the cut | finding | finding |
| Shank, collet nut, router body, clamp | finding | finding | finding |
| Z plate (fixed height, follows X and Y) | finding | finding | not applicable |

Also: Z travel at the stated stickout, X/Y/Z/A limits when given (missing G54 is reported, not guessed), plunge
deeper than the tool allows in uncut material, engagement deeper than the flute, feed above an axis limit,
spindle off during a cut, tool number without a definition, A beyond one turn.

Response:

    {"result": "CLEAN" | "FINDINGS" | "INCOMPLETE",
     "groups": [{"id", "kind", "part", "target", "severity": "collision" | "margin" | "limit" | "process",
                 "count", "lines": [[from, to], ...], "tool",
                 "worst": {"line", "nc", "point": [x, y, z, a], "depth_mm"},
                 "first": {"line", "nc", "point"},
                 "fix": {"action", "value", "unit", "needs_user": bool, "text"}}],
     "checked": [...], "not_checked": [{"what", "why"}],
     "error_mm": {...}, "stats": {"moves", "seconds", "peak_mb", "cell_mm"},
     "authorizes_machining": false}

`count` and `lines` cover the whole program: nothing is sampled or cut off silently. INCOMPLETE is returned
whenever anything in the table was not checked for every move. Unknown sizes are never guessed: estimated
bodies are named as estimated in `part` or `target`.

`fix.action` is one of `raise_clearance`, `retract_before_rapid`, `reduce_stepdown`, `ramp_entry`,
`avoid_region`, `increase_stickout`, `longer_tool`, `move_fixture`, `raise_plate`, `reduce_feed`,
`ask_breakthrough`, `define_tool`, `none`. `needs_user` is true for anything that changes a stated dimension,
stock, fixture, tool or the machine.

Targets: 500,000 moves in at most 60 s on 12 threads and 5 minutes on the server (2 cores, 2 GB, peak under
1.2 GB). Small jobs under 1 s. Progress lines on stderr: `progress <done> <total> <phase>`.

## 2. Service (`scripts/validate_service.py`)

`run(nc, job, on_progress=None) -> response` calls the core. `start(nc, job) -> id`, `status(id)`, `cancel(id)`
run long programs in the background, one at a time, with progress. Results are cached by SHA-256 of program,
job, geometry and core version. Routes, wired in `scripts/workshop.py`: `POST /api/validate`,
`GET /api/validate/<id>`. The app starts it when a program loads and shows the groups with a link to each line
and a marker in the 3D view.

## 3. Loop (`scripts/model_loop.py`)

`plan` (part, stock, tools, set-ups) -> `carve` -> post -> review -> `validate` -> part check against the design
-> correct -> repeat.

- Corrections go back as carve options or avoid regions, never as edits of posted text.
- Each round is saved: options, program digest, findings, deviation, estimated time, what changed and why.
- A change is kept only when findings go down and the deviation stays inside the tolerance. The best round wins.
- It stops at zero findings, after 8 rounds, when a round changes nothing, or when only `needs_user` fixes are left.
- It never changes the user's dimensions, tolerance, stock, fixtures or tools. It asks, with concrete choices.

Final answer: `VALIDATED IN MODEL` (zero findings, nothing unchecked, deviation inside tolerance),
`NEEDS DECISION` or `NOT SOLVED`, with the reason.

## 4. Acceptance

1. Skull, helix, turbine and the train tracks go from STL to a final answer without manual steps.
2. Planted faults (at least 200, every kind in the table, start, middle and last line) are all found on the
   right line. Clean programs give no finding.
3. The owner's earlier programs run through without false alarms that a person can refute by looking.
4. The same program gives the same result in the core, through MCP and in the app.
