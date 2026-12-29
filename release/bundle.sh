#!/usr/bin/env bash
# Builds Millroom as an app one downloads and double-clicks, from the public code. Nothing is uploaded.
# .github/workflows/release.yml runs it at every push to main, with VERSION edge, and at every tag.
#   release/bundle.sh PUBLIC_COPY VERSION OUT_FOLDER
# Needs zig and cargo-zigbuild (pip install ziglang cargo-zigbuild), rcodesign (cargo install apple-codesign), the Rust targets named below, ImageMagick and
# rsvg-convert, WebKitGTK 4.1 to link the Linux window with, and podman with qemu for the arm64 container.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
src="$(cd "$1" && pwd)"; version="$2"; mkdir -p "$3"; out="$(cd "$3" && pwd)"
[ -z "$(ls -A "$out")" ] || { echo "$out is not empty" >&2; exit 2; }
# The version of Rust that rust/ asks for: cargo is called from the folder above, where it would not be found.
export RUSTUP_TOOLCHAIN="$(sed -n 's/^channel = "\(.*\)"/\1/p' "$src/rust/rust-toolchain.toml")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$src/rust/target}"
export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo/registry/src=/cargo --remap-path-prefix=$src=/millroom"
stage="$(mktemp -d)"; trap 'rm -rf "$stage"' EXIT
number="$(sed -n 's/^version = "\(.*\)"/\1/p' "$src/rust/Cargo.toml" | head -1)" # macOS wants a number, also for edge
linux=x86_64-unknown-linux-musl; arm=aarch64-unknown-linux-musl; windows=x86_64-pc-windows-gnu; desktop=x86_64-unknown-linux-gnu
build() { cargo zigbuild --release --locked --manifest-path rust/Cargo.toml "$@"; }
built() { echo "$CARGO_TARGET_DIR/$1/release/$2"; }
cd "$src"
npm --prefix frontend ci --no-audit --no-fund
npm --prefix frontend run build
node "$here/licenses.mjs" "$src" > RUST_LICENSES.txt

# The icon, for Windows as a resource and for macOS as .icns (PNG pictures in a plain container).
for size in 16 32 48 128 256 512 1024; do rsvg-convert -w $size -h $size rust/window/icon.svg -o "$stage/$size.png"; done
"$(command -v magick || command -v convert)" "$stage"/{16,32,48,256}.png "$stage/icon.ico"
python3 - "$stage" <<'PY'
import pathlib, sys
at = pathlib.Path(sys.argv[1])
parts = [(kind + len(raw := (at / f"{size}.png").read_bytes()).__add__(8).to_bytes(4, "big") + raw)
         for kind, size in ((b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024))]
body = b"".join(parts)
(at / "icon.icns").write_bytes(b"icns" + (len(body) + 8).to_bytes(4, "big") + body)
(at / "icon.rc").write_text('1 ICON "icon.ico"\n')
PY
(cd "$stage" && python3 -m ziglang rc /:auto-includes none icon.rc icon.res)

# The window of Windows and Linux is packed with the app's files. That of macOS is part of the program.
build --target "$desktop.2.35" -p millroom-window
on_windows() { RUSTFLAGS="$RUSTFLAGS -Clink-arg=$stage/icon.res" build --target $windows "$@"; }
on_windows -p millroom-window
mkdir "$stage/on-linux" "$stage/on-windows"
cp "$(built $desktop millroom-window)" "$stage/on-linux/"
cp "$(built $windows millroom-window.exe)" "$stage/on-windows/"
loader="$(dirname "$(cargo metadata --locked --format-version 1 --manifest-path rust/Cargo.toml |
  python3 -c 'import json,sys; print(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"] == "webview2-com-sys"))')")"
cp "$loader/x64/WebView2Loader.dll" "$stage/on-windows/"
build --target $linux -p millroom-server
"$(built $linux millroom)" pack . "$stage/linux.pack" "$stage/on-linux"
"$(built $linux millroom)" pack . "$stage/windows.pack" "$stage/on-windows"
"$(built $linux millroom)" pack . "$stage/mac.pack"
node "$here/macstubs.mjs" "$stage/macos"
# The containers have no window. arm64 is for a Mac with an Apple processor and a Raspberry Pi.
mkdir -p "$stage/docker/bin/amd64" "$stage/docker/bin/arm64"
MILLROOM_BUNDLE="$stage/mac.pack" build --target $linux -p millroom-server --features bundle
cp "$(built $linux millroom)" "$stage/docker/bin/amd64/"
MILLROOM_BUNDLE="$stage/mac.pack" build --target $arm -p millroom-server --features bundle
cp "$(built $arm millroom)" "$stage/docker/bin/arm64/"
MILLROOM_BUNDLE="$stage/linux.pack" build --target $linux -p millroom-server --features bundle
MILLROOM_BUNDLE="$stage/windows.pack" on_windows -p millroom-server --features bundle
# Without the first setting it would only open on the newest macOS.
MACOSX_DEPLOYMENT_TARGET=11.0 MILLROOM_BUNDLE="$stage/mac.pack" SDKROOT="$stage/macos" build --target universal2-apple-darwin -p millroom-server --features bundle

papers() { cp "$here/START.txt" README.md THIRD_PARTY.md RUST_LICENSES.txt "$1/"; [ ! -f LICENSE ] || cp LICENSE "$1/"; }
clean() { if grep -aqE "$HOME|$(id -un)@" "$1"; then echo "$1 names this computer" >&2; exit 1; fi; }
name="Millroom-$version"; mkdir "$stage/$name-windows" "$stage/$name-mac" "$stage/$name-linux"
cp "$(built $windows millroom.exe)" "$stage/$name-windows/Millroom.exe"
cp "$(built $linux millroom)" "$stage/$name-linux/millroom"
app="$stage/$name-mac/Millroom.app/Contents"; mkdir -p "$app/MacOS" "$app/Resources"
cp "$(built universal2-apple-darwin millroom)" "$app/MacOS/Millroom"
cp "$stage/icon.icns" "$app/Resources/"
sed "s/VERSION/$number/" "$here/Info.plist" > "$app/Info.plist"
chmod 755 "$app/MacOS/Millroom" "$stage/$name-linux/millroom"
# Not a developer signature, only a whole one: without it macOS calls a downloaded app damaged on Apple processors.
rcodesign sign "$stage/$name-mac/Millroom.app"
clean "$stage/$name-windows/Millroom.exe"; clean "$stage/$name-linux/millroom"; clean "$app/MacOS/Millroom"
for system in windows mac linux; do papers "$stage/$name-$system"; done
cd "$stage"
for system in windows mac; do
  python3 -c 'import shutil,sys; shutil.make_archive(sys.argv[1], "zip", ".", sys.argv[2])' "$out/$name-$system" "$name-$system"
done
tar --sort=name --owner=0 --group=0 --numeric-owner -czf "$out/$name-linux.tar.gz" "$name-linux"
clean "$stage/docker/bin/amd64/millroom"; clean "$stage/docker/bin/arm64/millroom"
cp "$here/docker/Dockerfile" "$src/LICENSE" "$src/THIRD_PARTY.md" "$src/RUST_LICENSES.txt" docker/
image="ghcr.io/jonatanjacobsson/millroom:$version"
for arch in amd64 arm64; do
  podman build --quiet --format docker --platform "linux/$arch" --build-arg "VERSION=$version" -t "$image" docker
  podman save --format docker-archive "$image" | gzip -9 > "$out/$name-docker-$arch.tar.gz"
done
sed "s/:VERSION/:$version/" "$here/docker/compose.yaml" > "$out/compose.yaml"
(cd "$out" && sha256sum * > SHA256SUMS && cat SHA256SUMS && ls -la)
