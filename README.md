# Ravatar

Pure-Rust, macOS-first **Live2D-style transparent desktop avatar** application built on **Nano Banana 3 separated layers** (`model.json` + cropped RGBA WebP parts), featuring a borderless transparent desktop overlay, macOS menu bar tray, native `egui` control panel, and localhost `axum` REST API.

> **Terminology Note**: Ravatar implements a custom 2D triangle-grid WebGPU rig over Nano Banana 3 separated layer images. It is **not** affiliated with Live2D Inc. and does not use the Live2D Cubism SDK or `.moc3` files.

## Architecture

- [`crates/ravartar-rig`](crates/ravartar-rig): `#![forbid(unsafe_code)]` pure deformation math, 4-substep spring physics, mesh generation, expression/motion presets, and `RigSimulation` (verified 1:1 against [`ref/rig-js/rig_core.mjs`](ref/rig-js/rig_core.mjs) via `rust-anything`).
- [`crates/ravartar-core`](crates/ravartar-core): `#![forbid(unsafe_code)]` asset loader (premultiplied WebP textures + tray thumbnail), atomic `config.json` persistence, command/snapshot channel bridge, `--headless` simulation loop, localhost `axum` REST API (`127.0.0.1:7780`), and gRPC API (`127.0.0.1:7781`).
- [`crates/ravartar-app`](crates/ravartar-app): Native `ravartar` binary using `wgpu`, `winit`, `egui`, `tray-icon`, `muda`, and `objc2-app-kit` (zero WebView / Tauri / Electron).

## Quick Start

```sh
# Build release binary
cargo build --release -p ravartar-app

# Launch transparent character-only desktop overlay + tray + REST API
./target/release/ravartar

# Open with the native egui control panel immediately
./target/release/ravartar --control-panel

# Run headless simulation + REST API (for automation / CI)
./target/release/ravartar --headless --api-bind 127.0.0.1:7780

# Render an offscreen PNG snapshot
./target/release/ravartar --render-snapshot out.png --snapshot-expr smile --snapshot-bg dark
```

## CLI Flags

- `--character <SLUG_OR_DIR>` — Character slug or directory containing `model.json` (default: `assets/characters/rs-homin-bob`). Switch later from the control panel, tray menu, or `POST /api/v1/character`.
- `--list-characters` — Print discovered character slugs and paths, then exit
- `--api-bind <ADDR>` — REST API bind address (default: `127.0.0.1:7780`)
- `--no-api` — Disable the REST API server. gRPC is disabled too unless `--grpc-bind` is set
- `--grpc-bind <ADDR>` — gRPC API bind address (default: `127.0.0.1:7781`)
- `--no-grpc` — Disable the gRPC API server
- `--api-cors` — Enable permissive CORS headers
- `--headless` — Run rig simulation and REST API without GUI or system tray
- `--control-panel` — Open the native `egui` control panel immediately on startup
- `--transparent` / `--opaque` — Start in transparent character-only overlay or opaque window mode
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

Set `RAVARTAR_API_TOKEN` (or `api.api_token` in `config.json`) to require `Authorization: Bearer <token>` on all endpoints except `GET /api/v1/health`.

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

Ravatar ships with a dedicated agent skill at [`skills/ravartar-character`](skills/ravartar-character/SKILL.md) (auto-discovered in this repository via [`.agents/skills.json`](.agents/skills.json)) for turning a character idea or illustration into a Ravatar character package using Nano Banana 3 separated layers.

- **Install globally or in another workspace**:
  ```sh
  npx skills add <owner>/ravartar --skill ravartar-character
  ```
- **Pipeline overview**:
  1. Set `EVOLINK_API_KEY` (EvoLink) or `GEMINI_API_KEY` (Google Gemini API) and install `sharp` (`cd skills/ravartar-character/scripts && npm install`).
  2. Run `ravartar_pipeline.mjs` (`generate` / `prepare` -> `plan` -> `layers` -> `clean` -> `lock` -> `calibrate` -> `audit` -> `sheet` -> `build` -> `validate`) to output `model.json`, cropped `parts/*.webp`, `master.png`, and `rig.json` into `assets/characters/<slug>/`.
  3. Run `qa_ravartar.mjs` to verify `R1`–`R5` native WebGPU snapshots (including transparent silhouette bounds) and `--headless` REST API endpoints.
  4. Launch directly with `./target/release/ravartar --character assets/characters/<slug>`.

## Verification

```sh
rust-anything gate rust/units/rig-core-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
