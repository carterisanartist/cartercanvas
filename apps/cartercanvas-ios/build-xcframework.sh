#!/usr/bin/env bash
# Builds the CarterCanvas engine (this crate) as a static library for iOS devices and the
# simulator, and packages it with its C header as xcode/Frameworks/CarterCanvasEngine.xcframework.
#
#   build-xcframework.sh [debug|release] [all|sim|device]
#
# Xcode runs this as a pre-build phase (xcode/project.yml); it also runs standalone.
set -euo pipefail

PROFILE="${1:-debug}"
SLICES="${2:-all}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
# Where cargo puts the libraries: CARGO_TARGET_DIR (relative to the workspace) when set.
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
[[ "$TARGET_DIR" == /* ]] || TARGET_DIR="$ROOT/$TARGET_DIR"
OUT="$HERE/xcode/Frameworks/CarterCanvasEngine.xcframework"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-17.0}"

# Xcode's build phases run with a minimal PATH.
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
# Xcode exports SDK and arch settings that would leak into the host-side build scripts of
# dependencies (cc, cmake): clear them so each target picks its own SDK.
unset SDKROOT PLATFORM_NAME ARCHS CC CXX LD LIBRARY_PATH MACOSX_DEPLOYMENT_TARGET 2>/dev/null || true

# The craft-fonts build input (https://github.com/storytold/craft-fonts) embeds the CJK, Arabic,
# Thai and other UI faces. iOS has no drawable system Chinese font (PingFang is `hvgl`-only), so
# the app needs it: a checkout beside this repository is used unless CRAFT_FONTS_DIR names one.
if [[ -z "${CRAFT_FONTS_DIR:-}" && -f "$ROOT/../craft-fonts/fonts/manifest.txt" ]]; then
  CRAFT_FONTS_DIR="$(cd "$ROOT/../craft-fonts" && pwd)"
fi
if [[ -n "${CRAFT_FONTS_DIR:-}" ]]; then
  export CRAFT_FONTS_DIR
  echo "› craft-fonts: $CRAFT_FONTS_DIR"
else
  echo "warning: building without craft-fonts: Chinese text will not render. Clone https://github.com/storytold/craft-fonts beside this repository or set CRAFT_FONTS_DIR." >&2
fi

# The carterware brand faces (IBM Plex, Outfit) are not in this repository: fetch them, pinned and
# hash-checked, into carterware-fonts beside it (or CARTERWARE_FONTS_DIR). Release builds refuse to
# ship without them; debug builds fall back to the bundled faces when offline.
CARTERWARE_FONTS_DIR="${CARTERWARE_FONTS_DIR:-$ROOT/../carterware-fonts}"
if "$HERE/tools/fetch-brand-fonts.sh" "$CARTERWARE_FONTS_DIR"; then
  CARTERWARE_FONTS_DIR="$(cd "$CARTERWARE_FONTS_DIR" && pwd)"
  export CARTERWARE_FONTS_DIR
else
  echo "warning: the carterware brand faces could not be fetched; the interface falls back to the bundled faces." >&2
  unset CARTERWARE_FONTS_DIR
fi
[[ "$PROFILE" == release ]] && export CARTERWARE_FONTS_REQUIRED=1

case "$PROFILE" in
  debug) CARGO_PROFILE=(); DIR=debug ;;
  release) CARGO_PROFILE=(--release); DIR=release ;;
  *) echo "profile must be debug or release" >&2; exit 2 ;;
esac

targets=()
case "$SLICES" in
  all) targets=(aarch64-apple-ios aarch64-apple-ios-sim) ;;
  sim) targets=(aarch64-apple-ios-sim) ;;
  device) targets=(aarch64-apple-ios) ;;
  *) echo "slices must be all, sim or device" >&2; exit 2 ;;
esac

cd "$ROOT"
for t in "${targets[@]}"; do
  echo "› cargo build $PROFILE for $t"
  if [[ "$PROFILE" == debug && "$t" == aarch64-apple-ios && "${CC_DEVICE_DEBUG:-0}" != 1 ]]; then
    # A debug build on a phone or iPad is for trying the app, so it runs at release speed: the
    # workspace's dev profile is opt-level 1 with debug assertions (which also turn on per-frame
    # developer checks), far slower than what people get. Build scripts keep their own
    # build-override profile, so switching between Simulator and device rebuilds nothing extra.
    # CC_DEVICE_DEBUG=1 keeps the plain dev profile for stepping through code on a device.
    CARGO_PROFILE_DEV_OPT_LEVEL=3 CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false CARGO_PROFILE_DEV_OVERFLOW_CHECKS=false \
      cargo build -p cartercanvas-ios --lib --target "$t"
  else
    cargo build -p cartercanvas-ios --lib --target "$t" ${CARGO_PROFILE[@]+"${CARGO_PROFILE[@]}"}
  fi
done

HEADERS="$(mktemp -d)"
trap 'rm -rf "$HEADERS"' EXIT
cp "$HERE/include/cartercanvas.h" "$HERE/include/module.modulemap" "$HEADERS/"

# Package the slices just built plus any other slice already built for this profile: Xcode checks
# that the framework has the destination's library before this script runs, so a framework with
# only the Simulator slice fails the next device build or archive (and the reverse).
pack=()
for t in aarch64-apple-ios aarch64-apple-ios-sim; do
  lib="$TARGET_DIR/$t/$DIR/libcartercanvas_ios.a"
  if [[ " ${targets[*]} " == *" $t "* ]]; then
    [[ -f "$lib" ]] || { echo "missing $lib" >&2; exit 1; }
    pack+=("$t")
  elif [[ -f "$lib" ]]; then
    pack+=("$t")
  fi
done
args=()
for t in "${pack[@]}"; do
  args+=(-library "$TARGET_DIR/$t/$DIR/libcartercanvas_ios.a" -headers "$HEADERS")
done

# Only replace the framework when a library changed, so Xcode doesn't relink for nothing.
STAMP="$HERE/xcode/Frameworks/.engine-stamp"
new_stamp="$(for t in "${pack[@]}"; do lib="$TARGET_DIR/$t/$DIR/libcartercanvas_ios.a"; echo "$lib $(stat -f '%m %z' "$lib")"; done; shasum "$HERE/include/"* | cut -d' ' -f1)"
if [[ -d "$OUT" && -f "$STAMP" && "$(cat "$STAMP")" == "$new_stamp" ]]; then
  echo "› $OUT is up to date"
  exit 0
fi
rm -rf "$OUT"
mkdir -p "$(dirname "$OUT")"
xcodebuild -create-xcframework "${args[@]}" -output "$OUT" >/dev/null
echo "$new_stamp" > "$STAMP"
echo "› wrote $OUT"
