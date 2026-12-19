# Gaksi — Technical Design & Architecture Specification

**Gaksi** is a pure-Rust, macOS-first **Live2D-style transparent desktop avatar** application built from the Nano Banana 3 separated-layer web rig (`../virtuber/.agents/skills/nano-banana-live2d/assets/viewer/`).

> **Terminology Note**: Gaksi implements a custom 2D triangle-grid WebGPU rig over Nano Banana 3 separated layer images. It is **not** affiliated with Live2D Inc. and does not use the Live2D Cubism SDK or `.moc3` files.

---

## 1. Goals & Scope

1. **Character-Only Transparent Desktop Overlay + Tray Control**: Float the animated character directly over any desktop application with zero window chrome, zero drop shadow, full alpha transparency outside the character silhouette, optional click-through, and a macOS menu bar tray icon (`tray-icon` + `muda`).
2. **Full Web-Viewer Control Parity (Native Control Window)**: Expose every expression, motion, toggle, parameter slider (live tracking + drag-to-pin + double-click unpin), physics/wind setting, part visibility toggle, background mode, and exploded/wireframe inspection mode inside a dedicated GPUI (`gpui-kit`) master-detail window (`--ui-panel` subprocess)—keeping the avatar overlay 100% unobstructed.
3. **Local REST API (`axum`)**: Provide a localhost-only HTTP/JSON API (`127.0.0.1:7780` by default) so external tools (TTS lip-sync, LLM agents, Stream Deck, shell scripts) can query state and drive expressions, motions, gaze, mouth openness, sliders, and window overlay flags in real time.
4. **Native Deterministic 2.5D Rig Engine (`crates/gaksi-rig`)**: Originally bootstrapped from [`ref/rig-js/rig_core.mjs`](ref/rig-js/rig_core.mjs) via `rust-anything` in Wave 1 and now independently evolved (`ADR-010`) with unified 3D head dome morphing, 4-substep spring physics, and geometric invariant tests.

---

## 2. Architecture & Crate Boundaries

```mermaid
flowchart LR
    subgraph Core["crates/gaksi-core"]
        Assets["Model & WebP Loader"]
        Config["Atomic config.json"]
        Bus["Command Channel + Arc<RwLock<RigSnapshot>>"]
        API["Tokio Runtime + axum REST API (127.0.0.1:7780)"]
        API -->|RigCommand| Bus
        Bus -->|Read Snapshot| API
    end

    subgraph Rig["crates/gaksi-rig (#![forbid(unsafe_code)])"]
        Math["Deform / Blink / Head / Body / Hair Math"]
        Phys["4-Substep Springs & Auto Blink/Breath/Talk"]
        Presets["EXPR / MOTIONS / GRID / DEPTH / SPRING_K"]
    end

    subgraph App["crates/gaksi-app (Main Thread)"]
        Loop["winit EventLoop + EventLoopProxy<AppEvent>"]
        Overlay["Avatar Overlay Window (wgpu WGSL, Transparent, Click-Through)"]
        Panel["Control & Settings Panel (--ui-panel GPUI / gpui-kit subprocess)"]
        Tray["macOS Menu Bar Tray (tray-icon + muda)"]
        Cursor["Global Cursor Tracker (NSEvent::mouseLocation)"]
    end

    Core -->|RigState / RigSnapshot| Rig
    App -->|Commands & Frame Tick| Core
    Core -->|EventLoopProxy::send_event| Loop
    Overlay -->|Deform vertices| Rig
```

Dependency order is strictly acyclic: **`gaksi-rig` <- `gaksi-core` <- `gaksi-app`**.

### 2.1 `crates/gaksi-rig`
- `#![forbid(unsafe_code)]`, zero I/O, zero GPU/windowing dependencies.
- Holds the verified math lifted from `rust/units/rig-core-rs/src/port.rs`, plus stateful frame simulation (`RigSimulation`):
  - 14 interpolated parameters (`ax`, `ay`, `az`, `bx`, `bz`, `eyeL`, `eyeR`, `ebx`, `eby`, `browY`, `browA`, `mOpen`, `mForm`, `cheek`).
  - 4 user settings (`breath`, `physics`, `hair`, `wind`).
  - Exponential parameter smoothing (`1 - exp(-dt * RATE[k])`).
  - 4-substep semi-implicit Euler springs (`hairS`, `hairY`, `hop`, plus per-part spring with deterministic jitter `0.88 + 0.24 * ((p.z * 0.618) % 1)`).
  - Auto blink, breathing sine wave (`3.6s` period), random idle gaze saccades, procedural `talk` mouth cadence, and external TTS `talk_level` override with `ttl_ms` decay.
  - Triangle-grid mesh builder (`build_mesh`) generating `rest`, `uv`, `tri`, and `line` index buffers per `PartSpec`.

### 2.2 `crates/gaksi-core`
- `#![forbid(unsafe_code)]`.
- **Asset discovery & loading**: Reads `assets/characters/<slug>/model.yaml`, decodes WebP textures (`image` crate with `webp` feature) into RGBA8 pixel buffers, and computes premultiplied alpha upload buffers for `wgpu` (matching WebGL's `UNPACK_PREMULTIPLY_ALPHA_WEBGL = true`).
- **Concurrency bridge**:
  - `mpsc` / `crossbeam_channel` (or `async_channel`) carrying `RigCommand` from REST API, Tray, and Control UI into the simulation owner.
  - `Arc<RwLock<RigSnapshot>>` updated at the end of each simulation tick (or synchronously inside `--headless` loop) so `GET /api/v1/state` is lock-fast and non-blocking.
  - Wakes the GUI event loop immediately on external API commands via a generic callback / `Notifier` trait wrapping `EventLoopProxy<AppEvent>`.
- **Tokio + `axum` REST Server**: Dedicated Tokio multi-thread (2 workers) runtime owned by `CoreRuntime`, independent of the `winit` main thread.
- **Persistence**: Atomic write (`.json.tmp` -> rename) to `directories::ProjectDirs::from("dev", "homin", "gaksi")/config.json`.

### 2.3 `crates/gaksi-app`
- Binary crate (`gaksi`).
- Owns `winit::event_loop::EventLoop<AppEvent>`, shared `wgpu::Instance` / `Adapter` / `Device` / `Queue`, two windows (Avatar Overlay + lazy/toggleable Control Panel), macOS `tray-icon` + `muda`, and macOS `objc2` window/cursor integration (`NSWindow::setHasShadow(false)`, `setOpaque(false)`, `setIgnoresMouseEvents`, `NSEvent::mouseLocation`).

---

## 3. Asset Contract

Default runtime assets live under `assets/characters/go-gopher/`:

```text
assets/characters/go-gopher/
├── model.yaml     # Rig schema ("gaksi-character/v1"), 1752×2336 canvas, landmarks, tuning, 10 parts
├── rig.yaml       # Source calibration output (reference)
├── master.png     # Original 1752×2336 master illustration (reference / thumbnail)
└── parts/         # 10 cropped RGBA WebP textures
    ├── body.webp
    ├── eye_white.webp
    ├── eyes_closed.webp
    ├── head_base.webp
    ├── iris.webp
    ├── mouth_closed.webp
    ├── mouth_open.webp
    ├── nose.webp
    ├── santa_hat.webp
    └── scarf.webp
```

### `model.yaml` Contract
- `width: 1752`, `height: 2336`, `schema: "gaksi-character/v1"`.
- `parts[]`: each item contains `{ id, role, z, rest, crop: { x, y, w, h }, src: "parts/<id>.webp", depth?, swing?, label?, optional? }`.
  - `optional` (`bool`, default `false`): when `true`, the part starts unequipped (`visible: false`) until explicitly enabled by the user.
- `src` uses **relative file paths** (`parts/<id>.webp`), never embedded `data:image/...` URIs.
- **Multi-character discovery**: On startup, scan `assets/characters/` (and optional user data dir `characters/`) for character directories containing `model.yaml` or `.gaksi` archives of a character folder, making character switching clean in future waves. A `.gaksi` package is a zip archive whose extension is `.gaksi`.

---

## 4. WGSL Shader Parity Specification

The `wgpu` renderer in `gaksi-app` reproduces the exact WebGL 1 shaders and pipeline state of `runtime.js` (`VS`, `FS`, `LVS`, `LFS`).

### 4.1 Render Pipeline & Blending
- **Format**: Surface format with alpha support (e.g., `Bgra8UnormSrgb` or `Bgra8Unorm`; decode textures consistently so sRGB gamma matches browser Canvas2D/WebGL).
  > **Gamma Note**: WebGL 1 in `runtime.js` uploads `RGBA`/`UNSIGNED_BYTE` textures and outputs linear-encoded sRGB values directly to a non-sRGB framebuffer without hardware sRGB conversion. Use a non-sRGB surface view (or match `Bgra8Unorm` / linear texture view) so colors, blush `mix()`, and alpha compositing match Chrome/Safari 1:1.
- **Premultiplied Alpha**:
  - When uploading each WebP texture, premultiply `rgb = round(rgb * a / 255)` (equivalent to `gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true)`).
  - Pipeline blend state:
    ```rust
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
    ```
- **Clear Color**:
  - `bg == "transparent"`: `wgpu::Color::TRANSPARENT` (`0, 0, 0, 0`) — desktop shows through wherever no part covers the pixel.
  - `bg == "dark"` / `"studio"` / `"green"`: render full-screen background quad or clear color matching `template.html` (`#150f1c`/`#241729`, `#ece8f1`, `#00b140`).

### 4.2 Textured Mesh Shader (`part.wgsl`)

Vertex inputs (`VertexInput`):
- `pos: vec2<f32>` (deformed canvas coordinates)
- `uv: vec2<f32>` (static mesh UVs `[0, 1]`)
- `muv: vec2<f32>` (mask UVs computed on CPU for `iris` via `invBlinkXform`)
- `rest: vec2<f32>` (undeformed canvas coordinates, used for cheek blush distance)
- `alpha: f32` (per-vertex crossfade alpha for blinking / mouth open)

Uniforms (`PartUniforms`):
- `view: vec4<f32>` (`[sx, sy, tx, ty]` from `view_uniform`, mapping canvas `[0..W, 0..H]` to NDC `[-1..1, 1..-1]`)
- `use_mask: f32` (`1.0` when `role == "iris" && eye_white.visible && explode < 0.05`, else `0.0`)
- `alpha_mul: f32` (`1.0` normal, `0.5` for secondary `brows` pass)
- `blush: f32` (`P.cheek` when `role == "head_base"`, else `0.0`)
- `cheek: vec4<f32>` (`[left_x, left_y, right_x, right_y]`)
- `cheek_r: f32`
- `tint: vec3<f32>` (`ROLE_COLOR[role]`)
- `tint_amt: f32` (`0.0` default)

Fragment logic (exact match to `runtime.js` `FS` lines 132–149):
```wgsl
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    var c = textureSample(t_tex, s_linear, in.uv);
    if (u.use_mask > 0.5) {
        let m = textureSample(t_mask, s_linear, in.muv);
        var inside = clamp((m.a - 0.22) / 0.68, 0.0, 1.0);
        let mr = m.rgb / max(m.a, 0.001);
        let luma = dot(mr, vec3<f32>(0.299, 0.587, 0.114));
        let behind = clamp((luma - 0.45) / 0.20, 0.0, 1.0);
        if (in.muv.x < 0.0 || in.muv.y < 0.0 || in.muv.x > 1.0 || in.muv.y > 1.0) {
            inside = 0.0;
        }
        c *= inside * behind;
    }
    if (u.blush > 0.0) {
        let d1 = distance(in.rest, u.cheek.xy) / u.cheek_r;
        let d2 = distance(in.rest, u.cheek.zw) / u.cheek_r;
        let b = (exp(-d1 * d1 * 2.2) + exp(-d2 * d2 * 2.2)) * u.blush * 0.42;
        c = vec4<f32>(mix(c.rgb, vec3<f32>(1.0, 0.42, 0.5) * c.a, clamp(b, 0.0, 1.0)), c.a);
    }
    let rgb = mix(c.rgb, u.tint * c.a, u.tint_amt);
    return vec4<f32>(rgb, c.a) * u.alpha_mul * in.alpha;
}
```
> **Important WGSL Detail**: Notice `textureSample` must NOT be inside non-uniform control flow if strict uniformity applies — sample both `t_tex` and `t_mask` unconditionally before `if (u.use_mask > 0.5)` to satisfy WGSL uniformity rules!

### 4.3 Secondary Passes & Wireframe (`wire.wgsl`)
1. **Brows Through Bangs**: After rendering all visible parts in ascending `z` order (`10..60`), if `brows.visible && front_hair.visible && explode < 0.05`, draw `brows` a second time with `alpha_mul = 0.5`.
2. **Wireframe Overlay**: When `wire == true`, draw each part's `bLine` buffer (`PrimitiveTopology::LineList`) using `ROLE_COLOR[role]` at `alpha = 0.55` (`vec4(color.rgb * 0.55, 0.55)`).
3. **Exploded View**: When `explode > 0.0`, smoothly interpolate `explode` toward `explode_target` (`1 - exp(-dt * 5)`), scale view by `1 - 0.56 * explode`, offset each part diagonally via `explode_offset(i, n, W, H, explode)`, and inspect individual part toggles from the GPUI panel.

---

## 5. Feature 1 — System Tray & Transparent Character-Only Overlay

### 5.1 Transparent Overlay Mode (`transparent_overlay: true`, default)
When enabled, **everything outside the character silhouette is completely transparent**:
- **Window creation (`winit`)**:
  - `with_transparent(true)`
  - `with_decorations(false)` (no title bar, no traffic lights, no border)
  - `with_resizable(true)` (programmatic / corner resize when unlocked)
  - `with_window_level(WindowLevel::AlwaysOnTop)` (configurable)
  - Initial size e.g. `520 × 680` logical px positioned at bottom-right of primary monitor (restored from `config.json`).
- **macOS `NSWindow` attributes (`objc2-app-kit`)**:
  - `ns_window.setOpaque(false)`
  - `ns_window.setBackgroundColor(Some(&NSColor::clearColor()))`
  - `ns_window.setHasShadow(false)` — **critical** on macOS, otherwise macOS draws a rectangular window shadow around the invisible bounding box!
  - `ns_window.setCollectionBehavior(...)` optional toggle for staying visible across Spaces or normal Space behavior.
- **`wgpu` Surface Configuration**:
  - Pick `CompositeAlphaMode::PostMultiplied` (standard on macOS Metal `CAMetalLayer`) or `PreMultiplied` fallback; clear framebuffer with `Color::TRANSPARENT`.
  - No UI widgets, hints, or panels are drawn on the avatar window in overlay mode.

### 5.2 Click-Through Mode (`click_through: bool`)
- Toggleable from the **Tray Menu**, **Control Panel**, or **REST API**.
- Calls `window.set_cursor_hittest(enabled: !click_through)` (which maps to `NSWindow::setIgnoresMouseEvents(click_through)` on macOS).
- **Alpha Hit-Testing Option (Phase 2 enhancement / stretch)**: Optionally sample rendered/CPU hit mask under cursor so transparent margins pass clicks through while clicking directly on the character body still triggers hop/drag unless full click-through is forced.
- **Global Cursor Tracking (`global_cursor: bool`, default `true` in overlay)**:
  - Because `winit`'s `CursorMoved` only fires while the pointer is inside a non-click-through window, poll `NSEvent::mouseLocation()` (converted from Cocoa bottom-left screen coords to top-left screen coords, then relative to the avatar window's head center `(hc.x, hc.y)`).
  - Keeps eyes and head following the user's cursor across the entire desktop even while working in another app or with click-through enabled.

### 5.3 Direct Avatar Window Interactions (when `click_through == false`)
Matches `runtime.js` `wire()` lines 702–729:
- **Left Click**: Trigger `hop` impulse (`hop.v -= H * 0.5`) + random 1.3s reaction expression (`wink`, `smile`, `surprised`, `shy`). The rest pose is sunk by the hop peak (`hop_rest_reserve`, about `0.030 * H + 4` canvas px) so the upward hop stays inside that slack and the transparent viewport bottom does not open a gap under the silhouette.
- **Left Drag** (when `window_drag_mode == "window"`, default for desktop pet) or **Option + Drag**: Move the OS window across the desktop (`window.drag_window()`).
- **Right Drag** (or Left Drag when `window_drag_mode == "pan"`): Pan character inside the canvas (`pan_x`, `pan_y`).
- **Mouse Wheel**: Zoom (`clamp(zoom * exp(-delta_y * 0.0012), 0.6, 3.0)`).
- **Double Click**: Reset canvas view (`zoom = 1, pan_x = 0, pan_y = 0`).
- **Cursor**: Hovering the character silhouette uses the pointing-hand cursor; an active left/right drag uses the grabbing cursor. Both apply only while click-through is disabled. Transparent window margins keep the default arrow.
- **Keyboard Shortcuts** (when avatar or control window focused):
  - `w`: Toggle wireframe mesh (`wire`)
  - `e`: Toggle exploded layer breakdown (`layers`)
  - `Space`: Play `hop` motion
  - `Cmd+,`: Open / focus Control Panel window
  - `Cmd+Shift+T`: Toggle Click-Through (also accessible via tray so user is never locked out)

### 5.4 macOS Menu Bar Tray (`tray-icon` + `muda`)
Always stays alive on the main thread for the entire process lifetime:
- **Tray Icon**: Cropped face/head thumbnail generated from `master.png` / `head_base` (`32×32` / `44×44` RGBA template or color icon).
- **Menu Items**:
  1. `Gaksi — RS-Homin Bob` (disabled header) + status (`API: 127.0.0.1:7780`)
  2. `Show / Hide Avatar` (`CheckMenuItem`)
  3. `Transparent Overlay (Character Only)` (`CheckMenuItem`)
  4. `Click-Through (Pass Mouse Events)` (`CheckMenuItem`)
  5. `Always on Top` (`CheckMenuItem`)
  6. `Global Cursor Follow` (`CheckMenuItem`)
  7. ---
  8. `Open Control Panel…` (`Cmd+,`)
  9. `Expressions >` (`Normal`, `Smile`, `Tsun`, `Shy`, `Wink`, `Surprised`, `Angry`, `Sleepy`)
  10. `Motions >` (`Nod`, `Head Tilt`, `Talk (Toggle)`, `Breeze`, `Hop`)
  11. `Background >` (`Transparent`, `Dark`, `Studio Light`, `Green Screen`)
  12. `Reset View` / `Reset All Parameters`
  13. ---
  14. `Copy REST API URL` (`http://127.0.0.1:7780`)
  15. `Quit Gaksi`

---

## 6. Feature 2 — Native Control & Settings Panel (GPUI `gpui-kit` Window)

To preserve full interactive control without polluting the transparent avatar overlay, Gaksi launches a dedicated **Control & Settings Window** (`760 × 640` logical px, min `640 × 480`, opened on demand via Tray or `Cmd+,`, or `--control-panel` flag) rendered with GPUI (`gpui-kit`) inside an isolated `--ui-panel` subprocess (`ActivationPolicy::Accessory` on macOS, private local Unix socket IPC with the main `winit` process).

### Full Parity with Web Viewer (`template.html` + `runtime.js` + `i18n.js`)
1. **Master-Detail Layout & Persistent Live Header**:
   - Left non-collapsible `Sidebar` grouped into **Controls** (`Pose & Mood`, `Parameters`, `Parts`) and **Settings** (`General`, `Overlay`, `Character`, `API Servers`, `App Info`) with a persistent `Reset All` footer button.
   - Persistent `LiveHeaderBar` showing localized character name & intro, live active expression pill, active motion/talk badge, and real-time `FPS` readout.
2. **Pose & Mood (`Controls`)**:
   - **Expressions Grid (8 choices, active highlight)**: `normal`, `smile`, `tsun`, `shy`, `wink`, `surprised`, `angry`, `sleepy`.
   - **Motions Bar (5 choices, playing highlight)**: `nod`, `tilt`, `talk` (persistent toggle), `breeze`, `hop`.
   - **Behavior & View Switches**: `Mouse Follow`, `Auto Blink`, `Breathing`, `Physics`, `Show Mesh (w)`, `Layer Breakdown (e)`.
3. **Grouped Parameter Sliders (`Controls` -> `Parameters`, Live Sync + Pinning)**:
   - **Head & Face Angle**: `ax` (`-1..1`), `ay` (`-1..1`), `az` (`-15..15`).
   - **Eyes & Face**: `eyeL` (`0..1.2`), `eyeR` (`0..1.2`), `ebx` (`-1..1`), `eby` (`-1..1`), `browY` (`-1..1`), `browA` (`-1..1`), `mOpen` (`0..1`, hidden if model lacks `mouth_open`), `mForm` (`-1..1`), `cheek` (`0..1`).
   - **Body & Physics**: `bx` (`-1..1`), `bz` (`-1..1`), `s:breath` (`0..2`), `s:physics` (`0..2`), `s:hair` (`0..2`), `s:wind` (`0..1.5`).
   - **Pinning interaction**: Dragging a parameter slider marks it pinned (`📌` indicator) and locks it against expressions/idle/follow; double-clicking the slider row (or clicking unpin / `Clear Pins`) unpins it (or resets a setting to default `S0`).
4. **Part Layers Checklist (`Controls` -> `Parts`)**:
   - Listed in reverse `z` order (`front_hair` down to `back_hair`), showing localized part name, role badge, switch visibility toggle, and cropped pixel dimensions (`711×644` etc.).
5. **Settings Panes (`Settings`)**:
   - **General**: Language (`ko` default, `en`, `ja`, `zh`), open control panel on startup, and panel appearance (`Dark` / `Light` / `System`).
   - **Overlay**: Display toggles (`Transparent Overlay`, `Click-Through`, `Always on Top`, `Global Cursor Follow`, `Show Avatar Window`), background mode (`transparent`, `dark`, `studio`, `green`), size presets (`400×530`, `520×680`, `720×960`), `Reset View`, and input/drag mode toggles.
   - **Character**: Searchable discovered character selector, custom path loader, refresh button, and `Open Characters Folder`.
   - **API Servers**: Live REST/gRPC server status pills with copy buttons, enable/CORS/bind address inputs, shared Bearer token masked input, `Apply & Save`, and `Reset Defaults`.
   - **App Info**: Version readout, `config.json` path reveal button, and Nano Banana 3 attribution banner.

---

## 7. Feature 3 — Local REST API (`axum`)

### 7.1 Server Lifecycle & Threading
- Bound address defaults to `127.0.0.1:7780` (configurable via `--api-bind` or `config.json`; disable with `--no-api`).
- Spawned on `gaksi-core`'s dedicated Tokio runtime.
- **Write path**: Handlers validate JSON payloads -> enqueue `RigCommand` on the command channel -> call `notifier.wake()` (`EventLoopProxy::send_event(AppEvent::Wake)` in GUI mode, or immediate tick in `--headless` mode) -> wait briefly (or apply immediately via shared state ack) -> return updated snapshot or confirmation.
- **Read path**: Handlers read `Arc<RwLock<RigSnapshot>>` directly without blocking the render thread.

### 7.2 Security & Validation
- Loopback-only (`127.0.0.1`) by default.
- Optional Bearer authentication: if `GAKSI_API_TOKEN` env var (or config `api_token`) is non-empty, require `Authorization: Bearer <token>` on all endpoints except `GET /api/v1/health`.
- Strict validation: unknown expression/motion/part IDs, NaN/Inf floats, or out-of-range numbers return `400 Bad Request` (`404 Not Found` for unknown `part_id`) with JSON `{ "error": { "code": "...", "message": "..." } }`.
- CORS: disabled by default; opt-in via `--api-cors` / `config.json` for local browser dashboards.

### 7.3 Endpoint Reference

| Method & Path | Purpose | Request Body (JSON) | Response (200 OK) |
| --- | --- | --- | --- |
| `GET /api/v1/health` | Liveness & metadata | — | `{ "status": "ok", "version": "0.1.0", "character": "go-gopher", "headless": false }` |
| `GET /api/v1/state` | Full live rig, overlay & FPS snapshot | — | `RigSnapshot` JSON (params, pins, settings, auto flags, expr, motion, talking, window, parts visibility, fps) |
| `GET /api/v1/model` | Static character metadata & landmarks | — | `{ "schema", "width", "height", "meta", "landmarks", "tuning", "parts": [{ id, role, z, crop, label }] }` |
| `POST /api/v1/expression` | Set base or temporary reaction expression | `{ "name": "smile", "duration_ms": null }` (`duration_ms` triggers `react_expr` temporary override) | Updated `{ "expr", "react_expr" }` |
| `POST /api/v1/motion` | Trigger one-shot motion (`nod`/`tilt`/`breeze`/`hop`) or `talk` | `{ "name": "nod" }` | `{ "motion": "nod", "talking": false }` |
| `PATCH /api/v1/params` | Set/pin parameters (or unpin explicit keys with `null`) | `{ "params": { "ax": 0.4, "mOpen": 0.7 }, "pin": true, "mode": "manual" }` | `{ "params": {...}, "pins": {...}, "mode": "..." }` |
| `DELETE /api/v1/params/pins` | Clear all pinned parameters (or `?keys=ax,ay`) | — | `{ "pins": {} }` |
| `PATCH /api/v1/settings` | Update `breath`, `physics`, `hair`, `wind` (`0..2`) | `{ "wind": 1.1, "hair": 1.5 }` | `{ "settings": {...} }` |
| `PATCH /api/v1/toggles` | Update `mode`, `blink`, `breath`, `physics`, `wire`, `layers`, `bg`, `global_cursor` | `{ "blink": false, "wire": true, "bg": "transparent" }` | `{ "mode", "auto", "wire", "layers", "bg", "global_cursor" }` |
| `PATCH /api/v1/parts/{id}` | Show/hide a single part layer | `{ "visible": false }` | `{ "id": "santa_hat", "visible": false }` |
| `POST /api/v1/talk` | Toggle procedural talk OR stream live TTS lip-sync openness | `{ "talking": true }` OR `{ "open": 0.65, "form": 0.2, "ttl_ms": 180 }` | `{ "talking": true, "live_talk_open": 0.65 }` |
| `PATCH /api/v1/window` | Control transparent overlay, click-through, always-on-top, panel, geometry & camera | `{ "transparent_overlay": true, "click_through": true, "always_on_top": true, "visible": true, "control_panel_open": false, "x": 1200, "y": 400, "width": 520, "height": 680, "zoom": 1.1, "pan_x": 0, "pan_y": 0 }` | `WindowState` JSON |
| `POST /api/v1/pointer` | Inject virtual cursor position (normalized `[-1, 1]` or screen px, or `null` to release) | `{ "nx": 0.4, "ny": -0.2 }` or `{ "x": 400, "y": 300 }` or `{ "clear": true }` | `{ "pointer": ... }` |
| `POST /api/v1/reset` | Reset params, pins, expressions, part visibility, and/or view | `{ "view": true, "params": true }` | Full `RigSnapshot` |

### 7.4 External TTS Lip-Sync Behavior (`POST /api/v1/talk`)
When `open` (`0.0..=1.0`) is supplied with optional `form` (`-1.0..=1.0`) and `ttl_ms` (default `200` ms):
- Immediately drives `TG.mOpen` and `TG.mForm` without enabling random procedural chatter.
- Automatically decays `live_talk_open` back to `0.0` once `ttl_ms` elapses with no new packet, so the mouth closes cleanly if an external audio stream stops or crashes.

---

## 8. Persistence & CLI

### 8.1 Config (`config.json`)
Stored at `directories::ProjectDirs::from("dev", "homin", "gaksi").config_dir().join("config.json")` via atomic temp-file + rename:
- `character_dir`: path to active character directory or `.gaksi` package (defaults to `assets/characters/go-gopher`)
- `language`: `"ko"` | `"en"` | `"ja"` | `"zh"` (default `"ko"`)
- `window`: `{ x, y, width, height, transparent_overlay, click_through, always_on_top, visible, global_cursor, bg }`
- `api`: `{ enabled, bind_addr, cors_enabled }`

### 8.2 CLI Flags (`clap`)
```text
gaksi [OPTIONS]
  --character <SLUG_OR_DIR>  Character slug, directory containing model.yaml, or .gaksi character package [default: go-gopher]
  --list-characters          Print discovered character slugs and paths, then exit
  --api-bind <ADDR>          REST API bind address [default: 127.0.0.1:7780]
  --no-api                   Disable the REST API server (and gRPC unless --grpc-bind is set)
  --grpc-bind <ADDR>         gRPC API bind address [default: 127.0.0.1:7781]
  --no-grpc                  Disable the gRPC API server
  --api-cors                 Enable permissive localhost CORS headers
  --headless                 Run rig simulation + REST/gRPC APIs without opening GUI/tray (for CI & automated API tests)
  --control-panel            Open the GPUI control panel window immediately on startup
  --transparent              Start in transparent character-only overlay mode
  --opaque                   Start with opaque window and dark background
  --render-snapshot <PATH>   Render a single offscreen PNG snapshot and exit
  --snapshot-expr <NAME>     Expression preset for --render-snapshot [default: normal]
  --snapshot-params <JSON>   Manual rig parameter overrides JSON for --render-snapshot
  --snapshot-bg <MODE>       Background mode for --render-snapshot (transparent, dark, studio, green)
  --snapshot-wire            Enable wireframe overlay in --render-snapshot
  --snapshot-layers          Enable exploded layer breakdown in --render-snapshot
  --snapshot-width <PX>      Output PNG width for --render-snapshot [default: 520]
  --snapshot-height <PX>     Output PNG height for --render-snapshot [default: 680]
```

---

## 9. Verification Plan

1. **Wave 1 (`rust-anything` Rig Parity)**:
   - `rust-anything analyze ref/rig-js --json` (17/17 bridgeable exports)
   - `rust-anything bridge ref/rig-js rig_core.mjs --end-state scaffold -o rust/units/rig-core-rs`
   - `rust-anything record rust/units/rig-core-rs --float-tolerance 1e-6 --from-tests -- node test_smoke.mjs`
   - `rust-anything build` -> `diff` (100% pass) -> `gate` (PASS)
   - Lift pure math into `crates/gaksi-rig`.
2. **Wave 2 (`gaksi-core` & REST API Tests)**:
   - Unit tests for WebP asset decoding, `model.yaml` parsing, config atomic writes, validation errors (`400`/`404`), bearer auth (`401`), and `axum::Router` `tower::ServiceExt::oneshot` coverage of all 14 endpoints + `POST /api/v1/talk` `ttl_ms` decay.
   - `cargo test --workspace` + `--headless` integration smoke test via HTTP.
3. **Wave 3–4 (WGSL Renderer, Overlay, Tray & Control Panel)**:
   - Headless/offscreen `wgpu` texture render test comparing resting pose and expressions (`wink`, `smile`, `surprised`, `talk`) against `assets/characters/go-gopher/master.png` / web viewer screenshots.
   - Interactive macOS desktop verification: transparent overlay has zero rectangular shadow (`setHasShadow(false)`), click-through passes clicks to underlying terminal/editor while eyes still track cursor, tray toggles restore clickability, control panel pins/unpins parameters live, and `curl` REST calls update the live avatar instantaneously.
4. **Workspace Quality Gate**:
   - `cargo fmt --all --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
   - `cargo build --release -p gaksi-app`
