use std::collections::BTreeMap;

use ravatar_rig::{
    AutoFlags, BackgroundMode, ExpressionId, Landmarks, LocalizedText, ModelMeta, MotionId,
    ParamKey, PartRole, PointerInput, Rect, RigMode, RigParams, RigSettings, RigSimulation,
    SettingKey, Tuning,
};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::config::{AppConfig, WindowConfig, WindowDragMode};
use crate::error::CoreError;
use crate::model::CharacterModel;

/// Notifier used by background threads (`axum`) to wake the GUI event loop immediately.
pub trait WakeNotifier: Send + Sync {
    fn wake(&self);
}

/// No-op wake notifier for `--headless` mode and unit tests.
#[derive(Copy, Clone, Debug, Default)]
pub struct NoopNotifier;

impl WakeNotifier for NoopNotifier {
    fn wake(&self) {}
}

/// Runtime window, overlay, and camera state exposed in `RigSnapshot` and `PATCH /api/v1/window`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub transparent_overlay: bool,
    pub click_through: bool,
    pub always_on_top: bool,
    pub visible: bool,
    pub global_cursor: bool,
    pub ignore_keyboard: bool,
    pub ignore_mouse_follow: bool,
    #[serde(default)]
    pub open_control_panel_on_startup: bool,
    pub control_panel_open: bool,
    pub window_drag_mode: WindowDragMode,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
    #[serde(skip)]
    pub api_pointer_override: bool,
}

impl WindowState {
    /// Initializes runtime window state from persisted `WindowConfig`.
    #[must_use]
    pub fn from_config(cfg: &WindowConfig) -> Self {
        let zoom = if cfg.zoom.is_finite() {
            cfg.zoom.clamp(0.6, 3.0)
        } else {
            1.0
        };
        let pan_x = if cfg.pan_x.is_finite() {
            cfg.pan_x
        } else {
            0.0
        };
        let pan_y = if cfg.pan_y.is_finite() {
            cfg.pan_y
        } else {
            0.0
        };
        Self {
            transparent_overlay: cfg.transparent_overlay,
            click_through: cfg.click_through,
            always_on_top: cfg.always_on_top,
            visible: cfg.visible,
            global_cursor: cfg.global_cursor,
            ignore_keyboard: cfg.ignore_keyboard,
            ignore_mouse_follow: cfg.ignore_mouse_follow,
            open_control_panel_on_startup: cfg.open_control_panel_on_startup,
            control_panel_open: false,
            window_drag_mode: cfg.window_drag_mode,
            x: cfg.x.unwrap_or(0),
            y: cfg.y.unwrap_or(0),
            width: cfg.width.max(160),
            height: cfg.height.max(160),
            zoom,
            pan_x,
            pan_y,
            api_pointer_override: false,
        }
    }

    /// Exports persistent window settings back into `WindowConfig`.
    #[must_use]
    pub fn to_config(&self, bg: BackgroundMode) -> WindowConfig {
        WindowConfig {
            x: Some(self.x),
            y: Some(self.y),
            width: self.width,
            height: self.height,
            zoom: self.zoom,
            pan_x: self.pan_x,
            pan_y: self.pan_y,
            transparent_overlay: self.transparent_overlay,
            click_through: self.click_through,
            always_on_top: self.always_on_top,
            visible: self.visible,
            global_cursor: self.global_cursor,
            ignore_keyboard: self.ignore_keyboard,
            ignore_mouse_follow: self.ignore_mouse_follow,
            open_control_panel_on_startup: self.open_control_panel_on_startup,
            bg,
            window_drag_mode: self.window_drag_mode,
        }
    }
}

/// Partial update for `PATCH /api/v1/window`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowPatch {
    pub transparent_overlay: Option<bool>,
    pub click_through: Option<bool>,
    pub always_on_top: Option<bool>,
    pub visible: Option<bool>,
    pub global_cursor: Option<bool>,
    pub ignore_keyboard: Option<bool>,
    pub ignore_mouse_follow: Option<bool>,
    #[serde(default)]
    pub open_control_panel_on_startup: Option<bool>,
    #[serde(default)]
    pub window_drag_mode: Option<WindowDragMode>,
    pub control_panel_open: Option<bool>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub zoom: Option<f64>,
    pub pan_x: Option<f64>,
    pub pan_y: Option<f64>,
}

/// Pointer update sent via `POST /api/v1/pointer`.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PointerPatch {
    Clear,
    Normalized([f64; 2]),
    Screen([f64; 2]),
}

/// Serialized pointer coordinates in `RigSnapshot` and `POST /api/v1/pointer`.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PointerSnapshot {
    Screen { x: f64, y: f64 },
    Normalized { nx: f64, ny: f64 },
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Part layer visibility entry in `RigSnapshot`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartVisibilitySnapshot {
    pub id: String,
    pub role: PartRole,
    pub z: f64,
    pub visible: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    pub crop: Rect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<LocalizedText>,
}

/// Complete live rig, overlay, and FPS snapshot returned by `GET /api/v1/state`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigSnapshot {
    pub character: String,
    pub language: String,
    pub mode: RigMode,
    pub expr: ExpressionId,
    pub react_expr: Option<ExpressionId>,
    pub active_motion: Option<MotionId>,
    pub talking: bool,
    pub live_talk_open: f64,
    pub params: RigParams,
    pub pins: BTreeMap<String, f64>,
    pub settings: RigSettings,
    pub auto: AutoFlags,
    pub wire: bool,
    pub layers: bool,
    pub explode: f64,
    pub bg: BackgroundMode,
    pub window: WindowState,
    pub pointer: Option<PointerSnapshot>,
    pub parts: Vec<PartVisibilitySnapshot>,
    pub fps: f32,
}

impl RigSnapshot {
    /// Effective mouse-follow state shared by tray and control-panel toggles.
    ///
    /// Follow is on only when the rig is in [`RigMode::Follow`] and the window
    /// has not opted out via `ignore_mouse_follow`.
    #[must_use]
    pub fn mouse_follow_enabled(&self) -> bool {
        self.mode == RigMode::Follow && !self.window.ignore_mouse_follow
    }
}

/// Part summary entry returned by `GET /api/v1/model`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartSummary {
    pub id: String,
    pub role: PartRole,
    pub z: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    pub crop: Rect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<LocalizedText>,
}

/// Static character metadata returned by `GET /api/v1/model`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModelSummary {
    pub schema: String,
    pub width: f64,
    pub height: f64,
    pub meta: ModelMeta,
    pub landmarks: Landmarks,
    pub tuning: Tuning,
    pub parts: Vec<PartSummary>,
}

impl ModelSummary {
    /// Builds a static model summary from a loaded `CharacterModel`.
    #[must_use]
    pub fn from_model(model: &CharacterModel) -> Self {
        let parts = model
            .parts
            .iter()
            .map(|p| PartSummary {
                id: p.spec.id.clone(),
                role: p.spec.role.clone(),
                z: p.spec.z,
                optional: p.spec.optional,
                crop: p.spec.crop,
                label: p.spec.label.clone(),
            })
            .collect();
        Self {
            schema: model.spec.schema.clone(),
            width: model.spec.width,
            height: model.spec.height,
            meta: model.spec.meta.clone(),
            landmarks: model.spec.landmarks.clone(),
            tuning: model.spec.tuning,
            parts,
        }
    }
}

/// Commands dispatched from REST API, Tray, or Control Panel to the simulation owner.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum RigCommand {
    SetExpression {
        expr: ExpressionId,
        duration_ms: Option<u64>,
    },
    PlayMotion {
        motion: MotionId,
    },
    PatchParams {
        updates: Vec<(ParamKey, Option<f64>)>,
        pin: Option<bool>,
        mode: Option<RigMode>,
    },
    ClearPins {
        keys: Option<Vec<ParamKey>>,
    },
    PatchSettings {
        updates: Vec<(SettingKey, f64)>,
    },
    PatchToggles {
        mode: Option<RigMode>,
        blink: Option<bool>,
        breath: Option<bool>,
        physics: Option<bool>,
        idle: Option<bool>,
        wire: Option<bool>,
        layers: Option<bool>,
        bg: Option<BackgroundMode>,
        global_cursor: Option<bool>,
    },
    SetPartVisible {
        part_id: String,
        visible: bool,
    },
    SetTalking {
        talking: bool,
    },
    SetLiveTalk {
        open: f64,
        form: Option<f64>,
        ttl_ms: u64,
    },
    PatchWindow(WindowPatch),
    SetPointer(PointerPatch),
    Reset {
        view: bool,
        params: bool,
    },
    ClickHop,
    SetLanguage(String),
    SwitchCharacter {
        character: String,
    },
    Quit,
}

/// Command paired with an optional result acknowledgement channel for HTTP request/response parity.
pub struct CommandEnvelope {
    pub cmd: RigCommand,
    pub reply: Option<oneshot::Sender<Result<RigSnapshot, CoreError>>>,
}

/// Side-effect flags returned by `apply_command` so GUI hosts can update OS windows and `config.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOutcome {
    pub window_changed: bool,
    pub config_dirty: bool,
    pub quit: bool,
    pub switch_character: Option<String>,
}

/// Applies a single `RigCommand` to `RigSimulation` and `WindowState`.
pub fn apply_command(
    sim: &mut RigSimulation,
    window: &mut WindowState,
    language: &mut String,
    cmd: RigCommand,
) -> Result<CommandOutcome, CoreError> {
    let mut outcome = CommandOutcome::default();

    match cmd {
        RigCommand::SetExpression { expr, duration_ms } => {
            if let Some(ms) = duration_ms {
                sim.trigger_react_expression(expr, ms);
            } else {
                sim.set_expression(expr);
                outcome.config_dirty = true;
            }
        }
        RigCommand::PlayMotion { motion } => {
            sim.play_motion(motion);
        }
        RigCommand::PatchParams { updates, pin, mode } => {
            if let Some(m) = mode {
                sim.set_mode(m);
            }
            for (k, maybe_val) in updates {
                match maybe_val {
                    Some(v) => {
                        let should_pin = match pin {
                            Some(explicit) => explicit,
                            None => sim.mode != RigMode::Manual,
                        };
                        if should_pin {
                            sim.pins.insert(k, v);
                        } else {
                            sim.pins.remove(&k);
                        }
                        if sim.mode == RigMode::Manual {
                            sim.manual.insert(k, v);
                        }
                        sim.targets.set(k, v);
                    }
                    None => {
                        sim.pins.remove(&k);
                        sim.manual.remove(&k);
                    }
                }
            }
            outcome.config_dirty = true;
        }
        RigCommand::ClearPins { keys } => {
            match keys {
                Some(list) => {
                    for k in list {
                        sim.pins.remove(&k);
                    }
                }
                None => sim.pins.clear(),
            }
            outcome.config_dirty = true;
        }
        RigCommand::PatchSettings { updates } => {
            for (k, v) in updates {
                sim.settings.set(k, v);
            }
            outcome.config_dirty = true;
        }
        RigCommand::PatchToggles {
            mode,
            blink,
            breath,
            physics,
            idle,
            wire,
            layers,
            bg,
            global_cursor,
        } => {
            if let Some(m) = mode {
                sim.set_mode(m);
                // Enabling Follow from tray/controls clears the window-level
                // ignore flag so both UIs stay synchronized on "mouse follow".
                if m == RigMode::Follow && window.ignore_mouse_follow {
                    window.ignore_mouse_follow = false;
                    outcome.window_changed = true;
                }
                outcome.config_dirty = true;
            }
            if let Some(v) = blink {
                sim.auto.blink = v;
                outcome.config_dirty = true;
            }
            if let Some(v) = breath {
                sim.auto.breath = v;
                outcome.config_dirty = true;
            }
            if let Some(v) = physics {
                sim.auto.physics = v;
                outcome.config_dirty = true;
            }
            if let Some(v) = idle {
                sim.auto.idle = v;
                outcome.config_dirty = true;
            }
            if let Some(v) = wire {
                sim.wire = v;
                outcome.config_dirty = true;
            }
            if let Some(v) = layers {
                sim.explode_target = if v { 1.0 } else { 0.0 };
                outcome.config_dirty = true;
            }
            if let Some(b) = bg {
                sim.bg = b;
                outcome.config_dirty = true;
            }
            if let Some(gc) = global_cursor {
                window.global_cursor = gc;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
        }
        RigCommand::SetPartVisible { part_id, visible } => {
            if !sim.set_part_visible(&part_id, visible) {
                return Err(CoreError::NotFound {
                    code: "unknown_part",
                    message: format!("unknown part id: {part_id}"),
                });
            }
            outcome.config_dirty = true;
        }
        RigCommand::SetTalking { talking } => {
            sim.talking = talking;
            if !talking {
                sim.live_talk = None;
            } else if sim.mode == RigMode::Manual {
                sim.mode = RigMode::Follow;
            }
        }
        RigCommand::SetLiveTalk { open, form, ttl_ms } => {
            sim.set_live_talk(open, form, ttl_ms);
        }
        RigCommand::PatchWindow(patch) => {
            if let Some(v) = patch.transparent_overlay {
                window.transparent_overlay = v;
                if v && sim.bg != BackgroundMode::Transparent {
                    sim.bg = BackgroundMode::Transparent;
                }
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.click_through {
                window.click_through = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.always_on_top {
                window.always_on_top = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.visible {
                window.visible = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.global_cursor {
                window.global_cursor = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.ignore_keyboard {
                window.ignore_keyboard = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.ignore_mouse_follow {
                window.ignore_mouse_follow = v;
                if v && !window.api_pointer_override {
                    sim.pointer = None;
                }
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.open_control_panel_on_startup {
                window.open_control_panel_on_startup = v;
                outcome.config_dirty = true;
            }
            if let Some(mode) = patch.window_drag_mode {
                window.window_drag_mode = mode;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.control_panel_open {
                window.control_panel_open = v;
                outcome.window_changed = true;
            }
            if let Some(v) = patch.x {
                window.x = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.y {
                window.y = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.width {
                window.width = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.height {
                window.height = v;
                outcome.window_changed = true;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.zoom {
                let z = v.clamp(0.6, 3.0);
                window.zoom = z;
                sim.zoom = z;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.pan_x {
                window.pan_x = v;
                sim.pan_x = v;
                outcome.config_dirty = true;
            }
            if let Some(v) = patch.pan_y {
                window.pan_y = v;
                sim.pan_y = v;
                outcome.config_dirty = true;
            }
        }
        RigCommand::SetPointer(ptr) => match ptr {
            PointerPatch::Clear => {
                sim.pointer = None;
                window.api_pointer_override = false;
            }
            PointerPatch::Normalized(n) => {
                sim.pointer = Some(PointerInput::Normalized(n));
                window.api_pointer_override = true;
            }
            PointerPatch::Screen(s) => {
                sim.pointer = Some(PointerInput::Screen(s));
                window.api_pointer_override = true;
            }
        },
        RigCommand::Reset { view, params } => {
            if view {
                sim.reset_view();
                window.zoom = 1.0;
                window.pan_x = 0.0;
                window.pan_y = 0.0;
                outcome.config_dirty = true;
            }
            if params {
                sim.reset_params();
                window.api_pointer_override = false;
                outcome.config_dirty = true;
            }
        }
        RigCommand::ClickHop => {
            sim.trigger_click_hop();
        }
        RigCommand::SetLanguage(lang) => {
            if matches!(lang.as_str(), "ko" | "en" | "ja" | "zh") {
                *language = lang;
                outcome.config_dirty = true;
            } else {
                return Err(CoreError::BadRequest {
                    code: "invalid_language",
                    message: format!("unsupported language: {lang}"),
                });
            }
        }
        RigCommand::SwitchCharacter { character } => {
            if character.trim().is_empty() {
                return Err(CoreError::BadRequest {
                    code: "invalid_character",
                    message: "character must not be empty".to_owned(),
                });
            }
            outcome.switch_character = Some(character);
            outcome.config_dirty = true;
        }
        RigCommand::Quit => {
            outcome.quit = true;
        }
    }

    Ok(outcome)
}

/// Builds a fresh `RigSimulation` for `spec` initialized from persisted `AppConfig`.
#[must_use]
pub fn init_sim_from_config(
    spec: &ravatar_rig::ModelSpec,
    character_slug: &str,
    cfg: &AppConfig,
) -> RigSimulation {
    let mut sim = RigSimulation::from_model(spec);
    sim.bg = cfg.window.bg;
    sim.zoom = if cfg.window.zoom.is_finite() {
        cfg.window.zoom.clamp(0.6, 3.0)
    } else {
        1.0
    };
    sim.pan_x = if cfg.window.pan_x.is_finite() {
        cfg.window.pan_x
    } else {
        0.0
    };
    sim.pan_y = if cfg.window.pan_y.is_finite() {
        cfg.window.pan_y
    } else {
        0.0
    };
    cfg.rig.apply_to_sim(&mut sim, character_slug);
    sim
}

/// Builds a fresh `RigSimulation` for `spec` while preserving global user/view preferences from `prev`.
#[must_use]
pub fn reset_sim_for_new_model(
    prev: &RigSimulation,
    spec: &ravatar_rig::ModelSpec,
) -> RigSimulation {
    let mut next = RigSimulation::from_model(spec);
    next.bg = prev.bg;
    next.auto = prev.auto;
    next.settings = prev.settings;
    next.mode = prev.mode;
    next.expr = prev.expr;
    next.expr.apply_to(&mut next.params);
    next.expr.apply_to(&mut next.targets);
    next.wire = prev.wire;
    next.explode_target = prev.explode_target;
    next.explode = prev.explode;
    next.pointer = prev.pointer;
    next
}

/// Builds a serializable `RigSnapshot` from live simulation and window state.
#[must_use]
pub fn build_snapshot(
    character: &str,
    language: &str,
    sim: &RigSimulation,
    window: &WindowState,
    fps: f32,
) -> RigSnapshot {
    let pins = sim
        .pins
        .iter()
        .map(|(&k, &v)| (k.as_str().to_owned(), v))
        .collect();
    let parts = sim
        .parts
        .iter()
        .map(|p| PartVisibilitySnapshot {
            id: p.spec.id.clone(),
            role: p.spec.role.clone(),
            z: p.spec.z,
            visible: p.visible,
            optional: p.spec.optional,
            crop: p.spec.crop,
            label: p.spec.label.clone(),
        })
        .collect();
    let pointer = sim.pointer.map(|p| match p {
        PointerInput::Screen([x, y]) => PointerSnapshot::Screen { x, y },
        PointerInput::Normalized([nx, ny]) => PointerSnapshot::Normalized { nx, ny },
    });

    let mut synced_window = window.clone();
    synced_window.zoom = sim.zoom;
    synced_window.pan_x = sim.pan_x;
    synced_window.pan_y = sim.pan_y;

    RigSnapshot {
        character: character.to_owned(),
        language: language.to_owned(),
        mode: sim.mode,
        expr: sim.expr,
        react_expr: sim.react_expr.map(|(e, _)| e),
        active_motion: sim.active_motion.map(|m| m.id),
        talking: sim.talking,
        live_talk_open: sim.live_talk.map_or(0.0, |lt| lt.open),
        params: sim.params,
        pins,
        settings: sim.settings,
        auto: sim.auto,
        wire: sim.wire,
        layers: sim.explode_target > 0.5,
        explode: sim.explode,
        bg: sim.bg,
        window: synced_window,
        pointer,
        parts,
        fps,
    }
}
