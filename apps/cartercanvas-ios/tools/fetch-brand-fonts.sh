#!/usr/bin/env bash
# Fills a carterware-fonts checkout with the brand faces pinned in ../brand-fonts.txt (IBM Plex Sans,
# IBM Plex Mono, Outfit and their SIL OFL licences), each checked against its sha256. Files already
# there with the right hash are kept, so it is cheap to run before every build.
#
#   fetch-brand-fonts.sh [dir]     (default: carterware-fonts beside this repository)
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP="$(cd "$HERE/.." && pwd)"
ROOT="$(cd "$APP/../.." && pwd)"
PINS="$APP/brand-fonts.txt"
DEST="${1:-${CARTERWARE_FONTS_DIR:-$ROOT/../carterware-fonts}}"
mkdir -p "$DEST"
DEST="$(cd "$DEST" && pwd)"

sha() { shasum -a 256 "$1" | cut -d' ' -f1; }
trim() { local s="$1"; s="${s#"${s%%[![:space:]]*}"}"; printf '%s' "${s%"${s##*[![:space:]]}"}"; }

fetched=0
while IFS='|' read -r role file hash url; do
  role="$(trim "$role")"
  [[ -z "$role" || "$role" == \#* ]] && continue
  file="$(trim "$file")"; hash="$(trim "$hash")"; url="$(trim "$url")"
  case "$file" in /*|*..*) echo "error: $PINS: $file must stay inside the fonts folder" >&2; exit 1 ;; esac
  path="$DEST/$file"
  if [[ -f "$path" && "$(sha "$path")" == "$hash" ]]; then
    continue
  fi
  mkdir -p "$(dirname "$path")"
  tmp="$(mktemp "$DEST/.fetch.XXXXXX")"
  if ! curl -fsSL --retry 3 -A "Photocraft-dev" -o "$tmp" "$url"; then
    rm -f "$tmp"
    echo "error: downloading $url failed" >&2
    exit 1
  fi
  got="$(sha "$tmp")"
  if [[ "$got" != "$hash" ]]; then
    rm -f "$tmp"
    echo "error: $url has sha256 $got, expected $hash (the pin in $PINS)" >&2
    exit 1
  fi
  mv -f "$tmp" "$path"
  echo "› $role: $file"
  fetched=$((fetched + 1))
done < "$PINS"

cp "$PINS" "$DEST/manifest.txt"
cat > "$DEST/README.md" <<'EOF'
# carterware-fonts

The carterware brand faces (IBM Plex Sans, IBM Plex Mono, Outfit), unmodified, under the SIL Open
Font License 1.1 (the licence sits beside each family). The apps embed them at build time when
`CARTERWARE_FONTS_DIR` names this folder; `manifest.txt` lists every file with its sha256 and its
pinned source. Refresh with `apps/<app>-ios/tools/fetch-brand-fonts.sh` from the app's repository.
EOF
echo "› carterware-fonts: $DEST ($fetched downloaded)"
