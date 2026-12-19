//! Pure mathematical deformation, 4-substep spring physics, mesh generation,
//! expression/motion presets, and frame simulation for Ravatar's Live2D-style
//! Nano Banana 3 layered avatar rig.

#![forbid(unsafe_code)]

pub mod deform;
pub mod mesh;
pub mod params;
pub mod physics;
pub mod presets;
pub mod sim;
pub mod types;

pub use deform::{
    DeformFlags, DeformPhys, ViewTransform, blink_xform, body_xform, clamp, compute_framed_view,
    compute_iris_gaze, compute_view, deform_part_mesh, deform_vertex, explode_offset, eye_alpha,
    hair_swing, head_xform, inv_blink_xform, smoothstep, view_uniform,
};
pub use mesh::{DeformedVertex, MeshVertexRest, PartMesh, build_part_mesh};
pub use params::{
    AutoFlags, BackgroundMode, ParamKey, RigMode, RigParams, RigSettings, SettingKey,
};
pub use physics::{
    HOP_CLICK_IMPULSE, HOP_MOTION_IMPULSE, HOP_SPRING_C, HOP_SPRING_K, Spring, hop_rest_reserve,
    step_spring,
};
pub use presets::{ExpressionId, MotionDelta, MotionId, RoleDefaults, eval_motion, role_defaults};
pub use sim::{ActiveMotion, LiveTalk, PointerInput, RigSimulation};
pub use types::{
    BlushTuning, Landmarks, LocalizedText, ModelMeta, ModelMetrics, ModelSpec, PartRole, PartSpec,
    Point2, Radii, Rect, Tuning,
};
