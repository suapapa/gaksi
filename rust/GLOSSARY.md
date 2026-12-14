# Domain Glossary (Web Viewer `runtime.js` -> Ravatar Rust)

| Original JS / Viewer Term | Meaning | Rust Target (`crate::module::Type`) |
| --- | --- | --- |
| `window.__MODEL__` / `model.yaml` | Parsed character rig spec, landmarks, tuning, and cropped parts | `ravatar_core::model::CharacterModel` |
| `PartSpec` (`M.parts[]`) | Individual layer metadata (`id`, `role`, `z`, `crop`, `depth`, `swing`, `src`) | `ravatar_rig::types::PartSpec` |
| `PartRole` (`role`) | Semantic layer role (`back_hair`, `body`, `arm`, `head_base`, `eye_white`, `iris`, `eyes_closed`, `brows`, `nose`, `mouth_closed`, `mouth_open`, `front_hair`, `hair_tail`, `side_lock`, `accessory_head`, `accessory_body`) | `ravatar_rig::types::PartRole` |
| `Landmarks` (`L`) | Facial & torso pixel coordinates (`head`, `headCenter`, `face`, `headPivot`, `eyeL/R`, `irisL/R`, `browL/R`, `closedL/R`, `mouth`, `mouthOpen`, `nose`, `neckY`, `frontHair`, `backHair`) | `ravatar_rig::types::Landmarks` |
| `P` / `TG` / `ZERO` / `RATE` | Smoothed parameter state, targets, defaults, and exponential smoothing rates (14 keys: `ax`..`cheek`) | `ravatar_rig::params::RigParams` |
| `S` / `S0` | User settings (`breath`, `physics`, `hair`, `wind`) | `ravatar_rig::params::RigSettings` |
| `EXPR` (`normal`, `smile`, `tsun`, `wink`, `surprised`, `sleepy`, `angry`, `shy`) | 8 named facial expression parameter presets | `ravatar_rig::presets::ExpressionId` |
| `MOTIONS` (`nod`, `tilt`, `breeze`, `hop`, `talk`) | 4 time-curve motions + procedural/TTS `talk` state | `ravatar_rig::presets::MotionId` |
| `spring` / `stepSpring` | Damped harmonic oscillator (`x`, `v`, `k`, `c`) integrated with 4 substeps | `ravatar_rig::physics::Spring` |
| `deform(p)` | Per-vertex CPU mesh deformation + `iris` mask UV calculation | `ravatar_rig::deform::deform_vertex` / `deform_part_mesh` |
| `blinkXform` / `invBlinkXform` | Eyelid vertical squash/stretch and inverse UV lookup for `iris` mask | `ravatar_rig::deform::blink_xform` / `inv_blink_xform` |
| `headXform` / `bodyXform` / `hairSwing` | Pseudo-3D head bulge+parallax+roll, torso breath+twist, traveling hair wave | `ravatar_rig::deform::{head_xform, body_xform, hair_swing}` |
| `explodeOffset` (`explode`) | Diagonal layer breakdown offset & alpha lift (`layers` toggle) | `ravatar_rig::deform::explode_offset` |
| `VS` / `FS` & `LVS` / `LFS` | Textured mesh WebGL shader (iris mask + Gaussian blush) and wireframe shader | `ravatar_app::renderer::shaders::{part.wgsl, wire.wgsl}` |
| `state` + `live2d` JS API | Combined runtime state, auto toggles, pins, and window overlay flags | `ravatar_core::state::{RigSnapshot, RigCommand, WindowState}` |
| `template.html` `#left`/`#right`/`#toolbar` | Web viewer UI panels & parameter sliders | `ravatar_app::ui::ControlPanelHost` / `RavatarPanelRoot` (GPUI `gpui-kit`) |
| `TrayIcon` + `muda` | macOS menu bar tray icon and quick-control menu | `ravatar_app::tray::RavatarTray` |
| `axum` REST Server | Local HTTP/JSON control & state API (`127.0.0.1:7780`) | `ravatar_core::api::ApiServer` |
