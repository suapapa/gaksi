use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Axis-aligned rectangle in canvas pixel coordinates.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    /// Returns the geometric center of the rectangle.
    #[must_use]
    pub fn center(self) -> Point2 {
        Point2 {
            x: self.x + self.w * 0.5,
            y: self.y + self.h * 0.5,
        }
    }
}

/// 2D point in canvas pixel coordinates.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

/// Horizontal and vertical ellipse radii.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Radii {
    pub rx: f64,
    pub ry: f64,
}

/// Semantic layer role matching Nano Banana 3 separated layers (`model.yaml`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PartRole {
    BackHair,
    Body,
    Arm,
    HeadBase,
    EyeWhite,
    Iris,
    EyesClosed,
    Brows,
    Nose,
    MouthClosed,
    MouthOpen,
    FrontHair,
    HairTail,
    SideLock,
    AccessoryHead,
    AccessoryBody,
    Unknown(String),
}

impl PartRole {
    /// Parses a `model.yaml` role string into a typed `PartRole`.
    #[must_use]
    pub fn from_role_str(s: &str) -> Self {
        match s {
            "back_hair" => Self::BackHair,
            "body" => Self::Body,
            "arm" => Self::Arm,
            "head_base" => Self::HeadBase,
            "eye_white" => Self::EyeWhite,
            "iris" => Self::Iris,
            "eyes_closed" => Self::EyesClosed,
            "brows" => Self::Brows,
            "nose" => Self::Nose,
            "mouth_closed" => Self::MouthClosed,
            "mouth_open" => Self::MouthOpen,
            "front_hair" => Self::FrontHair,
            "hair_tail" => Self::HairTail,
            "side_lock" => Self::SideLock,
            "accessory_head" => Self::AccessoryHead,
            "accessory_body" => Self::AccessoryBody,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// Returns the canonical snake_case role identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::BackHair => "back_hair",
            Self::Body => "body",
            Self::Arm => "arm",
            Self::HeadBase => "head_base",
            Self::EyeWhite => "eye_white",
            Self::Iris => "iris",
            Self::EyesClosed => "eyes_closed",
            Self::Brows => "brows",
            Self::Nose => "nose",
            Self::MouthClosed => "mouth_closed",
            Self::MouthOpen => "mouth_open",
            Self::FrontHair => "front_hair",
            Self::HairTail => "hair_tail",
            Self::SideLock => "side_lock",
            Self::AccessoryHead => "accessory_head",
            Self::AccessoryBody => "accessory_body",
            Self::Unknown(other) => other.as_str(),
        }
    }

    /// Returns `true` for hanging hair strands whose head roll fades below the pivot.
    #[must_use]
    pub fn is_hanging(&self) -> bool {
        matches!(
            self,
            Self::BackHair | Self::FrontHair | Self::HairTail | Self::SideLock
        )
    }
}

impl Serialize for PartRole {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PartRole {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(Self::from_role_str(&s))
    }
}

/// Optional localized string table (`ko`, `en`, `ja`, `zh`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizedText {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ko: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zh: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ja: Option<String>,
}

impl LocalizedText {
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

fn is_false(v: &bool) -> bool {
    !*v
}

/// Single part layer entry in `model.yaml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartSpec {
    pub id: String,
    pub role: PartRole,
    pub z: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<LocalizedText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swing: Option<f64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    pub crop: Rect,
    pub src: String,
}

/// Model descriptive metadata from `model.yaml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelMeta {
    #[serde(default)]
    pub name: Option<LocalizedText>,
    #[serde(default)]
    pub intro: Option<LocalizedText>,
    #[serde(rename = "generatedBy", default)]
    pub generated_by: Option<String>,
    #[serde(default)]
    pub tier: Option<String>,
}

/// Facial and body calibration landmarks from `model.yaml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Landmarks {
    pub head: Rect,
    #[serde(rename = "headCenter")]
    pub head_center: Point2,
    pub face: Radii,
    #[serde(rename = "headPivot")]
    pub head_pivot: Point2,
    #[serde(rename = "eyeLine", default)]
    pub eye_line: Option<f64>,
    #[serde(rename = "eyeL", default)]
    pub eye_l: Option<Rect>,
    #[serde(rename = "eyeR", default)]
    pub eye_r: Option<Rect>,
    #[serde(rename = "irisL", default)]
    pub iris_l: Option<Rect>,
    #[serde(rename = "irisR", default)]
    pub iris_r: Option<Rect>,
    #[serde(rename = "browL", default)]
    pub brow_l: Option<Rect>,
    #[serde(rename = "browR", default)]
    pub brow_r: Option<Rect>,
    #[serde(rename = "closedL", default)]
    pub closed_l: Option<Rect>,
    #[serde(rename = "closedR", default)]
    pub closed_r: Option<Rect>,
    #[serde(rename = "cheekL", default, skip_serializing_if = "Option::is_none")]
    pub cheek_l: Option<Rect>,
    #[serde(rename = "cheekR", default, skip_serializing_if = "Option::is_none")]
    pub cheek_r: Option<Rect>,
    #[serde(default)]
    pub mouth: Option<Rect>,
    #[serde(rename = "mouthOpen", default)]
    pub mouth_open: Option<Rect>,
    #[serde(default)]
    pub nose: Option<Rect>,
    #[serde(default)]
    pub body: Option<Rect>,
    #[serde(rename = "neckY")]
    pub neck_y: f64,
    #[serde(rename = "hairTop", default)]
    pub hair_top: Option<f64>,
    #[serde(rename = "frontHair", default)]
    pub front_hair: Option<Rect>,
    #[serde(rename = "backHair", default)]
    pub back_hair: Option<Rect>,
}

const DEFAULT_BLUSH_SOFTNESS: f64 = 2.2;
const DEFAULT_BLUSH_COLOR: [f32; 3] = [1.0, 0.42, 0.5];

fn default_blush_softness() -> f64 {
    DEFAULT_BLUSH_SOFTNESS
}

fn default_blush_color() -> [f32; 3] {
    DEFAULT_BLUSH_COLOR
}

fn deserialize_blush_color<'de, D>(deserializer: D) -> Result<[f32; 3], D::Error>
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

/// Optional per-model cheek blush shape, position, and style overrides (`tuning.blush` in `model.yaml`).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlushTuning {
    /// Symmetrical outward horizontal offset in canvas pixels (positive moves left cheek left and right cheek right).
    #[serde(rename = "offsetX", default)]
    pub offset_x: f64,
    /// Vertical offset in canvas pixels (positive moves both cheeks down).
    #[serde(rename = "offsetY", default)]
    pub offset_y: f64,
    /// Optional horizontal ellipse radius override in canvas pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rx: Option<f64>,
    /// Optional vertical ellipse radius override in canvas pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ry: Option<f64>,
    /// Symmetrical tilt angle in degrees (left cheek rotated `-angle`, right cheek `+angle`).
    #[serde(default)]
    pub angle: f64,
    /// Gaussian falloff sharpness (`exp(-d^2 * softness)`). Default `2.2`.
    #[serde(default = "default_blush_softness")]
    pub softness: f64,
    /// Intensity multiplier applied on top of the base blush strength. Default `1.0`.
    #[serde(default = "default_one")]
    pub intensity: f64,
    /// Blush RGB color in `[0.0 ..= 1.0]` or `"#RRGGBB"` hex string. Default `[1.0, 0.42, 0.5]`.
    #[serde(
        default = "default_blush_color",
        deserialize_with = "deserialize_blush_color"
    )]
    pub color: [f32; 3],
}

impl Default for BlushTuning {
    fn default() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            rx: None,
            ry: None,
            angle: 0.0,
            softness: DEFAULT_BLUSH_SOFTNESS,
            intensity: 1.0,
            color: DEFAULT_BLUSH_COLOR,
        }
    }
}

impl BlushTuning {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Optional per-model tuning multipliers (`tuning` block in `model.yaml`).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tuning {
    #[serde(rename = "headTurn", default = "default_one")]
    pub head_turn: f64,
    #[serde(rename = "hairSwing", default = "default_one")]
    pub hair_swing: f64,
    #[serde(default = "default_one")]
    pub breath: f64,
    /// When true, show either the closed mouth or the open mouth, never both.
    #[serde(rename = "mouthExclusive", default)]
    pub mouth_exclusive: bool,
    /// Optional cheek blush position, ellipse radii, tilt, softness, intensity, and color overrides.
    #[serde(default, skip_serializing_if = "BlushTuning::is_default")]
    pub blush: BlushTuning,
}

fn default_one() -> f64 {
    1.0
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            head_turn: 1.0,
            hair_swing: 1.0,
            breath: 1.0,
            mouth_exclusive: false,
            blush: BlushTuning::default(),
        }
    }
}

/// Top-level `model.yaml` schema.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelSpec {
    pub schema: String,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub meta: ModelMeta,
    pub landmarks: Landmarks,
    pub parts: Vec<PartSpec>,
    #[serde(default)]
    pub tuning: Tuning,
}

impl ModelSpec {
    /// Derives precomputed rig metrics and mask/cheek geometry matching `runtime.js`.
    #[must_use]
    pub fn metrics(&self) -> ModelMetrics {
        let l = &self.landmarks;
        let hc = l.head_center;
        let rx = l.face.rx;
        let ry = l.face.ry;
        let pv = l.head_pivot;
        let front_top = l.front_hair.map_or(l.head.y, |fh| fh.y);
        let front_hair_root = front_top + l.head.h * 0.32;
        let front_hair_len = l
            .front_hair
            .map_or(l.head.h, |fh| fh.y + fh.h - front_hair_root);
        let back_hair_root = hc.y - ry * 0.2;
        let back_hair_len = l
            .back_hair
            .map_or(l.head.h, |bh| bh.y + bh.h - back_hair_root);

        let eye_white_part = self.parts.iter().find(|p| p.role == PartRole::EyeWhite);
        let has_eye_white = eye_white_part.is_some();
        let has_closed = self.parts.iter().any(|p| p.role == PartRole::EyesClosed);
        let has_open = self.parts.iter().any(|p| p.role == PartRole::MouthOpen);

        let eye_white_crop = eye_white_part.map(|p| p.crop);
        let eye_white_depth = eye_white_part.and_then(|p| p.depth).unwrap_or(0.55);

        let mouth_center = l.mouth.map(Rect::center);
        let mouth_open_center = l.mouth_open.map(Rect::center).or(mouth_center);

        let (
            cheek,
            cheek_r,
            cheek_radii,
            blush_angle,
            blush_softness,
            blush_intensity,
            blush_color,
        ) = derive_blush_metrics(l, &self.tuning.blush);

        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for part in &self.parts {
            if part.crop.w > 0.0 && part.crop.h > 0.0 {
                min_x = min_x.min(part.crop.x);
                min_y = min_y.min(part.crop.y);
                max_x = max_x.max(part.crop.x + part.crop.w);
                max_y = max_y.max(part.crop.y + part.crop.h);
            }
        }
        let content_bounds = if min_x.is_finite()
            && min_y.is_finite()
            && max_x.is_finite()
            && max_y.is_finite()
            && max_x > min_x
            && max_y > min_y
        {
            Rect {
                x: min_x,
                y: min_y,
                w: max_x - min_x,
                h: max_y - min_y,
            }
        } else {
            Rect {
                x: 0.0,
                y: 0.0,
                w: self.width.max(1.0),
                h: self.height.max(1.0),
            }
        };

        let neck_top = l.neck_y - l.head.h * 0.06;
        let content_bottom = content_bounds.y + content_bounds.h;
        let bottom_t =
            ((self.height - content_bottom) / (self.height - neck_top).max(1.0)).clamp(0.0, 1.0);
        // Compensate for upward breathing displacement at the bottom edge of shorter characters
        // (covers up to max breath setting 2.0 plus a small subpixel cushion).
        let bottom_bleed = if bottom_t > 0.0 {
            self.height * 0.0045 * bottom_t * self.tuning.breath.max(0.0) * 2.0 + 4.0
        } else {
            0.0
        };

        ModelMetrics {
            width: self.width,
            height: self.height,
            content_bounds,
            bottom_bleed,
            head_rect: l.head,
            head_h: l.head.h,
            hair_top: l.hair_top.unwrap_or(l.head.y),
            hc_x: hc.x,
            hc_y: hc.y,
            rx,
            ry,
            pv_x: pv.x,
            pv_y: pv.y,
            neck_top,
            head_turn: self.tuning.head_turn,
            breath_tuning: self.tuning.breath,
            hair_swing_tuning: self.tuning.hair_swing,
            mouth_exclusive: self.tuning.mouth_exclusive,
            front_hair_root,
            front_hair_len,
            back_hair_root,
            back_hair_len,
            eye_l: l.eye_l,
            eye_r: l.eye_r,
            eye_white_crop,
            eye_white_depth,
            brow_l: l.brow_l,
            brow_r: l.brow_r,
            mouth_cx: mouth_center.map_or(0.0, |c| c.x),
            mouth_cy: mouth_center.map_or(0.0, |c| c.y),
            mouth_w: l.mouth.map_or(0.0, |m| m.w),
            has_mouth: l.mouth.is_some(),
            mouth_open: l.mouth_open,
            mouth_open_cx: mouth_open_center.map_or(0.0, |c| c.x),
            mouth_open_cy: mouth_open_center.map_or(0.0, |c| c.y),
            has_mouth_open_rect: l.mouth_open.is_some(),
            has_eye_white,
            has_closed,
            has_open,
            cheek,
            cheek_r,
            cheek_radii,
            blush_angle,
            blush_softness,
            blush_intensity,
            blush_color,
        }
    }
}

fn derive_blush_metrics(
    l: &Landmarks,
    blush: &BlushTuning,
) -> ([f32; 4], f32, [f32; 4], f32, f32, f32, [f32; 3]) {
    let hc = l.head_center;
    let rx = l.face.rx;
    let ry = l.face.ry;

    let (auto_l, auto_r, auto_rad) = match (l.eye_l, l.eye_r) {
        (Some(el), Some(er)) => {
            let lc = el.center();
            let rc = er.center();
            (
                Point2 {
                    x: lc.x,
                    y: el.y + el.h * 1.75,
                },
                Point2 {
                    x: rc.x,
                    y: er.y + er.h * 1.75,
                },
                (el.w * 0.6).max(1.0),
            )
        }
        _ => (
            Point2 {
                x: hc.x - rx * 0.5,
                y: hc.y + ry * 0.2,
            },
            Point2 {
                x: hc.x + rx * 0.5,
                y: hc.y + ry * 0.2,
            },
            (rx * 0.3).max(1.0),
        ),
    };

    let (mut lx, mut ly, mut lrx, mut lry) = match l.cheek_l {
        Some(cl) if cl.w > 0.0 && cl.h > 0.0 => {
            let c = cl.center();
            (c.x, c.y, cl.w * 0.5, cl.h * 0.5)
        }
        _ => (auto_l.x, auto_l.y, auto_rad, auto_rad),
    };
    let (mut r_cx, mut r_cy, mut rrx, mut rry) = match l.cheek_r {
        Some(cr) if cr.w > 0.0 && cr.h > 0.0 => {
            let c = cr.center();
            (c.x, c.y, cr.w * 0.5, cr.h * 0.5)
        }
        _ => (auto_r.x, auto_r.y, auto_rad, auto_rad),
    };

    if blush.offset_x.is_finite() {
        lx -= blush.offset_x;
        r_cx += blush.offset_x;
    }
    if blush.offset_y.is_finite() {
        ly += blush.offset_y;
        r_cy += blush.offset_y;
    }
    if let Some(brx) = blush.rx
        && brx.is_finite()
        && brx > 0.0
    {
        lrx = brx;
        rrx = brx;
    }
    if let Some(bry) = blush.ry
        && bry.is_finite()
        && bry > 0.0
    {
        lry = bry;
        rry = bry;
    }

    let lrx = lrx.max(1.0) as f32;
    let lry = lry.max(1.0) as f32;
    let rrx = rrx.max(1.0) as f32;
    let rry = rry.max(1.0) as f32;
    let angle = if blush.angle.is_finite() {
        blush.angle.to_radians() as f32
    } else {
        0.0
    };
    let softness = if blush.softness.is_finite() && blush.softness > 0.0 {
        blush.softness as f32
    } else {
        DEFAULT_BLUSH_SOFTNESS as f32
    };
    let intensity = if blush.intensity.is_finite() && blush.intensity >= 0.0 {
        blush.intensity as f32
    } else {
        1.0
    };
    let color = [
        sanitize_channel(blush.color[0], DEFAULT_BLUSH_COLOR[0]),
        sanitize_channel(blush.color[1], DEFAULT_BLUSH_COLOR[1]),
        sanitize_channel(blush.color[2], DEFAULT_BLUSH_COLOR[2]),
    ];

    (
        [lx as f32, ly as f32, r_cx as f32, r_cy as f32],
        lrx.max(lry),
        [lrx, lry, rrx, rry],
        angle,
        softness,
        intensity,
        color,
    )
}

fn sanitize_channel(val: f32, fallback: f32) -> f32 {
    if val.is_finite() {
        val.clamp(0.0, 1.0)
    } else {
        fallback
    }
}

/// Precomputed rig geometry & capability flags derived from a `ModelSpec`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelMetrics {
    pub width: f64,
    pub height: f64,
    pub content_bounds: Rect,
    pub bottom_bleed: f64,
    pub head_rect: Rect,
    pub head_h: f64,
    pub hair_top: f64,
    pub hc_x: f64,
    pub hc_y: f64,
    pub rx: f64,
    pub ry: f64,
    pub pv_x: f64,
    pub pv_y: f64,
    pub neck_top: f64,
    pub head_turn: f64,
    pub breath_tuning: f64,
    pub hair_swing_tuning: f64,
    pub mouth_exclusive: bool,
    pub front_hair_root: f64,
    pub front_hair_len: f64,
    pub back_hair_root: f64,
    pub back_hair_len: f64,
    pub eye_l: Option<Rect>,
    pub eye_r: Option<Rect>,
    pub eye_white_crop: Option<Rect>,
    pub eye_white_depth: f64,
    pub brow_l: Option<Rect>,
    pub brow_r: Option<Rect>,
    pub mouth_cx: f64,
    pub mouth_cy: f64,
    pub mouth_w: f64,
    pub has_mouth: bool,
    pub mouth_open: Option<Rect>,
    pub mouth_open_cx: f64,
    pub mouth_open_cy: f64,
    pub has_mouth_open_rect: bool,
    pub has_eye_white: bool,
    pub has_closed: bool,
    pub has_open: bool,
    pub cheek: [f32; 4],
    pub cheek_r: f32,
    pub cheek_radii: [f32; 4],
    pub blush_angle: f32,
    pub blush_softness: f32,
    pub blush_intensity: f32,
    pub blush_color: [f32; 3],
}
