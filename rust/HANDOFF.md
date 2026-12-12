# Ravatar — Implementation Summary (Waves 0–5 Complete)

All implementation waves (Waves 0–5) are complete and verified in `/Users/suapapa/ws_suapapa/ravartar`.

## Completed Modules

- **`rust/units/rig-core-rs`**: `rust-anything` verification bridge (`17/17` exports, `4585/4585` recorded cases + held-out tests passing with `--float-tolerance 1e-6`).
- **`crates/ravartar-rig`** (`#![forbid(unsafe_code)]`): Pure deterministic Live2D-style Nano Banana 3 layered rig math, 4-substep spring physics, triangle/wireframe mesh builder, 8 expression presets, 5 motions, `live_talk` TTL decay, and `RigSimulation` (`5/5` parity tests).
- **`crates/ravartar-core`** (`#![forbid(unsafe_code)]`): `model.json` + cropped WebP loader with premultiplied RGBA8 upload prep and `44×44` tray icon generation, atomic `config.json` persistence, command bus + `RigSnapshot`, dedicated-runtime `axum` REST API (14 endpoints + optional Bearer auth + CORS), and `--headless` runner (`5/5` core & router tests).
- **`crates/ravartar-app` (`ravartar`)**:
  - `wgpu 30.0.2` WGSL renderer (`part.wgsl`, `wire.wgsl`, `bg.wgsl`) with premultiplied alpha blending, `eye_white` dual-texture iris masking, Gaussian cheek blush, secondary `brows` pass, and `--render-snapshot` offscreen exporter (`1/1` offscreen GPU render test).
  - macOS transparent character-only overlay (`NSWindow::setOpaque(false)`, `setHasShadow(false)`, `setIgnoresMouseEvents`, `NSEvent::mouseLocation()` global tracking).
  - System tray (`tray-icon 0.27` + `muda 0.22`) synchronized with live state.
  - Native secondary `egui 0.38` Control Panel with `ko`/`en`/`ja`/`zh` localization, live sliders with drag-to-pin / double-click unpin, part visibility checklist, and REST API status footer.

## Verification Commands

```sh
cd /Users/suapapa/ws_suapapa/ravartar

# 1. JS <-> Rust mathematical equivalence gate
CARGO_NET_OFFLINE=true rust-anything gate rust/units/rig-core-rs

# 2. Formatting, lints, and full workspace tests
cargo fmt --all --check
CARGO_NET_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
CARGO_NET_OFFLINE=true cargo test --workspace

# 3. Release binary & headless/snapshot verification
CARGO_NET_OFFLINE=true cargo build --release -p ravartar-app
./target/release/ravartar --headless --api-bind 127.0.0.1:7780
./target/release/ravartar --render-snapshot snapshot.png --snapshot-expr smile --snapshot-bg transparent
```
