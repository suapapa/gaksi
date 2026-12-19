#!/usr/bin/env bash
# Update Casks/gaksi.rb in suapapa/homebrew-tools for a published GitHub Release.
#
# Usage:
#   ./scripts/update-homebrew-cask.sh <version> <arm64-dmg> [x86_64-dmg]
#
# Modes:
#   - CI remote mode (default): requires GH_TOKEN or HOMEBREW_TAP_GITHUB_TOKEN with
#     write access to suapapa/homebrew-tools.
#   - Local tap mode (LOCAL_TAP_DIR=../homebrew-tools): updates an existing local clone
#     directly using your configured git identity (set NO_PUSH=1 to skip git push).
set -euo pipefail

if [ "${1:-}" = "" ] || [ "${2:-}" = "" ]; then
  echo "Usage: $0 <version> <arm64-dmg> [x86_64-dmg]" >&2
  exit 1
fi

VERSION="${1#v}"
ARM_DMG="$2"
INTEL_DMG="${3:-}"
TAP_REPO="suapapa/homebrew-tools"

if [ ! -f "$ARM_DMG" ]; then
  echo "arm64 DMG not found: $ARM_DMG" >&2
  exit 1
fi

ARM_SHA="$(shasum -a 256 "$ARM_DMG" | awk '{print $1}')"
INTEL_SHA=""
if [ -n "$INTEL_DMG" ]; then
  if [ ! -f "$INTEL_DMG" ]; then
    echo "x86_64 DMG not found: $INTEL_DMG" >&2
    exit 1
  fi
  INTEL_SHA="$(shasum -a 256 "$INTEL_DMG" | awk '{print $1}')"
fi

write_cask() {
  local dest="$1"
  if [ -n "$INTEL_SHA" ]; then
    cat >"$dest" <<EOF
# typed: false
# frozen_string_literal: true

cask "gaksi" do
  arch arm: "arm64", intel: "x86_64"

  version "${VERSION}"
  sha256 arm:   "${ARM_SHA}",
         intel: "${INTEL_SHA}"

  url "https://github.com/suapapa/gaksi/releases/download/v#{version}/Gaksi-#{version}-#{arch}.dmg"
  name "Gaksi"
  desc "Live2D-style transparent desktop avatar overlay for macOS"
  homepage "https://github.com/suapapa/gaksi"

  depends_on macos: :ventura

  app "Gaksi.app"
  binary "#{appdir}/Gaksi.app/Contents/MacOS/gaksi"

  zap trash: [
    "~/Library/Application Support/dev.homin.gaksi",
    "~/Library/Caches/dev.homin.gaksi",
    "~/Library/Preferences/dev.homin.gaksi.plist",
  ]
end
EOF
  else
    cat >"$dest" <<EOF
# typed: false
# frozen_string_literal: true

cask "gaksi" do
  version "${VERSION}"
  sha256 "${ARM_SHA}"

  url "https://github.com/suapapa/gaksi/releases/download/v#{version}/Gaksi-#{version}-arm64.dmg"
  name "Gaksi"
  desc "Live2D-style transparent desktop avatar overlay for macOS"
  homepage "https://github.com/suapapa/gaksi"

  depends_on macos: :ventura
  depends_on arch: :arm64

  app "Gaksi.app"
  binary "#{appdir}/Gaksi.app/Contents/MacOS/gaksi"

  zap trash: [
    "~/Library/Application Support/dev.homin.gaksi",
    "~/Library/Caches/dev.homin.gaksi",
    "~/Library/Preferences/dev.homin.gaksi.plist",
  ]
end
EOF
  fi
}

if [ -n "${LOCAL_TAP_DIR:-}" ]; then
  if [ ! -e "${LOCAL_TAP_DIR}/.git" ]; then
    echo "LOCAL_TAP_DIR is not a git repository: ${LOCAL_TAP_DIR}" >&2
    exit 1
  fi

  mkdir -p "${LOCAL_TAP_DIR}/Casks"
  CASK_PATH="${LOCAL_TAP_DIR}/Casks/gaksi.rb"
  write_cask "$CASK_PATH"
  ruby -c "$CASK_PATH" >/dev/null

  if [ -f "${LOCAL_TAP_DIR}/Casks/ravatar.rb" ]; then
    git -C "$LOCAL_TAP_DIR" rm -f Casks/ravatar.rb
  fi
  git -C "$LOCAL_TAP_DIR" add Casks/gaksi.rb
  if git -C "$LOCAL_TAP_DIR" diff --cached --quiet; then
    echo "homebrew-tools cask already up to date for gaksi ${VERSION}"
    exit 0
  fi

  git -C "$LOCAL_TAP_DIR" commit -m "Brew cask update for gaksi version v${VERSION}"
  if [ "${NO_PUSH:-0}" != "1" ]; then
    git -C "$LOCAL_TAP_DIR" push origin HEAD:main
  fi
  echo "Updated ${LOCAL_TAP_DIR}/Casks/gaksi.rb to v${VERSION}"
  exit 0
fi

# Prefer an explicit tap token. An empty GH_TOKEN env (common when a missing
# Actions secret expands to "") would otherwise block gh from falling back.
if [ -n "${HOMEBREW_TAP_GITHUB_TOKEN:-}" ]; then
  GH_TOKEN="$HOMEBREW_TAP_GITHUB_TOKEN"
fi
export GH_TOKEN="${GH_TOKEN:-}"

if [ -z "$GH_TOKEN" ]; then
  echo "GH_TOKEN or HOMEBREW_TAP_GITHUB_TOKEN is required to update ${TAP_REPO}" >&2
  exit 1
fi

WORKDIR="$(mktemp -d)"
cleanup() { rm -rf "$WORKDIR"; }
trap cleanup EXIT

TAP_DIR="$WORKDIR/homebrew-tools"
# Clone/push with an authenticated HTTPS URL. `gh repo clone` can succeed while
# leaving a credential-less origin, and `git push` then fails in CI with:
#   fatal: could not read Username for 'https://github.com': Device not configured
git clone --depth 1 \
  "https://x-access-token:${GH_TOKEN}@github.com/${TAP_REPO}.git" \
  "$TAP_DIR"
# Keep the stored remote credential-free so the token is not written to .git/config.
git -C "$TAP_DIR" remote set-url origin "https://github.com/${TAP_REPO}.git"
mkdir -p "$TAP_DIR/Casks"

CASK_PATH="$TAP_DIR/Casks/gaksi.rb"
write_cask "$CASK_PATH"
ruby -c "$CASK_PATH" >/dev/null

git -C "$TAP_DIR" config user.name "github-actions[bot]"
git -C "$TAP_DIR" config user.email "41898282+github-actions[bot]@users.noreply.github.com"
if [ -f "$TAP_DIR/Casks/ravatar.rb" ]; then
  git -C "$TAP_DIR" rm -f Casks/ravatar.rb
fi
git -C "$TAP_DIR" add Casks/gaksi.rb

if git -C "$TAP_DIR" diff --cached --quiet; then
  echo "homebrew-tools cask already up to date for gaksi ${VERSION}"
  exit 0
fi

git -C "$TAP_DIR" commit -m "Brew cask update for gaksi version v${VERSION}"
# Pass credentials only on the push URL (not via interactive prompt / empty helper).
git -C "$TAP_DIR" push \
  "https://x-access-token:${GH_TOKEN}@github.com/${TAP_REPO}.git" \
  HEAD:main
echo "Updated ${TAP_REPO} Casks/gaksi.rb to v${VERSION}"
