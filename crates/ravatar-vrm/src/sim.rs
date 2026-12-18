use std::collections::BTreeMap;

use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::camera::Camera3D;
use crate::expression::{
    VrmExpressionId, VrmVisemes, evaluate_expressions, visemes_from_open_form,
};
use crate::lookat::compute_look_at;
use crate::schema::{CameraFraming, Lighting3dSpec, LocalizedText3d, Model3dSpec};
use crate::skeleton::{
    LocalTransform, compute_skin_matrices, compute_world_transforms, evaluate_constraints,
    normalized_to_raw_local_rotation, world_pos_rot,
};
use crate::spring::SpringBoneState;
use crate::types::{HumanBone, VrmModelData, VrmaClip};

#[derive(Clone, Debug)]
struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_f32(&mut self) -> f32 {
        let bits = self.next_u64() >> 40;
        (bits as f32) / ((1u32 << 24) as f32)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }
}

/// The 14 canonical Ravatar rig parameter keys shared with the 2.5D control surface.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum VrmParamKey {
    #[serde(rename = "ax")]
    Ax,
    #[serde(rename = "ay")]
    Ay,
    #[serde(rename = "az")]
    Az,
    #[serde(rename = "bx")]
    Bx,
    #[serde(rename = "bz")]
    Bz,
    #[serde(rename = "eyeL")]
    EyeL,
    #[serde(rename = "eyeR")]
    EyeR,
    #[serde(rename = "ebx")]
    Ebx,
    #[serde(rename = "eby")]
    Eby,
    #[serde(rename = "browY")]
    BrowY,
    #[serde(rename = "browA")]
    BrowA,
    #[serde(rename = "mOpen")]
    MOpen,
    #[serde(rename = "mForm")]
    MForm,
    #[serde(rename = "cheek")]
    Cheek,
}

impl VrmParamKey {
    /// Ordered slice of all 14 parameters.
    pub const ALL: [Self; 14] = [
        Self::Ax,
        Self::Ay,
        Self::Az,
        Self::Bx,
        Self::Bz,
        Self::EyeL,
        Self::EyeR,
        Self::Ebx,
        Self::Eby,
        Self::BrowY,
        Self::BrowA,
        Self::MOpen,
        Self::MForm,
        Self::Cheek,
    ];

    /// Parses a camelCase parameter key.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ax" => Some(Self::Ax),
            "ay" => Some(Self::Ay),
            "az" => Some(Self::Az),
            "bx" => Some(Self::Bx),
            "bz" => Some(Self::Bz),
            "eyeL" => Some(Self::EyeL),
            "eyeR" => Some(Self::EyeR),
            "ebx" => Some(Self::Ebx),
            "eby" => Some(Self::Eby),
            "browY" => Some(Self::BrowY),
            "browA" => Some(Self::BrowA),
            "mOpen" => Some(Self::MOpen),
            "mForm" => Some(Self::MForm),
            "cheek" => Some(Self::Cheek),
            _ => None,
        }
    }

    /// Returns the canonical parameter key string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ax => "ax",
            Self::Ay => "ay",
            Self::Az => "az",
            Self::Bx => "bx",
            Self::Bz => "bz",
            Self::EyeL => "eyeL",
            Self::EyeR => "eyeR",
            Self::Ebx => "ebx",
            Self::Eby => "eby",
            Self::BrowY => "browY",
            Self::BrowA => "browA",
            Self::MOpen => "mOpen",
            Self::MForm => "mForm",
            Self::Cheek => "cheek",
        }
    }

    /// Returns the inclusive `(min, max)` parameter range.
    #[must_use]
    pub const fn range(self) -> (f32, f32) {
        match self {
            Self::Ax
            | Self::Ay
            | Self::Bx
            | Self::Bz
            | Self::Ebx
            | Self::Eby
            | Self::BrowY
            | Self::BrowA
            | Self::MForm => (-1.0, 1.0),
            Self::Az => (-15.0, 15.0),
            Self::EyeL | Self::EyeR => (0.0, 1.2),
            Self::MOpen | Self::Cheek => (0.0, 1.0),
        }
    }

    /// Returns the exponential smoothing rate for this parameter.
    #[must_use]
    pub const fn rate(self) -> f32 {
        match self {
            Self::Ax | Self::Ay => 7.0,
            Self::Az => 6.0,
            Self::Bx | Self::Bz | Self::Cheek => 4.0,
            Self::EyeL | Self::EyeR => 22.0,
            Self::Ebx | Self::Eby => 16.0,
            Self::BrowY | Self::BrowA => 10.0,
            Self::MOpen => 24.0,
            Self::MForm => 8.0,
        }
    }

    /// Returns the neutral resting value.
    #[must_use]
    pub const fn zero_value(self) -> f32 {
        match self {
            Self::EyeL | Self::EyeR => 1.0,
            Self::MForm => 0.15,
            _ => 0.0,
        }
    }
}

/// Complete 14-parameter pose state matching the 2.5D control surface.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VrmRigParams {
    pub ax: f32,
    pub ay: f32,
    pub az: f32,
    pub bx: f32,
    pub bz: f32,
    #[serde(rename = "eyeL")]
    pub eye_l: f32,
    #[serde(rename = "eyeR")]
    pub eye_r: f32,
    pub ebx: f32,
    pub eby: f32,
    #[serde(rename = "browY")]
    pub brow_y: f32,
    #[serde(rename = "browA")]
    pub brow_a: f32,
    #[serde(rename = "mOpen")]
    pub m_open: f32,
    #[serde(rename = "mForm")]
    pub m_form: f32,
    pub cheek: f32,
}

impl Default for VrmRigParams {
    fn default() -> Self {
        Self::zero()
    }
}

impl VrmRigParams {
    /// Returns the neutral resting parameter values.
    #[must_use]
    pub const fn zero() -> Self {
        Self {
            ax: 0.0,
            ay: 0.0,
            az: 0.0,
            bx: 0.0,
            bz: 0.0,
            eye_l: 1.0,
            eye_r: 1.0,
            ebx: 0.0,
            eby: 0.0,
            brow_y: 0.0,
            brow_a: 0.0,
            m_open: 0.0,
            m_form: 0.15,
            cheek: 0.0,
        }
    }

    /// Reads a parameter by key.
    #[must_use]
    pub const fn get(&self, key: VrmParamKey) -> f32 {
        match key {
            VrmParamKey::Ax => self.ax,
            VrmParamKey::Ay => self.ay,
            VrmParamKey::Az => self.az,
            VrmParamKey::Bx => self.bx,
            VrmParamKey::Bz => self.bz,
            VrmParamKey::EyeL => self.eye_l,
            VrmParamKey::EyeR => self.eye_r,
            VrmParamKey::Ebx => self.ebx,
            VrmParamKey::Eby => self.eby,
            VrmParamKey::BrowY => self.brow_y,
            VrmParamKey::BrowA => self.brow_a,
            VrmParamKey::MOpen => self.m_open,
            VrmParamKey::MForm => self.m_form,
            VrmParamKey::Cheek => self.cheek,
        }
    }

    /// Writes a parameter by key.
    pub fn set(&mut self, key: VrmParamKey, val: f32) {
        match key {
            VrmParamKey::Ax => self.ax = val,
            VrmParamKey::Ay => self.ay = val,
            VrmParamKey::Az => self.az = val,
            VrmParamKey::Bx => self.bx = val,
            VrmParamKey::Bz => self.bz = val,
            VrmParamKey::EyeL => self.eye_l = val,
            VrmParamKey::EyeR => self.eye_r = val,
            VrmParamKey::Ebx => self.ebx = val,
            VrmParamKey::Eby => self.eby = val,
            VrmParamKey::BrowY => self.brow_y = val,
            VrmParamKey::BrowA => self.brow_a = val,
            VrmParamKey::MOpen => self.m_open = val,
            VrmParamKey::MForm => self.m_form = val,
            VrmParamKey::Cheek => self.cheek = val,
        }
    }
}

/// Named one-shot/continuous motions for the 3D VRM backend.
///
/// The first five variants mirror the shared 2.5D control surface (head/body
/// params). The remaining variants are **VRM-only** procedural gestures that
/// drive humanoid arm and torso bones.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VrmMotionId {
    Nod,
    Tilt,
    Talk,
    Breeze,
    Hop,
    /// Right-hand greeting wave (arm raise + forearm oscillation).
    Wave,
    /// Forward waist/chest bow.
    Bow,
    /// Two-handed clap in front of the chest.
    Clap,
    /// Shoulder shrug with slight head tip.
    Shrug,
}

impl VrmMotionId {
    /// Shared 2.5D-compatible motions (head/body param curves).
    pub const SHARED: [Self; 5] = [Self::Nod, Self::Tilt, Self::Talk, Self::Breeze, Self::Hop];

    /// Procedural gestures that only make sense on a full VRM skeleton.
    pub const VRM_ONLY: [Self; 4] = [Self::Wave, Self::Bow, Self::Clap, Self::Shrug];

    /// Ordered list of every built-in motion (shared + VRM-only).
    pub const ALL: [Self; 9] = [
        Self::Nod,
        Self::Tilt,
        Self::Talk,
        Self::Breeze,
        Self::Hop,
        Self::Wave,
        Self::Bow,
        Self::Clap,
        Self::Shrug,
    ];

    /// Parses a lowercase motion identifier.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "nod" => Some(Self::Nod),
            "tilt" => Some(Self::Tilt),
            "talk" => Some(Self::Talk),
            "breeze" => Some(Self::Breeze),
            "hop" => Some(Self::Hop),
            "wave" => Some(Self::Wave),
            "bow" => Some(Self::Bow),
            "clap" => Some(Self::Clap),
            "shrug" => Some(Self::Shrug),
            _ => None,
        }
    }

    /// Returns the canonical lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nod => "nod",
            Self::Tilt => "tilt",
            Self::Talk => "talk",
            Self::Breeze => "breeze",
            Self::Hop => "hop",
            Self::Wave => "wave",
            Self::Bow => "bow",
            Self::Clap => "clap",
            Self::Shrug => "shrug",
        }
    }

    /// Returns `true` for arm/torso procedural gestures that are 3D-only.
    #[must_use]
    pub const fn is_vrm_only(self) -> bool {
        matches!(self, Self::Wave | Self::Bow | Self::Clap | Self::Shrug)
    }

    /// Returns the one-shot curve duration in seconds (`None` for continuous `Talk`).
    #[must_use]
    pub const fn duration(self) -> Option<f32> {
        match self {
            Self::Nod => Some(1.5),
            Self::Tilt => Some(2.4),
            Self::Breeze => Some(5.5),
            Self::Hop => Some(1.1),
            Self::Talk => None,
            Self::Wave => Some(2.2),
            Self::Bow => Some(2.0),
            Self::Clap => Some(1.6),
            Self::Shrug => Some(1.5),
        }
    }
}

/// Absolute arm poses + multiplicative spine/head deltas for a VRM-only gesture.
#[derive(Copy, Clone, Debug)]
struct ProceduralGestureBones {
    left_upper: Quat,
    right_upper: Quat,
    left_lower: Quat,
    right_lower: Quat,
    spine_extra: Quat,
    chest_extra: Quat,
    neck_extra: Quat,
    head_extra: Quat,
}

impl ProceduralGestureBones {
    fn idle() -> Self {
        Self {
            left_upper: Quat::from_rotation_z((-70.0_f32).to_radians()),
            right_upper: Quat::from_rotation_z(70.0_f32.to_radians()),
            left_lower: Quat::from_rotation_y((-14.0_f32).to_radians()),
            right_lower: Quat::from_rotation_y(14.0_f32.to_radians()),
            spine_extra: Quat::IDENTITY,
            chest_extra: Quat::IDENTITY,
            neck_extra: Quat::IDENTITY,
            head_extra: Quat::IDENTITY,
        }
    }
}

/// Smooth 0→1→0 envelope used by VRM-only gesture curves.
fn gesture_envelope(u: f32) -> f32 {
    (std::f32::consts::PI * u.clamp(0.0, 1.0))
        .sin()
        .max(0.0)
        .powf(0.85)
}

/// Evaluates absolute arm + torso deltas for a VRM-only procedural gesture at progress `u`.
fn eval_vrm_gesture(id: VrmMotionId, u: f32) -> ProceduralGestureBones {
    let idle = ProceduralGestureBones::idle();
    let e = gesture_envelope(u);
    match id {
        VrmMotionId::Wave => {
            // Raise right arm, bend elbow, oscillate forearm for a greeting wave.
            let osc = (u * std::f32::consts::PI * 6.0).sin();
            let raised_upper = Quat::from_euler(
                EulerRot::YXZ,
                18.0_f32.to_radians(),
                (-8.0_f32).to_radians(),
                18.0_f32.to_radians(),
            );
            let waved_lower = Quat::from_euler(
                EulerRot::YXZ,
                (osc * 28.0).to_radians(),
                0.0,
                (-70.0_f32 + osc * 18.0).to_radians(),
            );
            ProceduralGestureBones {
                left_upper: idle.left_upper,
                right_upper: idle.right_upper.slerp(raised_upper, e),
                left_lower: idle.left_lower,
                right_lower: idle.right_lower.slerp(waved_lower, e),
                spine_extra: Quat::from_euler(EulerRot::YXZ, (-4.0_f32 * e).to_radians(), 0.0, 0.0),
                chest_extra: Quat::IDENTITY,
                neck_extra: Quat::IDENTITY,
                head_extra: Quat::from_euler(
                    EulerRot::YXZ,
                    (6.0_f32 * e).to_radians(),
                    (-4.0_f32 * e).to_radians(),
                    0.0,
                ),
            }
        }
        VrmMotionId::Bow => {
            let pitch = (-38.0_f32 * e).to_radians();
            let chest_pitch = (-22.0_f32 * e).to_radians();
            let head_pitch = (-18.0_f32 * e).to_radians();
            let arms_forward =
                Quat::from_euler(EulerRot::YXZ, 0.0, (-12.0_f32 * e).to_radians(), 0.0);
            ProceduralGestureBones {
                left_upper: (idle.left_upper * arms_forward).normalize(),
                right_upper: (idle.right_upper * arms_forward).normalize(),
                left_lower: idle.left_lower,
                right_lower: idle.right_lower,
                spine_extra: Quat::from_euler(EulerRot::YXZ, 0.0, pitch, 0.0),
                chest_extra: Quat::from_euler(EulerRot::YXZ, 0.0, chest_pitch, 0.0),
                neck_extra: Quat::from_euler(EulerRot::YXZ, 0.0, head_pitch * 0.35, 0.0),
                head_extra: Quat::from_euler(EulerRot::YXZ, 0.0, head_pitch * 0.65, 0.0),
            }
        }
        VrmMotionId::Clap => {
            // Bring both hands to the chest midline and pulse a clap.
            let pulse = ((u * std::f32::consts::PI * 6.0).sin().abs()).powf(0.6);
            let clap_e = e * (0.55 + 0.45 * pulse);
            let left_upper = Quat::from_euler(
                EulerRot::YXZ,
                (-35.0_f32).to_radians(),
                (-25.0_f32).to_radians(),
                (-25.0_f32).to_radians(),
            );
            let right_upper = Quat::from_euler(
                EulerRot::YXZ,
                35.0_f32.to_radians(),
                (-25.0_f32).to_radians(),
                25.0_f32.to_radians(),
            );
            let left_lower = Quat::from_euler(
                EulerRot::YXZ,
                0.0,
                (-55.0_f32 - 20.0 * pulse).to_radians(),
                (-25.0_f32).to_radians(),
            );
            let right_lower = Quat::from_euler(
                EulerRot::YXZ,
                0.0,
                (55.0_f32 + 20.0 * pulse).to_radians(),
                25.0_f32.to_radians(),
            );
            ProceduralGestureBones {
                left_upper: idle.left_upper.slerp(left_upper, clap_e),
                right_upper: idle.right_upper.slerp(right_upper, clap_e),
                left_lower: idle.left_lower.slerp(left_lower, clap_e),
                right_lower: idle.right_lower.slerp(right_lower, clap_e),
                spine_extra: Quat::IDENTITY,
                chest_extra: Quat::from_euler(EulerRot::YXZ, 0.0, (-4.0_f32 * e).to_radians(), 0.0),
                neck_extra: Quat::IDENTITY,
                head_extra: Quat::from_euler(EulerRot::YXZ, 0.0, (6.0_f32 * e).to_radians(), 0.0),
            }
        }
        VrmMotionId::Shrug => {
            let left_upper = Quat::from_euler(
                EulerRot::YXZ,
                (-12.0_f32).to_radians(),
                (-8.0_f32).to_radians(),
                (-42.0_f32).to_radians(),
            );
            let right_upper = Quat::from_euler(
                EulerRot::YXZ,
                12.0_f32.to_radians(),
                (-8.0_f32).to_radians(),
                42.0_f32.to_radians(),
            );
            let left_lower = Quat::from_euler(
                EulerRot::YXZ,
                0.0,
                (-40.0_f32).to_radians(),
                (-20.0_f32).to_radians(),
            );
            let right_lower = Quat::from_euler(
                EulerRot::YXZ,
                0.0,
                40.0_f32.to_radians(),
                20.0_f32.to_radians(),
            );
            ProceduralGestureBones {
                left_upper: idle.left_upper.slerp(left_upper, e),
                right_upper: idle.right_upper.slerp(right_upper, e),
                left_lower: idle.left_lower.slerp(left_lower, e),
                right_lower: idle.right_lower.slerp(right_lower, e),
                spine_extra: Quat::IDENTITY,
                chest_extra: Quat::from_euler(EulerRot::YXZ, 0.0, (5.0_f32 * e).to_radians(), 0.0),
                neck_extra: Quat::IDENTITY,
                head_extra: Quat::from_euler(
                    EulerRot::YXZ,
                    0.0,
                    (8.0_f32 * e).to_radians(),
                    (6.0_f32 * e).to_radians(),
                ),
            }
        }
        // Shared motions never call this helper.
        VrmMotionId::Nod
        | VrmMotionId::Tilt
        | VrmMotionId::Talk
        | VrmMotionId::Breeze
        | VrmMotionId::Hop => idle,
    }
}

/// Procedural tuning multipliers matching `RigSettings`.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VrmSettings {
    pub breath: f32,
    pub physics: f32,
    pub hair: f32,
    pub wind: f32,
}

impl Default for VrmSettings {
    fn default() -> Self {
        Self {
            breath: 1.0,
            physics: 1.0,
            hair: 1.0,
            wind: 0.0,
        }
    }
}

/// Procedural behavior toggle flags matching `AutoFlags`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VrmAutoFlags {
    pub blink: bool,
    pub breath: bool,
    pub physics: bool,
    pub look: bool,
}

impl Default for VrmAutoFlags {
    fn default() -> Self {
        Self {
            blink: true,
            breath: true,
            physics: true,
            look: true,
        }
    }
}

/// Tracking mode matching `RigMode`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VrmMode {
    #[default]
    Follow,
    Idle,
    Manual,
}

/// Cursor input supplied in logical viewport pixels or normalized `[-1, 1]` coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum VrmPointerInput {
    Screen([f32; 2]),
    Normalized([f32; 2]),
}

/// External lip-sync input supporting legacy `{ open, form }` and direct 5-vowel visemes.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VrmLiveTalk {
    pub open: f32,
    pub form: Option<f32>,
    pub visemes: Option<VrmVisemes>,
    pub remaining_secs: f32,
}

/// Active directional and ambient lighting state for 3D MToon shading.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VrmLighting {
    pub key_azimuth_deg: f32,
    pub key_elevation_deg: f32,
    pub key_color: [f32; 3],
    pub key_intensity: f32,
    pub ambient_intensity: f32,
    pub outline_width_scale: f32,
}

impl Default for VrmLighting {
    fn default() -> Self {
        Self::from_spec(&Lighting3dSpec::default())
    }
}

impl VrmLighting {
    /// Initializes lighting from `model3d.yaml` `Lighting3dSpec`.
    #[must_use]
    pub const fn from_spec(spec: &Lighting3dSpec) -> Self {
        Self {
            key_azimuth_deg: spec.key_azimuth_deg,
            key_elevation_deg: spec.key_elevation_deg,
            key_color: spec.key_color,
            key_intensity: spec.key_intensity,
            ambient_intensity: spec.ambient_intensity,
            outline_width_scale: spec.outline_width_scale,
        }
    }

    /// Returns the unit direction vector pointing toward the directional key light.
    #[must_use]
    pub fn key_direction(&self) -> Vec3 {
        let az = self.key_azimuth_deg.to_radians();
        let el = self.key_elevation_deg.clamp(-85.0, 85.0).to_radians();
        let ce = el.cos();
        Vec3::new(ce * az.sin(), el.sin(), ce * az.cos()).normalize_or(Vec3::Z)
    }
}

/// Toggleable 3D part/accessory group exposed to the control panel and API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VrmPartState {
    pub id: String,
    pub role: String,
    pub label: Option<LocalizedText3d>,
    pub nodes: Vec<usize>,
    pub optional: bool,
    pub visible: bool,
}

/// Currently playing `.vrma` animation clip state.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveVrma {
    pub id: String,
    pub elapsed: f32,
    pub looping: bool,
    pub duration: f32,
}

#[derive(Copy, Clone, Debug)]
struct BlinkState {
    next: f32,
    t: f32,
}

#[derive(Copy, Clone, Debug)]
struct TalkState {
    next: f32,
    target: f32,
    form: f32,
}

#[derive(Copy, Clone, Debug)]
struct LookState {
    next: f32,
    x: f32,
    y: f32,
}

#[derive(Copy, Clone, Debug)]
struct ActiveMotion {
    id: VrmMotionId,
    t0: f32,
}

#[derive(Clone, Debug)]
struct RegisteredVrma {
    clip: VrmaClip,
    default_loop: bool,
}

/// Immutable per-frame evaluation output consumed by `ravatar-render` and diagnostics.
#[derive(Clone, Debug, PartialEq)]
pub struct VrmPoseFrame {
    pub node_world_transforms: Vec<Mat4>,
    pub skin_matrices: Vec<Vec<Mat4>>,
    pub mesh_morph_weights: Vec<Vec<f32>>,
    pub expression_weights: BTreeMap<String, f32>,
    pub visemes: VrmVisemes,
    pub cheek_blush: f32,
    pub hidden_nodes: Vec<bool>,
    pub explode_offsets: Vec<Vec3>,
    pub camera_view: Mat4,
    pub camera_proj: Mat4,
    pub light_dir: Vec3,
}

/// Complete frame-accurate VRM 1.0 simulation matching Ravatar's control semantics.
#[derive(Clone, Debug)]
pub struct VrmSimulation {
    pub model: VrmModelData,
    pub spec: Option<Model3dSpec>,
    pub camera: Camera3D,
    pub lighting: VrmLighting,
    pub params: VrmRigParams,
    pub targets: VrmRigParams,
    pub settings: VrmSettings,
    pub auto: VrmAutoFlags,
    pub mode: VrmMode,
    pub expr: VrmExpressionId,
    pub react_expr: Option<(VrmExpressionId, f32)>,
    active_motion: Option<ActiveMotion>,
    pub talking: bool,
    pub live_talk: Option<VrmLiveTalk>,
    pub direct_visemes: Option<VrmVisemes>,
    pub custom_expression_weights: BTreeMap<String, f32>,
    pub custom_expression_pinned: bool,
    pub bone_overrides: BTreeMap<HumanBone, Quat>,
    pub pins: BTreeMap<VrmParamKey, f32>,
    pub manual: BTreeMap<VrmParamKey, f32>,
    pub pointer: Option<VrmPointerInput>,
    pub wire: bool,
    pub explode_target: f32,
    pub explode: f32,
    pub parts: Vec<VrmPartState>,
    part_index_by_id: BTreeMap<String, usize>,
    vrma_clips: BTreeMap<String, RegisteredVrma>,
    pub active_vrma: Option<ActiveVrma>,
    pub t: f32,
    pub blink_f: f32,
    gust: f32,
    breath_v: f32,
    blink: BlinkState,
    talk: TalkState,
    look: LookState,
    rng: SplitMix64,
    spring: SpringBoneState,
    locals: Vec<LocalTransform>,
    frame: VrmPoseFrame,
}

impl VrmSimulation {
    /// Initializes a 3D simulation from normalized `model` and optional `model3d.yaml` `spec`.
    #[must_use]
    pub fn new(model: VrmModelData, spec: Option<Model3dSpec>) -> Self {
        let merged_spec = spec.or_else(|| model.ravatar_extras.clone());
        let camera = Camera3D::from_humanoid(&model, merged_spec.as_ref().map(|s| &s.camera));
        let lighting = merged_spec.as_ref().map_or_else(VrmLighting::default, |s| {
            VrmLighting::from_spec(&s.lighting)
        });

        let parts = build_part_states(&model, merged_spec.as_ref());
        let part_index_by_id: BTreeMap<String, usize> = parts
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.clone(), i))
            .collect();

        let spring = SpringBoneState::from_model(&model);
        let locals: Vec<LocalTransform> =
            model.nodes.iter().map(LocalTransform::from_node).collect();
        let mut world = vec![Mat4::IDENTITY; model.nodes.len()];
        compute_world_transforms(&model.nodes, &model.topo_order, &locals, &mut world);
        let mut skin_matrices = Vec::new();
        compute_skin_matrices(&model.skins, &world, &mut skin_matrices);

        let initial_eval = evaluate_expressions(&model, &BTreeMap::new());
        let node_count = model.nodes.len();
        let hidden_nodes = compute_hidden_nodes(node_count, &parts);

        let frame = VrmPoseFrame {
            node_world_transforms: world,
            skin_matrices,
            mesh_morph_weights: initial_eval.mesh_morph_weights,
            expression_weights: initial_eval.weights,
            visemes: VrmVisemes::default(),
            cheek_blush: 0.0,
            hidden_nodes,
            explode_offsets: vec![Vec3::ZERO; node_count],
            camera_view: camera.view_matrix(),
            camera_proj: camera.projection_matrix(1.0),
            light_dir: lighting.key_direction(),
        };

        let mut sim = Self {
            model,
            spec: merged_spec,
            camera,
            lighting,
            params: VrmRigParams::zero(),
            targets: VrmRigParams::zero(),
            settings: VrmSettings::default(),
            auto: VrmAutoFlags::default(),
            mode: VrmMode::Follow,
            expr: VrmExpressionId::Normal,
            react_expr: None,
            active_motion: None,
            talking: false,
            live_talk: None,
            direct_visemes: None,
            custom_expression_weights: BTreeMap::new(),
            custom_expression_pinned: false,
            bone_overrides: BTreeMap::new(),
            pins: BTreeMap::new(),
            manual: BTreeMap::new(),
            pointer: None,
            wire: false,
            explode_target: 0.0,
            explode: 0.0,
            parts,
            part_index_by_id,
            vrma_clips: BTreeMap::new(),
            active_vrma: None,
            t: 0.0,
            blink_f: 1.0,
            gust: 0.0,
            breath_v: 0.0,
            blink: BlinkState { next: 2.0, t: -1.0 },
            talk: TalkState {
                next: 0.0,
                target: 0.0,
                form: 0.0,
            },
            look: LookState {
                next: 0.0,
                x: 0.0,
                y: 0.0,
            },
            rng: SplitMix64::new(0x5241_5633_4453_494D),
            spring,
            locals,
            frame,
        };
        sim.update(0.0, [520.0, 680.0]);
        sim
    }

    /// Sets the active 8-way Ravatar expression preset.
    pub fn set_expression(&mut self, expr: VrmExpressionId) {
        self.expr = expr;
    }

    /// Triggers a built-in motion (`nod`/`tilt`/`talk`/`breeze`/`hop`, or VRM-only
    /// `wave`/`bow`/`clap`/`shrug`).
    pub fn trigger_motion(&mut self, motion: VrmMotionId) {
        if motion == VrmMotionId::Talk {
            self.talking = !self.talking;
            return;
        }
        // Arm/torso gestures conflict with packaged `.vrma` arm tracks.
        if motion.is_vrm_only() {
            self.active_vrma = None;
        }
        self.active_motion = Some(ActiveMotion {
            id: motion,
            t0: self.t,
        });
    }

    /// Returns the currently playing built-in motion, if any.
    #[must_use]
    pub fn active_motion(&self) -> Option<VrmMotionId> {
        self.active_motion.map(|m| m.id)
    }

    /// Enables or disables procedural talk oscillation.
    pub fn set_talking(&mut self, talking: bool) {
        self.talking = talking;
    }

    /// Applies an external TTS lip-sync frame with automatic TTL decay.
    pub fn set_live_talk(
        &mut self,
        open: f32,
        form: Option<f32>,
        visemes: Option<VrmVisemes>,
        ttl_ms: u64,
    ) {
        let ttl_secs = ((ttl_ms as f32) / 1000.0).clamp(0.02, 5.0);
        self.live_talk = Some(VrmLiveTalk {
            open: if open.is_finite() {
                open.clamp(0.0, 1.0)
            } else {
                0.0
            },
            form: form.filter(|v| v.is_finite()).map(|v| v.clamp(-1.0, 1.0)),
            visemes: visemes.map(VrmVisemes::clamped),
            remaining_secs: ttl_secs,
        });
    }

    /// Directly sets persistent 5-vowel viseme weights (`None` clears the direct override).
    pub fn set_visemes(&mut self, visemes: Option<VrmVisemes>) {
        self.direct_visemes = visemes.map(VrmVisemes::clamped);
    }

    /// Pins a canonical parameter to a fixed value across updates.
    pub fn set_param_pin(&mut self, key: VrmParamKey, value: f32) {
        let (lo, hi) = key.range();
        let clean = if value.is_finite() {
            value.clamp(lo, hi)
        } else {
            key.zero_value()
        };
        self.pins.insert(key, clean);
    }

    /// Removes a parameter pin.
    pub fn clear_param_pin(&mut self, key: VrmParamKey) {
        self.pins.remove(&key);
    }

    /// Sets or clears pointer cursor input for 3D eye/head LookAt tracking.
    pub fn set_pointer(&mut self, pointer: Option<VrmPointerInput>) {
        self.pointer = pointer;
    }

    /// Triggers a `hop` bounce plus a short 1.3-second click reaction expression.
    pub fn trigger_click_reaction(&mut self) {
        const REACTIONS: [VrmExpressionId; 3] = [
            VrmExpressionId::Smile,
            VrmExpressionId::Wink,
            VrmExpressionId::Surprised,
        ];
        let pick = REACTIONS[self.rng.next_usize(REACTIONS.len())];
        self.react_expr = Some((pick, self.t + 1.3));
        self.trigger_motion(VrmMotionId::Hop);
    }

    /// Shows or hides a toggleable 3D part group by `id`. Returns `false` if unknown.
    pub fn set_part_visible(&mut self, part_id: &str, visible: bool) -> bool {
        let Some(&idx) = self.part_index_by_id.get(part_id) else {
            return false;
        };
        self.parts[idx].visible = visible;
        self.frame.hidden_nodes = compute_hidden_nodes(self.model.nodes.len(), &self.parts);
        true
    }

    /// Sets direct VRM expression weights (preset or custom names).
    pub fn set_custom_expressions(&mut self, weights: BTreeMap<String, f32>, pin: bool) {
        self.custom_expression_weights.clear();
        for (k, v) in weights {
            if v.is_finite() && v > 0.0 {
                self.custom_expression_weights.insert(k, v.clamp(0.0, 1.0));
            }
        }
        self.custom_expression_pinned = pin;
    }

    /// Clears direct custom expression overrides.
    pub fn clear_custom_expressions(&mut self) {
        self.custom_expression_weights.clear();
        self.custom_expression_pinned = false;
    }

    /// Overrides a humanoid bone's normalized local rotation.
    pub fn set_bone_override(&mut self, bone: HumanBone, rot: Quat) {
        if rot.is_finite() && rot.length_squared() > 1e-8 {
            self.bone_overrides.insert(bone, rot.normalize());
        }
    }

    /// Clears all explicit humanoid bone rotation overrides.
    pub fn clear_bone_overrides(&mut self) {
        self.bone_overrides.clear();
    }

    /// Registers a parsed `.vrma` motion clip under `id`.
    pub fn register_vrma(&mut self, id: impl Into<String>, clip: VrmaClip, default_loop: bool) {
        self.vrma_clips
            .insert(id.into(), RegisteredVrma { clip, default_loop });
    }

    /// Starts playing a registered `.vrma` clip by `id`. Returns `false` if not found.
    pub fn play_vrma(&mut self, id: &str, looping: Option<bool>) -> bool {
        let Some(entry) = self.vrma_clips.get(id) else {
            return false;
        };
        // Packaged clips own the skeleton; cancel conflicting procedural gestures.
        if self.active_motion.is_some_and(|m| m.id.is_vrm_only()) {
            self.active_motion = None;
        }
        self.active_vrma = Some(ActiveVrma {
            id: id.to_owned(),
            elapsed: 0.0,
            looping: looping.unwrap_or(entry.default_loop),
            duration: entry.clip.duration.max(0.0),
        });
        true
    }

    /// Stops any active `.vrma` clip playback.
    pub fn stop_vrma(&mut self) {
        self.active_vrma = None;
    }

    /// Updates camera framing preset (`face` / `bust` / `waist` / `full`).
    pub fn set_camera_framing(&mut self, framing: CameraFraming) {
        self.camera.set_framing(&self.model, framing);
    }

    /// Resets simulation parameters, expressions, camera, and overrides to defaults.
    pub fn reset_all(&mut self) {
        self.mode = VrmMode::Follow;
        self.expr = VrmExpressionId::Normal;
        self.react_expr = None;
        self.active_motion = None;
        self.talking = false;
        self.live_talk = None;
        self.direct_visemes = None;
        self.custom_expression_weights.clear();
        self.custom_expression_pinned = false;
        self.bone_overrides.clear();
        self.pins.clear();
        self.manual.clear();
        self.params = VrmRigParams::zero();
        self.targets = VrmRigParams::zero();
        self.explode_target = 0.0;
        self.explode = 0.0;
        self.camera
            .reset(&self.model, self.spec.as_ref().map(|s| &s.camera));
    }

    /// Returns the most recently evaluated [`VrmPoseFrame`].
    #[must_use]
    pub fn frame(&self) -> &VrmPoseFrame {
        &self.frame
    }

    /// Steps the simulation forward deterministically in `1/60s` increments for `seconds`.
    pub fn settle(&mut self, seconds: f32, viewport: [f32; 2]) -> &VrmPoseFrame {
        let steps = ((seconds.max(0.0) * 60.0).round() as usize).max(1);
        let dt = 1.0 / 60.0;
        for _ in 0..steps {
            self.update(dt, viewport);
        }
        &self.frame
    }

    /// Advances procedural animations, FK, LookAt, node constraints, 4-substep Verlet SpringBone,
    /// skin matrices, and morph target weights by `dt_raw` seconds.
    pub fn update(&mut self, dt_raw: f32, viewport: [f32; 2]) -> &VrmPoseFrame {
        let dt = if dt_raw.is_finite() {
            dt_raw.clamp(0.0, 0.05)
        } else {
            0.0
        };
        self.t += dt;
        let t = self.t;

        let vw = if viewport[0].is_finite() {
            viewport[0].max(1.0)
        } else {
            520.0
        };
        let vh = if viewport[1].is_finite() {
            viewport[1].max(1.0)
        } else {
            680.0
        };
        let aspect = vw / vh;

        let active_expr = match self.react_expr {
            Some((react, until)) if t < until => react,
            _ => {
                self.react_expr = None;
                self.expr
            }
        };
        let recipe = self.recipe_for(active_expr);

        let mut base_targets = VrmRigParams::zero();
        base_targets.ax = (recipe.head_delta_deg[0] / 22.0).clamp(-1.0, 1.0);
        base_targets.ay = (recipe.head_delta_deg[1] / 18.0).clamp(-1.0, 1.0);
        base_targets.az = recipe.head_delta_deg[2].clamp(-15.0, 15.0);
        if let Some(blush) = recipe.cheek_blush {
            base_targets.cheek = blush.clamp(0.0, 1.0);
        }
        if let Some(&blink_w) = recipe.weights.get("blink") {
            let open = (1.0 - blink_w).clamp(0.0, 1.0);
            base_targets.eye_l = open;
            base_targets.eye_r = open;
        }
        if let Some(&blink_l) = recipe.weights.get("blinkLeft") {
            base_targets.eye_l = (1.0 - blink_l).clamp(0.0, 1.0);
        }
        if let Some(&blink_r) = recipe.weights.get("blinkRight") {
            base_targets.eye_r = (1.0 - blink_r).clamp(0.0, 1.0);
        }
        self.targets = base_targets;

        let mut cursor_ndc: Option<[f32; 2]> = None;
        match (self.mode, self.pointer) {
            (VrmMode::Follow, Some(ptr)) => {
                let (nx, ny) = match ptr {
                    VrmPointerInput::Screen([px, py]) => {
                        let nx = if px.is_finite() {
                            ((px / vw) * 2.0 - 1.0).clamp(-1.0, 1.0)
                        } else {
                            0.0
                        };
                        let ny = if py.is_finite() {
                            (1.0 - (py / vh) * 2.0).clamp(-1.0, 1.0)
                        } else {
                            0.0
                        };
                        (nx, ny)
                    }
                    VrmPointerInput::Normalized([nx, ny]) => (
                        if nx.is_finite() {
                            nx.clamp(-1.0, 1.0)
                        } else {
                            0.0
                        },
                        if ny.is_finite() {
                            ny.clamp(-1.0, 1.0)
                        } else {
                            0.0
                        },
                    ),
                };
                cursor_ndc = Some([nx, ny]);
                self.targets.ax = (nx * 0.9 + base_targets.ax).clamp(-1.0, 1.0);
                self.targets.ay = (ny + base_targets.ay).clamp(-1.0, 1.0);
                self.targets.ebx = (nx * 1.2).clamp(-1.0, 1.0);
                self.targets.eby = (ny * 1.2).clamp(-1.0, 1.0);
                self.targets.az = (base_targets.az - nx * 3.0).clamp(-15.0, 15.0);
                self.targets.bx = nx * 0.4;
                self.targets.bz = nx * 0.22;
            }
            (VrmMode::Idle, _) | (VrmMode::Follow, None) => {
                let amp = if self.mode == VrmMode::Follow {
                    0.35
                } else {
                    1.0
                };
                self.targets.ax = (amp * (0.35 * (t * 0.37).sin() + 0.12 * (t * 0.91 + 1.0).sin())
                    + base_targets.ax)
                    .clamp(-1.0, 1.0);
                self.targets.ay =
                    (amp * 0.18 * (t * 0.29 + 2.0).sin() + base_targets.ay).clamp(-1.0, 1.0);
                self.targets.az =
                    (amp * 4.0 * (t * 0.23).sin() + base_targets.az).clamp(-15.0, 15.0);
                self.targets.bx = self.targets.ax * 0.45;
                self.targets.bz = amp * 0.3 * (t * 0.19 + 1.0).sin();

                if t > self.look.next {
                    self.look.next = t + 1.2 + self.rng.next_f32() * 2.2;
                    self.look.x = (self.rng.next_f32() * 2.0 - 1.0) * 0.7;
                    self.look.y = (self.rng.next_f32() * 2.0 - 1.0) * 0.45;
                }
                self.targets.ebx = self.look.x * amp + self.targets.ax * 0.4;
                self.targets.eby = self.look.y * amp + self.targets.ay * 0.4;
            }
            (VrmMode::Manual, _) => {}
        }

        let mut active_visemes_override: Option<VrmVisemes> = None;
        if let Some(lt) = &mut self.live_talk {
            if lt.remaining_secs > 0.0 {
                if self.mode != VrmMode::Manual {
                    if let Some(v) = lt.visemes {
                        active_visemes_override = Some(v);
                    } else {
                        self.targets.m_open = self.targets.m_open.max(lt.open);
                        if let Some(form) = lt.form {
                            self.targets.m_form = form;
                        }
                    }
                }
                lt.remaining_secs -= dt;
            }
            if lt.remaining_secs <= 0.0 {
                self.live_talk = None;
            }
        } else if self.talking && self.mode != VrmMode::Manual {
            if t > self.talk.next {
                let pause = self.rng.next_f32() < 0.12;
                self.talk.next = t + if pause {
                    0.28 + self.rng.next_f32() * 0.3
                } else {
                    0.08 + self.rng.next_f32() * 0.09
                };
                self.talk.target = if pause {
                    0.0
                } else {
                    0.2 + self.rng.next_f32() * 0.75
                };
                self.talk.form = self.rng.next_f32() * 0.8 - 0.2;
            }
            self.targets.m_open = self.targets.m_open.max(self.talk.target);
            self.targets.m_form = (self.targets.m_form + self.talk.form * 0.5).clamp(-1.0, 1.0);
            self.targets.ay = (self.targets.ay + 0.07 * (t * 5.3).sin()).clamp(-1.0, 1.0);
        }

        self.gust = 0.0;
        let mut hop_y = 0.0_f32;
        let mut gesture_bones: Option<ProceduralGestureBones> = None;
        if let Some(active) = self.active_motion {
            if let Some(dur) = active.id.duration() {
                let u = ((t - active.t0) / dur).clamp(0.0, 1.0);
                if u >= 1.0 {
                    self.active_motion = None;
                } else {
                    match active.id {
                        VrmMotionId::Nod => {
                            let e =
                                (u * std::f32::consts::PI * 4.0).sin().max(0.0) * (1.0 - u * 0.45);
                            self.targets.ay = (self.targets.ay - 0.6 * e).clamp(-1.0, 1.0);
                            self.targets.eby = (self.targets.eby - 0.25 * e).clamp(-1.0, 1.0);
                        }
                        VrmMotionId::Tilt => {
                            let e = (std::f32::consts::PI * u).sin().powf(0.7);
                            self.targets.az = (self.targets.az + 13.0 * e).clamp(-15.0, 15.0);
                            self.targets.ax = (self.targets.ax + 0.12 * e).clamp(-1.0, 1.0);
                            self.targets.ebx = (self.targets.ebx + 0.3 * e).clamp(-1.0, 1.0);
                        }
                        VrmMotionId::Breeze => {
                            let e = (std::f32::consts::PI * u).sin().powf(0.8);
                            self.gust = 1.25 * e;
                            self.targets.az = (self.targets.az + 2.5 * e).clamp(-15.0, 15.0);
                            self.targets.eye_l = (self.targets.eye_l - 0.12 * e).clamp(0.0, 1.2);
                            self.targets.eye_r = (self.targets.eye_r - 0.12 * e).clamp(0.0, 1.2);
                        }
                        VrmMotionId::Hop => {
                            let e = (std::f32::consts::PI * u).sin();
                            hop_y = 0.06 * e;
                            self.targets.cheek = (self.targets.cheek + 0.3 * e).clamp(0.0, 1.0);
                        }
                        VrmMotionId::Talk => {}
                        VrmMotionId::Wave
                        | VrmMotionId::Bow
                        | VrmMotionId::Clap
                        | VrmMotionId::Shrug => {
                            gesture_bones = Some(eval_vrm_gesture(active.id, u));
                            if active.id == VrmMotionId::Clap {
                                let e = gesture_envelope(u);
                                self.targets.cheek =
                                    (self.targets.cheek + 0.25 * e).clamp(0.0, 1.0);
                                self.targets.m_form =
                                    (self.targets.m_form + 0.2 * e).clamp(-1.0, 1.0);
                            } else if active.id == VrmMotionId::Wave {
                                let e = gesture_envelope(u);
                                self.targets.m_form =
                                    (self.targets.m_form + 0.25 * e).clamp(-1.0, 1.0);
                            }
                        }
                    }
                }
            } else {
                self.active_motion = None;
            }
        }

        if self.mode == VrmMode::Manual {
            for (&k, &v) in &self.manual {
                self.targets.set(k, v);
            }
        }
        for (&k, &v) in &self.pins {
            self.targets.set(k, v);
        }

        // Procedural blink
        if self.auto.blink
            && self.mode != VrmMode::Manual
            && !self.pins.contains_key(&VrmParamKey::EyeL)
            && !self.pins.contains_key(&VrmParamKey::EyeR)
        {
            if self.blink.t < 0.0 && t > self.blink.next {
                self.blink.t = 0.0;
            }
            if self.blink.t >= 0.0 {
                self.blink.t += dt;
                let d = 0.16;
                self.blink_f = if self.blink.t < d * 0.5 {
                    1.0 - self.blink.t / (d * 0.5)
                } else if self.blink.t < d {
                    (self.blink.t - d * 0.5) / (d * 0.5)
                } else {
                    1.0
                };
                if self.blink.t >= d {
                    self.blink.t = -1.0;
                    self.blink.next = t + if self.rng.next_f32() < 0.15 {
                        0.25
                    } else {
                        2.2 + self.rng.next_f32() * 3.2
                    };
                }
            }
        } else {
            self.blink_f = 1.0;
        }

        // Exponential parameter smoothing
        for k in VrmParamKey::ALL {
            let cur = self.params.get(k);
            let tgt = self.targets.get(k);
            let alpha = 1.0 - (-dt * k.rate()).exp();
            self.params.set(k, cur + (tgt - cur) * alpha);
        }

        // Smooth explode interpolation
        let explode_alpha = 1.0 - (-dt * 10.0).exp();
        self.explode += (self.explode_target - self.explode) * explode_alpha;

        // Breathing cycle (3.6s period)
        self.breath_v = if self.auto.breath {
            0.5 + 0.5 * ((t * std::f32::consts::TAU) / 3.6).sin()
        } else {
            0.0
        };
        let breath_amt = self.breath_v * self.settings.breath.clamp(0.0, 2.0);

        // Reset local transforms to rest pose
        for (dst, src) in self.locals.iter_mut().zip(self.model.nodes.iter()) {
            *dst = LocalTransform::from_node(src);
        }

        // Build normalized humanoid bone rotations in canonical +X left, +Y up, +Z forward space
        let mut norm_rotations: BTreeMap<HumanBone, Quat> = BTreeMap::new();

        // Relaxed Idle baseline: natural lowered arms + gentle elbow bend + breathing chest
        let breath_deg = (breath_amt - 0.5) * 1.6;
        let weight_shift_deg = if self.auto.breath {
            (t * 0.65).sin() * 0.8 * self.settings.breath.clamp(0.0, 2.0)
        } else {
            0.0
        };
        let arm_breath_deg = (breath_amt - 0.5) * 1.8;

        if let Some(g) = gesture_bones {
            norm_rotations.insert(HumanBone::LeftUpperArm, g.left_upper);
            norm_rotations.insert(HumanBone::RightUpperArm, g.right_upper);
            norm_rotations.insert(HumanBone::LeftLowerArm, g.left_lower);
            norm_rotations.insert(HumanBone::RightLowerArm, g.right_lower);
        } else {
            norm_rotations.insert(
                HumanBone::LeftUpperArm,
                Quat::from_rotation_z((-70.0 - arm_breath_deg).to_radians()),
            );
            norm_rotations.insert(
                HumanBone::RightUpperArm,
                Quat::from_rotation_z((70.0 + arm_breath_deg).to_radians()),
            );
            norm_rotations.insert(
                HumanBone::LeftLowerArm,
                Quat::from_rotation_y((-14.0_f32).to_radians()),
            );
            norm_rotations.insert(
                HumanBone::RightLowerArm,
                Quat::from_rotation_y(14.0_f32.to_radians()),
            );
        }

        // Body & Spine from bx/bz + breathing
        let body_yaw = (self.params.bx * 10.0 + weight_shift_deg).to_radians();
        let body_roll = -(self.params.bz * 6.0).to_radians();
        let spine_pitch = (-breath_deg * 0.6).to_radians();
        let mut spine_rot =
            Quat::from_euler(EulerRot::YXZ, body_yaw * 0.5, spine_pitch, body_roll * 0.5);
        if let Some(g) = gesture_bones {
            spine_rot = (spine_rot * g.spine_extra).normalize();
        }
        norm_rotations.insert(HumanBone::Spine, spine_rot);
        let chest_bone = if self
            .model
            .humanoid
            .bone_node(HumanBone::UpperChest)
            .is_some()
        {
            HumanBone::UpperChest
        } else {
            HumanBone::Chest
        };
        if self.model.humanoid.bone_node(chest_bone).is_some() {
            let mut chest_rot = Quat::from_euler(
                EulerRot::YXZ,
                body_yaw * 0.5,
                (-breath_deg).to_radians(),
                body_roll * 0.5,
            );
            if let Some(g) = gesture_bones {
                chest_rot = (chest_rot * g.chest_extra).normalize();
            }
            norm_rotations.insert(chest_bone, chest_rot);
        }

        // Head & Neck from ax/ay/az
        let head_yaw = (self.params.ax * 12.0).to_radians();
        let head_pitch = -(self.params.ay * 10.0).to_radians();
        let head_roll = -self.params.az.to_radians();
        if self.model.humanoid.bone_node(HumanBone::Neck).is_some() {
            let mut neck_rot = Quat::from_euler(
                EulerRot::YXZ,
                head_yaw * 0.35,
                head_pitch * 0.35,
                head_roll * 0.35,
            );
            let mut head_rot = Quat::from_euler(
                EulerRot::YXZ,
                head_yaw * 0.65,
                head_pitch * 0.65,
                head_roll * 0.65,
            );
            if let Some(g) = gesture_bones {
                neck_rot = (neck_rot * g.neck_extra).normalize();
                head_rot = (head_rot * g.head_extra).normalize();
            }
            norm_rotations.insert(HumanBone::Neck, neck_rot);
            norm_rotations.insert(HumanBone::Head, head_rot);
        } else {
            let mut head_rot = Quat::from_euler(EulerRot::YXZ, head_yaw, head_pitch, head_roll);
            if let Some(g) = gesture_bones {
                head_rot = (head_rot * g.head_extra).normalize();
            }
            norm_rotations.insert(HumanBone::Head, head_rot);
        }

        // Sample active VRMA clip if playing
        let mut vrma_expressions: BTreeMap<String, f32> = BTreeMap::new();
        let mut hips_delta_world = Vec3::new(0.0, hop_y, 0.0);
        if let Some(active) = &mut self.active_vrma {
            if let Some(entry) = self.vrma_clips.get(&active.id) {
                active.elapsed += dt;
                if active.looping && active.duration > 1e-4 {
                    active.elapsed %= active.duration;
                }
                let sample_t = if active.duration > 1e-4 {
                    active.elapsed.clamp(0.0, active.duration)
                } else {
                    0.0
                };
                for (&bone, track) in &entry.clip.bone_rotations {
                    let clip_rot = track.sample(sample_t);
                    let combined = norm_rotations
                        .get(&bone)
                        .copied()
                        .map_or(clip_rot, |cur| (cur * clip_rot).normalize());
                    norm_rotations.insert(bone, combined);
                }
                if let Some(hips_track) = &entry.clip.hips_translation {
                    hips_delta_world += hips_track.sample(sample_t);
                }
                for (expr_name, track) in &entry.clip.expressions {
                    vrma_expressions
                        .insert(expr_name.clone(), track.sample(sample_t).clamp(0.0, 1.0));
                }

                if !active.looping && active.elapsed >= active.duration {
                    self.active_vrma = None;
                }
            } else {
                self.active_vrma = None;
            }
        }

        // Explicit bone overrides take precedence
        for (&bone, &rot) in &self.bone_overrides {
            norm_rotations.insert(bone, rot);
        }

        // Apply hips world translation delta (in hips' parent frame so VRM 0.x Ry(PI) is handled)
        if hips_delta_world.length_squared() > 1e-10
            && let Some(hips_idx) = self.model.humanoid.bone_node(HumanBone::Hips)
        {
            let parent_rest_rot = self.model.nodes[hips_idx]
                .parent
                .and_then(|p| self.model.humanoid.rest_world_rotations.get(p).copied())
                .unwrap_or(Quat::IDENTITY);
            self.locals[hips_idx].translation += parent_rest_rot.conjugate() * hips_delta_world;
        }

        // Convert normalized humanoid rotations to raw local rotations and update FK before LookAt
        for (&bone, &norm_rot) in &norm_rotations {
            if let Some(node_idx) = self.model.humanoid.bone_node(bone) {
                self.locals[node_idx].rotation =
                    normalized_to_raw_local_rotation(&self.model, node_idx, norm_rot);
            }
        }

        compute_world_transforms(
            &self.model.nodes,
            &self.model.topo_order,
            &self.locals,
            &mut self.frame.node_world_transforms,
        );

        // 3D LookAt evaluation
        let head_idx = self.model.humanoid.bone_node(HumanBone::Head).unwrap_or(0);
        let (head_pos, head_rot) = world_pos_rot(self.frame.node_world_transforms[head_idx]);
        let head_rest_rot = self
            .model
            .humanoid
            .rest_world_rotations
            .get(head_idx)
            .copied()
            .unwrap_or(Quat::IDENTITY);

        let look_target_world = if !self.auto.look {
            head_pos + Vec3::new(0.0, 0.0, 1.5)
        } else if let Some(ndc) = cursor_ndc {
            let gaze_plane_dist = (self.camera.distance * 0.45).max(0.45);
            self.camera
                .unproject_look_target(ndc, aspect, gaze_plane_dist, head_pos)
        } else {
            // Convert ebx/eby gaze parameters into a virtual target 1.5m ahead of the head
            let gaze_x = self.params.ebx * 0.85;
            let gaze_y = self.params.eby * 0.65;
            head_pos + Vec3::new(gaze_x, gaze_y, 1.5)
        };

        let has_eye_bones = self.model.humanoid.bone_node(HumanBone::LeftEye).is_some()
            || self.model.humanoid.bone_node(HumanBone::RightEye).is_some();
        let look_out = compute_look_at(
            &self.model.look_at,
            has_eye_bones,
            head_pos,
            head_rot,
            head_rest_rot,
            look_target_world,
        );

        if let Some(l_rot) = look_out.left_eye_norm_rot
            && !self.bone_overrides.contains_key(&HumanBone::LeftEye)
            && let Some(idx) = self.model.humanoid.bone_node(HumanBone::LeftEye)
        {
            self.locals[idx].rotation = normalized_to_raw_local_rotation(&self.model, idx, l_rot);
        }
        if let Some(r_rot) = look_out.right_eye_norm_rot
            && !self.bone_overrides.contains_key(&HumanBone::RightEye)
            && let Some(idx) = self.model.humanoid.bone_node(HumanBone::RightEye)
        {
            self.locals[idx].rotation = normalized_to_raw_local_rotation(&self.model, idx, r_rot);
        }

        compute_world_transforms(
            &self.model.nodes,
            &self.model.topo_order,
            &self.locals,
            &mut self.frame.node_world_transforms,
        );

        // Apply VRMC_node_constraint before secondary spring simulation
        evaluate_constraints(
            &self.model,
            &self.model.constraints,
            &mut self.locals,
            &mut self.frame.node_world_transforms,
        );

        // 4-substep Verlet SpringBone simulation
        let effective_wind = if self.auto.physics {
            let base_w = (self.settings.wind + self.gust).clamp(0.0, 3.0);
            let dir_x = (t * 2.1).sin() * 0.4 + 0.8;
            Vec3::new(dir_x, 0.1 * (t * 3.3).cos(), 0.25) * base_w
        } else {
            Vec3::ZERO
        };

        self.spring.step(
            &self.model,
            dt,
            effective_wind,
            self.settings.physics,
            self.settings.hair,
            self.auto.physics,
            &mut self.locals,
            &mut self.frame.node_world_transforms,
        );

        compute_skin_matrices(
            &self.model.skins,
            &self.frame.node_world_transforms,
            &mut self.frame.skin_matrices,
        );

        // Expressions, Visemes & Morph Weights
        let visemes = if let Some(direct) = self.direct_visemes {
            direct
        } else if let Some(override_v) = active_visemes_override {
            override_v
        } else {
            visemes_from_open_form(self.params.m_open, self.params.m_form)
        };

        let mut desired_weights = BTreeMap::new();
        for (name, &w) in &recipe.weights {
            desired_weights.insert(name.clone(), w);
        }

        // Apply eye blink/open from params * procedural blink_f
        let eff_eye_l = (self.params.eye_l * self.blink_f).clamp(0.0, 1.0);
        let eff_eye_r = (self.params.eye_r * self.blink_f).clamp(0.0, 1.0);
        let blink_l_w = (1.0 - eff_eye_l).clamp(0.0, 1.0);
        let blink_r_w = (1.0 - eff_eye_r).clamp(0.0, 1.0);
        if (blink_l_w - blink_r_w).abs() < 0.05 && self.model.expressions.contains_key("blink") {
            let b = blink_l_w.max(blink_r_w);
            let cur = desired_weights.get("blink").copied().unwrap_or(0.0);
            desired_weights.insert("blink".to_owned(), cur.max(b));
        } else {
            if blink_l_w > 0.0 {
                let cur = desired_weights.get("blinkLeft").copied().unwrap_or(0.0);
                desired_weights.insert("blinkLeft".to_owned(), cur.max(blink_l_w));
            }
            if blink_r_w > 0.0 {
                let cur = desired_weights.get("blinkRight").copied().unwrap_or(0.0);
                desired_weights.insert("blinkRight".to_owned(), cur.max(blink_r_w));
            }
        }

        // Wide eyes (> 1.0) slightly reinforce `surprised`
        let wide_eye = ((self.params.eye_l.max(self.params.eye_r) - 1.0) / 0.2).clamp(0.0, 1.0);
        if wide_eye > 0.01 {
            let cur = desired_weights.get("surprised").copied().unwrap_or(0.0);
            desired_weights.insert("surprised".to_owned(), cur.max(wide_eye * 0.6));
        }

        // Visemes -> aa / ih / ou / ee / oh
        desired_weights.insert("aa".to_owned(), visemes.aa);
        desired_weights.insert("ih".to_owned(), visemes.ih);
        desired_weights.insert("ou".to_owned(), visemes.ou);
        desired_weights.insert("ee".to_owned(), visemes.ee);
        desired_weights.insert("oh".to_owned(), visemes.oh);

        // Expression-based LookAt weights
        for (preset, w) in look_out.expr_weights {
            if w > 0.0 {
                desired_weights.insert(preset.as_str().to_owned(), w);
            }
        }

        // VRMA clip expression tracks
        for (name, w) in vrma_expressions {
            let cur = desired_weights.get(&name).copied().unwrap_or(0.0);
            desired_weights.insert(name, cur.max(w));
        }

        // Direct custom VRM expression overrides
        if self.custom_expression_pinned || !self.custom_expression_weights.is_empty() {
            for (name, &w) in &self.custom_expression_weights {
                desired_weights.insert(name.clone(), w);
            }
        }

        let eval = evaluate_expressions(&self.model, &desired_weights);
        self.frame.expression_weights = eval.weights;
        self.frame.mesh_morph_weights = eval.mesh_morph_weights;
        self.frame.visemes = visemes;
        self.frame.cheek_blush = self.params.cheek.clamp(0.0, 1.0);

        // 3D Exploded View offsets when `explode > 0`
        let center = (self.model.bounds_min + self.model.bounds_max) * 0.5;
        for (idx, offset) in self.frame.explode_offsets.iter_mut().enumerate() {
            if self.explode <= 1e-4 {
                *offset = Vec3::ZERO;
            } else {
                let pos = self.frame.node_world_transforms[idx].w_axis.truncate();
                let mut dir = pos - center;
                if dir.length_squared() <= 1e-6 {
                    let angle = (idx as f32) * std::f32::consts::GOLDEN_RATIO;
                    dir = Vec3::new(angle.cos(), 0.25, angle.sin());
                }
                *offset = dir.normalize_or(Vec3::X) * (0.28 * self.explode);
            }
        }

        self.frame.camera_view = self.camera.view_matrix();
        self.frame.camera_proj = self.camera.projection_matrix(aspect);
        self.frame.light_dir = self.lighting.key_direction();

        &self.frame
    }

    /// Exposes current SpringBone world tail positions for diagnostics and invariant tests.
    #[must_use]
    pub fn spring_tail_world_positions(&self) -> Vec<(usize, Vec3, f32)> {
        self.spring
            .tail_world_positions(&self.frame.node_world_transforms)
    }

    fn recipe_for(&self, expr: VrmExpressionId) -> crate::schema::ExpressionRecipe3d {
        if let Some(spec) = &self.spec
            && let Some(custom) = spec.expressions.get(expr.as_str())
        {
            return custom.clone();
        }
        expr.default_recipe()
    }
}

fn build_part_states(model: &VrmModelData, spec: Option<&Model3dSpec>) -> Vec<VrmPartState> {
    if let Some(s) = spec
        && !s.parts.is_empty()
    {
        return s
            .parts
            .iter()
            .map(|p| {
                let nodes: Vec<usize> = p
                    .nodes
                    .iter()
                    .filter_map(|name| model.nodes.iter().position(|n| n.name == *name))
                    .collect();
                VrmPartState {
                    id: p.id.clone(),
                    role: p.role.clone(),
                    label: p.label.clone(),
                    nodes,
                    optional: p.optional,
                    visible: !p.optional,
                }
            })
            .collect();
    }

    model
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.mesh.is_some())
        .map(|(idx, n)| {
            let id = if n.name.is_empty() {
                format!("part_{idx}")
            } else {
                n.name.clone()
            };
            VrmPartState {
                id,
                role: "mesh".to_owned(),
                label: None,
                nodes: vec![idx],
                optional: false,
                visible: true,
            }
        })
        .collect()
}

fn compute_hidden_nodes(node_count: usize, parts: &[VrmPartState]) -> Vec<bool> {
    let mut hidden = vec![false; node_count];
    for part in parts {
        if !part.visible {
            for &n in &part.nodes {
                if n < node_count {
                    hidden[n] = true;
                }
            }
        }
    }
    for part in parts {
        if part.visible {
            for &n in &part.nodes {
                if n < node_count {
                    hidden[n] = false;
                }
            }
        }
    }
    hidden
}
