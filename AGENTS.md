# AGENTS.md

Guidance for coding agents working in **Ravatar** — a pure Rust, macOS-first, Live2D-style transparent desktop avatar application with a native control panel, menu bar tray, and local REST API.

> Read [`DESIGN.md`](DESIGN.md) for the full architecture and API contract, and check [`rust/MAP.md`](rust/MAP.md) and [`rust/HANDOFF.md`](rust/HANDOFF.md) for the current wave status.

## Core Product Invariants

1. **Terminology Discipline**: Ravatar renders a **Live2D-style desktop avatar** using **Nano Banana 3 separated layers** (`model.yaml` + cropped WebP parts). Never refer to it as official Live2D or a Cubism `.moc3` model; no Live2D Cubism SDK is used.
2. **Native 2.5D Rig Quality**: `crates/ravatar-rig` is the independent source of truth for Ravatar's 2.5D deformation, spring physics, expression presets, motion curves, iris masking (`eye_white` alpha + luma), cheek blush, and foreground `nose` parallax (`depth = 0.62`), and is free to evolve beyond the original `../virtuber` `runtime.js` / [`ref/rig-js/rig_core.mjs`](ref/rig-js/rig_core.mjs) baseline.
3. **Read-Only Reference**: `../virtuber` is a read-only sibling repository; never modify files inside it.
4. **Zero WebView / Zero Tauri**: Render directly via `wgpu` + `winit` (avatar overlay) and GPUI (`gpui-kit`, Control & Settings subprocess `--ui-panel`) — no Electron, Tauri, or embedded browser runtime.
5. **Localhost-Only REST Security**: Default `axum` API bind is `127.0.0.1:7780`. Optional bearer token via `RAVATAR_API_TOKEN`. Validate every request cleanly with `400 Bad Request` JSON errors.

## Workspace Layout

```text
ravatar/
├── .github/workflows/release.yml      # Tag `v*` -> signed/notarized DMG release + homebrew-tools cask bump
├── Cargo.toml                         # Workspace root (excludes rust/units/rig-core-rs)
├── Makefile                           # Dev, check, test, macOS .app/.dmg/.zip build, sign & install
├── DESIGN.md                          # Architecture, WGSL shaders, Tray/Overlay, Control UI & REST API spec
├── AGENTS.md                          # Repository guardrails and conventions
├── packaging/
│   └── macos/                         # app-icon.svg, AppIcon.icns, Info.plist.in, Entitlements.plist
├── scripts/
│   ├── generate-icon.sh               # Renders AppIcon.icns from app-icon.svg via magick + iconutil
│   └── update-homebrew-cask.sh        # Updates suapapa/homebrew-tools Casks/ravatar.rb
├── docs/                              # API.md, GRPC.md, PACKAGING.md
├── proto/
│   └── ravatar/v1/ravatar.proto       # gRPC service & message definitions
├── packages/
│   └── go/                            # Go gRPC client (`github.com/suapapa/ravatar/packages/go`)
├── .agents/
│   └── skills.json                    # Auto-discovers local workspace skills under skills/
├── skills/
│   └── ravatar-character/            # Shareable skill: Nano Banana 3 (Gemini) -> Ravatar package + QA
│       ├── SKILL.md
│       ├── .env.example
│       ├── references/                # layer-prompts.md, qa.md, runtime.md, evals.md
│       └── scripts/                   # ravatar_pipeline.mjs & qa_ravatar.mjs (sharp only)
├── assets/
│   └── characters/
│       └── go-gopher/                 # Default runtime character assets
│           ├── model.yaml             # Rig metadata + part specs (relative WebP paths, no base64)
│           ├── rig.yaml               # Source calibration landmarks & part order
│           ├── master.png             # Reference master illustration
│           └── parts/*.webp           # 13 cropped RGBA WebP part textures (~406.7 KB total)
├── ref/
│   └── rig-js/                        # Archived Wave 1 deterministic JS reference core (superseded by crates/ravatar-rig)
│       ├── package.json
│       ├── README.md
│       ├── rig_core.mjs               # Archived 17 pure exported functions (no DOM/WebGL/randomness)
│       ├── rig_core.d.ts              # Typed contracts for archived rust-anything bridge
│       └── test_smoke.mjs             # Smoke test against assets/characters/go-gopher/model.yaml
├── crates/
│   ├── ravatar-rig/                  # `#![forbid(unsafe_code)]` math, 4-substep springs, mesh, presets, RigSimulation
│   ├── ravatar-core/                 # `#![forbid(unsafe_code)]` assets, WebP decode, config.json, headless loop, REST/gRPC APIs
│   └── ravatar-app/                  # Native `ravatar`: wgpu overlay, GPUI `--ui-panel` subprocess, tray-icon, global cursor
└── rust/
    ├── MAP.md                         # Wave plan and status
    ├── DECISIONS.md                   # Architecture Decision Records (ADR-001 .. ADR-010)
    ├── GLOSSARY.md                    # JS/Viewer -> Rust domain glossary
    ├── RULES.md                       # Port & coding rules enforced across sessions
    ├── HANDOFF.md                     # Next-session kickoff instructions
    └── units/
        └── rig-core-rs/               # Archived Wave 1 rust-anything napi-rs crate (excluded from Cargo workspace)
```

Dependency direction is strictly acyclic: `ravatar-rig` <- `ravatar-core` <- `ravatar-app`.

## Coding Standards & Guardrails

- **Clippy & Formatting**: Keep `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` clean. Prefer `#[expect(clippy::..., reason = "...")]` over `#[allow(...)]`.
- **Error Handling**: Return `Result` in all fallible library/engine functions (`thiserror` in `ravatar-rig`/`ravatar-core`, `anyhow` in `ravatar-app`). Never use `.unwrap()` or `.expect()` in fallible production paths.
- **No Unaudited `unsafe`**: Keep `ravatar-rig` and `ravatar-core` `#![forbid(unsafe_code)]`. Any macOS Objective-C window/cursor calls in `ravatar-app` should use safe `objc2` / `objc2-app-kit` wrappers (or isolated, documented `// SAFETY:` blocks if raw FFI is unavoidable).
- **Threading & Executor Boundaries**:
  - Main process: `winit` event loop, `wgpu` surface presentation, `tray-icon::TrayIcon`, and `muda::Menu` MUST stay on the main thread.
  - Control & Settings panel: runs in an isolated `--ui-panel` subprocess of the same `ravatar` binary using `gpui-kit` with `ActivationPolicy::Accessory` (no duplicate Dock icon), keeping all GPUI windows/entities on the GPUI main thread and communicating with the host over a private Unix domain socket (loopback TCP fallback on non-Unix).
  - `axum` REST API and gRPC server run on a dedicated Tokio runtime spawned by `ravatar-core`, sending `RigCommand` messages over `async_channel` / `crossbeam_channel`, waking the main loop via `winit::event_loop::EventLoopProxy<AppEvent>`, and serving reads from `Arc<RwLock<RigSnapshot>>`.
- **macOS Transparent Overlay Rules**:
  - Request `with_transparent(true)` and `with_decorations(false)` on the avatar `winit::Window`.
  - Select `CompositeAlphaMode::PostMultiplied` (or `PreMultiplied` fallback) and clear with `wgpu::Color::TRANSPARENT`.
  - Disable the macOS window drop shadow (`NSWindow::setHasShadow(false)`) and set `setOpaque(false)` so only the character silhouette is visible against the desktop.
  - Support click-through via `Window::set_cursor_hittest(false)` / `NSWindow::setIgnoresMouseEvents(true)` while optionally tracking `NSEvent::mouseLocation()` globally.

## Build, Run & Verification

### Development & Running Locally

```sh
# Build release binary
cargo build --release -p ravatar-app

# Launch transparent character-only desktop overlay + tray + REST/gRPC APIs
./target/release/ravatar

# Open with the native GPUI control panel immediately
./target/release/ravatar --control-panel

# Run headless simulation + REST/gRPC APIs (for automation / CI)
./target/release/ravatar --headless --api-bind 127.0.0.1:7780 --grpc-bind 127.0.0.1:7781

# Render an offscreen PNG snapshot
./target/release/ravatar --render-snapshot out.png --snapshot-expr smile --snapshot-bg dark
```

See [`DESIGN.md` §8.2](DESIGN.md#82-cli-flags-clap) for the full CLI flag reference.

### `Makefile` Targets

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

See [`docs/PACKAGING.md`](docs/PACKAGING.md) for signing, notarization, and Homebrew tap release workflows.

### Version Bump

When the user asks to bump the app version (`버전업`, version bump, release cut), always follow this procedure in order. That request is explicit permission to commit the version change, create the matching git tag, and push `HEAD` plus the tag. Do not skip steps, reorder them, or stop after the local bump.

1. **Bump the version in `Cargo.toml`.**
   - Edit only the root workspace version: `[workspace.package] version` in [`Cargo.toml`](Cargo.toml).
   - Member crates inherit it with `version.workspace = true`; do not edit crate `Cargo.toml` versions by hand.
   - If the user names a target version, use that. Otherwise increment the patch number (`0.4.2` → `0.4.3`).
   - Refresh `Cargo.lock` so the workspace package versions match, without updating third-party dependencies:
     ```sh
     cargo metadata --offline --format-version 1 >/dev/null
     ```
     Do not run `cargo update`.
   - Confirm the working tree is otherwise clean. If other finished work is still uncommitted, commit that work first, then make a dedicated version-bump commit.

2. **Commit, then create a tag for that version.**
   - Commit `Cargo.toml` and `Cargo.lock` with a message in the existing style: `Bump workspace version to X.Y.Z`.
   - After the commit succeeds, create an annotated tag on that commit. The tag name is `v` plus the Cargo version (`vX.Y.Z`), matching existing tags and [`.github/workflows/release.yml`](.github/workflows/release.yml):
     ```sh
     git tag -a "vX.Y.Z" -m "Release vX.Y.Z"
     ```
   - Do not tag before the version-bump commit, and do not move, reuse, or retag an existing version.

3. **Push `HEAD` and the tag.**
   ```sh
   git push origin HEAD
   git push origin "vX.Y.Z"
   ```
   - Push the current branch commit and the new tag only. Do not force-push, and do not use `git push --tags`.
   - The `v*` tag push starts the GitHub Release workflow (signed/notarized DMG + Homebrew cask bump). See [`docs/PACKAGING.md`](docs/PACKAGING.md).

### Verification Gate

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd packages/go && go test ./...
```

For character asset pipeline & WebGPU/REST QA (`ravatar_pipeline.mjs` and `qa_ravatar.mjs`), see [`skills/ravatar-character/SKILL.md`](skills/ravatar-character/SKILL.md).

## Document Index

| Document | Read when working on… |
| --- | --- |
| [`DESIGN.md`](DESIGN.md) | Full technical specification: crate layout, WGSL shaders, tray/overlay, control panel, REST API, CLI & config |
| [`docs/API.md`](docs/API.md) | REST API contract, error codes, validation rules, and endpoint examples |
| [`docs/GRPC.md`](docs/GRPC.md) | gRPC API contract, status mapping, and Go client ([`packages/go`](packages/go)) |
| [`docs/PACKAGING.md`](docs/PACKAGING.md) | macOS `.app`/`.dmg` packaging, codesigning, notarization, icon generation, version bump, and Homebrew cask release |
| [`rust/MAP.md`](rust/MAP.md) | Implementation wave breakdown and progress tracking |
| [`rust/DECISIONS.md`](rust/DECISIONS.md) | Architectural choices (`ADR-001` – `ADR-010`) |
| [`rust/GLOSSARY.md`](rust/GLOSSARY.md) | Exact mapping between JS viewer concepts and Rust symbols |
| [`rust/RULES.md`](rust/RULES.md) | Non-negotiable port invariants |
| [`rust/HANDOFF.md`](rust/HANDOFF.md) | Exact Wave 1 startup commands |
