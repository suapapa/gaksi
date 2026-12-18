use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::error::VrmError;

/// Canonical schema identifier for `model3d.yaml` sidecar manifests.
pub const MODEL3D_SCHEMA_V1: &str = "ravatar-3d/v1";

const DEFAULT_FOV_DEG: f32 = 28.0;
const DEFAULT_PITCH_DEG: f32 = 4.0;
const DEFAULT_KEY_AZIMUTH_DEG: f32 = 35.0;
const DEFAULT_KEY_ELEVATION_DEG: f32 = 28.0;
const DEFAULT_KEY_COLOR: [f32; 3] = [1.0, 0.98, 0.95];
const DEFAULT_KEY_INTENSITY: f32 = 1.0;
const DEFAULT_AMBIENT_INTENSITY: f32 = 0.45;
const DEFAULT_OUTLINE_WIDTH_SCALE: f32 = 1.0;
const DEFAULT_BLUSH_COLOR: [f32; 3] = [1.0, 0.42, 0.5];
const DEFAULT_BLUSH_INTENSITY: f32 = 0.55;

fn default_true() -> bool {
    true
}

fn default_fov_deg() -> f32 {
    DEFAULT_FOV_DEG
}

fn default_pitch_deg() -> f32 {
    DEFAULT_PITCH_DEG
}

fn default_key_azimuth_deg() -> f32 {
    DEFAULT_KEY_AZIMUTH_DEG
}

fn default_key_elevation_deg() -> f32 {
    DEFAULT_KEY_ELEVATION_DEG
}

fn default_key_color() -> [f32; 3] {
    DEFAULT_KEY_COLOR
}

fn default_one() -> f32 {
    DEFAULT_KEY_INTENSITY
}

fn default_ambient_intensity() -> f32 {
    DEFAULT_AMBIENT_INTENSITY
}

fn default_outline_width_scale() -> f32 {
    DEFAULT_OUTLINE_WIDTH_SCALE
}

fn default_blush_color() -> [f32; 3] {
    DEFAULT_BLUSH_COLOR
}

fn default_blush_intensity() -> f32 {
    DEFAULT_BLUSH_INTENSITY
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Optional localized string table (`ko`, `en`, `ja`, `zh`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedText3d {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ko: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zh: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ja: Option<String>,
}

impl LocalizedText3d {
    /// Picks the best available string for `lang`, falling back to `en` then other locales.
    #[must_use]
    pub fn pick(&self, lang: &str) -> Option<&str> {
        let preferred = match lang {
            "ko" => self.ko.as_deref(),
            "zh" => self.zh.as_deref(),
            "ja" => self.ja.as_deref(),
            "en" => self.en.as_deref(),
            _ => None,
        };
        preferred
            .or(self.en.as_deref())
            .or(self.ko.as_deref())
            .or(self.zh.as_deref())
            .or(self.ja.as_deref())
    }
}

/// Standard camera framing presets derived from humanoid bone landmarks.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraFraming {
    Face,
    #[default]
    Bust,
    Waist,
    Full,
}

impl CameraFraming {
    /// All framing presets in zoom-out order.
    pub const ALL: [Self; 4] = [Self::Face, Self::Bust, Self::Waist, Self::Full];

    /// Parses a lowercase framing name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "face" => Some(Self::Face),
            "bust" => Some(Self::Bust),
            "waist" => Some(Self::Waist),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    /// Returns the canonical lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Face => "face",
            Self::Bust => "bust",
            Self::Waist => "waist",
            Self::Full => "full",
        }
    }
}

/// Initial 3D camera framing specification from `model3d.yaml`.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera3dSpec {
    #[serde(default)]
    pub framing: CameraFraming,
    #[serde(rename = "fovDeg", alias = "fov_deg", default = "default_fov_deg")]
    pub fov_deg: f32,
    #[serde(rename = "yawDeg", alias = "yaw_deg", default)]
    pub yaw_deg: f32,
    #[serde(
        rename = "pitchDeg",
        alias = "pitch_deg",
        default = "default_pitch_deg"
    )]
    pub pitch_deg: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<f32>,
    #[serde(rename = "targetOffset", alias = "target_offset", default)]
    pub target_offset: [f32; 3],
}

impl Default for Camera3dSpec {
    fn default() -> Self {
        Self {
            framing: CameraFraming::Bust,
            fov_deg: DEFAULT_FOV_DEG,
            yaw_deg: 0.0,
            pitch_deg: DEFAULT_PITCH_DEG,
            distance: None,
            target_offset: [0.0, 0.0, 0.0],
        }
    }
}

/// Directional/ambient lighting and outline tuning specification from `model3d.yaml`.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lighting3dSpec {
    #[serde(
        rename = "keyAzimuthDeg",
        alias = "key_azimuth_deg",
        default = "default_key_azimuth_deg"
    )]
    pub key_azimuth_deg: f32,
    #[serde(
        rename = "keyElevationDeg",
        alias = "key_elevation_deg",
        default = "default_key_elevation_deg"
    )]
    pub key_elevation_deg: f32,
    #[serde(
        rename = "keyColor",
        alias = "key_color",
        default = "default_key_color"
    )]
    pub key_color: [f32; 3],
    #[serde(
        rename = "keyIntensity",
        alias = "key_intensity",
        default = "default_one"
    )]
    pub key_intensity: f32,
    #[serde(
        rename = "ambientIntensity",
        alias = "ambient_intensity",
        default = "default_ambient_intensity"
    )]
    pub ambient_intensity: f32,
    #[serde(
        rename = "outlineWidthScale",
        alias = "outline_width_scale",
        default = "default_outline_width_scale"
    )]
    pub outline_width_scale: f32,
}

impl Default for Lighting3dSpec {
    fn default() -> Self {
        Self {
            key_azimuth_deg: DEFAULT_KEY_AZIMUTH_DEG,
            key_elevation_deg: DEFAULT_KEY_ELEVATION_DEG,
            key_color: DEFAULT_KEY_COLOR,
            key_intensity: DEFAULT_KEY_INTENSITY,
            ambient_intensity: DEFAULT_AMBIENT_INTENSITY,
            outline_width_scale: DEFAULT_OUTLINE_WIDTH_SCALE,
        }
    }
}

fn deserialize_rgb_or_hex<'de, D>(deserializer: D) -> Result<[f32; 3], D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum ColorInput {
        Rgb([f32; 3]),
        Hex(String),
    }

    match ColorInput::deserialize(deserializer)? {
        ColorInput::Rgb(rgb) => Ok(rgb),
        ColorInput::Hex(s) => {
            let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
            if hex.len() != 6 || !hex.is_ascii() {
                return Err(serde::de::Error::custom(
                    "expected 6-digit hex color (#RRGGBB) or [r, g, b]",
                ));
            }
            let r = u8::from_str_radix(&hex[0..2], 16)
                .map_err(|_| serde::de::Error::custom("invalid hex red component"))?;
            let g = u8::from_str_radix(&hex[2..4], 16)
                .map_err(|_| serde::de::Error::custom("invalid hex green component"))?;
            let b = u8::from_str_radix(&hex[4..6], 16)
                .map_err(|_| serde::de::Error::custom("invalid hex blue component"))?;
            Ok([
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
            ])
        }
    }
}

/// Optional cheek blush overlay specification for 3D MToon face materials.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Blush3dSpec {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(
        default = "default_blush_color",
        deserialize_with = "deserialize_rgb_or_hex"
    )]
    pub color: [f32; 3],
    #[serde(default = "default_blush_intensity")]
    pub intensity: f32,
    #[serde(rename = "uvRect", alias = "uv_rect", default)]
    pub uv_rect: Option<[f32; 4]>,
}

impl Default for Blush3dSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            color: DEFAULT_BLUSH_COLOR,
            intensity: DEFAULT_BLUSH_INTENSITY,
            uv_rect: None,
        }
    }
}

/// Custom expression recipe mapping a Ravatar emotion preset to VRM weights and head pose deltas.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExpressionRecipe3d {
    #[serde(default)]
    pub weights: BTreeMap<String, f32>,
    #[serde(rename = "headDeltaDeg", alias = "head_delta_deg", default)]
    pub head_delta_deg: [f32; 3],
    #[serde(
        rename = "cheekBlush",
        alias = "cheek_blush",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub cheek_blush: Option<f32>,
}

/// Toggleable mesh/node group exposed in the GPUI Parts tab and API.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartGroup3d {
    pub id: String,
    #[serde(default)]
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<LocalizedText3d>,
    #[serde(default)]
    pub nodes: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
}

/// External `.vrma` motion clip binding declared in `model3d.yaml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionClip3d {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<LocalizedText3d>,
    pub src: String,
    #[serde(rename = "loop", default)]
    pub looping: bool,
}

/// Descriptive metadata block from `model3d.yaml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model3dMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<LocalizedText3d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro: Option<LocalizedText3d>,
    #[serde(rename = "generatedBy", alias = "generated_by", default)]
    pub generated_by: Option<String>,
    #[serde(rename = "sourceKind", alias = "source_kind", default)]
    pub source_kind: Option<String>,
    #[serde(rename = "baseMesh", alias = "base_mesh", default)]
    pub base_mesh: Option<String>,
}

/// Ravatar 3D sidecar manifest (`model3d.yaml`) or embedded glTF `extras.ravatar`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model3dSpec {
    #[serde(default = "default_schema")]
    pub schema: String,
    #[serde(default)]
    pub vrm: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub meta: Model3dMeta,
    #[serde(default)]
    pub camera: Camera3dSpec,
    #[serde(default)]
    pub lighting: Lighting3dSpec,
    #[serde(default)]
    pub blush: Blush3dSpec,
    #[serde(default)]
    pub expressions: BTreeMap<String, ExpressionRecipe3d>,
    #[serde(default)]
    pub parts: Vec<PartGroup3d>,
    #[serde(default)]
    pub motions: Vec<MotionClip3d>,
}

fn default_schema() -> String {
    MODEL3D_SCHEMA_V1.to_owned()
}

impl Default for Model3dSpec {
    fn default() -> Self {
        Self {
            schema: MODEL3D_SCHEMA_V1.to_owned(),
            vrm: String::new(),
            thumbnail: None,
            meta: Model3dMeta::default(),
            camera: Camera3dSpec::default(),
            lighting: Lighting3dSpec::default(),
            blush: Blush3dSpec::default(),
            expressions: BTreeMap::new(),
            parts: Vec::new(),
            motions: Vec::new(),
        }
    }
}

impl Model3dSpec {
    /// Parses and validates a `model3d.yaml` manifest string.
    pub fn from_yaml_str(raw: &str) -> Result<Self, VrmError> {
        #[derive(Deserialize)]
        struct RawModel3dSpec {
            #[serde(default)]
            schema: Option<String>,
            #[serde(default)]
            vrm: String,
            #[serde(default)]
            thumbnail: Option<String>,
            #[serde(default)]
            meta: Model3dMeta,
            #[serde(default)]
            camera: Camera3dSpec,
            #[serde(default)]
            lighting: Lighting3dSpec,
            #[serde(default)]
            blush: Blush3dSpec,
            #[serde(default)]
            expressions: BTreeMap<String, ExpressionRecipe3d>,
            #[serde(default)]
            parts: Vec<PartGroup3d>,
            #[serde(default)]
            motions: Vec<MotionClip3d>,
        }

        let parsed: RawModel3dSpec = serde_yaml_ng::from_str(raw)?;
        let schema = parsed.schema.unwrap_or_default();
        if schema != MODEL3D_SCHEMA_V1 {
            return Err(VrmError::InvalidSchema {
                expected: MODEL3D_SCHEMA_V1,
                found: schema,
            });
        }
        if parsed.vrm.trim().is_empty() {
            return Err(VrmError::Validation(
                "model3d.yaml `vrm` path must not be empty".to_owned(),
            ));
        }

        let spec = Self {
            schema,
            vrm: parsed.vrm,
            thumbnail: parsed.thumbnail,
            meta: parsed.meta,
            camera: parsed.camera,
            lighting: parsed.lighting,
            blush: parsed.blush,
            expressions: parsed.expressions,
            parts: parsed.parts,
            motions: parsed.motions,
        };
        spec.validate_values()?;
        Ok(spec)
    }

    /// Parses optional embedded `extras.ravatar` JSON from a `.vrm` glTF root object.
    pub fn from_ravatar_extras(extras: &serde_json::Value) -> Result<Option<Self>, VrmError> {
        let Some(obj) = extras.get("ravatar") else {
            return Ok(None);
        };
        if obj.is_null() {
            return Ok(None);
        }
        let spec: Self = serde_json::from_value(obj.clone())?;
        if spec.schema != MODEL3D_SCHEMA_V1 {
            return Err(VrmError::InvalidSchema {
                expected: MODEL3D_SCHEMA_V1,
                found: spec.schema,
            });
        }
        spec.validate_values()?;
        Ok(Some(spec))
    }

    fn validate_values(&self) -> Result<(), VrmError> {
        if !self.camera.fov_deg.is_finite() || !(5.0..=120.0).contains(&self.camera.fov_deg) {
            return Err(VrmError::Validation(format!(
                "camera.fovDeg must be finite within [5, 120], got {}",
                self.camera.fov_deg
            )));
        }
        if let Some(d) = self.camera.distance
            && (!d.is_finite() || d <= 0.0)
        {
            return Err(VrmError::Validation(format!(
                "camera.distance must be positive and finite, got {d}"
            )));
        }
        if !self.blush.intensity.is_finite() {
            return Err(VrmError::Validation(
                "blush.intensity must be finite".to_owned(),
            ));
        }
        Ok(())
    }
}
