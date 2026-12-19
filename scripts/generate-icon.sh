#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SVG_PATH="$ROOT_DIR/packaging/macos/app-icon.svg"
PNG_PATH="$ROOT_DIR/packaging/macos/app-icon.png"
OUT_ICNS="$ROOT_DIR/packaging/macos/AppIcon.icns"
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"

render_svg_master() {
  local dest="$1"
  if [[ -x "$CHROME" ]]; then
    "$CHROME" --headless --disable-gpu --hide-scrollbars \
      --default-background-color=00000000 \
      --window-size=1024,1024 \
      --screenshot="$dest" \
      "file://$SVG_PATH" >/dev/null
  elif command -v rsvg-convert >/dev/null 2>&1; then
    rsvg-convert -w 1024 -h 1024 "$SVG_PATH" -o "$dest"
  else
    return 1
  fi
}

if [[ -f "$SVG_PATH" ]]; then
  if render_svg_master "$PNG_PATH"; then
    echo "Rendered $PNG_PATH from $SVG_PATH"
  elif [[ -f "$PNG_PATH" ]]; then
    echo "No SVG renderer found; using existing $PNG_PATH" >&2
  else
    echo "Missing SVG renderer and $PNG_PATH" >&2
    exit 1
  fi
elif [[ ! -f "$PNG_PATH" ]]; then
  echo "Missing icon source: $SVG_PATH or $PNG_PATH" >&2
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
    magick "$PNG_PATH" -resize "${size}x${size}" "PNG32:$dest"
  elif command -v sips >/dev/null 2>&1; then
    sips -z "$size" "$size" "$PNG_PATH" --out "$dest" >/dev/null
  else
    echo "Neither magick nor sips is installed." >&2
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
