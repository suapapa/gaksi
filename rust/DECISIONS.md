# Architecture Decision Records

## ADR-001: Directory `ravatar` & Cargo Workspace Layout
Status: accepted (2026-12-13)
Context: Extracting the Live2D-style web viewer into a standalone Rust desktop application without modifying `../virtuber`. The parent directory `/Users/suapapa/ws_suapapa/ravatar` already existed as the target directory.
Decision: Use `/Users/suapapa/ws_suapapa/ravatar` as the project root with workspace crates `crates/ravatar-rig`, `crates/ravatar-core`, and `crates/ravatar-app` (binary `ravatar`). Keep `rust/units/rig-core-rs` outside `[workspace].members` as the `rust-anything` verification scaffold.
Consequences: `../virtuber` stays clean and read-only; acyclic dependency chain `ravatar-rig` <- `ravatar-core` <- `ravatar-app` enforces clean separation between math, IO/API, and GPU/OS UI.

## ADR-002: Cropped WebP + `model.json` Runtime Asset Format
Status: accepted (2026-12-13)
Context: `../virtuber/characters/rs-homin-bob` contains ~150+ MB of generation/export artifacts (`layers/locked/*.png` ~41 MB, `cubism/`, `inochi2d/`), whereas the runtime viewer only renders 13 cropped WebP parts (~407 KB) plus landmarks/rig metadata.
Decision: Extract the 13 cropped WebP parts from `dist/index.html` into `assets/characters/rs-homin-bob/parts/<id>.webp`, rewrite `part.src` to relative paths in `assets/characters/rs-homin-bob/model.json` (zero inline base64), and transfer `rig.json` and `master.png` as calibration/preview references.
Consequences: Lightweight runtime footprint (~5.7 MB total including `master.png`), fast startup decoding via `image`, and clean multi-character directory layout under `assets/characters/<slug>/`.

## ADR-003: Pure Rust Native Stack (`wgpu` + `winit`), Zero WebView/Tauri
Status: accepted (2026-12-13; control panel UI updated by ADR-009 on 2026-12-15)
Context: Running WebGL inside an embedded WebView adds Chromium/WebKit memory overhead and complicates transparent click-through hit-testing and frame-accurate API synchronization.
Decision: Implement rendering directly in `wgpu` (WGSL shaders matching `runtime.js` 1:1) and avatar overlay windowing in `winit` (originally with an `egui` secondary window, later migrated to a native GPUI `gpui-kit` subprocess in ADR-009). Do not use Tauri, wry, or Electron.
Consequences: Single small binary, low memory/CPU idle footprint, native Metal acceleration on macOS, and direct programmatic control over every parameter and render pass.

## ADR-004: macOS-First Transparent Overlay, Shadow Removal, Click-Through, Tray & Global Cursor
Status: accepted (2026-12-13)
Context: The user requires an avatar overlay where everything except the character is transparent, controllable from the system tray, and still responsive while interacting with other apps.
Decision: Configure the avatar `winit::Window` as borderless + transparent (`CompositeAlphaMode::PostMultiplied`/`PreMultiplied`, `Color::TRANSPARENT` clear), use `objc2-app-kit` on macOS to call `NSWindow::setOpaque(false)` and `NSWindow::setHasShadow(false)`, toggle `set_cursor_hittest` (`setIgnoresMouseEvents`) for click-through, keep `tray-icon` + `muda` on the main thread, and poll `NSEvent::mouseLocation()` for global eye/head cursor following.
Consequences: Clean floating character silhouette with zero rectangular desktop shadow; non-blocking overlay usage with tray recovery if click-through is enabled.

## ADR-005: `axum` Local REST API & Tokio-to-Winit Channel Bridge
Status: accepted (2026-12-13)
Context: External scripts, TTS lip-sync engines, and automation tools need programmatic read/write control over the avatar without stalling the 60 FPS render loop or introducing executor conflicts.
Decision: `ravatar-core` runs an `axum` HTTP server (`127.0.0.1:7780` default) on a dedicated Tokio runtime, validates JSON requests, dispatches `RigCommand`s over an async/crossbeam channel, wakes the `winit` event loop via `EventLoopProxy<AppEvent>`, and serves reads from `Arc<RwLock<RigSnapshot>>`. Optional Bearer auth is enabled via `RAVATAR_API_TOKEN`.
Consequences: Sub-millisecond API response times, lock-free rendering frames, and live external TTS mouth-open streaming (`POST /api/v1/talk` with `ttl_ms` auto-decay).

## ADR-006: `rust-anything` Hybrid Verification Scope (`--float-tolerance 1e-6`)
Status: superseded by ADR-010 (2026-12-16)
Context: Floating-point trig (`sin`/`cos`/`exp`) and FMA rounding between V8/JS and Rust `f64` may differ by ~1e-15 ULPs, and `runtime.js` mixes pure math with DOM/WebGL side effects.
Decision: Isolate all 17 pure mathematical/preset functions in `ref/rig-js/rig_core.mjs` with `rig_core.d.ts` (using inline object types and `Record` contracts so all 17/17 exports are bridgeable), and verify the Rust port in `rust/units/rig-core-rs` using `rust-anything` with `--float-tolerance 1e-6` and `--from-tests -- node test_smoke.mjs` before lifting into `crates/ravatar-rig`.
Consequences: Deterministic, machine-checked equivalence against the original web viewer formulas without brittle bit-identical float assertions.

## ADR-007: Local Atomic Config Persistence & `--headless` Test Mode
Status: accepted (2026-12-13)
Context: Overlay position/flags and API settings must survive restarts safely, and CI/automated tests need to verify the REST API and simulation without requiring a macOS GUI session.
Decision: Store `config.json` under `directories::ProjectDirs::from("io", "ravatar", "ravatar")` using atomic temp-file + rename writes. Add a `--headless` CLI flag that runs `RigSimulation` and the `axum` REST server in a fixed-timestep loop without opening `winit` or `tray-icon`.
Consequences: Crash-safe settings persistence and fast, reliable integration testing of all REST endpoints.

## ADR-008: i18n (`ko`/`en`/`ja`/`zh`), Terminology Rule & Wave 0–5 Verification Bar
Status: accepted (2026-12-13)
Context: The original viewer supports `zh`/`en`/`ja`; Korean (`ko`) is the user's primary language, and the `nano-banana-live2d` skill enforces strict non-Cubism attribution.
Decision: Support `ko` (default), `en`, `ja`, and `zh` in the Control Panel and Tray labels, always describe the model as a Live2D-style rig using Nano Banana 3 separated layers (never official Live2D/Cubism `.moc3`), and require `rust-anything gate`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and visual/overlay checks before declaring completion.
Consequences: Consistent localization, compliant terminology, and an enforceable definition of done.

## ADR-009: GPUI (`gpui-kit`) Subprocess Control & Settings Panel
Status: accepted (2026-12-15)
Context: `egui` required manual custom layouting for growing Settings/Controls tabs, while GPUI (`gpui-kit`) owns its own NSApplication event loop (`Application::run`) which cannot cleanly coexist in-process with `winit` + `tray-icon` + `muda` on the same macOS main thread.
Decision: Replace `egui*` crates with `gpui-kit` rendered in an isolated `--ui-panel` subprocess of the single `ravatar` binary (`ControlPanelHost` in the main `winit` process, `RavatarPanelRoot` in the GPUI child). The GPUI child sets `ActivationPolicy::Accessory` (no duplicate Dock icon) and `QuitMode::LastWindowClosed`, communicating over a private `0600` Unix domain socket (loopback TCP fallback on non-Unix) carrying newline-delimited JSON (`PanelFullState` on connect/discrete edits, ~30 Hz coalesced `PanelLiveTick`, and typed `PanelToHost` actions). The window uses a native macOS `TitleBar` and master-detail `Sidebar` layout (`Controls`: Pose & Mood, Parameters, Parts; `Settings`: General, Overlay, Character, API Servers, App Info) with `Dark` / `Light` / `System` appearance support.
Consequences: Native GPU-accelerated Zed-style Control & Settings UX with complete event-loop isolation from the `winit` transparent avatar overlay, zero WebView overhead, and zero extra binaries to package.

## ADR-010: Retire `rig_core.mjs` Math Parity & Adopt Unified 2.5D Head Surface Morphing
Status: accepted (2026-12-16)
Context: Enforcing exact formula parity with `../virtuber`'s `rig_core.mjs` / `runtime.js` caused two visible artifacts when characters look left/right: (1) `head_base` deformed with a uniform planar `depth = 0.0` while `eye_white` used `depth = 0.55`, causing eye-socket and eyelid shading baked into `head_base` to lag ~21px behind the eyes; (2) the symmetric `bulge` function shifted left/right face contours rigidly without 3/4 silhouette morphing, causing the far eye to crowd the outer face edge, the chin tip to lag behind the mouth, and the far ear to protrude past the cheek.
Decision: Retire the mandatory mathematical parity constraint with `../virtuber` `runtime.js` / `ref/rig-js/rig_core.mjs` (keeping `../virtuber` read-only and leaving `ref/rig-js/` + `rust/units/rig-core-rs/` on disk as archived Wave 1 references). Make `crates/ravatar-rig` the independent source of truth for Ravatar's 2.5D rig math: subdivide `head_base` to `32×32`, scale maximum yaw/pitch travel by `0.5` (`HEAD_TURN_SCALE = 0.5`) so full-range turns stay subtle and natural, move `head_base` and facial features onto a unified Gaussian/elliptical 3D head dome (`face_dome`) so `eye_white`/`head_base` have zero eye-socket slip, add directional 3/4 cheek roundness / near-jaw taper / far-ear tuck exclusively to `head_base` outside the eye band, keep `nose` foreground relief and gentle `back_hair` counter-parallax, and enforce rest-pose identity, mirror symmetry, strictly positive Jacobian, and landmark alignment via `ravatar-rig` tests.
Consequences: All existing character packages (`.yaml`/`.webp`/`.zip`) gain smooth 3/4 face morphing and locked eye-socket shading with zero asset changes; `rust-anything gate` is retired from the mandatory verification gate while `crates/ravatar-rig` tests guard geometric integrity.
