use std::collections::BTreeMap;

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::schema::Model3dSpec;

/// Source VRM specification version before normalization.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VrmVersion {
    Vrm1,
    Vrm0,
}

/// Descriptive VRM metadata extracted from `VRMC_vrm.meta` or `VRM.meta`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VrmMeta {
    pub version: VrmVersion,
    pub name: String,
    pub authors: Vec<String>,
    pub license_url: Option<String>,
    pub avatar_permission: Option<String>,
    pub commercial_usage: Option<String>,
    pub thumbnail_image: Option<usize>,
}

impl Default for VrmMeta {
    fn default() -> Self {
        Self {
            version: VrmVersion::Vrm1,
            name: String::new(),
            authors: Vec::new(),
            license_url: None,
            avatar_permission: None,
            commercial_usage: None,
            thumbnail_image: None,
        }
    }
}

/// Standard VRM 1.0 55-bone humanoid skeleton enumeration.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HumanBone {
    Hips,
    Spine,
    Chest,
    UpperChest,
    Neck,
    Head,
    LeftEye,
    RightEye,
    Jaw,
    LeftShoulder,
    LeftUpperArm,
    LeftLowerArm,
    LeftHand,
    RightShoulder,
    RightUpperArm,
    RightLowerArm,
    RightHand,
    LeftUpperLeg,
    LeftLowerLeg,
    LeftFoot,
    LeftToes,
    RightUpperLeg,
    RightLowerLeg,
    RightFoot,
    RightToes,
    LeftThumbMetacarpal,
    LeftThumbProximal,
    LeftThumbDistal,
    LeftIndexProximal,
    LeftIndexIntermediate,
    LeftIndexDistal,
    LeftMiddleProximal,
    LeftMiddleIntermediate,
    LeftMiddleDistal,
    LeftRingProximal,
    LeftRingIntermediate,
    LeftRingDistal,
    LeftLittleProximal,
    LeftLittleIntermediate,
    LeftLittleDistal,
    RightThumbMetacarpal,
    RightThumbProximal,
    RightThumbDistal,
    RightIndexProximal,
    RightIndexIntermediate,
    RightIndexDistal,
    RightMiddleProximal,
    RightMiddleIntermediate,
    RightMiddleDistal,
    RightRingProximal,
    RightRingIntermediate,
    RightRingDistal,
    RightLittleProximal,
    RightLittleIntermediate,
    RightLittleDistal,
}

impl HumanBone {
    /// All 15 humanoid bones required by the VRM 1.0 specification.
    pub const REQUIRED: [Self; 15] = [
        Self::Hips,
        Self::Spine,
        Self::Head,
        Self::LeftUpperArm,
        Self::LeftLowerArm,
        Self::LeftHand,
        Self::RightUpperArm,
        Self::RightLowerArm,
        Self::RightHand,
        Self::LeftUpperLeg,
        Self::LeftLowerLeg,
        Self::LeftFoot,
        Self::RightUpperLeg,
        Self::RightLowerLeg,
        Self::RightFoot,
    ];

    /// Parses a VRM 1.0 `humanBones` camelCase key.
    #[must_use]
    pub fn parse_vrm1(s: &str) -> Option<Self> {
        match s {
            "hips" => Some(Self::Hips),
            "spine" => Some(Self::Spine),
            "chest" => Some(Self::Chest),
            "upperChest" => Some(Self::UpperChest),
            "neck" => Some(Self::Neck),
            "head" => Some(Self::Head),
            "leftEye" => Some(Self::LeftEye),
            "rightEye" => Some(Self::RightEye),
            "jaw" => Some(Self::Jaw),
            "leftShoulder" => Some(Self::LeftShoulder),
            "leftUpperArm" => Some(Self::LeftUpperArm),
            "leftLowerArm" => Some(Self::LeftLowerArm),
            "leftHand" => Some(Self::LeftHand),
            "rightShoulder" => Some(Self::RightShoulder),
            "rightUpperArm" => Some(Self::RightUpperArm),
            "rightLowerArm" => Some(Self::RightLowerArm),
            "rightHand" => Some(Self::RightHand),
            "leftUpperLeg" => Some(Self::LeftUpperLeg),
            "leftLowerLeg" => Some(Self::LeftLowerLeg),
            "leftFoot" => Some(Self::LeftFoot),
            "leftToes" => Some(Self::LeftToes),
            "rightUpperLeg" => Some(Self::RightUpperLeg),
            "rightLowerLeg" => Some(Self::RightLowerLeg),
            "rightFoot" => Some(Self::RightFoot),
            "rightToes" => Some(Self::RightToes),
            "leftThumbMetacarpal" => Some(Self::LeftThumbMetacarpal),
            "leftThumbProximal" => Some(Self::LeftThumbProximal),
            "leftThumbDistal" => Some(Self::LeftThumbDistal),
            "leftIndexProximal" => Some(Self::LeftIndexProximal),
            "leftIndexIntermediate" => Some(Self::LeftIndexIntermediate),
            "leftIndexDistal" => Some(Self::LeftIndexDistal),
            "leftMiddleProximal" => Some(Self::LeftMiddleProximal),
            "leftMiddleIntermediate" => Some(Self::LeftMiddleIntermediate),
            "leftMiddleDistal" => Some(Self::LeftMiddleDistal),
            "leftRingProximal" => Some(Self::LeftRingProximal),
            "leftRingIntermediate" => Some(Self::LeftRingIntermediate),
            "leftRingDistal" => Some(Self::LeftRingDistal),
            "leftLittleProximal" => Some(Self::LeftLittleProximal),
            "leftLittleIntermediate" => Some(Self::LeftLittleIntermediate),
            "leftLittleDistal" => Some(Self::LeftLittleDistal),
            "rightThumbMetacarpal" => Some(Self::RightThumbMetacarpal),
            "rightThumbProximal" => Some(Self::RightThumbProximal),
            "rightThumbDistal" => Some(Self::RightThumbDistal),
            "rightIndexProximal" => Some(Self::RightIndexProximal),
            "rightIndexIntermediate" => Some(Self::RightIndexIntermediate),
            "rightIndexDistal" => Some(Self::RightIndexDistal),
            "rightMiddleProximal" => Some(Self::RightMiddleProximal),
            "rightMiddleIntermediate" => Some(Self::RightMiddleIntermediate),
            "rightMiddleDistal" => Some(Self::RightMiddleDistal),
            "rightRingProximal" => Some(Self::RightRingProximal),
            "rightRingIntermediate" => Some(Self::RightRingIntermediate),
            "rightRingDistal" => Some(Self::RightRingDistal),
            "rightLittleProximal" => Some(Self::RightLittleProximal),
            "rightLittleIntermediate" => Some(Self::RightLittleIntermediate),
            "rightLittleDistal" => Some(Self::RightLittleDistal),
            _ => None,
        }
    }

    /// Parses a VRM 0.x `humanoid.humanBones[].bone` name (camelCase or snake_case)
    /// into the canonical VRM 1.0 [`HumanBone`], including the VRM 0.x thumb phalanx shift.
    #[must_use]
    pub fn parse_vrm0(s: &str) -> Option<Self> {
        let lower = s.trim().to_ascii_lowercase().replace(['_', '-'], "");
        match lower.as_str() {
            "hips" => Some(Self::Hips),
            "spine" => Some(Self::Spine),
            "chest" => Some(Self::Chest),
            "upperchest" => Some(Self::UpperChest),
            "neck" => Some(Self::Neck),
            "head" => Some(Self::Head),
            "lefteye" => Some(Self::LeftEye),
            "righteye" => Some(Self::RightEye),
            "jaw" => Some(Self::Jaw),
            "leftshoulder" => Some(Self::LeftShoulder),
            "leftupperarm" => Some(Self::LeftUpperArm),
            "leftlowerarm" => Some(Self::LeftLowerArm),
            "lefthand" => Some(Self::LeftHand),
            "rightshoulder" => Some(Self::RightShoulder),
            "rightupperarm" => Some(Self::RightUpperArm),
            "rightlowerarm" => Some(Self::RightLowerArm),
            "righthand" => Some(Self::RightHand),
            "leftupperleg" => Some(Self::LeftUpperLeg),
            "leftlowerleg" => Some(Self::LeftLowerLeg),
            "leftfoot" => Some(Self::LeftFoot),
            "lefttoes" => Some(Self::LeftToes),
            "rightupperleg" => Some(Self::RightUpperLeg),
            "rightlowerleg" => Some(Self::RightLowerLeg),
            "rightfoot" => Some(Self::RightFoot),
            "righttoes" => Some(Self::RightToes),
            // VRM 0.x used Proximal/Intermediate/Distal for thumbs; VRM 1.0 uses Metacarpal/Proximal/Distal.
            "leftthumbproximal" | "leftthumbmetacarpal" => Some(Self::LeftThumbMetacarpal),
            "leftthumbintermediate" => Some(Self::LeftThumbProximal),
            "leftthumbdistal" => Some(Self::LeftThumbDistal),
            "leftindexproximal" => Some(Self::LeftIndexProximal),
            "leftindexintermediate" => Some(Self::LeftIndexIntermediate),
            "leftindexdistal" => Some(Self::LeftIndexDistal),
            "leftmiddleproximal" => Some(Self::LeftMiddleProximal),
            "leftmiddleintermediate" => Some(Self::LeftMiddleIntermediate),
            "leftmiddledistal" => Some(Self::LeftMiddleDistal),
            "leftringproximal" => Some(Self::LeftRingProximal),
            "leftringintermediate" => Some(Self::LeftRingIntermediate),
            "leftringdistal" => Some(Self::LeftRingDistal),
            "leftlittleproximal" => Some(Self::LeftLittleProximal),
            "leftlittleintermediate" => Some(Self::LeftLittleIntermediate),
            "leftlittledistal" => Some(Self::LeftLittleDistal),
            "rightthumbproximal" | "rightthumbmetacarpal" => Some(Self::RightThumbMetacarpal),
            "rightthumbintermediate" => Some(Self::RightThumbProximal),
            "rightthumbdistal" => Some(Self::RightThumbDistal),
            "rightindexproximal" => Some(Self::RightIndexProximal),
            "rightindexintermediate" => Some(Self::RightIndexIntermediate),
            "rightindexdistal" => Some(Self::RightIndexDistal),
            "rightmiddleproximal" => Some(Self::RightMiddleProximal),
            "rightmiddleintermediate" => Some(Self::RightMiddleIntermediate),
            "rightmiddledistal" => Some(Self::RightMiddleDistal),
            "rightringproximal" => Some(Self::RightRingProximal),
            "rightringintermediate" => Some(Self::RightRingIntermediate),
            "rightringdistal" => Some(Self::RightRingDistal),
            "rightlittleproximal" => Some(Self::RightLittleProximal),
            "rightlittleintermediate" => Some(Self::RightLittleIntermediate),
            "rightlittledistal" => Some(Self::RightLittleDistal),
            _ => None,
        }
    }

    /// Returns the canonical VRM 1.0 camelCase bone identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hips => "hips",
            Self::Spine => "spine",
            Self::Chest => "chest",
            Self::UpperChest => "upperChest",
            Self::Neck => "neck",
            Self::Head => "head",
            Self::LeftEye => "leftEye",
            Self::RightEye => "rightEye",
            Self::Jaw => "jaw",
            Self::LeftShoulder => "leftShoulder",
            Self::LeftUpperArm => "leftUpperArm",
            Self::LeftLowerArm => "leftLowerArm",
            Self::LeftHand => "leftHand",
            Self::RightShoulder => "rightShoulder",
            Self::RightUpperArm => "rightUpperArm",
            Self::RightLowerArm => "rightLowerArm",
            Self::RightHand => "rightHand",
            Self::LeftUpperLeg => "leftUpperLeg",
            Self::LeftLowerLeg => "leftLowerLeg",
            Self::LeftFoot => "leftFoot",
            Self::LeftToes => "leftToes",
            Self::RightUpperLeg => "rightUpperLeg",
            Self::RightLowerLeg => "rightLowerLeg",
            Self::RightFoot => "rightFoot",
            Self::RightToes => "rightToes",
            Self::LeftThumbMetacarpal => "leftThumbMetacarpal",
            Self::LeftThumbProximal => "leftThumbProximal",
            Self::LeftThumbDistal => "leftThumbDistal",
            Self::LeftIndexProximal => "leftIndexProximal",
            Self::LeftIndexIntermediate => "leftIndexIntermediate",
            Self::LeftIndexDistal => "leftIndexDistal",
            Self::LeftMiddleProximal => "leftMiddleProximal",
            Self::LeftMiddleIntermediate => "leftMiddleIntermediate",
            Self::LeftMiddleDistal => "leftMiddleDistal",
            Self::LeftRingProximal => "leftRingProximal",
            Self::LeftRingIntermediate => "leftRingIntermediate",
            Self::LeftRingDistal => "leftRingDistal",
            Self::LeftLittleProximal => "leftLittleProximal",
            Self::LeftLittleIntermediate => "leftLittleIntermediate",
            Self::LeftLittleDistal => "leftLittleDistal",
            Self::RightThumbMetacarpal => "rightThumbMetacarpal",
            Self::RightThumbProximal => "rightThumbProximal",
            Self::RightThumbDistal => "rightThumbDistal",
            Self::RightIndexProximal => "rightIndexProximal",
            Self::RightIndexIntermediate => "rightIndexIntermediate",
            Self::RightIndexDistal => "rightIndexDistal",
            Self::RightMiddleProximal => "rightMiddleProximal",
            Self::RightMiddleIntermediate => "rightMiddleIntermediate",
            Self::RightMiddleDistal => "rightMiddleDistal",
            Self::RightRingProximal => "rightRingProximal",
            Self::RightRingIntermediate => "rightRingIntermediate",
            Self::RightRingDistal => "rightRingDistal",
            Self::RightLittleProximal => "rightLittleProximal",
            Self::RightLittleIntermediate => "rightLittleIntermediate",
            Self::RightLittleDistal => "rightLittleDistal",
        }
    }
}

/// Humanoid bone-to-node map and cached rest-pose kinematics for normalized rotation mapping.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HumanoidSkeleton {
    pub bones: BTreeMap<HumanBone, usize>,
    pub rest_world_rotations: Vec<Quat>,
    pub rest_world_positions: Vec<Vec3>,
    pub rest_local_rotations: Vec<Quat>,
}

impl HumanoidSkeleton {
    /// Returns the glTF node index assigned to `bone`, if present.
    #[must_use]
    pub fn bone_node(&self, bone: HumanBone) -> Option<usize> {
        self.bones.get(&bone).copied()
    }

    /// Returns the rest-pose world position of `bone` in canonical `+Z` forward space.
    #[must_use]
    pub fn bone_rest_world_pos(&self, bone: HumanBone) -> Option<Vec3> {
        self.bone_node(bone)
            .and_then(|idx| self.rest_world_positions.get(idx).copied())
    }
}

/// Scene graph node with rest local TRS transform and optional mesh/skin bindings.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmNode {
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub mesh: Option<usize>,
    pub skin: Option<usize>,
}

/// GPU-ready skinned vertex attributes with precomputed smooth outline normal.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VrmVertexData {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub outline_normal: [f32; 3],
    pub uv0: [f32; 2],
    pub joints_0: [u32; 4],
    pub weights_0: [f32; 4],
}

/// Per-vertex position and normal deltas for one morph target (blendshape).
#[derive(Clone, Debug, PartialEq)]
pub struct MorphTargetData {
    pub name: Option<String>,
    pub position_deltas: Vec<[f32; 3]>,
    pub normal_deltas: Vec<[f32; 3]>,
}

/// Single renderable mesh primitive.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmPrimitive {
    pub material: Option<usize>,
    pub vertices: Vec<VrmVertexData>,
    pub indices: Vec<u32>,
    pub morph_targets: Vec<MorphTargetData>,
}

/// Mesh containing primitives and default morph target weights.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmMesh {
    pub name: String,
    pub primitives: Vec<VrmPrimitive>,
    pub default_morph_weights: Vec<f32>,
    pub target_names: Vec<String>,
}

/// Linear blend skinning joint table and inverse bind matrices.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmSkin {
    pub name: String,
    pub joints: Vec<usize>,
    pub inverse_bind_matrices: Vec<Mat4>,
    pub skeleton_root: Option<usize>,
}

/// Alpha blending behavior matching glTF 2.0 / MToon.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask {
        cutoff: f32,
    },
    Blend,
}

/// MToon 1.0 outline extrusion space.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OutlineWidthMode {
    #[default]
    None,
    WorldCoordinates,
    ScreenCoordinates,
}

/// Texture slot binding plus `KHR_texture_transform` parameters.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VrmTextureRef {
    pub texture_index: usize,
    pub tex_coord: u32,
    pub offset: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
}

impl VrmTextureRef {
    /// Creates a texture reference with identity UV transform.
    #[must_use]
    pub const fn new(texture_index: usize, tex_coord: u32) -> Self {
        Self {
            texture_index,
            tex_coord,
            offset: [0.0, 0.0],
            scale: [1.0, 1.0],
            rotation: 0.0,
        }
    }
}

/// Normalized `VRMC_materials_mtoon` material parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct MToonParams {
    pub is_mtoon: bool,
    pub lit_color: [f32; 4],
    pub shade_color: [f32; 3],
    pub shade_texture: Option<VrmTextureRef>,
    pub shading_shift_factor: f32,
    pub shading_shift_texture: Option<VrmTextureRef>,
    pub shading_shift_texture_scale: f32,
    pub shading_toony_factor: f32,
    pub gi_equalization_factor: f32,
    pub matcap_factor: [f32; 3],
    pub matcap_texture: Option<VrmTextureRef>,
    pub parametric_rim_color: [f32; 3],
    pub parametric_rim_fresnel_power: f32,
    pub parametric_rim_lift: f32,
    pub rim_lighting_mix_factor: f32,
    pub rim_multiply_texture: Option<VrmTextureRef>,
    pub outline_width_mode: OutlineWidthMode,
    pub outline_width_factor: f32,
    pub outline_width_multiply_texture: Option<VrmTextureRef>,
    pub outline_color: [f32; 3],
    pub outline_lighting_mix_factor: f32,
    pub uv_animation_mask_texture: Option<VrmTextureRef>,
    pub uv_animation_scroll_x_speed: f32,
    pub uv_animation_scroll_y_speed: f32,
    pub uv_animation_rotation_speed: f32,
    pub transparent_with_z_write: bool,
    pub render_queue_offset: i32,
}

impl Default for MToonParams {
    fn default() -> Self {
        Self {
            is_mtoon: false,
            lit_color: [1.0, 1.0, 1.0, 1.0],
            shade_color: [0.85, 0.85, 0.9],
            shade_texture: None,
            shading_shift_factor: 0.0,
            shading_shift_texture: None,
            shading_shift_texture_scale: 1.0,
            shading_toony_factor: 0.9,
            gi_equalization_factor: 0.9,
            matcap_factor: [0.0, 0.0, 0.0],
            matcap_texture: None,
            parametric_rim_color: [0.0, 0.0, 0.0],
            parametric_rim_fresnel_power: 5.0,
            parametric_rim_lift: 0.0,
            rim_lighting_mix_factor: 1.0,
            rim_multiply_texture: None,
            outline_width_mode: OutlineWidthMode::None,
            outline_width_factor: 0.0,
            outline_width_multiply_texture: None,
            outline_color: [0.0, 0.0, 0.0],
            outline_lighting_mix_factor: 1.0,
            uv_animation_mask_texture: None,
            uv_animation_scroll_x_speed: 0.0,
            uv_animation_scroll_y_speed: 0.0,
            uv_animation_rotation_speed: 0.0,
            transparent_with_z_write: false,
            render_queue_offset: 0,
        }
    }
}

/// Normalized glTF + MToon material definition.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmMaterial {
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub base_color_texture: Option<VrmTextureRef>,
    pub normal_texture: Option<VrmTextureRef>,
    pub emissive_factor: [f32; 3],
    pub emissive_strength: f32,
    pub emissive_texture: Option<VrmTextureRef>,
    pub alpha_mode: AlphaMode,
    pub double_sided: bool,
    pub unlit: bool,
    pub mtoon: MToonParams,
}

impl Default for VrmMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            base_color_texture: None,
            normal_texture: None,
            emissive_factor: [0.0, 0.0, 0.0],
            emissive_strength: 1.0,
            emissive_texture: None,
            alpha_mode: AlphaMode::Opaque,
            double_sided: false,
            unlit: false,
            mtoon: MToonParams::default(),
        }
    }
}

/// Texture sampling filter mode.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum VrmFilter {
    Nearest,
    #[default]
    Linear,
}

/// Texture address wrap mode.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum VrmWrap {
    ClampToEdge,
    MirroredRepeat,
    #[default]
    Repeat,
}

/// Texture sampler descriptor extracted from glTF.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VrmSampler {
    pub mag_filter: VrmFilter,
    pub min_filter: VrmFilter,
    pub wrap_s: VrmWrap,
    pub wrap_t: VrmWrap,
}

/// Texture combining an image index and optional sampler index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VrmTexture {
    pub name: String,
    pub image_index: usize,
    pub sampler_index: Option<usize>,
}

/// Raw encoded image bytes (PNG/JPEG/WebP) preserved without coupling to `image`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VrmImage {
    pub name: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

/// Standard VRM 1.0 18 expression presets.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub enum ExpressionPreset {
    Happy,
    Angry,
    Sad,
    Relaxed,
    Surprised,
    Aa,
    Ih,
    Ou,
    Ee,
    Oh,
    Blink,
    BlinkLeft,
    BlinkRight,
    LookUp,
    LookDown,
    LookLeft,
    LookRight,
    #[default]
    Neutral,
}

impl ExpressionPreset {
    /// All 18 VRM 1.0 preset expressions.
    pub const ALL: [Self; 18] = [
        Self::Happy,
        Self::Angry,
        Self::Sad,
        Self::Relaxed,
        Self::Surprised,
        Self::Aa,
        Self::Ih,
        Self::Ou,
        Self::Ee,
        Self::Oh,
        Self::Blink,
        Self::BlinkLeft,
        Self::BlinkRight,
        Self::LookUp,
        Self::LookDown,
        Self::LookLeft,
        Self::LookRight,
        Self::Neutral,
    ];

    /// Parses a VRM 1.0 preset expression name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "happy" => Some(Self::Happy),
            "angry" => Some(Self::Angry),
            "sad" => Some(Self::Sad),
            "relaxed" => Some(Self::Relaxed),
            "surprised" => Some(Self::Surprised),
            "aa" => Some(Self::Aa),
            "ih" => Some(Self::Ih),
            "ou" => Some(Self::Ou),
            "ee" => Some(Self::Ee),
            "oh" => Some(Self::Oh),
            "blink" => Some(Self::Blink),
            "blinkLeft" => Some(Self::BlinkLeft),
            "blinkRight" => Some(Self::BlinkRight),
            "lookUp" => Some(Self::LookUp),
            "lookDown" => Some(Self::LookDown),
            "lookLeft" => Some(Self::LookLeft),
            "lookRight" => Some(Self::LookRight),
            "neutral" => Some(Self::Neutral),
            _ => None,
        }
    }

    /// Parses a VRM 0.x `blendShapeGroups[].presetName` string.
    #[must_use]
    pub fn parse_vrm0(s: &str) -> Option<Self> {
        let lower = s.trim().to_ascii_lowercase().replace(['_', '-'], "");
        match lower.as_str() {
            "joy" | "happy" => Some(Self::Happy),
            "angry" => Some(Self::Angry),
            "sorrow" | "sad" => Some(Self::Sad),
            "fun" | "relaxed" => Some(Self::Relaxed),
            "surprised" => Some(Self::Surprised),
            "a" | "aa" => Some(Self::Aa),
            "i" | "ih" => Some(Self::Ih),
            "u" | "ou" => Some(Self::Ou),
            "e" | "ee" => Some(Self::Ee),
            "o" | "oh" => Some(Self::Oh),
            "blink" => Some(Self::Blink),
            "blinkl" | "blinkleft" => Some(Self::BlinkLeft),
            "blinkr" | "blinkright" => Some(Self::BlinkRight),
            "lookup" => Some(Self::LookUp),
            "lookdown" => Some(Self::LookDown),
            "lookleft" => Some(Self::LookLeft),
            "lookright" => Some(Self::LookRight),
            "neutral" => Some(Self::Neutral),
            _ => None,
        }
    }

    /// Returns the canonical VRM 1.0 preset string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Happy => "happy",
            Self::Angry => "angry",
            Self::Sad => "sad",
            Self::Relaxed => "relaxed",
            Self::Surprised => "surprised",
            Self::Aa => "aa",
            Self::Ih => "ih",
            Self::Ou => "ou",
            Self::Ee => "ee",
            Self::Oh => "oh",
            Self::Blink => "blink",
            Self::BlinkLeft => "blinkLeft",
            Self::BlinkRight => "blinkRight",
            Self::LookUp => "lookUp",
            Self::LookDown => "lookDown",
            Self::LookLeft => "lookLeft",
            Self::LookRight => "lookRight",
            Self::Neutral => "neutral",
        }
    }

    /// Returns `true` for blink presets (`blink`, `blinkLeft`, `blinkRight`).
    #[must_use]
    pub const fn is_blink(self) -> bool {
        matches!(self, Self::Blink | Self::BlinkLeft | Self::BlinkRight)
    }

    /// Returns `true` for gaze presets (`lookUp`, `lookDown`, `lookLeft`, `lookRight`).
    #[must_use]
    pub const fn is_look_at(self) -> bool {
        matches!(
            self,
            Self::LookUp | Self::LookDown | Self::LookLeft | Self::LookRight
        )
    }

    /// Returns `true` for mouth viseme presets (`aa`, `ih`, `ou`, `ee`, `oh`).
    #[must_use]
    pub const fn is_mouth(self) -> bool {
        matches!(self, Self::Aa | Self::Ih | Self::Ou | Self::Ee | Self::Oh)
    }
}

/// VRM 1.0 expression conflict override policy.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExpressionOverrideType {
    #[default]
    None,
    Block,
    Blend,
}

/// Binding from an expression weight to a morph target on a scene node.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MorphTargetBind {
    pub node: usize,
    pub index: usize,
    pub weight: f32,
}

/// Binding from an expression weight to a material color property.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialColorBind {
    pub material: usize,
    pub bind_type: String,
    pub target_value: [f32; 4],
}

/// Normalized VRM 1.0 preset or custom expression definition.
#[derive(Clone, Debug, PartialEq)]
pub struct ExpressionDef {
    pub name: String,
    pub preset: Option<ExpressionPreset>,
    pub is_binary: bool,
    pub override_blink: ExpressionOverrideType,
    pub override_look_at: ExpressionOverrideType,
    pub override_mouth: ExpressionOverrideType,
    pub morph_target_binds: Vec<MorphTargetBind>,
    pub material_color_binds: Vec<MaterialColorBind>,
}

/// VRM `lookAt` driving mechanism.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LookAtType {
    #[default]
    Bone,
    Expression,
}

/// Linear angle-to-output mapping curve from `VRMC_vrm.lookAt`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LookAtRangeMap {
    pub input_max_value: f32,
    pub output_scale: f32,
}

impl Default for LookAtRangeMap {
    fn default() -> Self {
        Self {
            input_max_value: 90.0,
            output_scale: 10.0,
        }
    }
}

/// Normalized `VRMC_vrm.lookAt` configuration.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LookAtConfig {
    pub offset_from_head_bone: Vec3,
    pub look_at_type: LookAtType,
    pub horizontal_inner: LookAtRangeMap,
    pub horizontal_outer: LookAtRangeMap,
    pub vertical_down: LookAtRangeMap,
    pub vertical_up: LookAtRangeMap,
}

impl Default for LookAtConfig {
    fn default() -> Self {
        Self {
            offset_from_head_bone: Vec3::ZERO,
            look_at_type: LookAtType::Bone,
            horizontal_inner: LookAtRangeMap::default(),
            horizontal_outer: LookAtRangeMap::default(),
            vertical_down: LookAtRangeMap::default(),
            vertical_up: LookAtRangeMap::default(),
        }
    }
}

/// Primitive collider geometry attached to a humanoid bone.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ColliderShape {
    Sphere {
        offset: Vec3,
        radius: f32,
    },
    Capsule {
        offset: Vec3,
        tail: Vec3,
        radius: f32,
    },
}

/// Single `VRMC_springBone` collider bound to `node`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SpringCollider {
    pub node: usize,
    pub shape: ColliderShape,
}

/// Named group of collider indices referenced by spring chains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpringColliderGroup {
    pub name: String,
    pub colliders: Vec<usize>,
}

/// Per-joint physical parameters along a `SpringChain`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SpringJoint {
    pub node: usize,
    pub hit_radius: f32,
    pub stiffness: f32,
    pub gravity_power: f32,
    pub gravity_dir: Vec3,
    pub drag_force: f32,
}

/// Sequential spring bone chain with collider group bindings.
#[derive(Clone, Debug, PartialEq)]
pub struct SpringChain {
    pub name: String,
    pub joints: Vec<SpringJoint>,
    pub collider_groups: Vec<usize>,
    pub center: Option<usize>,
    /// Virtual leaf tail offset in joint local space when a 1-joint VRM 0.x chain has no child node.
    pub virtual_tail_offset: Option<Vec3>,
}

/// Complete normalized `VRMC_springBone` setup.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpringBoneConfig {
    pub colliders: Vec<SpringCollider>,
    pub collider_groups: Vec<SpringColliderGroup>,
    pub chains: Vec<SpringChain>,
}

/// Axis selector for `VRMC_node_constraint.roll`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RollAxis {
    X,
    Y,
    Z,
}

impl RollAxis {
    /// Returns the unit vector for this axis.
    #[must_use]
    pub const fn unit(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }
}

/// Aim vector selector for `VRMC_node_constraint.aim`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum AimAxis {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}

impl AimAxis {
    /// Returns the signed unit vector for this aim axis.
    #[must_use]
    pub const fn unit(self) -> Vec3 {
        match self {
            Self::PositiveX => Vec3::X,
            Self::NegativeX => Vec3::NEG_X,
            Self::PositiveY => Vec3::Y,
            Self::NegativeY => Vec3::NEG_Y,
            Self::PositiveZ => Vec3::Z,
            Self::NegativeZ => Vec3::NEG_Z,
        }
    }
}

/// `VRMC_node_constraint` constraint rule variant.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ConstraintKind {
    Roll {
        source: usize,
        roll_axis: RollAxis,
        weight: f32,
    },
    Aim {
        source: usize,
        aim_axis: AimAxis,
        weight: f32,
    },
    Rotation {
        source: usize,
        weight: f32,
    },
}

/// Node constraint binding targeting `node`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct NodeConstraint {
    pub node: usize,
    pub kind: ConstraintKind,
}

/// Complete normalized VRM 1.0 internal model produced by [`crate::parse_vrm_bytes`].
#[derive(Clone, Debug, PartialEq)]
pub struct VrmModelData {
    pub meta: VrmMeta,
    pub nodes: Vec<VrmNode>,
    pub scene_roots: Vec<usize>,
    pub topo_order: Vec<usize>,
    pub meshes: Vec<VrmMesh>,
    pub skins: Vec<VrmSkin>,
    pub materials: Vec<VrmMaterial>,
    pub textures: Vec<VrmTexture>,
    pub samplers: Vec<VrmSampler>,
    pub images: Vec<VrmImage>,
    pub humanoid: HumanoidSkeleton,
    pub expressions: BTreeMap<String, ExpressionDef>,
    pub look_at: LookAtConfig,
    pub spring_bone: SpringBoneConfig,
    pub constraints: Vec<NodeConstraint>,
    pub ravatar_extras: Option<Model3dSpec>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

/// glTF animation keyframe interpolation mode.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum VrmaInterpolation {
    Step,
    #[default]
    Linear,
    CubicSpline,
}

/// Keyframed 3D vector track (e.g. `hips` translation).
#[derive(Clone, Debug, PartialEq)]
pub struct VrmaVec3Track {
    pub times: Vec<f32>,
    /// Values (for `CubicSpline`, 3 entries per keyframe: `[in_tangent, value, out_tangent]`).
    pub values: Vec<Vec3>,
    pub interpolation: VrmaInterpolation,
}

impl VrmaVec3Track {
    /// Evaluates the track at `time` seconds, clamping outside `[times[0], times.last()]`.
    #[must_use]
    pub fn sample(&self, time: f32) -> Vec3 {
        let Some((i0, i1, u)) = find_keyframe(&self.times, time) else {
            return Vec3::ZERO;
        };
        let stride = if self.interpolation == VrmaInterpolation::CubicSpline {
            3
        } else {
            1
        };
        let value_idx = |i: usize| -> Option<Vec3> {
            let off = if stride == 3 { i * 3 + 1 } else { i };
            self.values.get(off).copied()
        };
        let Some(v0) = value_idx(i0) else {
            return Vec3::ZERO;
        };
        if i0 == i1 || self.interpolation == VrmaInterpolation::Step {
            return v0;
        }
        let Some(v1) = value_idx(i1) else {
            return v0;
        };
        if self.interpolation == VrmaInterpolation::CubicSpline {
            let dt = (self.times[i1] - self.times[i0]).max(1e-6);
            let t_out = self.values.get(i0 * 3 + 2).copied().unwrap_or(Vec3::ZERO);
            let t_in = self.values.get(i1 * 3).copied().unwrap_or(Vec3::ZERO);
            cubic_hermite_vec3(v0, t_out, v1, t_in, u, dt)
        } else {
            v0.lerp(v1, u)
        }
    }
}

/// Keyframed quaternion rotation track in normalized humanoid space.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmaQuatTrack {
    pub times: Vec<f32>,
    /// Values (for `CubicSpline`, 3 entries per keyframe: `[in_tangent, value, out_tangent]`).
    pub values: Vec<Quat>,
    pub interpolation: VrmaInterpolation,
}

impl VrmaQuatTrack {
    /// Evaluates the rotation track at `time` seconds, returning a unit quaternion.
    #[must_use]
    pub fn sample(&self, time: f32) -> Quat {
        let Some((i0, i1, u)) = find_keyframe(&self.times, time) else {
            return Quat::IDENTITY;
        };
        let stride = if self.interpolation == VrmaInterpolation::CubicSpline {
            3
        } else {
            1
        };
        let value_idx = |i: usize| -> Option<Quat> {
            let off = if stride == 3 { i * 3 + 1 } else { i };
            self.values.get(off).copied()
        };
        let Some(q0) = value_idx(i0) else {
            return Quat::IDENTITY;
        };
        if i0 == i1 || self.interpolation == VrmaInterpolation::Step {
            return q0.normalize();
        }
        let Some(q1) = value_idx(i1) else {
            return q0.normalize();
        };
        let q1 = if q0.dot(q1) < 0.0 { -q1 } else { q1 };
        q0.slerp(q1, u).normalize()
    }
}

/// Keyframed scalar track used for `.vrma` expression animation channels.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmaScalarTrack {
    pub times: Vec<f32>,
    /// Values (for `CubicSpline`, 3 entries per keyframe: `[in_tangent, value, out_tangent]`).
    pub values: Vec<f32>,
    pub interpolation: VrmaInterpolation,
}

impl VrmaScalarTrack {
    /// Evaluates the scalar weight track at `time` seconds.
    #[must_use]
    pub fn sample(&self, time: f32) -> f32 {
        let Some((i0, i1, u)) = find_keyframe(&self.times, time) else {
            return 0.0;
        };
        let stride = if self.interpolation == VrmaInterpolation::CubicSpline {
            3
        } else {
            1
        };
        let value_idx = |i: usize| -> Option<f32> {
            let off = if stride == 3 { i * 3 + 1 } else { i };
            self.values.get(off).copied()
        };
        let Some(v0) = value_idx(i0) else {
            return 0.0;
        };
        if i0 == i1 || self.interpolation == VrmaInterpolation::Step {
            return v0;
        }
        let Some(v1) = value_idx(i1) else {
            return v0;
        };
        if self.interpolation == VrmaInterpolation::CubicSpline {
            let dt = (self.times[i1] - self.times[i0]).max(1e-6);
            let t_out = self.values.get(i0 * 3 + 2).copied().unwrap_or(0.0);
            let t_in = self.values.get(i1 * 3).copied().unwrap_or(0.0);
            let u2 = u * u;
            let u3 = u2 * u;
            (2.0 * u3 - 3.0 * u2 + 1.0) * v0
                + (u3 - 2.0 * u2 + u) * dt * t_out
                + (-2.0 * u3 + 3.0 * u2) * v1
                + (u3 - u2) * dt * t_in
        } else {
            v0 + (v1 - v0) * u
        }
    }
}

/// Parsed `VRMC_vrm_animation` (`.vrma`) humanoid and expression clip.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VrmaClip {
    pub name: String,
    pub duration: f32,
    pub hips_translation: Option<VrmaVec3Track>,
    pub bone_rotations: BTreeMap<HumanBone, VrmaQuatTrack>,
    pub expressions: BTreeMap<String, VrmaScalarTrack>,
}

fn find_keyframe(times: &[f32], time: f32) -> Option<(usize, usize, f32)> {
    if times.is_empty() {
        return None;
    }
    if times.len() == 1 || time <= times[0] {
        return Some((0, 0, 0.0));
    }
    let last = times.len() - 1;
    if time >= times[last] {
        return Some((last, last, 0.0));
    }
    let idx = times.partition_point(|&t| t <= time);
    let i0 = idx.saturating_sub(1);
    let i1 = idx.min(last);
    let span = times[i1] - times[i0];
    let u = if span > 1e-6 {
        ((time - times[i0]) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some((i0, i1, u))
}

fn cubic_hermite_vec3(v0: Vec3, t_out: Vec3, v1: Vec3, t_in: Vec3, u: f32, dt: f32) -> Vec3 {
    let u2 = u * u;
    let u3 = u2 * u;
    v0 * (2.0 * u3 - 3.0 * u2 + 1.0)
        + t_out * ((u3 - 2.0 * u2 + u) * dt)
        + v1 * (-2.0 * u3 + 3.0 * u2)
        + t_in * ((u3 - u2) * dt)
}
