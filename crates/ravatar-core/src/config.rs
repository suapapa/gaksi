use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use ravatar_rig::BackgroundMode;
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowConfig {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub character_dir: PathBuf,
    pub language: String,
    pub window: WindowConfig,
    pub api: ApiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            character_dir: PathBuf::from("assets/characters/go-gopher"),
            language: "ko".to_owned(),
            window: WindowConfig::default(),
            api: ApiConfig::default(),
        }
    }
}

/// Returns the platform-appropriate default `config.json` path (`io.ravatar.ravatar`).
#[must_use]
pub fn default_config_path() -> Option<PathBuf> {
    ProjectDirs::from("io", "ravatar", "ravatar").map(|dirs| dirs.config_dir().join("config.json"))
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
