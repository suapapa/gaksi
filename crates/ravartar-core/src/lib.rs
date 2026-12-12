//! Asset loading, WebP premultiplied texture decoding, atomic config persistence,
//! command/snapshot synchronization bus, headless runner, and local axum REST API.

#![forbid(unsafe_code)]

pub mod api;
pub mod config;
pub mod error;
pub mod headless;
pub mod model;
pub mod state;

pub use api::{ApiContext, ApiServer, build_router};
pub use config::{ApiConfig, AppConfig, WindowConfig, WindowDragMode, default_config_path};
pub use error::CoreError;
pub use headless::{HeadlessConfig, run_headless};
pub use model::{CharacterEntry, CharacterModel, DecodedTexture, LoadedPart, discover_characters};
pub use state::{
    CommandEnvelope, CommandOutcome, ModelSummary, NoopNotifier, PartSummary,
    PartVisibilitySnapshot, PointerPatch, PointerSnapshot, RigCommand, RigSnapshot, WakeNotifier,
    WindowPatch, WindowState, apply_command, build_snapshot,
};
