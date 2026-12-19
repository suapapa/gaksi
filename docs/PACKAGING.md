# Build, Signing, Packaging & Homebrew Distribution

## `Makefile` Targets (macOS)

Modeled on `../medi-folio/Makefile` (`APP_NAME=Gaksi`, `BIN_NAME=gaksi`, `BUNDLE_ID=dev.homin.gaksi`, `BUNDLED_CHARACTERS=go-gopher`):

| Target | Action |
| --- | --- |
| `make dev` | Run debug binary (`cargo run -p gaksi-app`) |
| `make check` | `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` |
| `make test` | `cargo test --workspace` |
| `make build` | Release binary (`target/release/gaksi`, thin LTO, single CGU, stripped) |
| `make icon` | Regenerate `packaging/macos/AppIcon.icns` via `scripts/generate-icon.sh` |
| `make app` | Build release binary, assemble `dist/Gaksi.app` (including `Contents/Resources/assets/characters/go-gopher`), validate `Info.plist` (`plutil -lint`), codesign & verify |
| `make dmg` / `make zip` | Package signed `dist/Gaksi-<version>-<arch>.dmg` or `.zip` |
| `make notarize` / `make release` | Submit DMG via `xcrun notarytool` (`NOTARY_PROFILE` or `~/Documents/apple-cert/AuthKey_54UQ65N542.p8`) and staple |
| `make install` / `make run` | Install `.app` to `/Applications` via `ditto` / launch `dist/Gaksi.app` |
| `make signing-info` / `make import-cert` | Inspect keychain identities and optionally import `~/Documents/apple-cert/DeveloperID.p12` |

`RESOLVE_SIGN_IDENTITY` checks `SIGN_IDENTITY` override first, then auto-detects `Developer ID Application: ...`, `Apple Development: ...`, or falls back to ad-hoc `-`.

## Packaging & Icon Assets

- `packaging/macos/app-icon.svg`: illustrated `1024×1024` squircle app icon of the traditional gaksi mask.
- `packaging/macos/app-icon.png`: `1024×1024` raster rendered from `app-icon.svg`.
- `scripts/generate-icon.sh`: Renders the SVG to PNG with Chrome or `rsvg-convert`, then uses `magick` (or `sips`) + `iconutil` to build `packaging/macos/AppIcon.icns`.
- `crates/gaksi-app/build.rs`: Injects `GAKSI_GIT_VERSION` at build time (exact git tag on clean `HEAD`, `<tag>+dirty.<sha>` when `HEAD` is ahead of the tag or the working tree has changes, or short hash / `CARGO_PKG_VERSION` fallback).
- `BUNDLED_CHARACTERS`: Defaults to `go-gopher` (`assets/characters/go-gopher`), copied into `Gaksi.app/Contents/Resources/assets/characters/go-gopher`. Users can place additional custom character folders or `.gaksi` packages under `~/Library/Application Support/dev.homin.gaksi/characters/` or load any directory / `.gaksi` path in **Settings (`Cmd+,`)**. A `.gaksi` file is a zip archive of the character folder.

## Version Bump

When cutting a new app version, follow the agent procedure in [`AGENTS.md`](../AGENTS.md#version-bump):

1. Bump `[workspace.package] version` in the root `Cargo.toml`, refresh workspace package versions in `Cargo.lock`, and keep member crates on `version.workspace = true`.
2. Commit that change, then create an annotated tag `vX.Y.Z` on the bump commit.
3. Push `HEAD` and the new tag (`git push origin HEAD` and `git push origin vX.Y.Z`).

`Makefile` reads `VERSION` from the first `version = "..."` line in the root `Cargo.toml`. Tag names use the `v` prefix so the release workflow (`v*`) picks them up.

## GitHub Release & Homebrew Tap

Tag push (`v*`) or manual `release` workflow (`.github/workflows/release.yml`):

1. Build, codesign, package, and notarize on `macos-15` (`arm64`) and `macos-15-intel` (`x86_64`) via `make release VERSION="${VERSION}"`
2. Create or update the GitHub Release (`gh release create` / `gh release upload --clobber`) with DMG assets
3. Update [`suapapa/homebrew-tools`](https://github.com/suapapa/homebrew-tools) `Casks/gaksi.rb` via `scripts/update-homebrew-cask.sh`

Local tap update against a sibling checkout (`../homebrew-tools`):

```sh
LOCAL_TAP_DIR=../homebrew-tools NO_PUSH=1 ./scripts/update-homebrew-cask.sh 0.1.2 dist/Gaksi-0.1.2-arm64.dmg
```

Required GitHub Actions repository secrets on `suapapa/gaksi`:

- `MACOS_SIGN_P12` (base64-encoded Developer ID `.p12`)
- `MACOS_SIGN_P12_PASSWORD`
- `MACOS_NOTARY_KEY` (App Store Connect `.p8` key)
- `MACOS_NOTARY_KEY_ID`
- `MACOS_NOTARY_ISSUER_ID`
- `HOMEBREW_TAP_GITHUB_TOKEN` (PAT or fine-grained token with **contents: write** on `suapapa/homebrew-tools`)

Install via Homebrew:

```sh
brew install --cask suapapa/tools/gaksi
# or:
brew tap suapapa/tools
brew trust --cask suapapa/tools/gaksi
brew install --cask gaksi
```
