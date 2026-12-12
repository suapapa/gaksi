# AGENTS.md

Guidance for coding agents working in **Ravatar** — a pure Rust, macOS-first, Live2D-style transparent desktop avatar application with a native control panel, menu bar tray, and local REST API.

> Read [`DESIGN.md`](DESIGN.md) for the full architecture and API contract, and check [`rust/MAP.md`](rust/MAP.md) and [`rust/HANDOFF.md`](rust/HANDOFF.md) for the current wave status.

## Core Product Invariants

1. **Terminology Discipline**: Ravatar renders a **Live2D-style desktop avatar** using **Nano Banana 3 separated layers** (`model.json` + cropped WebP parts). Never refer to it as official Live2D or a Cubism `.moc3` model; no Live2D Cubism SDK is used.
2. **Exact Rig Parity**: Mathematical transforms, spring physics, expression presets, motion curves, iris masking (`eye_white` alpha + luma), cheek blush, and `nose` foreground parallax (`depth = 0.62`) must match [`ref/rig-js/rig_core.mjs`](ref/rig-js/rig_core.mjs) and the original web viewer (`../virtuber/.agents/skills/nano-banana-live2d/assets/viewer/runtime.js`).
3. **Read-Only Reference**: `../virtuber` is a read-only sibling repository; never modify files inside it.
4. **Zero WebView / Zero Tauri**: Render directly via `wgpu` + `winit` + `egui` (no Electron, Tauri, or embedded browser runtime).
5. **Localhost-Only REST Security**: Default `axum` API bind is `127.0.0.1:7780`. Optional bearer token via `RAVARTAR_API_TOKEN`. Validate every request cleanly with `400 Bad Request` JSON errors.

## Workspace Layout

```text
ravartar/
├── Cargo.toml                         # Workspace root (excludes rust/units/rig-core-rs)
├── DESIGN.md                          # Architecture, WGSL shaders, Tray/Overlay, Control UI & REST API spec
├── AGENTS.md                          # Repository guardrails and conventions
├── .agents/
│   └── skills.json                    # Auto-discovers local workspace skills under skills/
├── skills/
│   └── ravartar-character/            # Shareable skill: Nano Banana 3 (EvoLink/Gemini) -> Ravatar package + QA
│       ├── SKILL.md
│       ├── .env.example
│       ├── references/                # layer-prompts.md, qa.md, runtime.md, evals.md
│       └── scripts/                   # ravartar_pipeline.mjs & qa_ravartar.mjs (sharp only)
├── assets/
│   └── characters/
│       └── rs-homin-bob/              # Transferred runtime character assets
│           ├── model.json             # Rig metadata + 13 part specs (relative WebP paths, no base64)
│           ├── rig.json               # Source calibration landmarks & part order
│           ├── master.png             # Reference master illustration
│           └── parts/*.webp           # 13 cropped RGBA WebP part textures (~406.7 KB total)
├── ref/
│   └── rig-js/                        # Deterministic JS reference core extracted for rust-anything
│       ├── package.json
│       ├── README.md
│       ├── rig_core.mjs               # 17 pure exported functions (no DOM/WebGL/randomness)
│       ├── rig_core.d.ts              # Typed contracts for rust-anything bridge
│       └── test_smoke.mjs             # Smoke test against assets/characters/rs-homin-bob/model.json
├── crates/
│   ├── ravartar-rig/                  # Pure math, deformation, physics, presets (verified by rust-anything)
│   ├── ravartar-core/                 # Asset loader, WebP decode, state/command bus, config, axum REST API
│   └── ravartar-app/                  # Binary `ravartar`: wgpu overlay, egui control panel, tray-icon, global cursor
└── rust/
    ├── MAP.md                         # Wave plan and status
    ├── DECISIONS.md                   # Architecture Decision Records (ADR-001 .. ADR-008)
    ├── GLOSSARY.md                    # JS/Viewer -> Rust domain glossary
    ├── RULES.md                       # Port & coding rules enforced across sessions
    ├── HANDOFF.md                     # Next-session kickoff instructions
    └── units/
        └── rig-core-rs/               # rust-anything napi-rs verification crate (excluded from Cargo workspace)
```

Dependency direction is strictly acyclic: `ravartar-rig` <- `ravartar-core` <- `ravartar-app`.

## Coding Standards & Guardrails

- **Clippy & Formatting**: Keep `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` clean. Prefer `#[expect(clippy::..., reason = "...")]` over `#[allow(...)]`.
- **Error Handling**: Return `Result` in all fallible library/engine functions (`thiserror` in `ravartar-rig`/`ravartar-core`, `anyhow` in `ravartar-app`). Never use `.unwrap()` or `.expect()` in fallible production paths.
- **No Unaudited `unsafe`**: Keep `ravartar-rig` and `ravartar-core` `#![forbid(unsafe_code)]`. Any macOS Objective-C window/cursor calls in `ravartar-app` should use safe `objc2` / `objc2-app-kit` wrappers (or isolated, documented `// SAFETY:` blocks if raw FFI is unavoidable).
- **Threading & Executor Boundaries**:
  - `winit` event loop, `wgpu` surface presentation, `egui` context, `tray-icon::TrayIcon`, and `muda::Menu` MUST stay on the main thread.
  - `axum` REST API runs on a dedicated Tokio runtime spawned by `ravartar-core`, sending `RigCommand` messages over `async_channel` / `crossbeam_channel`, waking the main loop via `winit::event_loop::EventLoopProxy<AppEvent>`, and serving reads from `Arc<RwLock<RigSnapshot>>`.
- **macOS Transparent Overlay Rules**:
  - Request `with_transparent(true)` and `with_decorations(false)` on the avatar `winit::Window`.
  - Select `CompositeAlphaMode::PostMultiplied` (or `PreMultiplied` fallback) and clear with `wgpu::Color::TRANSPARENT`.
  - Disable the macOS window drop shadow (`NSWindow::setHasShadow(false)`) and set `setOpaque(false)` so only the character silhouette is visible against the desktop.
  - Support click-through via `Window::set_cursor_hittest(false)` / `NSWindow::setIgnoresMouseEvents(true)` while optionally tracking `NSEvent::mouseLocation()` globally.

## Document Index

| Document | Read when working on… |
| --- | --- |
| [`DESIGN.md`](DESIGN.md) | Full technical specification: crate layout, WGSL shaders, tray/overlay, control panel, REST API, CLI & config |
| [`rust/MAP.md`](rust/MAP.md) | Implementation wave breakdown and progress tracking |
| [`rust/DECISIONS.md`](rust/DECISIONS.md) | Architectural choices (`ADR-001` – `ADR-008`) |
| [`rust/GLOSSARY.md`](rust/GLOSSARY.md) | Exact mapping between JS viewer concepts and Rust symbols |
| [`rust/RULES.md`](rust/RULES.md) | Non-negotiable port invariants |
| [`rust/HANDOFF.md`](rust/HANDOFF.md) | Exact Wave 1 startup commands |
