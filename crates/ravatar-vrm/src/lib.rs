//! Pure Rust VRM 1.0 / 0.x parser, humanoid FK, Verlet SpringBone physics,
//! expression/viseme blending, LookAt, 3D orbit camera, and frame simulation.

#![forbid(unsafe_code)]

pub mod camera;
pub mod error;
pub mod expression;
pub mod lookat;
pub mod parser;
pub mod schema;
pub mod sim;
pub mod skeleton;
pub mod spring;
pub mod types;

pub use camera::Camera3D;
pub use error::VrmError;
pub use expression::{
    EvaluatedExpressions, VrmExpressionId, VrmVisemes, evaluate_expressions, visemes_from_open_form,
};
pub use lookat::{LookAtOutput, compute_look_at};
pub use parser::{parse_vrm_bytes, parse_vrma_bytes};
pub use schema::{
    Blush3dSpec, Camera3dSpec, CameraFraming, ExpressionRecipe3d, Lighting3dSpec, LocalizedText3d,
    MODEL3D_SCHEMA_V1, Model3dMeta, Model3dSpec, MotionClip3d, PartGroup3d,
};
pub use sim::{
    ActiveVrma, VrmAutoFlags, VrmLighting, VrmLiveTalk, VrmMode, VrmMotionId, VrmParamKey,
    VrmPartState, VrmPointerInput, VrmPoseFrame, VrmRigParams, VrmSettings, VrmSimulation,
};
pub use skeleton::{
    LocalTransform, compute_skin_matrices, compute_topo_order, compute_world_transforms,
    evaluate_constraints, normalized_to_raw_local_rotation, update_subtree_world_transforms,
    world_pos_rot,
};
pub use spring::SpringBoneState;
pub use types::{
    AimAxis, AlphaMode, ColliderShape, ConstraintKind, ExpressionDef, ExpressionOverrideType,
    ExpressionPreset, HumanBone, HumanoidSkeleton, LookAtConfig, LookAtRangeMap, LookAtType,
    MToonParams, MaterialColorBind, MorphTargetBind, MorphTargetData, NodeConstraint,
    OutlineWidthMode, RollAxis, SpringBoneConfig, SpringChain, SpringCollider, SpringColliderGroup,
    SpringJoint, VrmFilter, VrmImage, VrmMaterial, VrmMesh, VrmMeta, VrmModelData, VrmNode,
    VrmPrimitive, VrmSampler, VrmSkin, VrmTexture, VrmTextureRef, VrmVersion, VrmVertexData,
    VrmWrap, VrmaClip, VrmaInterpolation, VrmaQuatTrack, VrmaScalarTrack, VrmaVec3Track,
};
