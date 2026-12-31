# Millroom product demo (scripted video)

A repeatable film of the whole flow, version 3 (the step by step app): a prompt typed in Claude with a clamp on
the stock; the first draft (`draft_nc`, shown in Millroom by `preview_live`), where a fast move goes through the
clamp; **Check** with the finding and its place in the cut; the correction by `run_job`'s `validation_loop`
(clearance 5 to 13 mm, with the real lines before and after); the same cut again, now over the clamp; **Look**; a
series of three programs on one board; **Get ready**; **Send** and **Follow** with a simulated machine; and an
ending that says you decide at the machine. The first version is kept in `demo/v1/` for reference and is not
rendered any more. Captions are Swedish (`sv`) and English (`en`); the app itself is in English. Silent by default.

    demo/render.sh                 # sv + en, 1920x1080, 30 fps -> out/demo/
    demo/render.sh --lang en       # one language
    demo/render.sh --sound         # add a quiet pad made by ffmpeg from sine waves (no samples)
    demo/render.sh --draft         # quick low-resolution check (960x540, 10 fps) -> out/demo/draft/
    demo/render.sh --storyboard FILE  # another storyboard
    demo/render.sh --src DIR       # copy the app from DIR (a consistent snapshot) instead of this checkout
    demo/render.sh --shots         # only the pictures of the main README -> docs/images/ (demo/shots.json)
    demo/render.sh --lang en --fps 8 --storyboard demo/readme.json --out FOLDER   # the film of the main README
    demo/render.sh --keep          # keep the temporary copy, frames and logs (path is printed)

Outputs in `out/demo/`: `millroom-demo-sv.mp4`, `millroom-demo-en.mp4` (H.264, yuv420p, faststart),
`millroom-demo-short-sv.mp4` / `-en.mp4` (about 20 s), `millroom-demo-poster-sv.png` / `-en.png`,
`millroom-demo-sv.gif` / `-en.gif` (`gif` in the storyboard; the main README shows the English one of
`demo/readme.json`, the Onefinity sign, copied to `docs/images/flow.gif`), `mcp-capture-<lang>.json` (the real call and answer shown in the chat) and `timeline-<lang>.json`.

Needs node 22+ (built-in `WebSocket`), ffmpeg with libx264, chromium, python3 and the built Rust core
(`rust/target/x86_64-unknown-linux-musl/release/millroom-core`). No packages are installed.
Every frame is captured on its own, so the result is the same on a slow or a fast machine. Chromium draws with the
graphics chip of the computer. Where that does not work, set `DEMO_GL=swiftshader` to draw in software, which is
much slower.

## What `render.sh` does

1. Copies the public app code (`scripts web docs research examples models inventory lua machine.json` and the
   Rust program) to a temporary folder. Nothing from `private/` or `out/`. Work in progress in `web/` cannot
   change a render half-way, and the workshop server on the LAN is never contacted. Build the app first:
   `npm --prefix frontend run build`.
2. Starts `scripts/millroom serve` from that copy on a free loopback port, with empty data.
   `demo/preflight.py` checks that the built app is there.
3. `demo/record.mjs` serves `demo/stage/` and the app on one origin (`demo/proxy.mjs`), drives Chromium over DevTools, and
   replaces `performance.now`, `Date` and `requestAnimationFrame` with a fake clock stepped by exactly 1/fps
   per frame. The app animates deterministically. At the scripted moment it **runs the real MCP server**
   (`scripts/millroom mcp`, tool `run_job`) against the local app and puts the real answer in the chat view. The
   job then appears in the app through the real live-preview stream, with no reload. `demo/proxy.mjs` answers every
   `/api/controller` call itself, as a simulated machine, so a recording can never reach a real one.
4. `demo/encode.mjs` encodes the frames with ffmpeg, makes the poster, the short version and the GIF.
5. Stops the server and deletes the temporary folder.

Useful while editing: `demo/render.sh --lang sv --from 20 --to 40 --every 5` records only those seconds,
every 5th frame, into `out/demo/frames-sv/` (no final encode).

## Change text

All words are in `demo/lang/sv.json` and `demo/lang/en.json`; scenes refer to them by key.
`prompt` is the text typed in the chat. The job that is really run is `demo/jobs/plate-clamp.json`: change the
sizes in both. `{line}`, `{result}`, `{nrounds}`, `{status}` and the like are filled in from the real answer. Add a language by copying a file
and passing `--lang xx`.

## Change scenes: `demo/storyboard.json`

Top level: `size`, `fps`, `series` (files in `demo/jobs/` saved as a series before the start), `open` (the program the app shows first, default `series/90/3`), `ready` (JS that
says the app is loaded), `chat` (the chat script), `scenes`, `poster` (`{scene, t}`), `short`
(`[{scene, from, to}]`, seconds inside scenes, cut from the main frames) and `gif` (`{width, fps, segments}`).

A scene runs `dur` seconds after the previous one. Times inside a scene are relative to its start.

| field | meaning |
| --- | --- |
| `frame` | `app`: the page the pointer and camera work in |
| `layers` | per layer `x y s o r` (position, scale, opacity, corner radius); `app`, `chat`. Moves smoothly from the previous scene over `trans` seconds |
| `cam` | camera keyframes `{t, rect:[x,y,w,h]}`, `{t, sel, pad, maxz}` or `{t, cx, cy, z}`; eased, `dur` is the move time |
| `pointer` | visible pointer: `{t, sel, text?, click?}` arrives at the element at `t`; a click really clicks 0.12 s later |
| `actions` | `click`, `set` (value), `hash`, `scrollTo`, `eval`, `scrub` (range input `from`/`to` 0..1 or `"cur"`, `dur`), `scroll` (`toSel`), and host actions below |
| `caps`, `badges` | captions and the orange label for sped-up scenes: `{t0, t1, key, vars?}`, for a badge also `y`. Captions live in a reserved strip under the picture, so they never cover content. `vars` is a call id (`c1`): `{line}`, `{finding}`, `{clearFrom}`, `{clearTo}`, `{result}` ... in the text come from that real answer |
| `card` | full-screen title or end card |

Host actions (run by `record.mjs`, flagged `"host": true`): `mcp` (run the real tool `tool` = `draft_nc`,
`preview_live` or `run_job` on `job` = a file in `demo/jobs/`, call id `id`, `jobBrief` = lang key for the job's
brief, `readyAt` = when the answer shows in the chat), `wait` (stop the video clock until a JS condition holds in
the app), `machine` (`set` the simulated machine:
`connected`, `run: {progress, clock}`), `post` (a job to an API path), `orbit` (a real mouse drag on a canvas), `wheel` (a real mouse wheel on a canvas).

The `chat` script blocks are `user` (typed), `asst` (`after` = a call id: shown when its answer is in), `tool`
(`call`, `compact`), `result` and `diff` (the real before/after NC lines of a `run_job` call).
The tool card shows the real arguments with long values replaced by a marked `…`.

The job `demo/jobs/plate-clamp.json` is the plate with the clamp `[44,54,0,56,70,8]`. Captions that state
Z5, 8 mm and the clamp size are written by hand: change them with the job.

## Honesty and privacy rules this video follows

- The chat is a clean reconstruction, but the call text and the answer come from the real run
  (`mcp-capture-<lang>.json`). The status stays BLOCKED on screen. Nothing suggests that the app starts the
  machine or approves machining; the ending says so.
- Send and Follow show a simulated machine and carry a label that says so.
- Sped-up or excerpted scenes carry an orange label (`badges`). Numbers on screen are the app's own.
- Synthetic jobs only. No files, names, serial numbers, network addresses, e-mail or postal addresses from
  `private/`. The fake clock also shows a fixed date. The saved capture replaces the local port in URLs.
- Check frames before publishing: `demo/render.sh --keep` and look at the extracted frames
  (`ffmpeg -i out/demo/millroom-demo-sv.mp4 -vf fps=1/3,scale=640:-1,tile=4x4 sheet.png`).

## Files

`render.sh` entry point · `record.mjs` recorder · `encode.mjs` ffmpeg · `proxy.mjs` one address and the simulated machine ·
`readme.json` film and `shots.mjs`, `shots.json` pictures for the main README · `preflight.py` is the app built ·
`jobs/` synthetic jobs sent to the real tools · `v1/` the first storyboard · `stage/` page that composes chat, app, captions, pointer and camera · `storyboard.json` · `lang/*.json`.
