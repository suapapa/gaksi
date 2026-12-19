//! Asset loading, WebP premultiplied texture decoding, atomic config persistence,
//! command/snapshot synchronization bus, headless runner, and local axum REST API.

#![forbid(unsafe_code)]

pub mod api;
pub mod config;
pub mod error;
pub mod grpc;
pub mod headless;
pub mod model;
pub mod state;

pub use api::{ApiContext, ApiServer, build_router};
pub use config::{
    ApiConfig, AppConfig, RigConfig, WindowConfig, WindowDragMode, default_config_path,
};
pub use error::CoreError;
pub use grpc::GrpcServer;
pub use headless::{HeadlessConfig, run_headless};
pub use model::{
    CharacterEntry, CharacterModel, DecodedTexture, LoadedPart, character_search_roots_for_exe,
    character_slug_from_path, default_character_search_roots, default_user_characters_dir,
    discover_characters, discover_characters_with_active, is_character_archive_path,
    resolve_character_dir,
};
pub use state::{
    CommandEnvelope, CommandOutcome, ModelSummary, NoopNotifier, PartSummary,
    PartVisibilitySnapshot, PointerPatch, PointerSnapshot, RigCommand, RigSnapshot, WakeNotifier,
    WindowPatch, WindowState, apply_command, build_snapshot, init_sim_from_config,
    reset_sim_for_new_model,
};
