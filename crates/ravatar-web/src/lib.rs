//! Browser WebAssembly (`wasm-bindgen` + WebGPU/WebGL2) dual-backend viewer bridge
//! for Ravatar 2.5D `.zip` packages and 3D `.vrm` / `model3d.yaml` avatars.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use ravatar_model::{
    LoadedAvatar, LoadedPackage, LoadedVrmPackage, load_avatar_from_bytes,
    load_package_from_zip_bytes,
};
use ravatar_render::{AvatarRenderer, Vrm3DRenderer};
use ravatar_rig::{
    AutoFlags, BackgroundMode, ExpressionId, Landmarks, ModelMeta, ModelSpec, MotionId, ParamKey,
    Point2, PointerInput, Radii, Rect, RigMode, RigParams, RigSettings, RigSimulation, SettingKey,
    Tuning,
};
use ravatar_vrm::{
    CameraFraming, VrmAutoFlags, VrmExpressionId, VrmMode, VrmMotionId, VrmParamKey,
    VrmPointerInput, VrmSettings, VrmSimulation, VrmVersion,
};
use serde::Serialize;

/// Active avatar rendering backend kind exposed to the web UI.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub enum WebAvatarKind {
    #[default]
    #[serde(rename = "layered_2d")]
    Layered2D,
    #[serde(rename = "vrm_3d")]
    Vrm3D,
}

/// Active simulation instance (either 2.5D layered rig or 3D VRM rig).
pub enum ActiveSim {
    Layered2D(Box<RigSimulation>),
    Vrm3D(Box<VrmSimulation>),
}

/// Character metadata returned to the web UI when a `.zip` or `.vrm` package finishes loading.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebCharacterSummary {
    pub slug: String,
    pub name: String,
    pub intro: String,
    pub avatar_kind: WebAvatarKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vrm_version: Option<String>,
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
    pub avatar_kind: WebAvatarKind,
    pub mode: RigMode,
    pub expr: ExpressionId,
    pub talking: bool,
    pub bg: BackgroundMode,
    pub wire: bool,
    pub explode: bool,
    pub zoom: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framing: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yaw_deg: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pitch_deg: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<f32>,
    pub auto: AutoFlags,
    pub settings: RigSettings,
    pub pins: BTreeMap<ParamKey, f64>,
    pub params: RigParams,
}

/// Platform-independent simulation & control state shared between native tests and the WASM viewer.
pub struct ViewerCore {
    pub active: ActiveSim,
    pub has_model: bool,
    pub bg: BackgroundMode,
    pub viewport_logical: [f64; 2],
    base_3d_distance: f32,
}

impl Default for ViewerCore {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewerCore {
    /// Creates an empty viewer simulation before any character `.zip` or `.vrm` is loaded.
    #[must_use]
    pub fn new() -> Self {
        Self {
            active: ActiveSim::Layered2D(Box::new(RigSimulation::from_model(
                &placeholder_model_spec(),
            ))),
            has_model: false,
            bg: BackgroundMode::Transparent,
            viewport_logical: [520.0, 680.0],
            base_3d_distance: 1.35,
        }
    }

    /// Returns the active avatar backend kind.
    #[must_use]
    pub fn avatar_kind(&self) -> WebAvatarKind {
        match &self.active {
            ActiveSim::Layered2D(_) => WebAvatarKind::Layered2D,
            ActiveSim::Vrm3D(_) => WebAvatarKind::Vrm3D,
        }
    }

    /// Reads current display/physics/tracking preferences so switching characters preserves them.
    fn current_prefs(&self) -> (RigMode, BackgroundMode, bool, AutoFlags, RigSettings) {
        match &self.active {
            ActiveSim::Layered2D(sim) => (sim.mode, self.bg, sim.wire, sim.auto, sim.settings),
            ActiveSim::Vrm3D(sim) => (
                vrm_mode_to_rig(sim.mode),
                self.bg,
                sim.wire,
                vrm_auto_to_rig(sim.auto),
                vrm_settings_to_rig(sim.settings),
            ),
        }
    }

    /// Parses and activates a 2.5D `.zip`, 3D `model3d.yaml` `.zip`, or standalone `.vrm` from bytes.
    pub fn load_avatar_bytes(
        &mut self,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<(LoadedAvatar, WebCharacterSummary), String> {
        let avatar = load_avatar_from_bytes(file_name, bytes).map_err(|err| err.to_string())?;
        let summary = self.activate_loaded_avatar(&avatar);
        Ok((avatar, summary))
    }

    /// Legacy 2.5D helper preserved for compatibility with existing callers.
    pub fn load_zip_package(
        &mut self,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<(LoadedPackage, WebCharacterSummary), String> {
        let slug = slug_from_filename(file_name);
        let pkg = load_package_from_zip_bytes(slug, bytes).map_err(|err| err.to_string())?;
        let summary = self.activate_2d_package(&pkg);
        Ok((pkg, summary))
    }

    fn activate_loaded_avatar(&mut self, avatar: &LoadedAvatar) -> WebCharacterSummary {
        match avatar {
            LoadedAvatar::Layered2D(pkg) => self.activate_2d_package(pkg),
            LoadedAvatar::Vrm3D(pkg) => self.activate_3d_package(pkg),
        }
    }

    fn activate_2d_package(&mut self, pkg: &LoadedPackage) -> WebCharacterSummary {
        let (prev_mode, prev_bg, prev_wire, prev_auto, prev_settings) = self.current_prefs();
        let mut next_sim = RigSimulation::from_model(&pkg.spec);
        next_sim.mode = prev_mode;
        next_sim.bg = prev_bg;
        next_sim.wire = prev_wire;
        next_sim.auto = prev_auto;
        next_sim.settings = prev_settings;

        self.bg = prev_bg;
        self.has_model = true;
        let summary = build_2d_summary(pkg, &next_sim);
        self.active = ActiveSim::Layered2D(Box::new(next_sim));
        summary
    }

    fn activate_3d_package(&mut self, pkg: &LoadedVrmPackage) -> WebCharacterSummary {
        let (prev_mode, prev_bg, prev_wire, prev_auto, prev_settings) = self.current_prefs();
        let mut next_sim = VrmSimulation::new(pkg.model.clone(), pkg.spec.clone());
        for (id, clip) in &pkg.motions {
            let default_loop = pkg
                .spec
                .as_ref()
                .and_then(|s| s.motions.iter().find(|m| m.id == *id))
                .is_some_and(|m| m.looping);
            next_sim.register_vrma(id.clone(), clip.clone(), default_loop);
        }
        next_sim.mode = rig_mode_to_vrm(prev_mode);
        next_sim.wire = prev_wire;
        next_sim.auto = rig_auto_to_vrm(prev_auto);
        next_sim.settings = rig_settings_to_vrm(prev_settings);

        self.bg = prev_bg;
        self.has_model = true;
        self.base_3d_distance = next_sim.camera.distance.max(0.25);
        let summary = build_3d_summary(pkg, &next_sim);
        self.active = ActiveSim::Vrm3D(Box::new(next_sim));
        summary
    }

    /// Builds a JSON-serializable state snapshot.
    #[must_use]
    pub fn snapshot(&self) -> WebStateSnapshot {
        match &self.active {
            ActiveSim::Layered2D(sim) => WebStateSnapshot {
                has_model: self.has_model,
                avatar_kind: WebAvatarKind::Layered2D,
                mode: sim.mode,
                expr: sim.expr,
                talking: sim.talking,
                bg: self.bg,
                wire: sim.wire,
                explode: sim.explode_target > 0.5,
                zoom: sim.zoom,
                framing: None,
                yaw_deg: None,
                pitch_deg: None,
                distance: None,
                auto: sim.auto,
                settings: sim.settings,
                pins: sim.pins.clone(),
                params: sim.params,
            },
            ActiveSim::Vrm3D(sim) => {
                let mut pins = BTreeMap::new();
                for (&k, &v) in &sim.pins {
                    if let Some(pk) = vrm_param_to_rig(k) {
                        pins.insert(pk, f64::from(v));
                    }
                }
                let zoom = f64::from(self.base_3d_distance / sim.camera.distance.max(0.25))
                    .clamp(0.4, 3.0);
                WebStateSnapshot {
                    has_model: self.has_model,
                    avatar_kind: WebAvatarKind::Vrm3D,
                    mode: vrm_mode_to_rig(sim.mode),
                    expr: vrm_expr_to_rig(sim.expr),
                    talking: sim.talking,
                    bg: self.bg,
                    wire: sim.wire,
                    explode: sim.explode_target > 0.5,
                    zoom,
                    framing: Some(sim.camera.framing.as_str().to_owned()),
                    yaw_deg: Some(sim.camera.yaw_deg),
                    pitch_deg: Some(sim.camera.pitch_deg),
                    distance: Some(sim.camera.distance),
                    auto: vrm_auto_to_rig(sim.auto),
                    settings: vrm_settings_to_rig(sim.settings),
                    pins,
                    params: vrm_params_to_rig(sim.params),
                }
            }
        }
    }

    /// Serializes the current state snapshot to JSON.
    pub fn snapshot_json(&self) -> Result<String, String> {
        serde_json::to_string(&self.snapshot()).map_err(|err| err.to_string())
    }

    /// Advances simulation time by `dt_secs` on the active backend.
    pub fn update(&mut self, dt_secs: f64) {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => {
                sim.update(dt_secs, self.viewport_logical, [0.0; 3]);
            }
            ActiveSim::Vrm3D(sim) => {
                sim.update(
                    dt_secs as f32,
                    [
                        self.viewport_logical[0] as f32,
                        self.viewport_logical[1] as f32,
                    ],
                );
            }
        }
    }

    /// Applies an expression preset name.
    pub fn set_expression(&mut self, expr: &str) -> Result<(), String> {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => {
                let parsed = ExpressionId::parse(expr)
                    .ok_or_else(|| format!("unknown expression: {expr}"))?;
                sim.set_expression(parsed);
            }
            ActiveSim::Vrm3D(sim) => {
                let parsed = VrmExpressionId::parse(expr)
                    .ok_or_else(|| format!("unknown expression: {expr}"))?;
                sim.set_expression(parsed);
            }
        }
        Ok(())
    }

    /// Triggers a motion (`nod`/`tilt`/`breeze`/`hop`/`talk`, plus VRM-only
    /// `wave`/`bow`/`clap`/`shrug` when a 3D avatar is active).
    pub fn trigger_motion(&mut self, motion: &str) -> Result<(), String> {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => {
                let parsed =
                    MotionId::parse(motion).ok_or_else(|| format!("unknown motion: {motion}"))?;
                sim.play_motion(parsed);
            }
            ActiveSim::Vrm3D(sim) => {
                let parsed = VrmMotionId::parse(motion)
                    .ok_or_else(|| format!("unknown motion: {motion}"))?;
                sim.trigger_motion(parsed);
            }
        }
        Ok(())
    }

    /// Enables or disables procedural talking animation.
    pub fn set_talking(&mut self, talking: bool) {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.talking = talking,
            ActiveSim::Vrm3D(sim) => sim.set_talking(talking),
        }
    }

    /// Triggers a click hop reaction.
    pub fn trigger_click_hop(&mut self) {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.trigger_click_hop(),
            ActiveSim::Vrm3D(sim) => sim.trigger_click_reaction(),
        }
    }

    /// Sets rig tracking mode (`follow`, `idle`, `manual`).
    pub fn set_mode(&mut self, mode: &str) -> Result<(), String> {
        let parsed = RigMode::parse(mode).ok_or_else(|| format!("unknown mode: {mode}"))?;
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.set_mode(parsed),
            ActiveSim::Vrm3D(sim) => sim.mode = rig_mode_to_vrm(parsed),
        }
        Ok(())
    }

    /// Sets canvas background mode (`transparent`, `dark`, `studio`, `green`).
    pub fn set_background(&mut self, bg: &str) -> Result<(), String> {
        let parsed =
            BackgroundMode::parse(bg).ok_or_else(|| format!("unknown background: {bg}"))?;
        self.bg = parsed;
        if let ActiveSim::Layered2D(sim) = &mut self.active {
            sim.bg = parsed;
        }
        Ok(())
    }

    /// Toggles wireframe overlay.
    pub fn set_wire(&mut self, wire: bool) {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.wire = wire,
            ActiveSim::Vrm3D(sim) => sim.wire = wire,
        }
    }

    /// Toggles exploded view.
    pub fn set_explode(&mut self, explode: bool) {
        let target = if explode { 1.0 } else { 0.0 };
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.explode_target = target,
            ActiveSim::Vrm3D(sim) => sim.explode_target = target as f32,
        }
    }

    /// Sets an auto-animation flag (`blink`, `idle`, `breath`, `physics`).
    pub fn set_auto(&mut self, key: &str, enabled: bool) -> Result<(), String> {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => match key {
                "blink" => sim.auto.blink = enabled,
                "idle" => sim.auto.idle = enabled,
                "breath" => sim.auto.breath = enabled,
                "physics" => sim.auto.physics = enabled,
                _ => return Err(format!("unknown auto flag: {key}")),
            },
            ActiveSim::Vrm3D(sim) => match key {
                "blink" => sim.auto.blink = enabled,
                "idle" => sim.auto.look = enabled,
                "breath" => sim.auto.breath = enabled,
                "physics" => sim.auto.physics = enabled,
                _ => return Err(format!("unknown auto flag: {key}")),
            },
        }
        Ok(())
    }

    /// Sets a tuning setting (`breath`, `physics`, `hair`, `wind`).
    pub fn set_setting(&mut self, key: &str, value: f64) -> Result<(), String> {
        let parsed = SettingKey::parse(key).ok_or_else(|| format!("unknown setting key: {key}"))?;
        if !value.is_finite() {
            return Err("setting value must be finite".to_owned());
        }
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.settings.set(parsed, value),
            ActiveSim::Vrm3D(sim) => {
                let v = value.clamp(0.0, 2.0) as f32;
                match parsed {
                    SettingKey::Breath => sim.settings.breath = v,
                    SettingKey::Physics => sim.settings.physics = v,
                    SettingKey::Hair => sim.settings.hair = v,
                    SettingKey::Wind => sim.settings.wind = v,
                }
            }
        }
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
        match &mut self.active {
            ActiveSim::Layered2D(sim) => {
                sim.pins.insert(parsed, clamped);
                sim.manual.insert(parsed, clamped);
            }
            ActiveSim::Vrm3D(sim) => {
                if let Some(vk) = rig_param_to_vrm(parsed) {
                    sim.set_param_pin(vk, clamped as f32);
                    sim.manual.insert(vk, clamped as f32);
                }
            }
        }
        Ok(())
    }

    /// Clears a single pinned rig parameter so expressions/follow/idle control it again.
    pub fn clear_param_pin(&mut self, key: &str) -> Result<(), String> {
        let parsed = ParamKey::parse(key).ok_or_else(|| format!("unknown param key: {key}"))?;
        match &mut self.active {
            ActiveSim::Layered2D(sim) => {
                sim.pins.remove(&parsed);
                sim.manual.remove(&parsed);
            }
            ActiveSim::Vrm3D(sim) => {
                if let Some(vk) = rig_param_to_vrm(parsed) {
                    sim.clear_param_pin(vk);
                    sim.manual.remove(&vk);
                }
            }
        }
        Ok(())
    }

    /// Toggles visibility of a named part/accessory group.
    pub fn set_part_visible(&mut self, part_id: &str, visible: bool) -> bool {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.set_part_visible(part_id, visible),
            ActiveSim::Vrm3D(sim) => sim.set_part_visible(part_id, visible),
        }
    }

    /// Updates screen pointer coordinates for cursor gaze tracking.
    pub fn set_pointer(&mut self, css_x: f64, css_y: f64) {
        if !css_x.is_finite() || !css_y.is_finite() {
            return;
        }
        match &mut self.active {
            ActiveSim::Layered2D(sim) => {
                sim.pointer = Some(PointerInput::Screen([css_x, css_y]));
            }
            ActiveSim::Vrm3D(sim) => {
                sim.set_pointer(Some(VrmPointerInput::Screen([css_x as f32, css_y as f32])));
            }
        }
    }

    /// Clears screen pointer tracking.
    pub fn clear_pointer(&mut self) {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.pointer = None,
            ActiveSim::Vrm3D(sim) => sim.set_pointer(None),
        }
    }

    /// Sets camera zoom (2.5D zoom multiplier or 3D distance ratio).
    pub fn set_zoom(&mut self, zoom: f64) {
        if !zoom.is_finite() {
            return;
        }
        let z = zoom.clamp(0.4, 3.0);
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.zoom = z.clamp(0.6, 3.0),
            ActiveSim::Vrm3D(sim) => {
                sim.camera.distance = (self.base_3d_distance / (z as f32)).clamp(0.25, 12.0);
            }
        }
    }

    /// Pans the camera target in screen-pixel delta coordinates.
    pub fn add_pan(&mut self, dx: f64, dy: f64) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        match &mut self.active {
            ActiveSim::Layered2D(sim) => {
                sim.pan_x = (sim.pan_x + dx).clamp(-400.0, 400.0);
                sim.pan_y = (sim.pan_y + dy).clamp(-400.0, 400.0);
            }
            ActiveSim::Vrm3D(sim) => {
                let scale = 0.0018 * sim.camera.distance;
                sim.camera.pan(-(dx as f32) * scale, (dy as f32) * scale);
            }
        }
    }

    /// Orbits the 3D camera by `(d_yaw_deg, d_pitch_deg)` (no-op in 2.5D mode).
    pub fn orbit_camera(&mut self, d_yaw_deg: f32, d_pitch_deg: f32) {
        if let ActiveSim::Vrm3D(sim) = &mut self.active {
            sim.camera.orbit(d_yaw_deg, d_pitch_deg);
        }
    }

    /// Dollies the 3D camera distance multiplicatively (or adjusts 2.5D zoom).
    pub fn dolly_camera(&mut self, scale: f32) {
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        match &mut self.active {
            ActiveSim::Vrm3D(sim) => sim.camera.dolly(scale),
            ActiveSim::Layered2D(sim) => {
                sim.zoom = (sim.zoom / f64::from(scale)).clamp(0.6, 3.0);
            }
        }
    }

    /// Switches the 3D camera framing preset (`face`, `bust`, `waist`, `full`).
    pub fn set_camera_framing(&mut self, framing: &str) -> Result<(), String> {
        let parsed = CameraFraming::parse(framing)
            .ok_or_else(|| format!("unknown 3D framing: {framing}"))?;
        if let ActiveSim::Vrm3D(sim) = &mut self.active {
            sim.set_camera_framing(parsed);
            self.base_3d_distance = sim.camera.distance.max(0.25);
        }
        Ok(())
    }

    /// Resets camera framing/orbit/zoom to defaults.
    pub fn reset_camera(&mut self) {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => sim.reset_view(),
            ActiveSim::Vrm3D(sim) => {
                sim.camera
                    .reset(&sim.model, sim.spec.as_ref().map(|s| &s.camera));
                self.base_3d_distance = sim.camera.distance.max(0.25);
            }
        }
    }

    /// Resets pose, pins, expressions, and camera.
    pub fn reset_pose(&mut self) {
        match &mut self.active {
            ActiveSim::Layered2D(sim) => {
                sim.reset_params();
                sim.reset_view();
            }
            ActiveSim::Vrm3D(sim) => {
                sim.reset_all();
                self.base_3d_distance = sim.camera.distance.max(0.25);
            }
        }
    }
}

fn slug_from_filename(file_name: &str) -> String {
    let base = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file_name)
        .trim();
    let stripped = [".zip", ".ZIP", ".vrm", ".VRM"]
        .iter()
        .find_map(|ext| base.strip_suffix(ext))
        .unwrap_or(base);
    if stripped.is_empty() {
        "character".to_owned()
    } else {
        stripped.to_owned()
    }
}

fn build_2d_summary(pkg: &LoadedPackage, sim: &RigSimulation) -> WebCharacterSummary {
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
        avatar_kind: WebAvatarKind::Layered2D,
        vrm_version: None,
        width: pkg.spec.width,
        height: pkg.spec.height,
        parts,
    }
}

fn build_3d_summary(pkg: &LoadedVrmPackage, sim: &VrmSimulation) -> WebCharacterSummary {
    let name = pkg
        .spec
        .as_ref()
        .and_then(|s| s.meta.name.as_ref())
        .and_then(|n| n.ko.as_deref().or(n.en.as_deref()))
        .filter(|s| !s.is_empty())
        .or_else(|| (!pkg.model.meta.name.is_empty()).then_some(pkg.model.meta.name.as_str()))
        .unwrap_or(&pkg.slug)
        .to_owned();
    let intro = pkg
        .spec
        .as_ref()
        .and_then(|s| s.meta.intro.as_ref())
        .and_then(|i| i.ko.as_deref().or(i.en.as_deref()))
        .unwrap_or("")
        .to_owned();
    let vrm_version = Some(match pkg.model.meta.version {
        VrmVersion::Vrm1 => "VRM 1.0".to_owned(),
        VrmVersion::Vrm0 => "VRM 0.x (Normalized)".to_owned(),
    });
    let parts = sim
        .parts
        .iter()
        .enumerate()
        .map(|(idx, p)| WebPartSummary {
            id: p.id.clone(),
            role: p.role.clone(),
            z: idx as f64,
            optional: p.optional,
            visible: p.visible,
        })
        .collect();

    WebCharacterSummary {
        slug: pkg.slug.clone(),
        name,
        intro,
        avatar_kind: WebAvatarKind::Vrm3D,
        vrm_version,
        width: 0.0,
        height: 0.0,
        parts,
    }
}

fn rig_mode_to_vrm(mode: RigMode) -> VrmMode {
    match mode {
        RigMode::Follow => VrmMode::Follow,
        RigMode::Idle => VrmMode::Idle,
        RigMode::Manual => VrmMode::Manual,
    }
}

fn vrm_mode_to_rig(mode: VrmMode) -> RigMode {
    match mode {
        VrmMode::Follow => RigMode::Follow,
        VrmMode::Idle => RigMode::Idle,
        VrmMode::Manual => RigMode::Manual,
    }
}

fn rig_auto_to_vrm(a: AutoFlags) -> VrmAutoFlags {
    VrmAutoFlags {
        blink: a.blink,
        breath: a.breath,
        physics: a.physics,
        look: a.idle,
    }
}

fn vrm_auto_to_rig(a: VrmAutoFlags) -> AutoFlags {
    AutoFlags {
        blink: a.blink,
        idle: a.look,
        breath: a.breath,
        physics: a.physics,
    }
}

fn rig_settings_to_vrm(s: RigSettings) -> VrmSettings {
    VrmSettings {
        breath: s.breath as f32,
        physics: s.physics as f32,
        hair: s.hair as f32,
        wind: s.wind as f32,
    }
}

fn vrm_settings_to_rig(s: VrmSettings) -> RigSettings {
    RigSettings {
        breath: f64::from(s.breath),
        physics: f64::from(s.physics),
        hair: f64::from(s.hair),
        wind: f64::from(s.wind),
    }
}

fn vrm_expr_to_rig(e: VrmExpressionId) -> ExpressionId {
    match e {
        VrmExpressionId::Normal => ExpressionId::Normal,
        VrmExpressionId::Smile => ExpressionId::Smile,
        VrmExpressionId::Tsun => ExpressionId::Tsun,
        VrmExpressionId::Shy => ExpressionId::Shy,
        VrmExpressionId::Wink => ExpressionId::Wink,
        VrmExpressionId::Surprised => ExpressionId::Surprised,
        VrmExpressionId::Angry => ExpressionId::Angry,
        VrmExpressionId::Sleepy => ExpressionId::Sleepy,
    }
}

fn rig_param_to_vrm(k: ParamKey) -> Option<VrmParamKey> {
    VrmParamKey::parse(k.as_str())
}

fn vrm_param_to_rig(k: VrmParamKey) -> Option<ParamKey> {
    ParamKey::parse(k.as_str())
}

fn vrm_params_to_rig(p: ravatar_vrm::VrmRigParams) -> RigParams {
    RigParams {
        ax: f64::from(p.ax),
        ay: f64::from(p.ay),
        az: f64::from(p.az),
        bx: f64::from(p.bx),
        bz: f64::from(p.bz),
        eye_l: f64::from(p.eye_l),
        eye_r: f64::from(p.eye_r),
        ebx: f64::from(p.ebx),
        eby: f64::from(p.eby),
        brow_y: f64::from(p.brow_y),
        brow_a: f64::from(p.brow_a),
        m_open: f64::from(p.m_open),
        m_form: f64::from(p.m_form),
        cheek: f64::from(p.cheek),
    }
}

fn placeholder_model_spec() -> ModelSpec {
    ModelSpec {
        schema: "ravatar/model@1".to_owned(),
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

/// Ensures both 2.5D and 3D renderers stay linked and clippy-clean on host checks.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn render_empty_background_available(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
) -> (AvatarRenderer, Vrm3DRenderer) {
    (
        AvatarRenderer::new_empty(device, format),
        Vrm3DRenderer::new(device, queue, format, 1),
    )
}

#[cfg(target_arch = "wasm32")]
mod wasm_viewer {
    use wasm_bindgen::prelude::*;
    use web_sys::HtmlCanvasElement;

    use super::*;

    /// Browser WebGPU/WebGL2 dual-backend avatar viewer controlled from JS via `wasm-bindgen`.
    #[wasm_bindgen]
    pub struct RavatarViewer {
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface: wgpu::Surface<'static>,
        surface_config: wgpu::SurfaceConfiguration,
        renderer_2d: AvatarRenderer,
        renderer_3d: Vrm3DRenderer,
        backend_label: String,
        core: ViewerCore,
    }

    #[wasm_bindgen]
    impl RavatarViewer {
        /// Initializes `wgpu` (WebGPU with WebGL2 fallback) on the target `<canvas>` element.
        pub async fn create(canvas: HtmlCanvasElement) -> Result<RavatarViewer, JsValue> {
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
                    label: Some("ravatar-web-device"),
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

            let supports_4x = adapter
                .get_texture_format_features(format)
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4);
            let sample_count = if supports_4x { 4 } else { 1 };

            let renderer_2d = AvatarRenderer::new_empty(&device, format);
            let renderer_3d = Vrm3DRenderer::new(&device, &queue, format, sample_count);
            let mut core = ViewerCore::new();
            core.viewport_logical = [f64::from(width), f64::from(height)];

            Ok(Self {
                device,
                queue,
                surface,
                surface_config,
                renderer_2d,
                renderer_3d,
                backend_label,
                core,
            })
        }

        /// Returns the active graphics backend (`"WebGPU"` or `"WebGL2"`).
        #[must_use]
        pub fn backend_name(&self) -> String {
            self.backend_label.clone()
        }

        /// Loads a `.zip` (2.5D or 3D) or `.vrm` avatar from bytes and returns metadata JSON.
        pub fn load_avatar(&mut self, file_name: &str, bytes: &[u8]) -> Result<String, JsValue> {
            let (avatar, summary) = self
                .core
                .load_avatar_bytes(file_name, bytes)
                .map_err(|err| JsValue::from_str(&err))?;
            match (&avatar, &self.core.active) {
                (LoadedAvatar::Layered2D(pkg), ActiveSim::Layered2D(sim)) => {
                    self.renderer_2d
                        .load_parts(&self.device, &self.queue, &pkg.parts, sim);
                }
                (LoadedAvatar::Vrm3D(pkg), ActiveSim::Vrm3D(_)) => {
                    self.renderer_3d.load_vrm(&self.device, &self.queue, pkg);
                }
                _ => {}
            }
            serde_json::to_string(&summary)
                .map_err(|err| JsValue::from_str(&format!("JSON serialize failed: {err}")))
        }

        /// Legacy alias for [`Self::load_avatar`].
        pub fn load_zip(&mut self, file_name: &str, bytes: &[u8]) -> Result<String, JsValue> {
            self.load_avatar(file_name, bytes)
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

        /// Advances the active simulation by `dt_secs` and renders onto the canvas.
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
                    label: Some("ravatar-web-encoder"),
                });

            if self.core.has_model {
                self.core.update(dt_secs);
                let bg = self.core.bg;
                let vp = self.core.viewport_logical;
                let px_size = [self.surface_config.width, self.surface_config.height];
                match &mut self.core.active {
                    ActiveSim::Layered2D(sim) => {
                        self.renderer_2d.render_to_view(
                            &self.queue,
                            &mut encoder,
                            &view,
                            vp,
                            sim,
                            [0.0; 3],
                        );
                    }
                    ActiveSim::Vrm3D(sim) => {
                        self.renderer_3d.render_to_view(
                            &self.device,
                            &self.queue,
                            &mut encoder,
                            &view,
                            px_size,
                            bg,
                            sim,
                        );
                    }
                }
            } else {
                self.renderer_2d.render_background_only(
                    &self.queue,
                    &mut encoder,
                    &view,
                    self.core.viewport_logical,
                    self.core.bg,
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
            self.core.set_talking(talking);
        }

        pub fn trigger_click_hop(&mut self) {
            self.core.trigger_click_hop();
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
            self.core.set_wire(wire);
        }

        pub fn set_explode(&mut self, explode: bool) {
            self.core.set_explode(explode);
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
            self.core.set_part_visible(part_id, visible)
        }

        pub fn set_pointer(&mut self, css_x: f64, css_y: f64) {
            self.core.set_pointer(css_x, css_y);
        }

        pub fn clear_pointer(&mut self) {
            self.core.clear_pointer();
        }

        pub fn set_zoom(&mut self, zoom: f64) {
            self.core.set_zoom(zoom);
        }

        pub fn add_pan(&mut self, dx: f64, dy: f64) {
            self.core.add_pan(dx, dy);
        }

        pub fn orbit_camera(&mut self, d_yaw_deg: f32, d_pitch_deg: f32) {
            self.core.orbit_camera(d_yaw_deg, d_pitch_deg);
        }

        pub fn dolly_camera(&mut self, scale: f32) {
            self.core.dolly_camera(scale);
        }

        pub fn set_camera_framing(&mut self, framing: &str) -> Result<(), JsValue> {
            self.core
                .set_camera_framing(framing)
                .map_err(|err| JsValue::from_str(&err))
        }

        pub fn reset_camera(&mut self) {
            self.core.reset_camera();
        }

        pub fn reset_pose(&mut self) {
            self.core.reset_pose();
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
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn slug_parses_filenames() {
        assert_eq!(slug_from_filename("go-gopher.zip"), "go-gopher");
        assert_eq!(slug_from_filename("C:\\chars\\MyAvatar.ZIP"), "MyAvatar");
        assert_eq!(slug_from_filename("nova.vrm"), "nova");
        assert_eq!(slug_from_filename(".zip"), "character");
    }

    #[test]
    fn viewer_core_controls_validate_inputs() {
        let mut core = ViewerCore::new();
        assert!(core.set_expression("smile").is_ok());
        assert!(core.set_expression("invalid").is_err());
        assert!(core.trigger_motion("nod").is_ok());
        assert!(core.trigger_motion("talk").is_ok());
        // VRM-only motions are rejected while no 3D avatar is loaded.
        assert!(core.trigger_motion("wave").is_err());
        assert!(core.set_param_pin("az", 99.0).is_ok());
        assert!(core.clear_param_pin("az").is_ok());
        assert!(core.snapshot_json().is_ok());
    }

    #[test]
    fn viewer_core_loads_3d_vrm_and_controls_camera() {
        let vrm_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/characters/rs-homin-3d/avatar.vrm");
        let bytes = std::fs::read(&vrm_path).expect("read humanoid avatar.vrm");

        let mut core = ViewerCore::new();
        let (_, summary) = core
            .load_avatar_bytes("avatar.vrm", &bytes)
            .expect("load 3D VRM into ViewerCore");
        assert_eq!(summary.avatar_kind, WebAvatarKind::Vrm3D);
        assert_eq!(core.avatar_kind(), WebAvatarKind::Vrm3D);

        assert!(core.set_expression("wink").is_ok());
        assert!(core.trigger_motion("wave").is_ok());
        assert!(core.trigger_motion("bow").is_ok());
        assert!(core.set_camera_framing("full").is_ok());
        core.orbit_camera(25.0, 5.0);
        core.dolly_camera(0.8);
        core.update(1.0 / 60.0);

        let snap = core.snapshot();
        assert_eq!(snap.avatar_kind, WebAvatarKind::Vrm3D);
        assert_eq!(snap.framing.as_deref(), Some("full"));
        assert!((snap.yaw_deg.unwrap_or_default() - 25.0).abs() < 1e-4);
    }
}
