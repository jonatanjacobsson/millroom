# Millroom · local operation

Start with `scripts/millroom serve` from the project root and open http://127.0.0.1:8765. The service listens only on loopback. On another trusted computer with existing SSH access, run `ssh -N -L 8765:127.0.0.1:8765 me@WORKSHOP_HOST` using the actual host, then open the same local address. No SSH account or network access was configured. Do not expose this unauthenticated service directly to the LAN or internet. The workshop guest is reachable at https://millroom.example.com through a reverse proxy, which asks for a login first. The server accepts that name, and only its https origin, because `MILLROOM_PUBLIC_HOST` names it in `/etc/systemd/system/millroom.service.d/public.conf` on the guest. Users on the host can read and add records.

On program load, F2 Checks shows file insight: extents, tools, feeds and unsupported codes. Inch programs keep native F words and also show converted mm/min. Unknown rapids stay unknown. F2 Camera opens an inspection pane labeled as not machine control. Add a go2rtc or Home Assistant streaming URL, or discover local streams. Millroom itself stays on loopback. F6 can import documented XYZ probe-point text into the 3D view.

The tool library saves versions. Select a tool, edit dimensions and save a new entry. Give it a distinct tool number and revision. Saving a job preserves a snapshot of the tool and the review in out/workshop.sqlite. Reopening recalculates against the current profile. The demo is synthetic. Material is recorded as text and has no automatic cutting data. F7 opens with eight tasks (cut a job, change the cutter, set zero and so on) and a second group of eight for the rotary axis: measuring, fitting, wiring the DM542T card, MASSO settings, first test, finding the centre, cutting and faults (web/rotarysteps.mjs, web/rotaryart.mjs, sources in research/rotary/install.md). A third group of three leads through the change to MASSO V6: prepare, install and go back to v5 (values for this machine in docs/firmware-v6.md). Each shows one step at a time with a drawing, what to do, how to see that it is right and what to do if it is not, in Swedish or English. The steps are in web/steps.mjs and the drawings in web/stepart.mjs. Ticks are dropped after 12 hours, except the one-time checks. The complete checklists from research/onefinity/guide.md stay folded below, with citations resolved from sources.json. F8 is the job-specific playbook generated from the reviewed job, mill-review, machine.json, the selected tool, stock, fixtures and the matching F7 checks. Each F7 and F8 check has a recorded-value field. Empty fields stay Missing. Typed values stay in this browser and are saved through `/api/evidence`. Those notes do not update machine.json, clear BLOCKED, or authorize machining. Missing values stay missing. The playbook cannot authorize machining, Cycle Start, or USB load. The controller identity card can record observed serial, firmware, software level and Lua entitlement in this browser. Those notes do not update machine.json or clear a machine blocker. Model-specific claims stay provisional until the installed hardware and firmware match. F5 is the MCP page: client config, sessions that are connected right now, the current job with its review status, recent tool calls, and the part form for drafting by hand. Agents draft rectangle, pocket, circle, profile, multi-operation and nested sheet jobs, review them, write Lua text and open the 3D preview. Nested sheet drafts cover outer contours, simple rounded profiles, holding tabs and predrill holes. Remaining stock after the full program is a FreeCAD or SolidCraft solid. Millroom only visualizes the returned mesh. A brief is not a posted job. Missing real-setup data stays explicit.

## New front end

The new front end is a Svelte 5 app in `frontend/`, with plain three.js for the 3D view. It is the start page, `/`, and is also served at `/next/`. The old app at `/old` was removed on 2026-12-28 and is kept under the git tag old-app. Old page names in these documents and in the playbook: F1 machine profile (Make a simple part, More settings), F2 Look and Check, F4 More, Your cutters, F5 More, Make a part with Claude, and Make a simple part, F6 Open, Send and Follow, F7 Help, F8 More, Checklist for this program. The links `/#f1` to `/#f8` still work. The toolpath, collision, stock, look and viewer code is in the modules of `web/`.

## One file, and whose machine it is

`release/bundle.sh PUBLIC_COPY VERSION OUT` builds Millroom as one program for Windows, macOS (Intel and Apple) and Linux, from a public copy only. The app's files are packed into it (`millroom pack`, feature `bundle`). Without arguments it lays them out in the user's data folder, serves this computer only from port 8765 to 8774 and shows the app in a window of its own. Starting it again brings that window to the front, and closing the window ends it. The window (`rust/window`, tao and wry) uses the web view the system has: WebView2, WebKit or WebKitGTK 4.1. On macOS it is part of the program, in `Millroom.app`. On Windows and Linux it is a small program in the data folder's `bin/`, since the web view may be missing there: then the user's browser shows the app, and the program ends five minutes after the last page is closed. `cargo build` leaves `rust/window` out unless it is named. `serve`, `mcp` and the other commands work in the same file. An update replaces the app's files and never touches `out/` or `my-machine.json`. MILLROOM_HOME names another folder. The programs are not signed.

The data folder also has `bin/millroom`, a copy of the program that the AI programs start: the download can be moved, and macOS runs it from a hidden place. `out/open-at` holds the address of the page since the last start, so the MCP server finds it whatever port it got. A downloaded copy knows no controller address before the first successful connection (`out/controller-at`), and never looks for one by itself until then.

`release/docker/` makes the container for x86-64 and arm64 from the same program, without the window. `MILLROOM_MCP_COMMAND` in the image is the command that reaches the MCP server from outside. `scripts/try_app.py` starts a downloaded app, or takes a running container, makes a part over MCP and sees it on the page.

The start guide (More, Your machine) asks for machine, working area, what the machine stands on, router, height of the Z plate, Z travel and controller, and writes `my-machine.json` (`/api/machine`, `rust/crates/model/src/machine.rs`). It takes the place of `machine.json`, `web/setup-geometry.json` and the axis limits in the checks. What the user did not state is left out and named in the answer: an installed copy never uses this workshop's plate height, Z travel or feeds. `plate_height_mm` (1 to 299) and `z_travel_mm` (10 to 1000) may be left out like the rest. How wide and deep the plate is, is not asked, so the review names everything as high as the plate (`Z plate may reach ...`), wherever it stands. The Z travel is compared with the whole span of the program in the collision check (`z_span`). Whether the cutter reaches the work needs the height of the collet nut with Z at its top, which the measuring steps ask for. `frame` is `qcw`, `other` or not stated. Without `qcw` the 3D view shows a plain table instead of the QCW frame and its stand. `job.frame` and screws are checked against `web/table-frame.json` only for a Journeyman on that frame, the one size that has been measured; otherwise the review says that they are not. The workshop's own checkout and server have neither `my-machine.json` nor `installed.json`, and work as before.

The measuring steps (`web/measures.mjs`, pictures in `web/measureart.mjs`, page `Measure.svelte`) ask for the fields of the machine profile that the start guide leaves empty. `/api/measures` keeps them in `out/measures.json`, which stays when the program is updated (`rust/crates/model/src/measures.rs`). `machine` holds until it is changed: the ends of X, Y and Z in the machine's own numbers, `max_feed_mm_min`, `max_plunge_mm_min`, `max_a_feed_deg_min`, `rpm_range` and the height of the nut. `max_a_feed_deg_min` is how fast A may turn while cutting and may be left out: A then counts like X and Y. With it a move that turns A is split as the controller does it, F along X, Y, Z and A together with a degree as a millimetre, and each part is held against its own limit. Four-axis programs that Millroom makes stay below it too. `program` is tied to the SHA-256 of one program and holds for 12 hours: the cutter that is fitted, the zero in the machine's own numbers, `clearance_z_mm` and `lowest_tip_z_mm`. From the ends and the zero come `g54_tool_center_bounds_mm` and the work offset for the collision check (not for a program that turns A). The working area in the start guide is never used for that, since it is the size in the name of the machine. The measures only fill what `machine.json` or `my-machine.json` leaves null. In this folder the ends and the height of the nut are known, so those steps are not shown. With every field known and no finding a program becomes MANUAL REVIEW, never more.

- `npm --prefix frontend ci` installs the build tools. `npm --prefix frontend run build` writes `web/next/`, which is not in git. `npm --prefix frontend run check` checks the components.
- `npm --prefix frontend run dev` gives a live page that passes API calls to `MILLROOM_URL`, by default http://127.0.0.1:8791.
- `web/machine.mjs` draws and plays and never looks up page elements. It reports through `web/viewhost.mjs`. `web/machinedom.mjs` ties it to the old page and `frontend/src/lib/viewer.svelte.js` to the new one.
- The new app goes step by step: Open, Look, Check, Get ready, Send, Follow (`frontend/src/lib/steps.svelte.js`). Open has programs, saved parts, series and read-only replays, and leads to the form for a simple part or the board of an existing file. Look shows the finished part. Check puts the review and the collision check in plain words (`frontend/src/lib/words.js`), with the G-code and the exact texts folded below. Get ready leads through three tasks in the guide in order, on, cutter and zero, with Next after every step and task, and on to Send (`FLOWS` in `frontend/src/lib/nav.svelte.js`, `#do/ready.zero/<program>`). After Send comes the last look before the cut, and then Follow. The list of all tasks is only under Help. Z zero is set with the touch plate and its magnet on the MASSO probing screen; the plate thickness is asked for and never assumed. When the open program has Z 0 on the table, those steps say so and put the plate there. Send stores the open program on the machine or saves it for a USB stick; the volume-checked XYZ handoff is folded below. Follow (`/#follow`) shows the estimated place in the running program, and its own playback is off meanwhile. Help, the checklist and the agent page are pages of their own (`/#guide`, `#playbook/<program>`, `#agents`). The reasons for the layout are in docs/usability.md.
- The slider under the picture is the place in the cut. It has the whole width and is 48 px high, so it can be pressed or dragged anywhere, also with a finger. The arrow keys and the buttons ‹ and › go one move at a time, Page Up and Page Down a twentieth of the program. A program with several cutters shows under the slider which one is in (`frontend/src/components/Playback.svelte`).
- The wood that is left is shown at every place on the slider. `web/cutting.mjs` cuts a grid of heights in the browser with the rules of the Rust core: fast moves do not cut, and wood deeper than the flute is left. The grid is coarse (0.57 mm on a 250 x 320 board) and only a picture.
- The finished part is cut in the browser too, on a finer grid (0.28 mm on the same board, never below 0.1 mm), by `web/finish.mjs` in a worker of its own. Until it is ready the coarse board is shown. The volumes in the status line come from it, or from the exact solid when a plain flat program has one. For a later step in a series the browser asks `POST /api/stock` with `{earlier: true, job: {stock, series}}` for what the earlier steps cut, also from the other side, and cuts that first; the answer has paths and cutters, no model. The server's model is still fetched for turned work, for a cutter that cuts under the wood (dovetail, T-slot, keyhole) or whose shape is not known, also when an earlier step used one, and when the worker fails. Review, collision check, export and the tools for agents do not use the browser's picture.
- While a program opens, the 3D view shows a router that cuts a board with the shapes of the job's own cutters, a progress bar and about how long is left; the panel lists what is being done (`frontend/src/lib/loading.svelte.js`). The server gives no count during the review, so that part is an estimate from the number of lines and from how long earlier programs took in this browser (`frontend/src/lib/eta.js`). The download is counted. A replay shows a time only from the second time it is opened. The animation (`frontend/src/lib/milling.js`) is only a picture: nothing in it is read from the path. It runs in a worker, since reading and drawing a long program holds up the page.
- A job published over MCP opens by itself, except while the machine is followed, while a part is being described, or when the address named a program: then it waits with an Open button. It never touches the draft. Everything in the old app was in the new one, apart from the hidden XY, XZ, YZ and STEP views.
- Both apps keep the same draft in the browser, so a part started in one continues in the other. An edit in the new app drops the review on screen at once.
- Several cutters: `job.tools` is an object by the number in the program, `{"1": {...}, "2": {...}}` (or a list with `number`), with `job.tool` as the first one, unless `job.tools` has it under another number. M6 fits a cutter, T alone only fetches the next one. The review, the collision check, the remaining stock, the 3D picture and later steps of a series use the cutter that is fitted at each line (`rust/crates/server/src/program_cutters.rs`). A cutter without sizes is a finding, and its cuts are then judged with another one: those moves have its number in `no_sizes`, and the remaining stock names it in `missing`. The report lists every change in `cutters`. That the right cutter is put in, and its length measured, is up to the operator.
- The address names the open program, for example `/#archive/8` or `/#series/88/1`.

## Agent integration

Read [prompts](prompts.md). A local agent can submit [this example contract](../examples/setup.json) through standard input with `scripts/millroom review < examples/setup.json`. Read report.status, errors, missing and limitations even if the command succeeds. Alternatively use HTTP JSON on port 8765.

- GET /api/tools and /api/jobs return saved records newest first. POST /api/tools takes the tool object alone.
- POST /api/insight takes `{source}` and returns commanded extents, tools, feeds, unsupported codes and an unknown rapid rate.
- GET /api/cameras lists reachable Home Assistant and go2rtc hosts. POST /api/cameras with `{scan:true}` searches the local subnet for ports 8123 and 1984. Stream URLs are inspection links only.
- POST /api/probe takes `{text,name}` and imports CSV or `X Y Z` point lists. MASSO G38.6 USB digitize files stay unsupported until a local sample documents the format.
- POST /api/path takes only `{source}` and gives the path of a program whose board and cutter are not known. The answer is always BLOCKED, names the board and the cutter first among the errors, and is no review. The app uses it when a file is opened.
- POST /api/review checks without saving. POST /api/jobs repeats the check and saves a revision. Send Content-Type application/json. Send `rectangle`, `shape`, `operations` or a `source` string containing the actual NC program. The revision covers job and profile inputs. The program SHA-256 covers generated or submitted text. Preserve original bytes separately.
- GET /api/connect says how an AI program starts the MCP server of a downloaded copy, and which of the Claude app, Cursor and Codex are on this computer. POST `{"client": "claude-desktop"}` adds Millroom to one of them; only the app itself does that (`start`), not a server. One entry is added, and the file as it was is kept as `NAME.before-millroom`.
- GET /api/mcp returns MCP sessions, recent tool calls and the current job. POST /api/mcp is how `scripts/millroom mcp` reports itself: `hello`, `heartbeat`, `call` or `bye`. A session counts as connected for 16 seconds after its last report. The data is in memory only and cannot review or start anything.
- GET /api/controller returns the MASSO Link session. POST /api/controller/connect takes an optional IPv4 `host` and defaults to the documented controller `10.0.0.164`. POST /api/controller/disconnect closes UDP 11000. GET /api/controller/status refreshes the keepalive fields. GET /api/controller/tools reads names for indices 1–120. POST /api/controller/upload takes `name` and `content` or `content_b64` and writes to the controller USB root. POST /api/controller/download and GET /api/controller/files return an error: the documented protocol has no download or directory-list opcode. No run, unlock, jog, home or Cycle Start endpoint exists. Never treat HTTP success as approval. Upload does not load a file or replace mill-review.
- The controller is asked over UDP. For V6 software it asks MASSO Link 3 on the same computer instead: when V6 is chosen under Connection in the app, where Millroom fetches and runs MASSO Link itself (`/api/link`), or with `MILLROOM_CONTROLLER=link3`, together with `MILLROOM_LINK3_API=/full/path/api.json` when somebody else starts it. Any other value stops the start, and it never changes by itself. The same routes then also give `backend`, `machine` (state, alarm, waiting, tool in the spindle), `transfer` and `events`, and more routes come to life: POST /api/controller/check (`name`, `content`: cutters of a program without a name in the machine's table), GET /api/controller/screen (a picture of the MASSO screen with what Millroom reads from it), GET /api/controller/live (the last reading: axes, work offset, feed and program line, with its age; it asks for a new picture only when one is due) and POST `{on}` to turn the pictures off or on for everyone, GET /api/controller/picture (the last picture), GET /api/controller/health (Wi-Fi signal, spindle and lubrication hours), GET /api/controller/machines, POST /api/controller/tools/plan (`tools`: what would change in the machine's tool table, old and new, with the digest `plan`; changes nothing), POST /api/controller/tools/write (`plan`: writes exactly that list after the person's yes, and reads it back; refused while the machine runs) and POST /api/controller/alerts (`cursor`, `seconds`: waits for a tool change, an alarm, the end of the program or lost contact; information only). A value that the screen does not show is null. `scripts/millroom link3 add --ip ADDRESS --name NAME` gives MASSO Link the machine and asks for its access code without showing it. What has been seen on the real machine, and what has not: [v6-support.md](../research/masso/v6-support.md).
- GET /api/playbook returns the F8 sheet for the small `examples/setup.json` job after mill-review. POST /api/playbook takes the current job, repeats workshop review, and returns the same sections: identity, program, field-guide actions, blockers, controller steps and after the cut.
- GET /api/evidence returns recorded F7 and F8 check values. POST /api/evidence takes `{page, values}` or `{page, key, value}` with `page` `f7` or `f8`. Empty values stay empty. Saved notes cannot authorize machining, Cycle Start, or USB load.
- GET /api/cad reports whether FreeCAD or SolidCraft is installed; Millroom does not use them. POST /api/stock takes `{archive}` or `{job, source}`, mill-reviews the program, asks the Rust core (default) for remaining stock and returns the mesh. Manifold is not the remaining-stock authority. A missing Rust binary is an error, and so is a missing kernel under `MILLROOM_ENGINE=python`. Neither engine falls back to the other. CAD remaining stock cannot authorize machining.
- GET /api/live returns the current MCP preview. POST /api/live publishes a reviewed job for the open UI. GET /api/live/stream is a Server-Sent Events feed. The page applies a new preview without a manual reload. Status is always BLOCKED or MANUAL REVIEW. Live preview cannot authorize machining.

## Job geometry, operations and export

A job holds `brief`, `material`, `stock` (`[x0, y0, z0, x1, y1, 0]`, G54 stock top at Z0), `fixtures` (boxes in the same form), `tool`, an optional `breakthrough_allowance_mm`, and exactly one of `rectangle`, `shape`, `operations` or `source`. Units are millimetres. Numbers take at most four decimals.

### operations

`operations` is a list of 1 to 100 entries. All entries use the job's one `tool` and post as one program, in list order, with one header, one `M5` and one `M30`. Each entry is the object that `shape` or `rectangle` would hold, plus an optional `name` (text, 80 characters at most, written as a program comment). A job without `operations` posts the same way as before. An entry without `kind` is a `rectangle`.

A round bar on the rotary axis has its zero in the middle: `stock` is `[x0, -r, -r, x1, r, r]`, with the chuck at the left end. It is taken only with a posted program that has A words. The review then sets `rotary`, and leaves the nut, the router, the Z plate, rapids and plunges to the collision check, since its own checks know only a flat board. The form asks for the length and the size across when an opened file has A words. `POST /api/stock` with `progressive` gives the bar while it is cut, as for the archive replays below. `examples/four-axis` is such a job.

### The frame under the board, and the screws

The machine stands on a QCW frame: boards between T-tracks, with steel bearers under their edges. Its sizes are in `web/table-frame.json`, each with where it comes from. A job on a flat board may say how it lies there and where it is screwed down:

- `frame`: `{"middle_x": 570, "front_y": -60}`, the middle of the middle bay and the front edge of the table's wood, in program coordinates.
- `screws`: `[{"x": 82, "y": 160, "length": 25}]`, the length of the whole screw.

The review then refuses a cutter or a screw that reaches a T-track, a bearer or a tube, a cutter that goes through the table, a screw that does not reach the table, and a cut that comes near a screw. The distance between the bays is known only to within 6 mm, and both ends count. `report.frame` gives the free strips and the longest screw. Without the fields nothing changes. The 3D view shows the board in that place, with its screws.

### The rotary unit in its box

`"mount": "qcw_box"` puts the bar in the plywood box that is sunk into the bay to the right (`web/rotary-box.json`). The bar lies along Y with the chuck at the back, and the axis is 9 mm under the table. The program is written as the machine runs it: X across the bar with zero over the axis, Y along it, from Y0 at the chuck towards minus. `stock` and `section` stay as for any bar, `[x0, -r, -r, x1, r, r]` along it from the chuck.

Checks and pictures turn the program so that the bar lies along X, and give moves and findings that way: X there is -Y of the program, Y there is X. Lines keep their numbers. The box, the table around it and the Z plate, which is behind the router in Y, count as obstacles. `plan_job` with `around` or `sides` writes the program along Y by itself. A finished program for a bar along X is turned with

```
scripts/millroom along-y --nc old.nc --out new.nc
```

It refuses G18, G19, G28, G30, G51, G53 and G68. The direction in which A turns is unchanged and has to be tried in the air. The box is taken from its cutting programs: measure the height of the axis when it is built, and correct `axis.z`.

For a model on the rotary axis Millroom chooses by itself when Y and A move together: only on a part that twists along the bar, and only when that is clearly faster under the speed limit of A. Otherwise it is X, Z and A, or X, Y and Z with A still. The rule and the measured times are in [rust/CARVE.md](../rust/CARVE.md), When X, Y, Z and A move together.

Every kind except `sheet` takes `x`, `y`, `depth`, `stepdown`, `clearance`, `rpm`, `feed` and `plunge`. `depth` is positive, measured down from stock top. `rpm` is a whole number.

| `kind` | `x`, `y` | More fields |
| --- | --- | --- |
| `rectangle` | tool-centre start corner | `width`, `height` of the tool-centre groove |
| `pocket` | lower-left of the finished pocket | `width`, `height`, `stepover` |
| `circle` | centre | finished `diameter`, `stepover`. `diameter` equal to `tool.diameter` is a straight plunge hole |
| `profile` | lower-left of the finished part | `width`, `height`, optional `radius` (corner, default 0), `tabs` (default true), `tab_width` (default 10), `tab_height` (default 3) |
| `sheet` | none | `thickness`, `parts`, `stepdown`, `clearance`, `rpm`, `feed`, `plunge`, optional `breakthrough` (cut depth past `thickness`, default 0.4), `tab_width`, `tab_height` |

`profile` cuts outside a rectangular contour, counter-clockwise, and is also valid as the single `shape`. `tab_width` is the length of the raised tool-centre segment. The tab left in the material is `tab_width` minus `tool.diameter`, so `tab_width` must be larger than the cutter. `tab_height` is the tab thickness measured up from the stock bottom, or from `depth` when the cut stops above the bottom. Every pass below the tab top lifts over the tabs. Sheet `parts` take `x`, `y`, `width`, `height`, optional `name`, `profile` (`rect`, `rounded_rect`, `gable`), `radius`, `tabs` and `holes`. A sheet hole is one G81 plunge at the cutter diameter, so `holes[].diameter` must equal `tool.diameter` or be absent. Use a `circle` operation for a larger hole.

### Operations for shaped cutters

The Rust core (`rust/crates/cam`) posts these kinds, for `shape` and for entries of `operations`. They take `depth`, `stepdown` (default the whole depth), `clearance`, `rpm`, `feed` and `plunge`.

| `kind` | Cutter | More fields |
| --- | --- | --- |
| `surface` | flat, wide | `stepover`. The whole board, turning outside it |
| `contour` | any that is not wider at the bottom | an outline, `side` (`outside`, `inside`, `on`), `tabs` (default true; false, or a number of tabs), `tab_width` (wood left, default 8), `tab_height` (default 2.5). Tabs come only when the cut goes through. `lead`: true (the radius of the cutter) or a radius in mm. `finish`: true (0.25) or 0.05 to 1 mm |
| `area` | the same | an outline, `stepover`. Clears it to one depth; letters keep their holes. `strategy`: `rings` (default) or `adaptive`, see below. `finish` as above, not with `adaptive` |
| `vcarve` | V or engraving | an outline. `depth` is the deepest cut, default as deep as the cutter is wide |
| `engrave` | any | an outline, or `points` as a line with optional `closed`. `style` `line` (default for text: one line per stroke) or `outline` |
| `edge` | roundover, cove, ogee, chamfer, V | the outline of the finished part, `side`. A V cutter needs `size`, the width of the bevel. `depth` defaults to the whole profile. The wood outside the outline must be gone, or the outline is the edge of the board |
| `groove` | dovetail, T-slot | `points` from an edge of the board, optional `width` at the bottom. A T-slot needs a straight groove first, as an earlier step of the job series |
| `keyhole` | keyhole | `x`, `y` of the round end, `length`, `angle` (default 90, along Y) |
| `drill` | any that cuts at its centre | `points` or `x`, `y`. Each `stepdown` lifts out of the hole |
| `inlay` | V, engraving or flat | an outline, `part` (`pocket` or `plug`), and see Inlays. `finish` as above, only for a flat cutter without `vee_angle` |

An outline is one of `width` and `height` with `x`, `y` (lower left) and optional `radius`; `diameter` with `x`, `y` (centre); `text` with `height` (of the capital letters), `font` (`sans`, `sans-bold`, `serif-bold`), `align`, `spacing`; `svg` (a path, or a file with plain paths) with `width`, `height` or `scale`; `dxf` (the text of a DXF file, not its name) with the same and `layer` (a name or a list); or `points`. `angle` turns it around `x`, `y`.

A cutter that does not cut at its centre always goes down along a slope of 1 in 10. A V cutter with a point of at most 0.5 mm may go straight down.

A `dxf` is read with its unit (mm when it states none) and put with its lower left corner at `x`, `y`. Lines, arcs, circles, polylines with bulges, ellipses and splines count; loose lines whose ends meet within 0.02 mm are joined, a line drawn twice counts once, and an outline inside another is a hole. Texts, dimensions and hatches are left out. A block, a binary file, an unknown kind or an outline that does not close is refused with words that say what to do. `engrave` follows open lines too.

Paths of these kinds are written as G2 and G3 wherever the points lie on an arc within 0.008 mm, also on the way down (the test plate showed that the machine runs a helix). An arc is at most half a turn. Shallow bends between straight sides stay straight lines. That gives a tenth of the lines for round work and far fewer corners where the machine has to change direction at once.

With `lead` the cutter goes down in the waste beside the outline, meets it along a quarter of a circle, goes once around at each depth and leaves the same way, so no step or burn mark is left where it came in. It looks for a long straight side away from the tabs, and keeps off the part, its tabs and the parts of the other operations. Where there is no room the radius is halved, down to 0.5 mm; then that outline is cut without, and the program says so in a comment. It is off unless stated: the wood that a lead cuts, two cutter diameters and the radius beside the part, is not always waste. Another program on the same board is not known to it.

With `finish` roughing stays that much off the wall, and one lap at the full depth then takes it, climb cutting as before. The size of the part does not change; the kerf gets wider by `finish`. The 0.25 mm and the limits 0.05 and 1 mm are rules of thumb. The cutting edge must be as long as the cut is deep. The lap goes down in the open kerf and draws near to the wall slowly, on the arc of `lead` when that is stated.

- Tabs stand in the same places in roughing and finishing and keep at least their stated size. With `tabs: false` roughing leaves 1 mm of the board (a third of a thin one) under the part, so that it is not loose before its last lap; that lap cuts this too, and the part comes loose at its end. With a small `stepdown` less is left, so that this lap stays one pass; under 0.3 mm it is refused. A V or tapered cutter that would take more than twice `finish` at the top that way is refused. Hold the part down.
- Where roughing cannot get in (a neck, a sharp corner, a dogbone, or a short side between the slopes of two tabs) that stretch is first cut to size in steps of `stepdown`; the program says `NOT OPENED BY ROUGHING - CUT TO SIZE IN STEPS`. The wall there is not a finished one.
- `side: "on"`, `area` through the board with pieces left inside, and all other kinds refuse it. `pocket` and `circle` have none: use `area` with the same sizes, which are finished sizes there too, or `contour` with `side: "inside"` for a hole.

With `strategy` `adaptive` an `area` is cleared in narrow cuts of even width, so that one pass may be deep. Rings start in a slot and meet the full width of the cutter; here the angle over which the cutter touches wood stays near that of a straight cut `stepover` wide (`acos(1 - stepover / radius)`, 46 degrees at 15 % of the cutter). The finished program is run over a model of the board before it is given out: more than 10 degrees above that angle, held over 0.15 mm of travel, wood that is left, a path outside the area, a rapid move in wood or a way straight down into it are not accepted. It is then tried again with 85 and 70 % of the stepover, and after that refused with the place. The model counts wood however thin it is. At 5 % of the cutter nearly one drawing in three is refused, mostly those with sharp points; at 8 to 10 % few, and from 15 % up hardly any (1 of 428 in trials). A separate measurement by exact geometry, along the whole path of 644 programs from new trial drawings, counts a little more strictly: 25 of them, all at 5 to 10 % of the cutter, were over the limit for 0.15 to 0.19 mm, and none from 15 % up. What is shorter than 0.15 mm of travel does not count, and in a sharp corner of the path the angle may be far higher for that long. The 10 degrees are a choice and not a measured limit of any cutter.

- The program takes a few seconds to make, and up to a few minutes for large drawings with a small `stepover`.
- The bound does not hold for the way in. That is a helix in the full width of the cutter, down 1 in 10 and in each turn at most the start value for a full slot, 1.2 mm for a 6 mm cutter. The program says so in a NOTE.
- A place too narrow to go around in, less than about 1.3 cutters wide, or a corner too sharp for that, is cut in the full width in steps of that same depth, and a NOTE says how many there are.
- It needs a flat cutter, or a bull cutter that is flat over half its width, and a `stepover` of at most half the cutter. Others are refused.
- It pays only in deep cuts. A pocket of 100 x 60 mm with a 6 mm cutter at 2500 mm/min, by the length of the path alone: rings 2.4 mm apart in passes of 3 mm take 231 s to 12 mm depth and 348 s to 18 mm. Adaptive in one pass takes 316 s and 321 s with a `stepover` of 0.9 mm, and 215 s to 12 mm with 1.5 mm. So with 0.9 mm it is faster only below about 17 mm, and a `stepdown` that small steps divide up makes it slower at any depth. Its other use is that the cutter is never in a deep slot.
- The program is long, about 5500 moves for that pocket, half of them shorter than 1.4 mm. Whether the machine keeps its feed on them has not been tried. Whether the cutter, its holder and the board bear a pass that deep is not checked here.

### Outlines of machine parts, and copies

An outline is also `gear` (`{teeth, module, bore, pressure_angle, backlash}`, involute, 20 degrees and 0.1 mm when left out) or `flange` (`{diameter, bore, holes, hole_diameter, bolt_circle, first}`), placed with `x`, `y`. Every outline takes `flip` (`"x"` or `"y"`) and then `angle`. `corners` clears the wood that a round cutter leaves in inside corners, so that a square part goes in: `"dogbone"` along the corner, `"x"` or `"y"` along one side. It works with `contour` and `area`, and says so when the outline has no such corner.

### Whole pieces of work: plan_job

The MCP tool `plan_job` (`rust/crates/layout`, `rust/crates/server/src/plan.rs`) turns one description into ordinary jobs in cutting order. Each is drafted, mill-reviewed and checked for collisions with what the steps before it cut taken away, and comes with what the operator does before it. Nothing is a special kind of program. `save: true` with `project`, `name` and as wanted `board`, `picture` saves the steps as job series, only when nothing was found. The description is a job with `plan`.

Everywhere an operation may have `repeat` (`{columns, rows, dx, dy}` or `{count, cx, cy, angle, turn}`), `mirror` (`{axis, at, keep}`) and `cutter`, a name in `plan.cutters`. Several cutters give one program each, in the order they come.

| `plan.kind` | What it makes | Fields |
| --- | --- | --- |
| left out | the operations, written out | `fill: true` also gives the resin that fills the pockets, ml (flat cutters) |
| `nest` | parts packed on boards | `parts` (`{name, count, grain, operations}`; `grain: true` keeps the direction it is drawn in), `boards` (`{name, stock, count, blocked}`, the ones to use up first), `edge` (5), `gap` (1), `offcuts` |
| `two_sides` | holes for two pins, the front, the back | `axis`, `pin_diameter`, `table_depth`, `pin_cut`, optional `pin_room` (4), `pin_cutter`. `job.back` holds the other side as it lies after the turn |
| `stages` | a board longer than the machine, moved along on pins | `axis`, `length`, the pin fields, optional `step`, `overlap` (2) |
| `around` | a flat drawing wound around a round bar | `bar` (`{diameter, to, wall}`). Y of the drawing goes around, Y 0 is on top at A 0 |
| `sides` | the sides of a bar one by one | `bar` (`{width, height, wall, to}` or `{diameter, to}`), `sides` (`{angle, operations}`), Y 0 along the middle of the side and Z 0 on it |
| `relief` | a picture as a solid, cut and measured against it | `picture`, `name`, `width`, `depth`, `tolerance_mm`, `tools`, `style` (`grey`: light is high, `rounded`: a dark figure rises), `invert`, `round`, `smooth`, `detail`, `x`, `y`. Goes on in `run_model` |

- Offcuts: with `offcuts: true` the saved offcuts of the same material and thickness are used first. When the plan is saved, the used ones are taken off the shelf and the largest rectangle that is left of every board, at least 80 mm wide, is put there. `GET /api/offcuts` lists them.
- Pins: the places are chosen in wood that neither side cuts, so that the board fits one way only. The pin holes go through the board and `table_depth` into the table; that allowance is only for this program.
- Stages: `length` is measured by the operator, never taken from a data sheet. All stages have the same X and Y zero. At a seam the cutter may have to go straight down in fresh wood; then `tool.center_cut` must be true. The end that hangs out must be held up.
- Bars: a square bar or a pipe has `job.section` (`{width, height, wall}`, or `{wall}` for a round pipe), and `stock` reaches out to the corners. The bar turns only above its corners. Remaining stock and the collision check know the flat sides and the hole; the first picture does not show the hole. The jaws are taken to be as far out as the corners. `section.tenon` `{width, height, length}` is a left end cut down to a smaller square for the chuck: the jaws stand on its flats. In a series, earlier steps of a bar are taken out in the collision check and in remaining stock as long as the bar stays in the chuck (no `turned`) and has the same section; wood glued on between two steps is not known. F is set anew for every move that turns the bar, since MASSO counts a degree as a millimetre, and A stays under 6000 degrees a minute.

### Inlays

A pocket in one board and a plug of other wood are two jobs. Both state the same outline and the same `depth`, the depth of the pocket.

- **V cutter.** `part: "pocket"` is a V-carving of that depth. `part: "plug"` cuts the wood around the shape away, as in a mirror, so that the plug is turned over into the pocket with sharp corners. `glue_gap` (default 0.5) is the room under the plug, `proud` (default 1.5) how far the two boards stay apart for the saw, `fit` (default 0) extra play, `margin` how far around the shape the field is cleared. The cutter must reach `depth - glue_gap + proud`. Cut the plug free at the edge of the cleared field before it is glued: the wood outside is higher. Then saw it off and plane it flush.
- **A flat cutter first.** The same operation with a flat cutter and `vee_angle` (the whole angle of the V cutter that follows) takes the wide places. State `cleared_by`, the diameter of that flat cutter, for the V cutter, and it only cuts what is left. These are two programs, the flat one first.
- **Flat cutter alone.** Straight walls. Both pieces get one cutter radius in every corner, so state `corner_radius` as the radius of the larger cutter when they are cut with different ones. The plug is cut through its board, not in a mirror, with `fit` (default 0.1) all around. It stands up by the thickness of its board less `depth` and `glue_gap`. State `breakthrough` for the plug to cut past its board, together with `breakthrough_allowance_mm`.

### Cutter shapes

`tool.shape` is `straight`, `upcut`, `downcut`, `compression`, `face`, `ball`, `bull` (`corner_radius`), `tapered_ball` (`tip_radius`, `angle_deg` per side), `vee` or `engraving` (`included_angle_deg`, `tip_diameter`), `chamfer` (`angle_deg`), `roundover`, `cove` or `ogee` (`profile_radius`), each of these four with `bearing_diameter` and `bearing_height` or `pilot_diameter`, `dovetail` (`angle_deg`), `tslot` or `keyhole` (`head_height`, `neck_diameter`), `drill` (`point_angle_deg`) or `profile` (`profile`: `[[radius, height], …]` from the tip up). A missing size is an error that names it. `/api/review` adds the worked out `tip` and `profile` to the job. `GET /api/cutters` returns 57 common cutters with their outlines, `POST /api/cutters` with `{tool, material}` one cutter with its outline and start speeds. The sizes are usual catalog sizes and the speeds a general rule: measure the cutter, test the speed. Agents use `list_cutters`, and `run_model` takes the ids of the flat, ball, bull, tapered and V cutters as `sku`.

### Chips and cutter load

The start speeds want a chip of 0.025 mm for each mm of the cutter's working width, less in hard materials. The feed stops at 2500 mm/min, so a wide cutter gets a thinner chip than that. `speeds.chip_mm` is what one cutting edge takes with the start speeds, `chip_rule_mm` what the rule wants, and `note` says so when the cap (or the lowest feed, 200) makes a difference of a tenth or more, with the router speed between 10000 and 18000 that comes closer. The recommended rpm is not changed: the rpm of the test behind the 2500 was not noted, so try a slower router in scrap wood.

A reviewed job that states its cuts has `advice` beside `report` (`/api/review`, `run_job`, `draft_nc`; `plan_job` has the sentences in each step). It is never a finding, never changes a status, and does not ask for another round. `cuts` lists every different cut once:

- `at`: the operations it holds for. `says`: sentences, only when something is worth a word: a chip under 0.6 or over 1.5 times the start rule, or more than 1.5 times its depth (for `strategy` `adaptive`, for `surface` and for a `finish` lap: its wood in one pass of a slot). These limits are rules of thumb.
- `load`: `chip_mm` (feed / rpm / cutting edges), `chip_thickest_mm` (thinner than the chip when less than half of a flat cutter is in the wood), `depth_mm`, `depth_in_diameters`, `width_mm`, `removed_cm3_min` at the stated feed, `first_pass` of a clearing, which is as wide as the cutter, `finish`, and the same from the start rule as `chip_rule_mm`, `depth_rule_mm`, `removed_rule_cm3_min` (a slot as deep as this cut at most).

`assumed_edges` stands there when `tool.teeth` is not stated: two are assumed. V-carving, shaped edges and undercut grooves have another width at every place, so only their chip is given; going straight down is not compared at all. Forces and bending are not calculated. There is no `advice` for a program without its operations, for material called synthetic, or when neither the material nor `tool.teeth` is known. The material is read from its name (pine, oak, birch plywood, furu, MDF, …).

### Names and codes of cutter sizes

Sizes follow ISO 13399, the standard that tool makers use in their catalogs. `rust/crates/cutters/src/standard.json` is the one place that ties a field of a cutter to its code, name and meaning: `diameter` is DC (DCX where the cutter has a narrower tip), `flute` APMX (LU for cutters with a bearing or a neck), `corner_radius` and `tip_radius` RE, `included_angle_deg` SIG, `angle_deg` TACH, `profile_radius` PRFRAD, `neck_diameter` DN, `shank` DCONMS, `length` OAL, `stickout` LPR, `teeth` ZEFP and `rpm_limit` RPMX. DMM, SFDM, LCF, NOF, CEDC and LB are read too. A bearing, the collet nut and cutting at the centre have no code that could be confirmed, and say so. A tool may be stated with codes wherever a tool is read, `{"shape": "bull", "DC": 6, "APMX": 22, "RE": 1}`; it is kept with field names. The codes were checked against public lists of tool makers, not against the text of the standard, which is sold by ISO.

A new shape needs an entry in `standard.json`, an outline in `resolve`, plain words in `frontend/src/lib/shapes.js` and a picture in `frontend/src/lib/cutterart.js`. `tests/shapes.test.mjs` fails until all of them agree.

`tests/test_cutter_jobs.py` has a test job for every shape (about 40 seconds: `.venv/bin/python -m unittest tests.test_cutter_jobs`, after the musl build). It works out by itself, from the stated sizes, what each cutter should take away, and compares that with the server: all cutters of the library and the workshop's own alone, every shape at several depths, all 324 ordered pairs in one program, 18 shapes in one program, a series of two steps for each shape, a turned board, and a generated job for each shape. The other half makes mistakes on purpose, for every shape, and expects each one to be found. A new shape fails there until it has its formula.

`save_tool` adds to the user's own cutters: `cutter` is an id from `list_cutters` to begin with, `tool` the sizes that differ. Its answer lists every size with its code, and what is unknown and must be measured.

Remaining stock shows every shape. For a cutter that is wider at the bottom it shows the opening from above, not the hollow under the edge. The collision check knows the real shape, the bearing and the neck, and finds a cutter lifted out of its own groove. Rotary programs do not take profile cutters.

Plate with a pocket and four holes, 6 mm cutter, through holes 0.3 mm into the spoilboard:

    "stock": [0, 0, -10, 100, 70, 0],
    "breakthrough_allowance_mm": 0.3,
    "operations": [
      {"name": "pocket", "kind": "pocket", "x": 30, "y": 20, "width": 40, "height": 30, "depth": 4, "stepdown": 1, "stepover": 2.4, "clearance": 5, "rpm": 8000, "feed": 300, "plunge": 90},
      {"name": "hole 1", "kind": "circle", "x": 8, "y": 8, "diameter": 6, "depth": 10.3, "stepdown": 2, "stepover": 2.4, "clearance": 5, "rpm": 8000, "feed": 300, "plunge": 90}
    ]

(the other three holes repeat `hole 1` at x 92, y 8, at x 8, y 62 and at x 92, y 62).

### Cutting past the stock bottom

A tool tip at or below stock bottom is BLOCKED. `breakthrough_allowance_mm` is a number (0 or more) that the user enters to allow cutting that far past the bottom into a spoilboard. Leaving it out (or `null`) keeps through cuts blocked. It has no default, and a sheet's `breakthrough` does not supply it. It relaxes only the stock-bottom check. Fixtures, clearance, `lowest_tip_z_mm` and travel are still checked.

### What review blocks

Each generated feature, including the full cutter width, must lie inside stock in X and Y. For `profile` and sheet parts that is the outline plus one cutter diameter. Sheet parts and profile operations need at least one cutter diameter between outlines. Sheet holes must lie inside their part. A sheet `thickness` must equal the stock thickness.

A `pocket`, `circle` or `rectangle` may not cut into the band one cutter diameter wide around a `profile` or sheet part, where the contour and its tabs are, at any depth or position in the list. A cut flush with the outline is allowed. One that lies inside the part must be listed before the operation that cuts the part out, because afterwards only tabs hold it. Both findings name both operations. `contour` is checked the same way against everything else in the list, by its real outline:

- an outline cut out so near another part that the cutter goes into it, with the distance;
- a cut inside a part after the operation that cuts the part out, also with tabs;
- the same cut listed twice, also when the outline is stated in another way. A second pass with another feed or depth is not the same cut;
- a `contour`, `area` or flat `inlay` with a place narrower than the cutter, which would stay uncut, with the place. State `leave_narrow` true when that wood may stay. Wood in inside corners down to about 45 degrees is what every round cutter leaves and is not a finding.

No cut may take away the holding tabs of a part, whichever kind makes it and whichever comes first: another outline, an `area`, a hole, a groove, or the same operation where two of its outlines lie close. Review reads the programs of all operations and measures the wood that is left in each tab of a `contour`, `inlay` plug, `profile` or sheet part. A tab must keep 0.6 of its wood, counted by height too. The finding names both operations and says how many mm are left, of how many, and where. Two parts whose tabs meet at the same place keep them. The cuts of earlier steps of the series count too. `run_job` and `plan_job` show the finding as well. Two limits are rules of thumb: the 0.6, and that wood narrower than 0.5 mm beside the cut holds nothing. A wider strip counts as solid, although a long thin one between two cuts may bend or break. Not looked at: whether this step cuts tabs that an earlier step left, and turned work.

The order is never changed for you. These findings start with the field path, for example `operations[2].x`. `report.errors` keeps the raw list. `report.findings` groups it as `{message, count, lines}`, where `lines` reads like `L10-13, L41` and is empty for findings without a line. `/api/review`, `/api/jobs`, export and reviewed handoff run the post-create hook on the exact NC and keep the stricter of the mill-review and workshop results.

### Job series

Several programs on the same board share `job.series`: `{"number": 88, "step": 2, "name": "dragon", "turned": "x"}`.
Files are named `088-02-dragon.nc`. The number is new for each piece and continues from the controller's own
job counter, the step is the cutting order. `POST /api/series` with `{job, number?, step?, name?, turned?, replace?}`
saves a step (empty number = next series, empty step = next place), `GET /api/series` lists them.

A project is often several boards. `project` (the thing being made, the same text for all its boards) and `board` (which
piece this board is) go beside `job` in the same call, and the start page lists the boards under their project. They are
kept in `about.json` beside the steps, so a name changes no program. `{number, project?, board?}` without `job` names a
series that is already saved.

The start page shows a picture of every program: the board as the steps leave it up to there, with what this program
cuts in light wood. The server draws it from the moves (`GET /api/series/N/S.png`, `picture.rs`) and keeps it in
`out/pictures` until a step changes. It is only for recognising a job, never for judging one. `picture` in
`POST /api/series`, a PNG or JPEG as base64 text (the job_series tool takes a file in the project folder), is the picture
of the finished thing. Give it on one board of the project. Without it the last program's picture is shown.

Review, collision check and remaining stock take the earlier steps as already cut. The stock size must be the
same in every step (0.5 mm); zero may move, the boards are matched by their lower left corner. `turned` says that
the board was turned over before this step, around X (front edge to the back) or Y (left edge to the right), and is
relative to the step before. From the other side only cuts that go right through count. Pockets there are left as
wood and the review says so. A step that is not saved, or has another stock size, is a finding.

### POST /api/export

Send `{"job": {...}}` or `{"nc": "..."}`, not both. The answer is

    {"filename": "BLOCKED-plate-1a2b3c4d.nc", "nc": "...", "status": "BLOCKED", "sha256": "...",
     "review": {"status": "BLOCKED", "errors": [], "findings": [], "missing": [], "limitations": [],
                "revision": "...", "out": "out/export/...", "authorized": false}}

`status` is `BLOCKED` or `MANUAL REVIEW` and the file name starts with `BLOCKED-` or `REVIEW-` to match. `sha256` covers the exact UTF-8 bytes of `nc`. Bare `{nc}` carries no stock, fixtures or tool, so it is always BLOCKED and `revision` is null. To export an existing program for manual review, send it as `job.source` with the setup. Export does not contact the controller, store to USB or authorize machining. A job the generator cannot post returns HTTP 400 with `{"error": "..."}` naming the field.

## MCP server

Cursor, Claude and Codex start `scripts/millroom mcp` over stdio on the computer that has this project. It drafts and reviews there, then shows the result in the Millroom UI named by `MILLROOM_URL`. Without that variable the target is http://127.0.0.1:8765. An unreachable UI does not stop drafting; the reply says the preview was not shown.

Opened in this project folder, each client reads its own project config, which targets the workshop guest at http://127.0.0.1:8765:

- Claude Code reads `.mcp.json`. Run `claude` here and approve millroom when asked.
- Cursor reads `.cursor/mcp.json`. Enable millroom in the MCP settings.
- Codex reads `.codex/config.toml` in a trusted project. Start it from the project root, because the script path is relative.

If the guest address changes, update those three files. To use Millroom from any folder, copy the command for your client from F5:

    claude mcp add --scope user millroom -e MILLROOM_URL=http://127.0.0.1:8765 -- /path/to/millroom/scripts/millroom mcp
    codex mcp add millroom --env MILLROOM_URL=http://127.0.0.1:8765 -- /path/to/millroom/scripts/millroom mcp

Then ask for "an example toolbox 300x150x100". Open Millroom pages switch to F2 with the new job. F5 lists a client only while its MCP server process reports, so a configured client that is not running shows as not connected.

### Use it from Claude elsewhere

Everything runs on your own computer, and the MCP server above is started there by Claude Code, Cursor or Codex. Claude on the web and phone is different: it connects from Anthropic's servers and cannot reach your computer. For that, `/mcp` has to have a public HTTPS address.

Millroom answers MCP over HTTP at `/mcp` only when `MILLROOM_MCP_TOKEN` is set, with at least 32 characters:

    MILLROOM_MCP_TOKEN=... MILLROOM_PUBLIC_HOST=millroom.example.com scripts/millroom serve

You set up the public address yourself, with a reverse proxy or a tunnel that has HTTPS and keeps the host name. **Let only the path `/mcp` through.** The token protects that path and nothing else: the pages and the rest of the API have no login of their own, so put them behind a login or keep them off the internet.

In Claude, add a custom connector with the address `https://millroom.example.com/mcp` and a request header `Authorization` with the value `Bearer TOKEN`. The tools are the same as over stdio, but they run and keep their files on your computer. That includes sending a file to the USB drive in the controller. No tool can start, stop or move the machine. Anyone with the token can use the tools, so keep it secret. Set a new one and restart to shut out the old one.

Without a client:

    scripts/millroom mcp --list
    scripts/millroom mcp --call status
    scripts/millroom mcp --call run_job '{"synthetic":true,"preview":true}'

Start with `run_job`. It takes a brief, a structured `job`, or both, plus earlier messages as `history`. Other tools: `status`, `profile`, `list_tools`, `read_tool`, `save_tool`, `intake_brief`, `generate_model`, `submit_model`, `draft_nc`, `review_nc`, `lint_nc`, `simulate_job`, `preview_live`, `screenshot_preview`, `render_tests`, `draft_lua_app`, `lua_check`, `lua_events`, `read_doc`, `controller_connect`, `controller_status`, `controller_tools`, `controller_check_tools`, `controller_screen`, `controller_upload`, `controller_disconnect`. `run_model` takes a 3D model alone (`model_path`, STL or STEP in the project): it plans it, starts the correction loop and says in `assumed` what nobody stated. A plan that needs a decision is not started; its questions are answered with `answers`. Follow it with `model_status`. `controller_upload` stores a program on the USB drive in the controller when the operator asks for it. It is reviewed first, refused while the machine runs, and never loads or starts anything.

Replies leave out the motion trace, and NC above 24,000 characters is returned as a file path. The full review is in the `out` folder of the reply. `preview_live` always reviews the job again and ignores a status sent by the client. With a remote `MILLROOM_URL`, the tool library is the one in that UI.

`save_tool` stores a new catalog version and requires a distinct tool number and revision. Controller tools use the existing Millroom MASSO Link: connect, status and tool-table names only. Download, directory list, Cycle Start, jog, home and unlock stay unavailable. `lint_nc` is mill-review plus file insight. `simulate_job` traces the program and asks FreeCAD or SolidCraft for remaining stock. `screenshot_preview` captures the target UI and the mill-review SVG.

Typical outside flow: generate or submit a 3D STL, keep missing setup explicit, draft documented NC, mill-review the posted text, then `preview_live` or `run_job` so the Millroom UI shows the path. mill-create still covers only documented rectangle, pocket, circle and sheet drafts. Other geometry uses mill-cam and a verified MASSO post. A mesh extent is not a travel limit, fixture or cutting recipe. Isolated synthetic values must stay labeled. mill-review every NC. Read status, errors, missing and limitations even when the tool succeeds. No tool starts the machine.

Minimal outside client:

    python3 examples/mcp_client.py

That client initializes the server, lists tools, runs the labeled synthetic rectangle example, mill-reviews it, and asks the running app to show the preview.

## Runs at the machine

The server notes every run that it sees in the status answers (`rust/crates/server/src/runs.rs`): the file, how long it cut, how long it waited, and whether it reached the end. `GET /api/runs` gives the run that goes on, the time of the last whole run of exactly that program, and the last 100 runs. Follow shows them under Earlier runs, and tells when a run has cut clearly longer than last time or, for a new program, than estimated. The server asks the controller on its own while a program runs, and for half an hour after the last page was open; it never connects by itself, so runs without contact are not in the list.

## Research and next implementation steps

1. **Prompt to CAD.** [CADTestBench](https://github.com/dimitrismallis/CADTestBench) pairs text with geometric tests. Use it for prompt evaluation. [CadQuery examples](https://github.com/CadQuery/cadquery/blob/master/doc/examples.rst) provide patterns for parameterized solids. Run generated CAD in isolation. Compare dimensions and features before selecting CAM operations. Neither resource validates machining.
2. **Lint the posted program.** Use [MASSO's directory](https://docs.masso.com.au/supported-g-codes) as the dialect authority. Use [RS274 modal groups and execution order](https://www.linuxcnc.org/docs/html/gcode/overview.html) as test design guidance. Keep parser, modal state, tool changes, geometric moves and machine policy separate. Reject unknown semantics and preserve raw lines. Add arc sweep tests before enabling arcs. Compare against known-good programs and observed MASSO diagnostics by installed firmware. Track missed faults and false alarms per revision.
3. **Verify physical geometry.** [CAMotics](https://github.com/CauldronDevelopmentLLC/CAMotics) is a candidate for independent three-axis simulation. Confirm dialect coverage first. See [CAM sources](../research/cam/README.md) and camotics-compare. [Fusion simulation](https://help.autodesk.com/view/fusion360/ENU/?contextId=MFG-REF-SIMULATION) distinguishes stock, fixtures, machine and rapid collisions. Add measured assembly geometry, evolving stock, machine kinematics and fixture meshes. Verify posted NC as well as the CAM plan. The current model handles straight moves and static boxes only. It can miss real collisions and produce false alarms.
4. **Machine handoff.** [MASSO loading and running](https://docs.masso.com.au/getting-started-guides/machining-with-masso/loading-and-running-g-code) documents USB or MASSO Link transfer, file selection, Rewind and Cycle Start. [myWorkshop](https://docs.masso.com.au/myWorkshop-app) documents monitoring. No supported network start API was established. Keep motion under local operator control. Before integrating transfer verify firmware, hardware, controller-specific post, machine limits, mounted tooling and actual offsets. Invalidate reviews on any setup change.

## Geometry test bench and agent iteration

Run `scripts/millroom render-tests` from the workshop root, then open F5 → Open XYZ + rotary test bench. The default viewer is at http://127.0.0.1:8765/render.html. If that port is occupied, start a separate local session with `scripts/millroom serve --port 8766` and use http://127.0.0.1:8766/render.html. Reload after a run. Node and a working CAD kernel are required. The FreeCAD path uses continuous planar sweeps for compatible flat-endmill paths. Sampled fallback can fail the volume checks.

An agent can invoke the MCP tool `render_tests` with `{}` or `{"cases":["circle","sector"]}`. The command-line equivalent for a focused run is `scripts/millroom render-tests --case circle --case sector`. All results stay under `out/render/run-*/`. Each case preserves the setup, draft bytes, mill-review JSON and SVG, plus scene geometry for completed simulations. The latest summary points to the most recently completed batch, including focused runs. A nonzero CLI exit indicates a failed geometry check or an execution error.

1. Establish an independent dimension, point inside a cut and point on untouched stock before modifying the generator. The XYZ fixtures cover a groove, finished pocket and circular recess. The three rotary NC fixtures exercise indexed bores, opposite-side inspection, flutes and a continuous quarter-turn. They are hand-authored synthetic renderer inputs. Rotary assumes A about X, zero on the cylinder axis, and inverse rotation in the stock frame. No physical rotary calibration, chuck clearance or post is established.
2. Run the suite and read `failed`, `readings`, `expected`, `removed`, `same_nc` and `removed_delta`. Compare the first failed block and last known pose in review.json before interpreting geometry. The loop compares viewer and CAD segments, raycasts the finished mesh, checks rotary feed paths and compares solid removal with independent formulas. The regression thresholds are 0.1 mm at probes, 0.01% XYZ volume and 4% rotary volume. They are software checks only. Point samples can miss a defect elsewhere.
3. For an NC discrepancy inspect the generator and traced moves. For a wrong-side cut inspect the stock transform. For a volume discrepancy inspect cutter sampling and CAD booleans. Change one cause and rerun the failing cases. Preserve the reference values unless the part definition itself changed. Finish with all six cases. Never auto-tune a feed, machine setting or tolerance to make a run pass.
4. Geometry success is independent of machine release. Synthetic cases stay BLOCKED. Use the workshop review for a real measured setup.

## Reviewed XYZ handoff

F2 Checks offers preparation for generated XYZ rectangles, pockets and circles after MANUAL REVIEW, including `operations` made only of those kinds whose cut areas do not overlap. A refusal returns HTTP 400 with `error` giving the reason, plus `findings` and `missing` when the review blocked it. Preparation repeats workshop checks against the current profile and source digest, runs the post-create hook on the stored NC, compares CAD removal with the full feature volume, and writes a new folder under `out/handoff/` with the exact NC, setup, profile, review, preview, stock and manifest. Volume agreement cannot establish feature location, machine clearance or actual tool identity. Inspect the part and setup separately. The existing generic file uploader remains independent of this workflow.

After connecting separately, the operator can explicitly confirm USB storage. The server regenerates the source, checks the revision and stored bytes, and compares the connected serial and firmware under the controller lock. No automatic transfer, remote load or start occurs. Imported CAM posts, sheets, rotary cases and labeled examples are outside this handoff. Keep the physical setup and initial pose under operator review.

## Dense rotary stock playback

For long rotary archive replays with positive Z, the viewer requests progressive stock in parallel with the collision scan. The Rust core samples known feed segments into an axial and angular grid, checks a closed mesh and measures its volume; with `MILLROOM_ENGINE=python`, FreeCADCmd with NumPy does this. The browser applies changed vertices at up to 80 timeline checkpoints. Scrub or use Finished cut to inspect the last shape. The last large archive trace (at least 1 MB of NC) and dense rotary animation can be reused after a server restart. Millroom keeps two replaceable files under `out/replay-cache/`. They include derived paths and geometry. Treat them as private workshop data. Millroom checks the original file checksum on every load. Each stage checks its inputs and implementation fingerprint before reusing a result. A missing or corrupt entry is rebuilt. The current tab can reuse the last matching archive fixture scan. Machine mesh checks still run on every load.

This is an approximate outer surface. It models cutter faces using the replay diameters and omits undercuts, side contact, taper and ball-end geometry. A stopped trace, G53 gaps, estimated stock and provisional rotary setup remain limitations. The collision scan uses the original blank. A displayed mesh can be ready before collision findings. Archive replay stays BLOCKED.
