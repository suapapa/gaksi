#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

SITE_DIR="${SITE_DIR:-site}"
WASM_TARGET="wasm32-unknown-unknown"
WASM_BIN="target/${WASM_TARGET}/release/gaksi_web.wasm"
SITE_CHARACTERS="${SITE_CHARACTERS:-}"

DO_WASM=1
DO_CHARS=1
for arg in "$@"; do
  case "$arg" in
    --wasm-only) DO_CHARS=0 ;;
    --characters-only) DO_WASM=0 ;;
    *)
      echo "Unknown option: $arg" >&2
      echo "Usage: $0 [--wasm-only | --characters-only]" >&2
      exit 2
      ;;
  esac
done

build_wasm() {
  if ! rustup target list --installed | grep -qx "$WASM_TARGET"; then
    echo "Missing Rust target '$WASM_TARGET'." >&2
    echo "Install it with: rustup target add $WASM_TARGET" >&2
    exit 1
  fi

  if ! command -v wasm-bindgen >/dev/null 2>&1; then
    local required_ver
    required_ver="$(awk '/name = "wasm-bindgen"/{getline; gsub(/"/, "", $3); print $3; exit}' Cargo.lock)"
    echo "Missing 'wasm-bindgen' CLI." >&2
    echo "Install it with: cargo install wasm-bindgen-cli --version ${required_ver:-0.2.130}" >&2
    exit 1
  fi

  echo "Building gaksi-web (${WASM_TARGET}, release)..."
  CARGO_PROFILE_RELEASE_STRIP=none cargo build --release --target "$WASM_TARGET" -p gaksi-web

  rm -rf "${SITE_DIR}/pkg"
  mkdir -p "${SITE_DIR}/pkg"

  echo "Generating wasm-bindgen JS/WASM bundle in ${SITE_DIR}/pkg..."
  wasm-bindgen \
    --target web \
    --no-typescript \
    --out-dir "${SITE_DIR}/pkg" \
    "$WASM_BIN"

  if command -v wasm-opt >/dev/null 2>&1; then
    echo "Optimizing WASM with wasm-opt..."
    wasm-opt -Oz \
      --enable-bulk-memory \
      --enable-nontrapping-float-to-int \
      --enable-sign-ext \
      --enable-mutable-globals \
      --enable-reference-types \
      -o "${SITE_DIR}/pkg/gaksi_web_bg.wasm.opt" \
      "${SITE_DIR}/pkg/gaksi_web_bg.wasm"
    mv "${SITE_DIR}/pkg/gaksi_web_bg.wasm.opt" "${SITE_DIR}/pkg/gaksi_web_bg.wasm"
  fi
}

build_characters() {
  echo "Packaging web character .gaksi files into ${SITE_DIR}/characters..."
  python3 - "$SITE_DIR" "$SITE_CHARACTERS" <<'PY'
import json
import re
import sys
import zipfile
from pathlib import Path

site_dir = Path(sys.argv[1])
filter_raw = sys.argv[2].strip()
filter_slugs = filter_raw.split() if filter_raw else None

chars_root = Path("assets/characters")
out_dir = site_dir / "characters"
out_dir.mkdir(parents=True, exist_ok=True)
for pattern in ("*.zip", "*.gaksi"):
    for old in out_dir.glob(pattern):
        old.unlink()

if not chars_root.is_dir():
    (out_dir / "index.json").write_text("[]\n", encoding="utf-8")
    sys.exit(0)

candidates = sorted(
    p for p in chars_root.iterdir()
    if p.is_dir() and (p / "model.yaml").is_file()
)
if filter_slugs is not None:
    by_name = {p.name: p for p in candidates}
    candidates = [by_name[s] for s in filter_slugs if s in by_name]

# Prefer rs-homin first as the default web demo character.
candidates.sort(key=lambda p: (0 if p.name == "rs-homin" else 1, p.name))

def extract_display_name(yaml_text: str, fallback: str) -> str:
    in_meta = False
    in_name = False
    names = {}
    for line in yaml_text.splitlines():
        if re.match(r"^\S", line):
            in_meta = line.startswith("meta:")
            in_name = False
            continue
        if in_meta and re.match(r"^  name:\s*$", line):
            in_name = True
            continue
        if in_name:
            if re.match(r"^  \S", line):
                in_name = False
                continue
            m = re.match(r"^    (ko|en|ja|zh):\s*(.+?)\s*$", line)
            if m:
                val = m.group(2).strip().strip("'\"")
                names[m.group(1)] = val
    return names.get("ko") or names.get("en") or fallback

index = []
for char_dir in candidates:
    slug = char_dir.name
    zip_name = f"{slug}.gaksi"
    zip_path = out_dir / zip_name
    model_yaml = (char_dir / "model.yaml").read_text(encoding="utf-8")

    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        zf.write(char_dir / "model.yaml", arcname=f"{slug}/model.yaml")
        parts_dir = char_dir / "parts"
        if parts_dir.is_dir():
            for part_file in sorted(parts_dir.rglob("*")):
                if not part_file.is_file():
                    continue
                if part_file.name.startswith("._") or part_file.name in {".DS_Store", "Thumbs.db"}:
                    continue
                rel = part_file.relative_to(char_dir)
                zf.write(part_file, arcname=f"{slug}/{rel.as_posix()}")

    size_kb = zip_path.stat().st_size / 1024.0
    print(f"  - {zip_path} ({size_kb:.1f} KiB)")
    index.append({
        "slug": slug,
        "name": extract_display_name(model_yaml, slug),
        "file": zip_name,
    })

(out_dir / "index.json").write_text(
    json.dumps(index, ensure_ascii=False, indent=2) + "\n",
    encoding="utf-8",
)
PY
}

if [[ "$DO_WASM" -eq 1 ]]; then
  build_wasm
fi

if [[ "$DO_CHARS" -eq 1 ]]; then
  build_characters
fi

echo "Site assets updated in ${SITE_DIR}/"
