use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use gaksi_rig::{
    AutoFlags, BackgroundMode, ExpressionId, ParamKey, RigMode, RigSettings, RigSimulation,
    SettingKey,
};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Left-drag behavior when click-through is disabled.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowDragMode {
    #[default]
    Window,
    Pan,
}

/// Persisted overlay & window geometry preferences.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowConfig {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
    pub transparent_overlay: bool,
    pub click_through: bool,
    pub always_on_top: bool,
    pub visible: bool,
    pub global_cursor: bool,
    pub ignore_keyboard: bool,
    pub ignore_mouse_follow: bool,
    pub open_control_panel_on_startup: bool,
    pub bg: BackgroundMode,
    pub window_drag_mode: WindowDragMode,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: 520,
            height: 680,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            transparent_overlay: true,
            click_through: false,
            always_on_top: true,
            visible: true,
            global_cursor: true,
            ignore_keyboard: false,
            ignore_mouse_follow: false,
            open_control_panel_on_startup: false,
            bg: BackgroundMode::Transparent,
            window_drag_mode: WindowDragMode::Window,
        }
    }
}

/// Persisted rig controls, physics/wind settings, pinned parameters, and per-character part visibility.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RigConfig {
    pub mode: RigMode,
    pub expr: ExpressionId,
    pub auto: AutoFlags,
    pub settings: RigSettings,
    pub wire: bool,
    pub layers: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pins: BTreeMap<ParamKey, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub manual: BTreeMap<ParamKey, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden_parts: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shown_parts: BTreeMap<String, Vec<String>>,
}

impl Default for RigConfig {
    fn default() -> Self {
        Self {
            mode: RigMode::Follow,
            expr: ExpressionId::Normal,
            auto: AutoFlags::default(),
            settings: RigSettings::default(),
            wire: false,
            layers: false,
            pins: BTreeMap::new(),
            manual: BTreeMap::new(),
            hidden_parts: BTreeMap::new(),
            shown_parts: BTreeMap::new(),
        }
    }
}

impl RigConfig {
    /// Applies persisted rig settings, toggles, pins, manual values, and per-character hidden parts.
    pub fn apply_to_sim(&self, sim: &mut RigSimulation, character_slug: &str) {
        sim.mode = self.mode;
        sim.expr = self.expr;
        sim.auto = self.auto;

        for key in [
            SettingKey::Breath,
            SettingKey::Physics,
            SettingKey::Hair,
            SettingKey::Wind,
        ] {
            let raw = self.settings.get(key);
            let sanitized = if raw.is_finite() {
                let (lo, hi) = key.api_range();
                raw.clamp(lo, hi)
            } else {
                key.default_value()
            };
            sim.settings.set(key, sanitized);
        }

        sim.wire = self.wire;
        let explode_val = if self.layers { 1.0 } else { 0.0 };
        sim.explode_target = explode_val;
        sim.explode = explode_val;

        self.expr.apply_to(&mut sim.params);
        self.expr.apply_to(&mut sim.targets);

        sim.manual.clear();
        for (&k, &v) in &self.manual {
            if v.is_finite() {
                let (lo, hi) = k.range();
                let clamped = v.clamp(lo, hi);
                sim.manual.insert(k, clamped);
                if self.mode == RigMode::Manual {
                    sim.params.set(k, clamped);
                    sim.targets.set(k, clamped);
                }
            }
        }

        sim.pins.clear();
        for (&k, &v) in &self.pins {
            if v.is_finite() {
                let (lo, hi) = k.range();
                let clamped = v.clamp(lo, hi);
                sim.pins.insert(k, clamped);
                sim.params.set(k, clamped);
                sim.targets.set(k, clamped);
            }
        }

        self.apply_part_visibility(sim, character_slug);
    }

    /// Applies persisted hidden and optional-shown part overrides for `character_slug`.
    pub fn apply_part_visibility(&self, sim: &mut RigSimulation, character_slug: &str) {
        if let Some(ids) = self.hidden_parts.get(character_slug) {
            for id in ids {
                let _ = sim.set_part_visible(id, false);
            }
        }
        if let Some(ids) = self.shown_parts.get(character_slug) {
            for id in ids {
                let _ = sim.set_part_visible(id, true);
            }
        }
    }

    /// Captures non-default hidden and optional-shown part IDs for `character_slug` from `sim`.
    pub fn capture_part_visibility(&mut self, sim: &RigSimulation, character_slug: &str) {
        let mut hidden: Vec<String> = sim
            .parts
            .iter()
            .filter(|p| !p.spec.optional && !p.visible)
            .map(|p| p.spec.id.clone())
            .collect();
        hidden.sort();
        if hidden.is_empty() {
            self.hidden_parts.remove(character_slug);
        } else {
            self.hidden_parts.insert(character_slug.to_owned(), hidden);
        }

        let mut shown: Vec<String> = sim
            .parts
            .iter()
            .filter(|p| p.spec.optional && p.visible)
            .map(|p| p.spec.id.clone())
            .collect();
        shown.sort();
        if shown.is_empty() {
            self.shown_parts.remove(character_slug);
        } else {
            self.shown_parts.insert(character_slug.to_owned(), shown);
        }
    }

    /// Captures all persistent rig controls and per-character part visibility from `sim`.
    pub fn capture_from_sim(&mut self, sim: &RigSimulation, character_slug: &str) {
        self.mode = sim.mode;
        self.expr = sim.expr;
        self.auto = sim.auto;
        self.settings = sim.settings;
        self.wire = sim.wire;
        self.layers = sim.explode_target > 0.5;
        self.pins = sim.pins.clone();
        self.manual = sim.manual.clone();
        self.capture_part_visibility(sim, character_slug);
    }
}

/// Persisted local REST API configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiConfig {
    pub enabled: bool,
    pub bind_addr: String,
    pub cors_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_token: Option<String>,
    pub grpc_enabled: bool,
    pub grpc_bind_addr: String,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bind_addr: "127.0.0.1:7780".to_owned(),
            cors_enabled: false,
            api_token: None,
            grpc_enabled: true,
            grpc_bind_addr: "127.0.0.1:7781".to_owned(),
        }
    }
}

/// Top-level persisted application configuration (`config.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub character_dir: PathBuf,
    pub language: String,
    pub window: WindowConfig,
    pub rig: RigConfig,
    pub api: ApiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            character_dir: PathBuf::from("assets/characters/go-gopher"),
            language: "ko".to_owned(),
            window: WindowConfig::default(),
            rig: RigConfig::default(),
            api: ApiConfig::default(),
        }
    }
}

/// Returns the platform-appropriate default `config.json` path (`dev.homin.gaksi`).
///
/// If the new location is empty and a config still exists under the previous
/// `dev.homin.ravatar` directory, that file is copied forward so existing
/// settings survive the rename.
#[must_use]
pub fn default_config_path() -> Option<PathBuf> {
    let new_path = ProjectDirs::from("dev", "homin", "gaksi")
        .map(|dirs| dirs.config_dir().join("config.json"))?;
    if new_path.exists() {
        return Some(new_path);
    }

    let legacy_path = ProjectDirs::from("dev", "homin", "ravatar")
        .map(|dirs| dirs.config_dir().join("config.json"));
    if let Some(legacy_path) = legacy_path.filter(|path| path.exists()) {
        if let Some(parent) = new_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::copy(&legacy_path, &new_path).is_err() {
            return Some(legacy_path);
        }
    }

    Some(new_path)
}

impl AppConfig {
    /// Loads `config.json` from `path`, returning `AppConfig::default()` if the file does not exist.
    pub fn load_from(path: &Path) -> Result<Self, CoreError> {
        match std::fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).map_err(|source| CoreError::Json {
                path: path.to_path_buf(),
                source,
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(CoreError::Io {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    /// Saves `AppConfig` atomically via a temporary sibling file (`sync_all` + `rename`).
    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let encoded = serde_json::to_string_pretty(self).map_err(|source| CoreError::Json {
            path: path.to_path_buf(),
            source,
        })?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.json");
        let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));

        {
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(&tmp_path)
                .map_err(|source| CoreError::Io {
                    path: tmp_path.clone(),
                    source,
                })?;
            file.write_all(encoded.as_bytes())
                .map_err(|source| CoreError::Io {
                    path: tmp_path.clone(),
                    source,
                })?;
            file.write_all(b"\n").map_err(|source| CoreError::Io {
                path: tmp_path.clone(),
                source,
            })?;
            file.sync_all().map_err(|source| CoreError::Io {
                path: tmp_path.clone(),
                source,
            })?;
        }

        std::fs::rename(&tmp_path, path).map_err(|source| {
            let _ = std::fs::remove_file(&tmp_path);
            CoreError::Io {
                path: path.to_path_buf(),
                source,
            }
        })
    }
}
