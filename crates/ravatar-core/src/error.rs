use std::net::SocketAddr;
use std::path::PathBuf;

use ravatar_model::ModelError;
use thiserror::Error;

/// Structured errors returned by `ravatar-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("JSON parse/serialize error at {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("YAML parse error at {path}: {source}")]
    Yaml {
        path: PathBuf,
        #[source]
        source: serde_yaml_ng::Error,
    },

    #[error("image decode error at {path}: {source}")]
    Image {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },

    #[error("zip archive error at {path}: {message}")]
    Zip { path: PathBuf, message: String },

    #[error("unsafe relative path for part `{id}`: {src}")]
    UnsafePartPath { id: String, src: String },

    #[error("duplicate part id `{id}` in model.yaml")]
    DuplicatePartId { id: String },

    #[error("VRM error: {message}")]
    Vrm { message: String },

    #[error("{message}")]
    BadRequest { code: &'static str, message: String },

    #[error("{message}")]
    NotFound { code: &'static str, message: String },

    #[error("failed to bind REST API on {addr}: {source}")]
    ApiBind {
        addr: SocketAddr,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to initialize Tokio runtime: {0}")]
    RuntimeInit(#[source] std::io::Error),

    #[error("simulation command channel closed")]
    ChannelClosed,
}

impl From<ModelError> for CoreError {
    fn from(err: ModelError) -> Self {
        match err {
            ModelError::Io { path, source } => Self::Io { path, source },
            ModelError::Yaml { path, source } => Self::Yaml { path, source },
            ModelError::Image { path, source } => Self::Image { path, source },
            ModelError::Zip { path, message } => Self::Zip { path, message },
            ModelError::UnsafePartPath { id, src } => Self::UnsafePartPath { id, src },
            ModelError::DuplicatePartId { id } => Self::DuplicatePartId { id },
            ModelError::Vrm(err) => Self::Vrm {
                message: err.to_string(),
            },
        }
    }
}
