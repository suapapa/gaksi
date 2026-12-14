#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SVG_PATH="$ROOT_DIR/packaging/macos/app-icon.svg"
OUT_ICNS="$ROOT_DIR/packaging/macos/AppIcon.icns"

if [[ ! -f "$SVG_PATH" ]]; then
  echo "Missing icon source: $SVG_PATH" >&2
  exit 1
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
ICONSET="$TMP_DIR/AppIcon.iconset"
mkdir -p "$ICONSET"

render_png() {
  local size="$1"
  local dest="$2"
  if command -v magick >/dev/null 2>&1; then
    magick -background none "$SVG_PATH" -resize "${size}x${size}" "PNG32:$dest"
  elif command -v rsvg-convert >/dev/null 2>&1; then
    rsvg-convert -w "$size" -h "$size" "$SVG_PATH" -o "$dest"
  else
    echo "Neither magick nor rsvg-convert is installed." >&2
    exit 1
  fi
}

render_png 16   "$ICONSET/icon_16x16.png"
render_png 32   "$ICONSET/icon_16x16@2x.png"
render_png 32   "$ICONSET/icon_32x32.png"
render_png 64   "$ICONSET/icon_32x32@2x.png"
render_png 128  "$ICONSET/icon_128x128.png"
render_png 256  "$ICONSET/icon_128x128@2x.png"
render_png 256  "$ICONSET/icon_256x256.png"
render_png 512  "$ICONSET/icon_256x256@2x.png"
render_png 512  "$ICONSET/icon_512x512.png"
render_png 1024 "$ICONSET/icon_512x512@2x.png"

iconutil -c icns "$ICONSET" -o "$OUT_ICNS"
echo "Generated $OUT_ICNS"
