#!/usr/bin/env bash
# Record the App Review walkthrough (CarterCanvasUITests/ReviewWalkthroughTests) as an MP4.
#
#   tools/review-video.sh [device|iphone|<simulator UDID or name>] [output.mp4]
#
# `device` runs on the connected iPhone (unlocked, Auto-Lock off for the run); App Review asks for a
# recording from a physical device. The walkthrough opens Van Gogh's "Wheat Field with Cypresses"
# (The Met, CC0), which this script downloads once, checks and copies into the app's Documents.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
XCODE="$HERE/../xcode"
WHICH="${1:-device}"
OUT="${2:-$HERE/../target/review-video/CarterCanvas.mp4}"
BUNDLE=com.carterware.cartercanvas
PHOTO_NAME="Wheat Field with Cypresses.jpg"
PHOTO_URL="https://upload.wikimedia.org/wikipedia/commons/0/0b/Wheat_Field_with_Cypresses_MET_DT1567.jpg"
PHOTO_SHA256=60dd5df0617da232cc02425acf0d52fa7abfe604a13ad02b3a82020acfc341e5
CACHE="$HERE/../target/review-video"
PHOTO="$CACHE/$PHOTO_NAME"
DERIVED="$XCODE/build/ReviewDerivedData"
RESULT="$CACHE/CarterCanvasReview.xcresult"

mkdir -p "$CACHE" "$(dirname "$OUT")"
if [[ ! -f "$PHOTO" ]] || [[ "$(shasum -a 256 "$PHOTO" | cut -d' ' -f1)" != "$PHOTO_SHA256" ]]; then
  curl -fsSL -A "Photocraft-dev" -o "$PHOTO.part" "$PHOTO_URL"
  got="$(shasum -a 256 "$PHOTO.part" | cut -d' ' -f1)"
  if [[ "$got" != "$PHOTO_SHA256" ]]; then
    rm -f "$PHOTO.part"
    echo "the downloaded photo's sha256 is $got, expected $PHOTO_SHA256" >&2
    exit 1
  fi
  mv "$PHOTO.part" "$PHOTO"
fi

if [[ "$WHICH" == device ]]; then
  # devicectl's id (for install and copy) and the hardware UDID (for xcodebuild) of the iPhone
  # named by REVIEW_DEVICE, or else the first reachable one
  LIST="$(mktemp)"
  xcrun devicectl list devices --json-output "$LIST" >/dev/null
  read -r DEVICE UDID < <(python3 - "$LIST" "${REVIEW_DEVICE:-}" <<'EOF'
import json, sys
want = sys.argv[2]
for d in json.load(open(sys.argv[1]))['result']['devices']:
    hw = d.get('hardwareProperties', {})
    name = d.get('deviceProperties', {}).get('name', '')
    reachable = d.get('connectionProperties', {}).get('tunnelState') != 'unavailable'
    if hw.get('deviceType') == 'iPhone' and (want in (name, d['identifier'], hw.get('udid')) if want else reachable):
        print(d['identifier'], hw['udid']); sys.exit(0)
sys.exit(f'no iPhone named {want}' if want else 'no reachable iPhone (unlock it and keep it on the same network)')
EOF
)
  rm -f "$LIST"
  DEST="id=$UDID"
  PRODUCTS="$DERIVED/Build/Products/Debug-iphoneos"
else
  [[ "$WHICH" == iphone ]] && WHICH="iPhone 17 Pro Max"
  UDID="$(xcrun simctl list devices available -j | python3 -c "
import json, sys
want = sys.argv[1]
for runtime, devs in json.load(sys.stdin)['devices'].items():
    for d in devs:
        if d['udid'] == want or d['name'] == want:
            print(d['udid']); sys.exit(0)
sys.exit('no simulator named ' + want)
" "$WHICH")"
  DEST="platform=iOS Simulator,id=$UDID"
  PRODUCTS="$DERIVED/Build/Products/Debug-iphonesimulator"
  xcrun simctl boot "$UDID" 2>/dev/null || true
  xcrun simctl bootstatus "$UDID" -b >/dev/null
fi

# Xcode checks the engine framework for the destination's library before its pre-build phase
# can build it, so build that slice first.
if [[ "$WHICH" == device ]]; then SLICE=device; else SLICE=sim; fi
"$HERE/../build-xcframework.sh" debug "$SLICE"

cd "$XCODE"
xcodegen generate --quiet
xcodebuild build-for-testing -project CarterCanvas.xcodeproj -scheme CarterCanvasReview -destination "$DEST" \
  -derivedDataPath "$DERIVED" -allowProvisioningUpdates -quiet

if [[ "$WHICH" == device ]]; then
  xcrun devicectl device install app --device "$DEVICE" "$PRODUCTS/CarterCanvas.app" >/dev/null
  xcrun devicectl device copy to --device "$DEVICE" --domain-type appDataContainer --domain-identifier "$BUNDLE" \
    --source "$PHOTO" --destination "Documents/$PHOTO_NAME" >/dev/null
else
  xcrun simctl install "$UDID" "$PRODUCTS/CarterCanvas.app"
  DOCS="$(xcrun simctl get_app_container "$UDID" "$BUNDLE" data)/Documents"
  mkdir -p "$DOCS"
  cp "$PHOTO" "$DOCS/$PHOTO_NAME"
fi

rm -rf "$RESULT"
xcodebuild test-without-building -project CarterCanvas.xcodeproj -scheme CarterCanvasReview -destination "$DEST" \
  -derivedDataPath "$DERIVED" -resultBundlePath "$RESULT" -quiet

# the recording, with the share sheet's suggested contacts blurred
python3 "$HERE/redact-share-sheet.py" "$RESULT" "$OUT"
echo "$OUT"
