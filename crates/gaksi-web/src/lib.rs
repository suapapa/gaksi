//! Browser WebAssembly (`wasm-bindgen` + WebGPU/WebGL2) viewer bridge for Gaksi `.gaksi` character packages.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use gaksi_model::{LoadedPackage, load_package_from_zip_bytes, strip_character_archive_suffix};
use gaksi_render::AvatarRenderer;
use gaksi_rig::{
    AutoFlags, BackgroundMode, ExpressionId, Landmarks, ModelMeta, ModelSpec, MotionId, ParamKey,
    Point2, Radii, Rect, RigMode, RigSimulation, SettingKey, Tuning,
};
use serde::Serialize;

/// Character metadata returned to the web UI when a `.gaksi` package finishes loading.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebCharacterSummary {
    pub slug: String,
    pub name: String,
    pub intro: String,
    pub width: f64,
    pub height: f64,
    pub parts: Vec<WebPartSummary>,
}

/// Per-part visibility and metadata entry exposed to the web UI.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebPartSummary {
    pub id: String,
    pub role: String,
    pub z: f64,
    pub optional: bool,
    pub visible: bool,
}

/// Serializable snapshot of current simulation state for syncing web UI controls.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebStateSnapshot {
    pub has_model: bool,
    pub mode: RigMode,
    pub expr: ExpressionId,
    pub talking: bool,
    pub bg: BackgroundMode,
    pub wire: bool,
    pub explode: bool,
    pub zoom: f64,
    pub auto: AutoFlags,
    pub settings: gaksi_rig::RigSettings,
    pub pins: BTreeMap<ParamKey, f64>,
    pub params: gaksi_rig::RigParams,
}

/// Platform-independent simulation & control state shared between native tests and the WASM viewer.
pub struct ViewerCore {
    pub sim: RigSimulation,
    pub has_model: bool,
    pub viewport_logical: [f64; 2],
}

impl Default for ViewerCore {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewerCore {
    /// Creates an empty viewer simulation before any character `.gaksi` is loaded.
    #[must_use]
    pub fn new() -> Self {
        Self {
            sim: RigSimulation::from_model(&placeholder_model_spec()),
            has_model: false,
            viewport_logical: [520.0, 680.0],
        }
    }

    /// Parses and activates a character `.gaksi` package, preserving user display/physics preferences.
    pub fn load_zip_package(
        &mut self,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<(LoadedPackage, WebCharacterSummary), String> {
        let slug = slug_from_filename(file_name);
        let pkg = load_package_from_zip_bytes(slug, bytes).map_err(|err| err.to_string())?;

        let prev_mode = self.sim.mode;
        let prev_bg = self.sim.bg;
        let prev_wire = self.sim.wire;
        let prev_auto = self.sim.auto;
        let prev_settings = self.sim.settings;

        let mut next_sim = RigSimulation::from_model(&pkg.spec);
        next_sim.mode = prev_mode;
        next_sim.bg = prev_bg;
        next_sim.wire = prev_wire;
        next_sim.auto = prev_auto;
        next_sim.settings = prev_settings;

        self.sim = next_sim;
        self.has_model = true;

        let summary = build_summary(&pkg, &self.sim);
        Ok((pkg, summary))
    }

    /// Builds a JSON-serializable state snapshot.
    #[must_use]
    pub fn snapshot(&self) -> WebStateSnapshot {
        WebStateSnapshot {
            has_model: self.has_model,
            mode: self.sim.mode,
            expr: self.sim.expr,
            talking: self.sim.talking,
            bg: self.sim.bg,
            wire: self.sim.wire,
            explode: self.sim.explode_target > 0.5,
            zoom: self.sim.zoom,
            auto: self.sim.auto,
            settings: self.sim.settings,
            pins: self.sim.pins.clone(),
            params: self.sim.params,
        }
    }

    /// Serializes the current state snapshot to JSON.
    pub fn snapshot_json(&self) -> Result<String, String> {
        serde_json::to_string(&self.snapshot()).map_err(|err| err.to_string())
    }

    /// Applies an expression preset name.
    pub fn set_expression(&mut self, expr: &str) -> Result<(), String> {
        let parsed =
            ExpressionId::parse(expr).ok_or_else(|| format!("unknown expression: {expr}"))?;
        self.sim.set_expression(parsed);
        Ok(())
    }

    /// Triggers a motion (`nod`, `tilt`, `breeze`, `hop`, `talk`).
    pub fn trigger_motion(&mut self, motion: &str) -> Result<(), String> {
        let parsed = MotionId::parse(motion).ok_or_else(|| format!("unknown motion: {motion}"))?;
        self.sim.play_motion(parsed);
        Ok(())
    }

    /// Sets rig tracking mode (`follow`, `idle`, `manual`).
    pub fn set_mode(&mut self, mode: &str) -> Result<(), String> {
        let parsed = RigMode::parse(mode).ok_or_else(|| format!("unknown mode: {mode}"))?;
        self.sim.set_mode(parsed);
        Ok(())
    }

    /// Sets canvas background mode (`transparent`, `dark`, `studio`, `green`).
    pub fn set_background(&mut self, bg: &str) -> Result<(), String> {
        let parsed =
            BackgroundMode::parse(bg).ok_or_else(|| format!("unknown background: {bg}"))?;
        self.sim.bg = parsed;
        Ok(())
    }

    /// Sets an auto-animation flag (`blink`, `idle`, `breath`, `physics`).
    pub fn set_auto(&mut self, key: &str, enabled: bool) -> Result<(), String> {
        match key {
            "blink" => self.sim.auto.blink = enabled,
            "idle" => self.sim.auto.idle = enabled,
            "breath" => self.sim.auto.breath = enabled,
            "physics" => self.sim.auto.physics = enabled,
            _ => return Err(format!("unknown auto flag: {key}")),
        }
        Ok(())
    }

    /// Sets a tuning setting (`breath`, `physics`, `hair`, `wind`).
    pub fn set_setting(&mut self, key: &str, value: f64) -> Result<(), String> {
        let parsed = SettingKey::parse(key).ok_or_else(|| format!("unknown setting key: {key}"))?;
        if !value.is_finite() {
            return Err("setting value must be finite".to_owned());
        }
        self.sim.settings.set(parsed, value);
        Ok(())
    }

    /// Pins a rig parameter slider (`ax`, `ay`, `az`, `bx`, `bz`, `eyeL`, ...).
    pub fn set_param_pin(&mut self, key: &str, value: f64) -> Result<(), String> {
        let parsed = ParamKey::parse(key).ok_or_else(|| format!("unknown param key: {key}"))?;
        if !value.is_finite() {
            return Err("parameter value must be finite".to_owned());
        }
        let (min, max) = parsed.range();
        let clamped = value.clamp(min, max);
        self.sim.pins.insert(parsed, clamped);
        self.sim.manual.insert(parsed, clamped);
        Ok(())
    }

    /// Clears a single pinned rig parameter so expressions/follow/idle control it again.
    pub fn clear_param_pin(&mut self, key: &str) -> Result<(), String> {
        let parsed = ParamKey::parse(key).ok_or_else(|| format!("unknown param key: {key}"))?;
        self.sim.pins.remove(&parsed);
        self.sim.manual.remove(&parsed);
        Ok(())
    }
}

fn slug_from_filename(file_name: &str) -> String {
    let base = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file_name)
        .trim();
    let stripped = strip_character_archive_suffix(base);
    if stripped.is_empty() {
        "character".to_owned()
    } else {
        stripped.to_owned()
    }
}

fn build_summary(pkg: &LoadedPackage, sim: &RigSimulation) -> WebCharacterSummary {
    let name = pkg
        .spec
        .meta
        .name
        .as_ref()
        .and_then(|n| n.ko.as_deref().or(n.en.as_deref()))
        .unwrap_or(&pkg.slug)
        .to_owned();
    let intro = pkg
        .spec
        .meta
        .intro
        .as_ref()
        .and_then(|i| i.ko.as_deref().or(i.en.as_deref()))
        .unwrap_or("")
        .to_owned();
    let parts = sim
        .parts
        .iter()
        .map(|p| WebPartSummary {
            id: p.spec.id.clone(),
            role: p.spec.role.as_str().to_owned(),
            z: p.spec.z,
            optional: p.spec.optional,
            visible: p.visible,
        })
        .collect();

    WebCharacterSummary {
        slug: pkg.slug.clone(),
        name,
        intro,
        width: pkg.spec.width,
        height: pkg.spec.height,
        parts,
    }
}

fn placeholder_model_spec() -> ModelSpec {
    ModelSpec {
        schema: "gaksi/model@1".to_owned(),
        width: 520.0,
        height: 680.0,
        meta: ModelMeta::default(),
        landmarks: Landmarks {
            head: Rect {
                x: 160.0,
                y: 80.0,
                w: 200.0,
                h: 220.0,
            },
            head_center: Point2 { x: 260.0, y: 190.0 },
            face: Radii {
                rx: 95.0,
                ry: 105.0,
            },
            head_pivot: Point2 { x: 260.0, y: 300.0 },
            eye_line: None,
            eye_l: None,
            eye_r: None,
            iris_l: None,
            iris_r: None,
            brow_l: None,
            brow_r: None,
            closed_l: None,
            closed_r: None,
            cheek_l: None,
            cheek_r: None,
            mouth: None,
            mouth_open: None,
            nose: None,
            body: None,
            neck_y: 300.0,
            hair_top: None,
            front_hair: None,
            back_hair: None,
        },
        parts: Vec::new(),
        tuning: Tuning::default(),
    }
}

/// Ensures `AvatarRenderer::new_empty` stays linked and clippy-clean on host checks.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn render_empty_background_available(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> AvatarRenderer {
    AvatarRenderer::new_empty(device, format)
}

#[cfg(target_arch = "wasm32")]
mod wasm_viewer {
    use gaksi_rig::PointerInput;
    use wasm_bindgen::prelude::*;
    use web_sys::HtmlCanvasElement;

    use super::*;

    /// Browser WebGPU/WebGL2 avatar viewer controlled from JS via `wasm-bindgen`.
    #[wasm_bindgen]
    pub struct GaksiViewer {
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface: wgpu::Surface<'static>,
        surface_config: wgpu::SurfaceConfiguration,
        renderer: AvatarRenderer,
        backend_label: String,
        core: ViewerCore,
    }

    #[wasm_bindgen]
    impl GaksiViewer {
        /// Initializes `wgpu` (WebGPU with WebGL2 fallback) on the target `<canvas>` element.
        pub async fn create(canvas: HtmlCanvasElement) -> Result<GaksiViewer, JsValue> {
            console_error_panic_hook::set_once();

            let instance =
                wgpu::util::new_instance_with_webgpu_detection(wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL,
                    ..wgpu::InstanceDescriptor::new_without_display_handle()
                })
                .await;

            let surface = instance
                .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
                .map_err(|err| JsValue::from_str(&format!("create_surface failed: {err}")))?;

            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                    ..Default::default()
                })
                .await
                .map_err(|err| JsValue::from_str(&format!("request_adapter failed: {err}")))?;

            let backend_info = adapter.get_info();
            let backend_label = match backend_info.backend {
                wgpu::Backend::BrowserWebGpu => "WebGPU".to_owned(),
                wgpu::Backend::Gl => "WebGL2".to_owned(),
                other => format!("{other:?}"),
            };

            let required_limits = if backend_info.backend == wgpu::Backend::Gl {
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
            } else {
                wgpu::Limits::default()
            };

            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some("gaksi-web-device"),
                    required_limits,
                    ..Default::default()
                })
                .await
                .map_err(|err| JsValue::from_str(&format!("request_device failed: {err}")))?;

            let caps = surface.get_capabilities(&adapter);
            let format = caps
                .formats
                .iter()
                .copied()
                .find(|f| !f.has_srgb_suffix())
                .or_else(|| caps.formats.first().copied())
                .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

            let alpha_mode = if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
            {
                wgpu::CompositeAlphaMode::PreMultiplied
            } else if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
            {
                wgpu::CompositeAlphaMode::PostMultiplied
            } else {
                caps.alpha_modes
                    .first()
                    .copied()
                    .unwrap_or(wgpu::CompositeAlphaMode::Auto)
            };

            let width = canvas.width().max(1);
            let height = canvas.height().max(1);
            let surface_config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width,
                height,
                present_mode: wgpu::PresentMode::AutoVsync,
                alpha_mode,
                view_formats: vec![],
                desired_maximum_frame_latency: 2,
                color_space: wgpu::SurfaceColorSpace::Auto,
            };
            surface.configure(&device, &surface_config);

            let renderer = AvatarRenderer::new_empty(&device, format);
            let mut core = ViewerCore::new();
            core.viewport_logical = [f64::from(width), f64::from(height)];

            Ok(Self {
                device,
                queue,
                surface,
                surface_config,
                renderer,
                backend_label,
                core,
            })
        }

        /// Returns the active graphics backend (`"WebGPU"` or `"WebGL2"`).
        #[must_use]
        pub fn backend_name(&self) -> String {
            self.backend_label.clone()
        }

        /// Loads a `.gaksi` character package from bytes and returns metadata JSON.
        pub fn load_zip(&mut self, file_name: &str, bytes: &[u8]) -> Result<String, JsValue> {
            let (pkg, summary) = self
                .core
                .load_zip_package(file_name, bytes)
                .map_err(|err| JsValue::from_str(&err))?;
            self.renderer
                .load_parts(&self.device, &self.queue, &pkg.parts, &self.core.sim);
            serde_json::to_string(&summary)
                .map_err(|err| JsValue::from_str(&format!("JSON serialize failed: {err}")))
        }

        /// Updates swapchain size and logical viewport (CSS pixels).
        pub fn resize(&mut self, pixel_width: u32, pixel_height: u32, dpr: f64) {
            let w = pixel_width.max(1);
            let h = pixel_height.max(1);
            let scale = if dpr.is_finite() && dpr > 0.0 {
                dpr
            } else {
                1.0
            };
            self.core.viewport_logical = [f64::from(w) / scale, f64::from(h) / scale];
            if self.surface_config.width != w || self.surface_config.height != h {
                self.surface_config.width = w;
                self.surface_config.height = h;
                self.surface.configure(&self.device, &self.surface_config);
            }
        }

        /// Advances the simulation by `dt_secs` and renders the current frame onto the canvas.
        pub fn step_and_render(&mut self, dt_secs: f64) -> Result<(), JsValue> {
            let frame = match self.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(f)
                | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                    self.surface.configure(&self.device, &self.surface_config);
                    return Ok(());
                }
                wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                    return Ok(());
                }
                wgpu::CurrentSurfaceTexture::Validation => {
                    return Err(JsValue::from_str("surface validation error"));
                }
            };

            let view = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("gaksi-web-encoder"),
                });

            if self.core.has_model {
                self.core
                    .sim
                    .update(dt_secs, self.core.viewport_logical, [0.0; 3]);
                self.renderer.render_to_view(
                    &self.queue,
                    &mut encoder,
                    &view,
                    self.core.viewport_logical,
                    &mut self.core.sim,
                    [0.0; 3],
                );
            } else {
                self.renderer.render_background_only(
                    &self.queue,
                    &mut encoder,
                    &view,
                    self.core.viewport_logical,
                    self.core.sim.bg,
                );
            }

            self.queue.submit(std::iter::once(encoder.finish()));
            self.queue.present(frame);
            Ok(())
        }

        pub fn set_expression(&mut self, expr: &str) -> Result<(), JsValue> {
            self.core
                .set_expression(expr)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn trigger_motion(&mut self, motion: &str) -> Result<(), JsValue> {
            self.core
                .trigger_motion(motion)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn set_talking(&mut self, talking: bool) {
            self.core.sim.talking = talking;
        }

        pub fn trigger_click_hop(&mut self) {
            self.core.sim.trigger_click_hop();
        }

        pub fn set_mode(&mut self, mode: &str) -> Result<(), JsValue> {
            self.core
                .set_mode(mode)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn set_background(&mut self, bg: &str) -> Result<(), JsValue> {
            self.core
                .set_background(bg)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn set_wire(&mut self, wire: bool) {
            self.core.sim.wire = wire;
        }

        pub fn set_explode(&mut self, explode: bool) {
            self.core.sim.explode_target = if explode { 1.0 } else { 0.0 };
        }

        pub fn set_auto(&mut self, key: &str, enabled: bool) -> Result<(), JsValue> {
            self.core
                .set_auto(key, enabled)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn set_setting(&mut self, key: &str, value: f64) -> Result<(), JsValue> {
            self.core
                .set_setting(key, value)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn set_param_pin(&mut self, key: &str, value: f64) -> Result<(), JsValue> {
            self.core
                .set_param_pin(key, value)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn clear_param_pin(&mut self, key: &str) -> Result<(), JsValue> {
            self.core
                .clear_param_pin(key)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn set_part_visible(&mut self, part_id: &str, visible: bool) -> bool {
            self.core.sim.set_part_visible(part_id, visible)
        }

        pub fn set_pointer(&mut self, css_x: f64, css_y: f64) {
            if css_x.is_finite() && css_y.is_finite() {
                self.core.sim.pointer = Some(PointerInput::Screen([css_x, css_y]));
            }
        }

        pub fn clear_pointer(&mut self) {
            self.core.sim.pointer = None;
        }

        pub fn set_zoom(&mut self, zoom: f64) {
            if zoom.is_finite() {
                self.core.sim.zoom = zoom.clamp(0.6, 3.0);
            }
        }

        pub fn add_pan(&mut self, dx: f64, dy: f64) {
            if dx.is_finite() && dy.is_finite() {
                self.core.sim.pan_x = (self.core.sim.pan_x + dx).clamp(-400.0, 400.0);
                self.core.sim.pan_y = (self.core.sim.pan_y + dy).clamp(-400.0, 400.0);
            }
        }

        pub fn reset_camera(&mut self) {
            self.core.sim.reset_view();
        }

        pub fn reset_pose(&mut self) {
            self.core.sim.reset_params();
            self.core.sim.reset_view();
        }

        /// Returns the current simulation state as JSON so JS sliders/buttons can stay in sync.
        #[must_use]
        pub fn get_state_json(&self) -> String {
            self.core
                .snapshot_json()
                .unwrap_or_else(|_| "{}".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_parses_filenames() {
        assert_eq!(slug_from_filename("go-gopher.gaksi"), "go-gopher");
        assert_eq!(slug_from_filename("C:\\chars\\MyAvatar.GAKSI"), "MyAvatar");
        assert_eq!(slug_from_filename("go-gopher.zip"), "go-gopher");
        assert_eq!(slug_from_filename(".gaksi"), "character");
        assert_eq!(slug_from_filename(".zip"), "character");
    }

    #[test]
    fn viewer_core_controls_validate_inputs() {
        let mut core = ViewerCore::new();
        assert!(core.set_expression("smile").is_ok());
        assert!(core.set_expression("invalid").is_err());
        assert!(core.trigger_motion("nod").is_ok());
        assert!(core.trigger_motion("talk").is_ok());
        assert!(core.sim.talking);
        assert!(core.set_param_pin("az", 99.0).is_ok());
        assert_eq!(core.sim.pins.get(&ParamKey::Az), Some(&15.0));
        assert!(core.clear_param_pin("az").is_ok());
        assert!(!core.sim.pins.contains_key(&ParamKey::Az));
        assert!(core.snapshot_json().is_ok());
    }
}
