# The Millroom backend in Rust

`rust/crates/server` is one static binary, `millroom`, with the HTTP API, the MCP server, the review hooks and the command line. It is the live server since 2026-12-23, see [Switch over](#switch-over). The Python backend it was ported from was removed on 2026-12-23. It is in git under the tag `python-backend`, where the names `scripts/*.py`, `rust/parity` and `rust/bench.py` below can be read.

Nothing here authorizes machining. Reviews end as `BLOCKED` or `MANUAL REVIEW`, as before.

Status words: **ported** = the same answers as Python in the comparison below. **stays Python** = not ported, with the reason. **standalone** = a script that neither the server nor MCP uses.

## Decisions for the user

1. **STEP files need a second program, `millroom-cad`, on the guest** (32 MB, and a prepared kernel of 184 MB). Without it the 3D model tools take STL only and say so. See [CAD kernel](#cad-kernel).
2. **`MILLROOM_ENGINE=python` is not in the Rust server.** That switch sends review to `masso_trace.py` and remaining stock to FreeCAD or SolidCraft. `serve` refuses to start when it is set, so the engine never changes silently. That engine is gone.
3. **Going live** was done on 2026-12-23 with a systemd drop-in beside the old launcher, see [Switch over](#switch-over).

## Run it

Build from the project root. SQLite is C code; `.cargo/config.toml` has the settings that let the system gcc build it for musl.

```bash
cargo build --release --target x86_64-unknown-linux-musl --manifest-path rust/Cargo.toml
```

```bash
rust/target/x86_64-unknown-linux-musl/release/millroom serve --port 8765
```

STEP files are read by a program of its own, which is built and prepared once:

```bash
cd rust/cad && cargo build --release --target x86_64-unknown-linux-musl --config ../../.cargo/config.toml
```

```bash
rust/cad/target/x86_64-unknown-linux-musl/release/millroom-cad prepare
```

`millroom` looks for `millroom-cad` in its own folder, or where `MILLROOM_CAD` says.

`millroom help` lists the commands. The project folder is `--root`, else `MILLROOM_ROOT`, else the folder above the binary that has `machine.json` and `web/`, else the current folder. As in Python, a server on a loopback address never connects to the controller by itself. One on a LAN address does so when a page asks for the controller status.

## HTTP routes

Source: `scripts/workshop.py`. All are ported.

| Route | Method | Rust module |
|---|---|---|
| `/` (the app, from `web/next/`), listed files of `web/`, `/guide.md`, `/sources.json`, `/controller-link.md`, `/guide` | GET | `http.rs` |
| `/next`, `/next/`, `/next/assets/…` (Svelte app in `web/next/`) | GET | `http.rs` |
| `/api/bench/<id>.nc\|mesh\|stl` | GET | `http.rs` |
| `/api/live/stream` (server-sent events) | GET | `http.rs`, `live.rs` |
| `/api/bench`, `/api/profile`, `/api/measured` | GET | `routes.rs` |
| `/api/review`, `/api/path`, `/api/jobs`, `/api/tools` | POST, GET+POST | `routes.rs`, `workshop.rs`, `db.rs` |
| `/api/insight` | POST | `core.rs` |
| `/api/cutters` | GET, POST | `routes.rs`, crate `cutters` |
| `/api/stock` | POST | `stock.rs`, `blank.rs`, `replay_cache.rs` |
| `/api/cad` | GET | `stock.rs` |
| `/api/archive`, `/api/archive/<n>` | GET | `archive.rs` |
| `/api/series`, `/api/series/<n>/<step>` | GET, POST | `series.rs` |
| `/api/series/example`, `/api/series/0/<step>`: the built-in example, never in the list | GET | `series.rs` |
| `/api/export` | POST | `export.rs` |
| `/api/handoff`, `/api/handoff/send` | POST | `handoff.rs` |
| `/api/playbook` | GET, POST | `playbook.rs`, crate `playbook` |
| `/api/evidence` | GET, POST | `evidence.rs` |
| `/api/validate`, `/api/validate/<id>`, `…/cancel` | POST, GET, POST | `validate_service.rs` |
| `/api/live`, `/api/mcp` | GET, POST | `live.rs`, `mcp_feed.rs` |
| `/api/render/latest`, `/api/render/run-…/<case>` | GET | `render.rs` |
| `/api/probe` | POST | crate `inspect` |
| `/api/cameras` | GET, POST | crate `inspect` |
| `/api/controller`, `/connect`, `/disconnect`, `/status`, `/tools`, `/program`, `/program/<name>`, `/upload`, `/files`, `/download`, `/check`, `/screen`, `/machines` | GET, POST | crate `masso` |

Host, origin and path checks are the same as in Python. The size limits are higher, see [Long programs](#long-programs). `/next/` follows the rule in `scripts/workshop.py`: only names like `index.html` and `assets/x.js` with a known type, and never a file outside the folder, also not through a link.

One addition: a new module `web/<name>.mjs` is served without being in the list in `http.rs`, because the front end is still being split into more modules. Python needs every module listed.

## MCP tools

Source: `scripts/mcp.py`, 27 tools. Rust: `mcp.rs`, with the same tool list in `mcp_tools.json`. Start with `millroom mcp`; `--list` and `--call NAME JSON` work as before.

| Tools | Status |
|---|---|
| status, profile, list_tools, read_tool, save_tool, read_doc | ported |
| intake_brief, draft_nc, review_nc, lint_nc, run_job, job_series, preview_live | ported |
| simulate_job, generate_model, submit_model | ported |
| lua_events, lua_check, draft_lua_app | ported (the interpreter `lua5.4` and `luac` are still external programs) |
| controller_connect, controller_status, controller_tools, controller_disconnect | ported |
| controller_upload | new, Rust only |
| controller_check_tools, controller_screen, controller_position, controller_health, controller_tools_plan, controller_tools_write, controller_wait_alert | new, only with MASSO Link 3 (software V6) |
| render_tests | ported (`node scripts/render_check.mjs` is still an external program) |
| screenshot_preview | ported (needs a local Chrome or Chromium, as before) |
| run_model, model_status | ported, with the loop, the planner and the part check |

A new or changed tool is written in `rust/crates/server/src/mcp_tools.json`.

## Commands and hooks

| Python | Rust | Status |
|---|---|---|
| `python3 -m scripts.workshop serve\|review` | `millroom serve\|review` | ported |
| `scripts/mill.py draft\|review` | `millroom mill draft\|review` | ported |
| `scripts/job_hook.py` | `millroom job-hook` | ported |
| `scripts/agent_review_hook.py` | `millroom agent-hook` | ported |
| `scripts/mcp.py` | `millroom mcp` | ported |
| `scripts/playbook.py` | `millroom playbook` | ported |
| `scripts/lua_check.py` | `millroom lua-check` | ported |
| `scripts/evidence.py` | `millroom evidence` | ported |
| `scripts/render_loop.py` | `millroom render-tests` | ported |
| `scripts/model_plan.py` | `millroom model_plan` | ported, `--help` lists the options |
| `scripts/model_loop.py run\|resume\|coarse\|stop` | `millroom model_loop …` | ported |
| `scripts/cad_stock.py detect` | `millroom cad detect` | ported |
| `scripts/cad_stock.py simulate` | `POST /api/stock` or MCP `simulate_job` | no own command |
| `scripts/masso_link.py HOST --monitor` | the controller routes | no own command |
| `scripts/clearance_check.py`, `scripts/validate.py` | `millroom clearance`, `millroom validate` take the core's JSON request | the Python command lines stay |
| `millroom-core …` | same commands in `millroom` (`review` as `millroom core review`) | ported; `millroom-core` is still built for Python |

Claude, Codex and Cursor start `scripts/millroom mcp` and `scripts/millroom agent-hook`. `scripts/millroom` is a small shell file that runs the program built in this folder, or in the main checkout for a worktree without a build. The skills name the same commands.

## Python modules

| Module | Rust |
|---|---|
| workshop, mill, sheet, masso_trace | crates `server`, `draft`, `review` |
| intake | crate `intake` |
| playbook | crate `playbook` |
| probe, cameras | crate `inspect` |
| masso_link, controller | crate `masso` |
| archive, cad_stock, replay_cache, series, export, handoff, evidence, live, mcp_feed, job_hook, validate_loop, validate_service, lua_check, lua_job, render_loop, harness, model_jobs, mcp, mcp_shot, agent_review_hook | crate `server` |
| rust_core | gone: the calculation crates run in-process. Collision validation is still a process of its own, at low priority, so that it can be stopped |
| clearance_hook, clearance_check | crate `clearance` through `job_hook.rs`. Not ported: the slower check for a core without `validate`; this binary always has it |
| rotary_mesh and the FreeCAD and SolidCraft paths of cad_stock | gone, the Rust crates replace them |
| model_loop, model_plan, part_check | `model_loop.rs`, and crate `model` |
| carve_job | the parts that the loop uses: `carve_job.rs`, `carve_mesh.rs`, `carve_post.rs` |

The workshop's own jobs are `scripts/millroom make NAME --out FOLDER`: `test_plate`, `track_fit --thickness MM`, `beyblade`, `diplomat_job`, `diplomat_slit`, `diplomat_split` and `diplomat_plan` (crates `job-plates`, `job-tops` and `job-diplomat`). Their files are the same to the byte as those of the Python scripts; the tests hold the digests. The folder must not have the files already, and the programs still go through `job-hook`.

The studies of 2026-12-21 to 23 (chess set, bench parts, model parts and the first track set) were removed with their scripts on 2026-12-24. They are under the tag `python-backend`, and their results are kept. `node scripts/rotary_model.mjs` makes the model of the rotary unit.

## CAD kernel

Only STEP files need a CAD kernel: `millroom-cad` turns them into triangles, and everything after that is in `millroom`. It is Open CASCADE, the kernel that Python uses, as WebAssembly (`occt-wasm` 8.7.0), so the program is static and needs no FreeCAD, C++ or CMake. Source: `rust/cad`, a workspace of its own so that the backend does not pay for its build.

- `prepare` turns the kernel into machine code for this processor: some 20 s and 1.5 GB of memory, once. The result is `millroom-cad.kernel` (184 MB) next to the program, or `MILLROOM_CAD_KERNEL`. A file from another version or processor is refused and made again. The folder must be writable for the first run. A part then takes 10 to 120 ms.
- 29 STEP files (19 from this project; fillets, sphere, torus, cone, crossing holes, loft, spline, inches) were read by both kernels: the same surfaces within 0.01 mm. Files that are not STEP are refused by both.
- The triangles come in another order than in Python, so the planner's random sample points differ for a STEP file. In 8 files all decisions were the same; estimates of unreachable area moved, at most from 0.24 to 0.26 % on a small part.
- Pure Rust readers were tried and lose shapes: `truck` and `foxtrot` read 22 of the 29.
- The version is pinned: the crate is young, has one main author and changes often. The kernel is LGPL 2.1 with the OCCT exception.

## Data and other programs

- `out/workshop.sqlite`: the same tables `items` and `evidence`. Each side can read what the other wrote. SQLite is compiled into the binary.
- `out/series`, `out/export`, `out/handoff`, `out/controller`, `out/hook`, `out/mcp`, `out/render`, `out/loop`: the same files.
- `out/replay-cache` and `out/validate`: the keys contain the program that calculated the entry, so each backend makes its own entries. Results are calculated again once after a switch or a rollback. Nothing has to be deleted.
- Read: `private/masso-20261220` (archive), `machine.json`, `docs/`, `research/`, `examples/`, `lua/`, `web/setup-geometry.json`.
- Environment: `MILLROOM_URL`, `MILLROOM_VALIDATE_DIR`, `MILLROOM_VALIDATE_LIMIT_S`, `MILLROOM_VALIDATE_WAIT_S`, `MILLROOM_LOOP_DIR`, `MILLROOM_CORE` (only for collision validation) as before. New: `MILLROOM_ROOT`, `MILLROOM_CAD`, `MILLROOM_CAD_KERNEL`. For MASSO Link 3: `MILLROOM_CONTROLLER`, `MILLROOM_LINK3_API`, `MILLROOM_LINK3_MACHINE`, `MILLROOM_LINK3_PROGRAM`, `MILLROOM_LINK3_RELEASE` (research/masso/v6-support.md).

## Long programs

A program may have 1,000,000 lines or 40 million characters (Python: 200,000 and 8 million), and a request 64 MB (Python: 24 MB).

Measured with the static binary on a laptop with 6 cores. "Before" is the Rust core that Python uses today. The findings are the same, and the stock is the same to the byte.

| Collision check | Lines | Before | Now |
|---|---|---|---|
| mould, three axes | 515,045 | 160 s | 13 s |
| king, rotary | 62,303 | 354 s | 2 s |
| Lightsaber, rotary, 4 million positions | 129,441 | 400 s | 18 s |
| made-up helix, rotary, 12 million positions | 235,418 | 1,056 s | 46 s |
| a helix with many collisions | 60,002 | 572 s | 48 s |

| Mould, 515,045 lines | Before | Now |
|---|---|---|
| Remaining stock, calculation only | 31 s | 6 s |
| Page: review, stock and collision check, one after the other | over 4 min | 38 s |
| MCP `review_nc` | 105 s | 26 s |
| MCP `run_job`, with the collision check already saved | 92 s | 13 s |

Larger ones, in the core alone: coldplate (950,672 lines) 26 s and impeller (893,099 lines) 29 s for all three calculations.

- **Collision check, three axes:** the height map is cut in blocks of 4 x 4 cells, with a pyramid of the highest points.
- **Collision check, rotary:** the time follows the number of tool positions, not of lines. The program is split at moves into parts that are checked at the same time, on up to 8 threads, and merged in program order. The exact stock is followed only on the lines where a part asks for it. A line that is asked for and was not followed stops the program, so it cannot give a false clear.
- **Remaining stock:** a cell that is under a flat cutter during a whole sloped move takes one height in place of 64, and heights under shaped cutters are calculated for a row of cells at once.
- **Memory allocation:** the allocator of the static build (musl) makes threads wait for each other, so work that runs on several threads must not allocate for every position. Measure with the static binary: the ordinary build hides this.
- **Server:** the mesh goes to the page as text instead of through values, the moves are not copied, and the two readings of a review run at the same time.
- The heaviest rotary programs can still pass a minute: 46 s for 12 million positions means some 100 s for a helix like that with 500,000 lines.
- A review of 515,045 lines writes 370 MB to `out/hook` or `out/mcp`, the same files as Python. Nothing removes them.

Tests that hold the results in place: `validate/tests/long.rs` (answers of the old program, on 1, 3 and all threads) and `heightfield/src/point.rs` (the formula for one point against the rows, bit for bit).

## Evidence

Checked 2026-12-23 with the static binary against the Python backend, which used the review core from before this work:

| Comparison (`rust/parity/run.py`) | Steps | Different |
|---|---|---|
| `http`: every route, with bad input, wrong hosts and origins, and a fake controller and cameras | 509 | 0 |
| `http --data`: the same with copies of the private archive, benches and saved jobs | 611 | 0 |
| `mcp`: 27 tools and the protocol | 107 | 0 |
| `cli`: commands and hooks | 25 | 0 |
| `validate`: collision validation, also cancelled | 24 | 0 |
| `tools`: render tests, screenshot, model start and status | 12 | 0 |
| `pages`: all files of both front ends, and their pages opened in Chromium | 85 | 0 |
| `rust/parity/model_loop.py`: the 3D model loop, file by file, also stopped and resumed by the other backend | 50 | 0 |

- A step counts as the same when only clock times, durations, folder names, random ids, the size of a screenshot or the wording of a JSON syntax error differ. `run.py` has the list.
- The Svelte app in `pages` was built from the front-end session's branch of that day. Later versions have not been run.
- `cargo test --workspace`: 232 passed, 9 timing tests skipped. Run it without `--target`: for musl, `flat_output_is_frozen` and `golden_digests` fail, because their fingerprints were recorded with the sine and cosine of glibc. Clippy has no warnings.
- The Python suite: 805 tests, of which three errors (no `lua5.4` on this computer) and one failure (no private files in this checkout). Those four pass when Lua 5.5 stands in for 5.4 and the private files are there.
- `lua5.4` itself was not available here, so the Lua tools were compared with Lua 5.5.
- `run_model` was run from start to end over MCP on a STEP part: plan, loop, answer with a question in 9 s.
- The planner gave the same plans as Python for 59 runs on real STL files. For STEP files see [CAD kernel](#cad-kernel).
- Remaining stock, old against new code: 164 real programs with cutting moves, each with one flat cutter and with five cutters of four shapes. All the same to the byte.
- Collision check, old against new code: 10 long programs, the same findings.
- A stock answer of 12 MB takes 0.25 s, against 0.35 s in Python.

The comparison was last run on 2026-12-23 with no differences. Its recorded answers are now tests of their own: `tests/golden` and `tests/test_answers.py` (record again with `MILLROOM_RECORD=1` after a deliberate change), and `rust/crates/server/tests/replay.rs`.

Not tested: the real controller, real cameras, and the guest itself.

## Known differences

Deliberate messages, status codes, fields and files are the same. These differ:

- **Longer programs are accepted**, see [Long programs](#long-programs).
- **Programs with several cutters.** Python at first judged and drew the whole program with `job.tool`. Now the review, the remaining stock (`/api/stock` and MCP `simulate_job`) and the collision check use the cutter that T and M6 have fitted at each move, and the report has `tool` on each move and every change in `cutters`. `job.tools` is an object by number or a list with `number`.
  - A number without sizes is a finding in the review. Its moves have `no_sizes` with that number, and `tool` is then the cutter used in its place. `/api/stock` names it in `missing` (`tools.2`) and in `limitations`.
  - `job.tool` is the first cutter only when `job.tools` does not have it under another number. In a program that changes cutter it so never stands in for a number without sizes, also not in the collision check.
  - Programs with one cutter have the same answers as before. In `tests/golden` only the steps with an unknown cutter, and the texts of `tools/list`, were recorded again for this.
- **MCP answers without the program twice.** For a program over 24,000 characters Python leaves out `source` but repeats it in `job.source`. Rust leaves out both; `source_file` has the exact bytes.
- **Repair of a 3D model.** Python uses `networkx` to turn faces the right way, and skips that silently because the package is not in the project environment. Rust does it. A model with mixed faces can therefore get another plan (one test part: 41,898 mm³ and ready, against 13,477 mm³ with questions).
- **3D model loop.** No FreeCAD is used and `post.log` is not written. A model with `-0.0` in its STL can get another cache key.
- **Wording of accidental errors.** Python type errors and JSON syntax errors have other texts. They are still status 400 with `error`.
- **Dropped connections.** Where an unexpected Python exception closes the connection without an answer, Rust answers 400, or 500 for a defect.
- **JSON.** `NaN`, `Infinity` and lone surrogates are refused in a request, nesting stops at 128 levels, and whole numbers beyond 64 bits become floats. The order of keys and `1` against `1.0` may differ in answers.
- **MCP.** A message that is a list ends the Python server; Rust answers `Invalid request`. Arguments that are not an object are an error for every tool.
- **Addresses.** `MILLROOM_URL` must be `http://`, and proxy variables are not used. A camera that redirects to https is reported as an error.
- **Names on the local network.** A static binary does not know mDNS. For a `.local` name it asks the system's `getent`. Check `homeassistant.local` on the guest.
- **Time limit.** A calculation over 300 s is reported as timed out, but its thread runs to its end. Python killed the process.
- **Controller.** Automatic connection keeps the link locked from its first question to the end, so that a disconnect cannot fall in between.
- `rust/DIFFERENCES.md` lists where the review core differs from `masso_trace.py`. Both backends use that core, so it does not change with a switch. One more was found here: `py_float_repr` of the core rounds an exact tie in the 17th digit the other way than Python. It takes numbers far beyond any travel to see it, so the core is left as it is. The API uses `millroom_py::repr_float`, which agreed with Python for 2 million values.

## Found in Python

These bugs came along from the Python backend. Mended on 2026-12-29:

- MCP `run_model` with only `model_path` answered `NEEDS INPUT`. Now it plans the model (STL or STEP), starts the loop with the first set-up, or `setup`, and says what it assumed. A plan with blocking questions is not started: they come back, and go in `answers`.
- After a loop ended, `state.json` kept the state of its start, and a resume with all rounds used lost the open questions.
- A brief with `@` and a lowercase letter, such as an e-mail address, made `intake` fail. The words in an address are left out too: `me@example.com` asked for example values.
- A camera address whose password contains `@` was not fully hidden in the answer of `/api/cameras`.
- The planner took the reach from a private file, which is not on the server, or 1250 x 816 mm. Now it uses `docs/axis-limits.json` or what the user stated, like the checks.

Kept: a planar part more than 65.5 mm from zero wraps in the loop's `mesh.gz` picture. The planner allows no flat part that high.

## Switch over

**Done on 2026-12-23**, also step 8: the agents use `scripts/millroom`. On the guest `/etc/systemd/system/millroom.service.d/rust.conf` starts `/opt/millroom/start-rust.sh`, which has the arguments of `start-lan.sh`; that file is untouched. `millroom-cad` and its prepared kernel lie beside `millroom`: after a new `millroom-cad`, copy it there from `rust/cad/target/…` and run `prepare` as the user `millroom`. The state from before is in `/var/backups/millroom-before-rust`. The guest has 4 GB; a review of 500,008 lines took 16 s and 2.7 GB there.

The live service is the server (`millroom`), application in `/opt/millroom`, started by the systemd service `millroom`.

**What the guest needs.** Linux x86-64 and 240 MB of disk for the three programs and the prepared kernel, twice that while they are replaced. No Python (the deploy script itself uses `python3` there), numpy, FreeCAD or SolidCraft for the service and the 3D model loop. Programs that it calls when they are there: `getent`, `luac` and `lua5.4` (Lua check), `node` (render tests), Chromium (screenshots).

| Memory of the server | |
|---|---|
| Idle | 5 MB |
| Highest, review of 515,045 lines from the page | 2.9 GB |
| Highest, `review_nc` and `run_job` of the same over MCP | 3.1 GB |
| Afterwards | 38 MB |
| `run_model`, a small STEP part with three axes, with its collision check | 371 MB |
| Model loop on the comparison cases, rotary | 28 to 93 MB (Python 180 to 290 MB) |
| Model loop, a large relief | 1.3 GB (Python 4.3 GB) |
| `millroom-cad prepare`, once | 1.5 GB |

Programs of half a million lines so need a guest with 4 GB. With less, Linux may stop the service in the middle of a review. Ordinary programs need far less.

Done on 2026-12-23. Since 2026-12-29 the server is a container instead (docs/workshop.md, The workshop server), so the steps below are history.

1. Allow these programs in `scripts/deploy_millroom.sh`, with mode 0755 as for `millroom-core`. The front-end session owns that file now.
   - `rust/target/x86_64-unknown-linux-musl/release/millroom`
   - `rust/cad/target/x86_64-unknown-linux-musl/release/millroom-cad`, to be placed beside `millroom`, or anywhere with `MILLROOM_CAD` in the drop-in of step 6

   The files of `web/next/` are allowed already. Build them with `npm --prefix frontend run build` and deploy them too. Without them `/` only says how to build the app.
2. Read the launcher on the guest and keep a copy: `systemctl cat millroom`. Note its arguments (`--port`, `--bind`, `--allow-host`), user and environment. They have not been read from here. Check the memory and disk too: `free -m`, `df -h /opt`.
3. Make sure that no upload is running and that no job is waiting in the app, and make a copy of `out/workshop.sqlite`.
4. Deploy the programs, and `millroom-core` with them, by the script. It restarts the service, which is still the Python one. Then prepare the CAD kernel on the guest, as the user `millroom`, who owns that folder: `millroom-cad prepare`. It depends on the processor, so do not copy it from another computer.
5. Try it on the guest beside the live service, on loopback, where it does not connect to the controller. Use a copy of the data, not the live folder: `millroom --root COPY serve --port 8766`. Check `/api/cad`, a review, a saved job, `/` and `/next/`, and `millroom --root COPY model_plan` on a STEP file.
6. Add a systemd drop-in that replaces only `ExecStart` with `/opt/millroom/rust/target/x86_64-unknown-linux-musl/release/millroom serve` and the arguments from step 2. Then `systemctl daemon-reload` and `systemctl restart millroom`. Never run both on the LAN address: each would connect to the controller.
7. Check the page on the LAN, the controller status, the cameras and an MCP call.
8. When that holds, change `.mcp.json`, `.codex/`, `.cursor/` and `.claude/settings.json` to `millroom mcp` and `millroom agent-hook`.

**Roll back:** remove the drop-in, `systemctl daemon-reload`, `systemctl restart millroom`. The Python files are still there and read the same database and files. In the agent settings, put the Python commands back.

Removing the Python backend is a later decision. The standalone generators still need it.
