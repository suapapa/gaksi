# Ravatar Port & Implementation Map

Goal: Build a pure-Rust, macOS-first **Live2D-style transparent desktop avatar** application in `/Users/suapapa/ws_suapapa/ravartar` from the web viewer in `../virtuber/.agents/skills/nano-banana-live2d/assets/viewer/` (`rs-homin-bob` assets), adding character-only transparent overlay + tray control, native `egui` control panel, and local `axum` REST API.

## Waves & Units

| Wave | Unit / Crate | Status | Notes |
| --- | --- | --- | --- |
| Wave 0 | Asset migration, `ref/rig-js`, `DESIGN.md`, `rust/` ADRs & planning | `done` | 13 WebPs (`406.7 KB`), `model.json`, `rig.json`, `master.png`; `ref/rig-js` (`17/17` bridgeable exports, `test_smoke.mjs` pass) |
| Wave 1 | `rust/units/rig-core-rs` -> `crates/ravartar-rig` | `done` | `rust-anything gate` passed (`4585/4585` + held-out), `crates/ravartar-rig` implemented & tested (`5/5`) |
| Wave 2 | `crates/ravartar-core` | `done` | `model.json` + WebP loader (premultiplied RGBA8), atomic `config.json`, command bus, `axum` REST API (14 endpoints + Bearer auth), headless runner (`5/5` tests) |
| Wave 3 | `crates/ravartar-app` (WGSL Renderer) | `done` | `wgpu 30.0.2` (`part.wgsl` + `wire.wgsl` + `bg.wgsl`), premultiplied alpha, `eye_white` dual-texture iris mask, blush, secondary `brows` pass, offscreen PNG test pass |
| Wave 4 | `crates/ravartar-app` (Overlay, Tray, Control UI) | `done` | `winit 0.30.13` transparent borderless overlay + `objc2-app-kit` (`setHasShadow(false)`, click-through, `NSEvent::mouseLocation`), `tray-icon 0.27` + `muda 0.22`, secondary `egui 0.38` panel (`ko/en/ja/zh`) |
| Wave 5 | Verification, `--headless` REST QA & Packaging | `done` | `rust-anything gate` PASS, `fmt` + `clippy -D warnings` clean, `cargo test --workspace` (`11/11`), release build, live `--headless` 14-endpoint smoke test, offscreen PNG inspection, `README.md` |

## Out of Scope
- Official Live2D Cubism SDK / `.moc3` loading (`cubism/` and `inochi2d/` exports stay in `../virtuber`)
- Nano Banana 3 image generation / layer splitting pipeline (`../virtuber` keeps `live2d_pipeline.mjs` and raw/intermediate layers)
- WebView / Tauri / Electron runtimes
- Remote/cloud sync or multi-host networking beyond localhost REST API
