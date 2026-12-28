#!/usr/bin/env bash
# One command: render the Millroom demo videos from a clean start.
#
#   demo/render.sh                      # Swedish and English, 1080p30, into out/demo/
#   demo/render.sh --lang sv            # one language
#   demo/render.sh --from 20 --to 40    # record only these seconds (preview, no final encode)
#   demo/render.sh --sound              # add a quiet synthetic pad made by ffmpeg
#   demo/render.sh --draft              # quick low-resolution check: 960x540, 10 fps, into out/demo/draft/
#   demo/render.sh --shots              # only the pictures of the README, into docs/images/
#   demo/render.sh --keep               # keep the temporary copy and frames for inspection
#   demo/render.sh --src DIR            # copy the app from DIR instead of this checkout
#
# The app is copied to a temporary folder first, so work in progress in web/ or scripts/ cannot
# change a render half-way and the workshop server on the LAN is never touched. The local server
# listens on a free loopback port, uses empty data and is stopped at the end.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
LANGS="sv en"; FPS=30; DRAFT=0; STORY="demo/storyboard.json"; REC_EXTRA=(); SOUND=""; SHOTS=0; KEEP=0; FROM=""; TO=""; EVERY=""; OUT="$ROOT/out/demo"; SRC="$ROOT"
while [ $# -gt 0 ]; do
  case "$1" in
    --lang) case "$2" in both) LANGS="sv en";; *) LANGS="$2";; esac; shift 2;;
    --fps) FPS="$2"; shift 2;;
    --sound) SOUND="--sound"; shift;;
    --keep) KEEP=1; shift;;
    --shots) SHOTS=1; LANGS=en; shift;;
    --from) FROM="$2"; shift 2;;
    --to) TO="$2"; shift 2;;
    --every) EVERY="$2"; shift 2;;
    --out) OUT="$2"; shift 2;;
    --draft) DRAFT=1; shift;;
    --storyboard) STORY="$2"; shift 2;;
    --src) SRC="$(cd "$2" && pwd)"; shift 2;;
    -h|--help) sed -n 2,14p "$0"; exit 0;;
    *) echo "unknown option $1" >&2; exit 2;;
  esac
done
[ "$DRAFT" = 1 ] && { FPS=10; REC_EXTRA=(--scale 0.5 --quality 70); OUT="$OUT/draft"; }
for tool in node ffmpeg chromium python3; do command -v "$tool" >/dev/null || { echo "missing $tool" >&2; exit 2; }; done
CORE="rust/target/x86_64-unknown-linux-musl/release/millroom"
[ -x "$SRC/$CORE" ] || { echo "missing $CORE (build the Rust program first)" >&2; exit 2; }

TMP="$(mktemp -d "${TMPDIR:-/tmp}/millroom-demo.XXXXXX")"
PIDS=()
cleanup() {
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill "$p" 2>/dev/null || true; done
  wait 2>/dev/null || true
  if [ "$KEEP" = 1 ]; then echo "kept $TMP"; else rm -rf "$TMP"; fi
}
trap cleanup EXIT INT TERM
mkdir -p "$OUT"

free_port() { python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])'; }

for L in $LANGS; do
  R="$TMP/$L/app"; mkdir -p "$R/out" "$R/rust/target/x86_64-unknown-linux-musl/release"
  # Public application code only: no private/, no out/ data, no databases.
  for d in scripts web docs research examples models inventory lua; do cp -r "$SRC/$d" "$R/"; done
  cp "$SRC/machine.json" "$R/"; cp "$SRC/$CORE" "$R/$CORE"
  PORT="$(free_port)"
  (cd "$R" && exec scripts/millroom serve --port "$PORT" >"$TMP/$L/server.log" 2>&1) &
  PIDS+=($!)
  echo "$PORT" > "$TMP/$L/port"
  for i in $(seq 1 50); do curl -sf "http://127.0.0.1:$PORT/api/live" >/dev/null && break; sleep 0.2; done
  curl -sf "http://127.0.0.1:$PORT/api/live" >/dev/null || { echo "server for $L did not start" >&2; cat "$TMP/$L/server.log" >&2; exit 1; }
  python3 demo/preflight.py "http://127.0.0.1:$PORT"
done

if [ "$SHOTS" = 1 ]; then
  node demo/shots.mjs --workshop "http://127.0.0.1:$PORT" --out docs/images
  exit
fi

REC=()
for L in $LANGS; do
  PORT="$(cat "$TMP/$L/port")"
  mkdir -p "$TMP/$L/frames"
  EXTRA=()
  [ -n "$FROM" ] && EXTRA+=(--from "$FROM"); [ -n "$TO" ] && EXTRA+=(--to "$TO"); [ -n "$EVERY" ] && EXTRA+=(--every "$EVERY")
  node demo/record.mjs --workshop "http://127.0.0.1:$PORT" --root "$TMP/$L/app" --lang "$L" --fps "$FPS" \
    --out "$TMP/$L/frames" --storyboard "$STORY" "${REC_EXTRA[@]}" "${EXTRA[@]}" 2>"$TMP/$L/record.log" &
  REC+=($!)
done
FAIL=0
for i in "${!REC[@]}"; do
  wait "${REC[$i]}" || FAIL=1
done
for L in $LANGS; do tail -n 3 "$TMP/$L/record.log"; done
[ "$FAIL" = 0 ] || { echo "recording failed; see $TMP/*/record.log (use --keep)" >&2; KEEP=1; for L in $LANGS; do cat "$TMP/$L/record.log" >&2; done; exit 1; }

if [ -n "$FROM$TO$EVERY" ]; then
  for L in $LANGS; do mkdir -p "$OUT/frames-$L"; rm -f "$OUT/frames-$L"/*.jpg; cp "$TMP/$L/frames"/*.jpg "$OUT/frames-$L/"; done
  echo "partial render: frames in $OUT/frames-*"; exit 0
fi
for L in $LANGS; do
  cp "$TMP/$L/mcp-capture-$L.json" "$TMP/$L/timeline-$L.json" "$OUT/" 2>/dev/null || true
  node demo/encode.mjs --lang "$L" --frames "$TMP/$L/frames" --timeline "$TMP/$L/timeline-$L.json" --fps "$FPS" --out "$OUT" --storyboard "$STORY" $SOUND
done
ls -la "$OUT"
