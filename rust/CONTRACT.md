# millroom-core

The Python files named here were removed on 2026-12-23. They are in git under the tag `python-backend`.

A static binary with one calculation per call. The same crates run inside `millroom`, the server. It is the engine for NC review and remaining stock. It has no network access and cannot authorize machining.

One JSON request on stdin, one JSON value on stdout. On failure the exit code is 1 and stdout is `{"error": "message"}`. The caller raises that error. It never falls back silently to another engine.

## review

Request: `{source, cfg, source_path, index}`. `source_path` is null or an absolute path, used only for the file label and sibling M98 programs. `index` is docs/gcodes.json.

Response: the same shape as `scripts.masso_trace.review(source, cfg, source_path)`, so the web client and callers keep working. Python is a cross-check, not the target. Rust should be faster and more exact. Every difference from Python must be listed in `rust/DIFFERENCES.md` with the reason, its evidence (docs/gcodes.json, a cited MASSO source or geometry) and a test. A difference may add or sharpen a finding. It may remove one only when the finding is demonstrably false. Unexplained differences are bugs.

## stock

Request: `{job, moves, rotary}`. `moves` is `report["moves"]`.

Response: `{kernel: "millroom-rust", method, planar, mesh: {positions, indices}, initialVolume, remainingVolume, removedVolume, cutters, resolution, limitations}`. Units are mm and mm³. `planar` is true only when the result is computed from exact sweep outlines. `resolution` is the grid size in mm, or null when planar. The mesh is closed with outward winding. The response also has `meshVolume` and `segments`. Optional request keys: `gridMm` asks the grid engines for a cell size, `planarTolerance` sets the chord error of the volume outline.

## rotary

Request: `{job, moves}`. Response: an animation in the format the viewer already plays. The surface should be at least as accurate as `scripts/rotary_mesh.py`: `{positions, indices, frames: [{t, ids, yz}], dx, degrees, volume, initialVolume, limitations}`. Removed volume is `initialVolume - volume`, with little-endian base64 buffers.

## clearance

`millroom-core clearance` checks a reviewed program's moves against the stock, existing parts and clamps. It is a calculation on stated geometry with a stated error; it never authorizes machining and its output has `authorizes_machining: false`. Source: `rust/crates/clearance`, notes and measured error in `research/clearance/README.md`. Python bridge: `scripts/clearance_check.py` (`check`, `call`), job-hook step: `scripts/clearance_hook.py`.

Request: `{op: "check" | "safe_height" | "route", moves, tools, stock, protected, margin_mm, ...}`.
- `moves`: `{line, rapid, tool, x, y, z, a, via}` in program order, from the mill-review report (`via` holds arc points).
- `tools`: per tool `{number, tip, diameter, flute, shank, stickout, collet_nut {diameter, length}, body {diameter, length}}`. The tool assembly is revolved from parts: flute (cutting), shank, collet_nut, body.
- `stock`: `{kind: "box" | "mesh" | "tube", ...}`. Meshes must be closed with outward winding; open meshes are refused. `protected`: boxes, meshes or tubes that must not be touched by any part.
- `margin_mm` (policy, default stated in the reply), optional `cell_mm`, `rapid_models`, `rapid_feed`, `max_findings`.

Response: `verdict` is one of `FINDINGS`, `CONTACT NOT EXCLUDED`, `WITHIN MARGIN`, `NO FINDINGS (stated geometry, stated error)`, with `(INCOMPLETE)` when `not_checked` is not empty. `findings` carry `line`, `part`, `target`, `kind` (`collision`, `contact_not_excluded`, `within_margin`), `move`, `path_model`, `gap_lower_bound_mm`. Also `error_mm`, `closest`, `grid`, `timing_ms`. Rules: feed moves may cut with the flute but no other part may touch stock; rapids check every part against stock; every part is checked against `protected` always.

A core without this command answers with its usage text; `rust_core.call` raises `ValueError` and the hook reports "Clearance check did not run".

### Job hook

`scripts/job_hook.py` adds `result["clearance"]` and, for findings, `L<line> Clearance ...` errors in `mill_review.errors` (status BLOCKED). The key set and `missing` of old results are unchanged. Required job fields for the check: `stock`, `fixtures` (may be empty), `tool.diameter/flute/stickout/shank`. The collet nut diameter, the start and diameter of the router body come from `web/setup-geometry.json` through `workshop.setup_geometry(job)` (one source of the setup dimensions, also `plate_height_mm`); `tool.collet_nut` and `tool.body` override them; the body is taken as unbounded upward (400 mm). The plate, Z reach, nut and body against stock and fixture boxes are `workshop.analyze` findings and are not repeated: a clearance finding is dropped (counted in `clearance.duplicates_dropped`) when the same line already has an error naming the same stock or fixture. The dust boot is handled by the operator by hand and is not checked. When anything is missing `clearance.ran` is false and `clearance.missing` lists it. No finding, no run or an incomplete run never lifts BLOCKED or MANUAL REVIEW.

## Selecting the engine

Rust is the only engine. `millroom serve` refuses to start with another `MILLROOM_ENGINE`. `MILLROOM_CORE` overrides the binary path. There is no silent fallback: a missing or failing binary is an error, and so is a missing FreeCAD under `MILLROOM_ENGINE=python`.

Build from the project root: `cargo build --release --target x86_64-unknown-linux-musl --manifest-path rust/Cargo.toml`. The binary is `rust/target/x86_64-unknown-linux-musl/release/millroom-core`.

the server has no FreeCAD. It computes review and remaining stock with this binary. `scripts/deploy_millroom.sh` accepts the binary path above and installs it executable at the same path under /opt/millroom; ship it with `scripts/rust_core.py`, `scripts/cad_stock.py` and `scripts/masso_trace.py`.

Review and simulation cannot authorize machining.

## Why Rust is the default

`rust/bench.py` compared both engines on the same inputs, end to end through the bridge, and saved the runs under `out/rust-bench/` (folders tagged `final`, normal and `--cores 2`). All five areas (review, planar, heightfield, rotary, replay) came out RUST READY. Both runs are marked preliminary because other work loaded the machine. Examples from the normal run, median of 5 runs, Python then Rust: review of Lightsaber 4.35 s then 2.25 s; the 30 MB cycloid review 20.5 s then 3.5 s; remaining-stock replay of egg 43 s then 1.7 s, of Lightsaber 39 s then 4.2 s, of cricket 437 s then 1.3 s. Review differences from Python are listed in `rust/DIFFERENCES.md`. Re-run `python3 rust/bench.py` after any change to the core.
