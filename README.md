<img src="packaging/macos/app-icon.svg" alt="Ravatar" width="96" height="96" />

# Ravatar

Pure-Rust, macOS-first **Live2D-style transparent desktop avatar** application built on **Nano Banana 3 separated layers** (`model.yaml` + cropped RGBA WebP parts), featuring a borderless transparent desktop overlay, macOS menu bar tray, native GPUI (`gpui-kit`) control panel, and localhost `axum` REST API.

> **Terminology Note**: Ravatar implements a custom 2D triangle-grid WebGPU rig over Nano Banana 3 separated layer images. It is **not** affiliated with Live2D Inc. and does not use the Live2D Cubism SDK or `.moc3` files.

## Architecture

- [`crates/ravatar-rig`](crates/ravatar-rig): `#![forbid(unsafe_code)]` pure deformation math, 4-substep spring physics, mesh generation, expression/motion presets, and `RigSimulation` (verified 1:1 against [`ref/rig-js/rig_core.mjs`](ref/rig-js/rig_core.mjs) via `rust-anything`).
- [`crates/ravatar-core`](crates/ravatar-core): `#![forbid(unsafe_code)]` asset loader (premultiplied WebP textures + tray thumbnail), atomic `config.json` persistence, command/snapshot channel bridge, `--headless` simulation loop, localhost `axum` REST API (`127.0.0.1:7780`), and gRPC API (`127.0.0.1:7781`).
- [`crates/ravatar-app`](crates/ravatar-app): Native `ravatar` binary using `wgpu`, `winit`, GPUI (`gpui-kit` subprocess for Control & Settings), `tray-icon`, `muda`, and `objc2-app-kit` (zero WebView / Tauri / Electron).

## Install (Homebrew)

Homebrew 6+ requires [tap trust](https://docs.brew.sh/Tap-Trust) before evaluating Ruby casks in a third-party tap. One-line install (trusts only this cask) is recommended:

```sh
brew install --cask suapapa/tools/ravatar
```

Or tap and trust explicitly:

```sh
brew tap suapapa/tools
brew trust --cask suapapa/tools/ravatar
brew install --cask ravatar
```

This installs `/Applications/Ravatar.app` (with `go-gopher` bundled inside `Contents/Resources/assets/characters/`) and links the `ravatar` CLI binary into your Homebrew `bin` directory.

Update:

```sh
brew upgrade --cask ravatar
```

Pushing a `v*` tag triggers [`.github/workflows/release.yml`](.github/workflows/release.yml) to build, codesign, notarize DMGs (`arm64` + `x86_64`), and update `Casks/ravatar.rb` in [`suapapa/homebrew-tools`](https://github.com/suapapa/homebrew-tools).

## Build & Packaging (`Makefile`)

```sh
make dev           # Run debug build (cargo run -p ravatar-app)
make check         # cargo fmt --all --check + cargo clippy (-D warnings)
make test          # Run workspace tests
make icon          # Regenerate packaging/macos/AppIcon.icns from app-icon.svg
make app           # Build release binary, bundle dist/Ravatar.app, and codesign
make install       # Install dist/Ravatar.app to /Applications
make package       # Build, sign .app, and create dist/Ravatar-<version>-<arch>.dmg
make signing-info  # Show keychain signing identities and certificate paths
```

See [`docs/PACKAGING.md`](docs/PACKAGING.md) for signing, notarization, and Homebrew tap update instructions.

## Quick Start

```sh
# Build release binary
cargo build --release -p ravatar-app

# Launch transparent character-only desktop overlay + tray + REST API
./target/release/ravatar

# Open with the native GPUI control panel immediately
./target/release/ravatar --control-panel

# Run headless simulation + REST API (for automation / CI)
./target/release/ravatar --headless --api-bind 127.0.0.1:7780

# Render an offscreen PNG snapshot
./target/release/ravatar --render-snapshot out.png --snapshot-expr smile --snapshot-bg dark
```

## CLI Flags & In-App Settings (`Cmd+,`)

Most startup flags can also be configured interactively from the **Settings** tab in the Control Panel (accessible from the menu bar tray **Settings… (`Cmd+,`)** or shortcut `Cmd+,`), which hot-reloads REST/gRPC servers and persists changes to `config.json`:

- `--character <SLUG_OR_DIR>` — Character slug or directory containing `model.yaml` (default: `go-gopher`). Switch or load custom paths from Control Panel / Settings, tray menu, or `POST /api/v1/character`.
- `--list-characters` — Print discovered character slugs and paths, then exit
- `--api-bind <ADDR>` — REST API bind address (default: `127.0.0.1:7780`, configurable in Settings)
- `--no-api` — Disable the REST API server (and gRPC unless `--grpc-bind` is set). Can also be toggled in Settings.
- `--grpc-bind <ADDR>` — gRPC API bind address (default: `127.0.0.1:7781`, configurable in Settings)
- `--no-grpc` — Disable the gRPC API server (also toggleable in Settings)
- `--api-cors` — Enable permissive CORS headers (also toggleable in Settings)
- `--headless` — Run rig simulation and REST API without GUI or system tray
- `--control-panel` — Open the native GPUI control panel immediately on startup (persisted option available in Settings)
- `--transparent` / `--opaque` — Start in transparent character-only overlay or opaque window mode (also toggleable in Settings)
- `--render-snapshot <PATH>` — Render a single offscreen PNG snapshot and exit (`--snapshot-expr`, `--snapshot-params`, `--snapshot-bg`, `--snapshot-wire`, `--snapshot-layers`, `--snapshot-width`, `--snapshot-height`)

## Avatar Interactions & Shortcuts

- **Left Click**: Hop impulse + temporary reaction expression
- **Left Drag** (or `Option + Drag`): Move overlay window across desktop
- **Right Drag**: Pan character inside viewport
- **Mouse Wheel**: Zoom (`0.6×` – `3.0×`)
- **Double Click**: Reset camera view
- `w`: Toggle wireframe mesh overlay
- `e`: Toggle exploded layer breakdown
- `Space`: Play `hop` motion
- `Cmd+,`: Open / focus Control Panel window
- `Cmd+Shift+T`: Toggle Click-Through mode (also toggleable from the menu bar tray)

## REST API (`127.0.0.1:7780`)

Set `RAVATAR_API_TOKEN` (or `api.api_token` in `config.json`) to require `Authorization: Bearer <token>` on all endpoints except `GET /api/v1/health`.

```sh
# Check health & full state
curl -s http://127.0.0.1:7780/api/v1/health | jq
curl -s http://127.0.0.1:7780/api/v1/state | jq

# Trigger expression or motion
curl -s -X POST http://127.0.0.1:7780/api/v1/expression -H 'Content-Type: application/json' -d '{"name":"wink","duration_ms":1300}'
curl -s -X POST http://127.0.0.1:7780/api/v1/motion -H 'Content-Type: application/json' -d '{"name":"nod"}'

# Stream live TTS mouth openness (auto-decays back to 0 after ttl_ms)
curl -s -X POST http://127.0.0.1:7780/api/v1/talk -H 'Content-Type: application/json' -d '{"open":0.75,"form":0.2,"ttl_ms":180}'

# Toggle click-through or transparent overlay
curl -s -X PATCH http://127.0.0.1:7780/api/v1/window -H 'Content-Type: application/json' -d '{"click_through":true,"transparent_overlay":true}'
```

See [`docs/API.md`](docs/API.md) for the full Korean REST API reference (parameters, validation rules, error codes, and Python/shell/JS integration examples) and [`DESIGN.md`](DESIGN.md) for the architecture and shader specification.

## gRPC API (`127.0.0.1:7781`)

The same controls are available over gRPC. See [`docs/GRPC.md`](docs/GRPC.md) and the Go client in [`packages/go`](packages/go).

```sh
cd packages/go
go test ./...
```

## Creating Custom Characters (Agent Skill)

Ravatar ships with a dedicated agent skill at [`skills/ravatar-character`](skills/ravatar-character/SKILL.md) (auto-discovered in this repository via [`.agents/skills.json`](.agents/skills.json)) for turning a character idea or illustration into a Ravatar character package using Nano Banana 3 separated layers.

- **Install globally or in another workspace**:
  ```sh
  npx skills add suapapa/ravatar --skill ravatar-character
  ```
- **Pipeline overview**:
  1. Set `GEMINI_API_KEY` (Google Gemini API) and install script dependencies (`cd skills/ravatar-character/scripts && npm install`).
  2. Run `ravatar_pipeline.mjs` (`generate` / `prepare` -> `plan` -> `layers` -> `clean` -> `lock` -> `calibrate` -> `audit` -> `sheet` -> `build` -> `validate`) to output `model.yaml`, cropped `parts/*.webp`, `master.png`, and `rig.yaml` into `assets/characters/<slug>/`.
  3. Run `qa_ravatar.mjs` to verify `R1`–`R5` native WebGPU snapshots (including transparent silhouette bounds) and `--headless` REST API endpoints.
  4. Launch directly with `./target/release/ravatar --character assets/characters/<slug>`.

## Verification

```sh
rust-anything gate rust/units/rig-core-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
