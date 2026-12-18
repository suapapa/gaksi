use thiserror::Error;

/// Errors returned while parsing, normalizing, or validating VRM/VRMA/model3d assets.
#[derive(Debug, Error)]
pub enum VrmError {
    /// Error from the underlying glTF 2.0 binary or JSON parser.
    #[error("glTF parse error: {0}")]
    Gltf(#[from] gltf::Error),

    /// Error decoding embedded VRM or `extras.ravatar` JSON payloads.
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),

    /// Error decoding a `model3d.yaml` sidecar manifest.
    #[error("YAML parse error: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),

    /// Malformed GLB container header or chunk layout.
    #[error("invalid GLB container: {0}")]
    InvalidGlb(String),

    /// Asset lacks both `VRMC_vrm` (1.0) and `VRM` (0.x) extensions.
    #[error("unsupported VRM format: {0}")]
    UnsupportedFormat(String),

    /// Animation archive lacks the `VRMC_vrm_animation` extension.
    #[error("unsupported VRMA animation: {0}")]
    UnsupportedVrma(String),

    /// One of the 15 required VRM humanoid bones is missing or unmapped.
    #[error("missing required humanoid bone `{bone}`")]
    MissingRequiredBone { bone: &'static str },

    /// An index referenced a non-existent glTF node.
    #[error("invalid node index {index} in {context} (node count: {node_count})")]
    InvalidNodeIndex {
        context: &'static str,
        index: usize,
        node_count: usize,
    },

    /// Node parent/child links form a cycle.
    #[error("cyclic node hierarchy detected at node {node}")]
    CyclicNodeHierarchy { node: usize },

    /// `model3d.yaml` schema tag does not match `ravatar-3d/v1`.
    #[error("invalid model3d schema: expected `{expected}`, found `{found}`")]
    InvalidSchema {
        expected: &'static str,
        found: String,
    },

    /// Semantic or structural validation failure.
    #[error("VRM validation error: {0}")]
    Validation(String),
}
