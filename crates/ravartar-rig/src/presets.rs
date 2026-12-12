use serde::{Deserialize, Serialize};

use crate::params::{ParamKey, RigParams};
use crate::types::PartRole;

/// Named expression preset (`EXPR` in `runtime.js`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpressionId {
    #[default]
    Normal,
    Smile,
    Tsun,
    Shy,
    Wink,
    Surprised,
    Angry,
    Sleepy,
}

impl ExpressionId {
    /// Ordered display list of all 8 expression presets.
    pub const ALL: [Self; 8] = [
        Self::Normal,
        Self::Smile,
        Self::Tsun,
        Self::Shy,
        Self::Wink,
        Self::Surprised,
        Self::Angry,
        Self::Sleepy,
    ];

    /// Parses an expression name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "normal" => Some(Self::Normal),
            "smile" => Some(Self::Smile),
            "tsun" => Some(Self::Tsun),
            "shy" => Some(Self::Shy),
            "wink" => Some(Self::Wink),
            "surprised" => Some(Self::Surprised),
            "angry" => Some(Self::Angry),
            "sleepy" => Some(Self::Sleepy),
            _ => None,
        }
    }

    /// Returns the canonical lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Smile => "smile",
            Self::Tsun => "tsun",
            Self::Shy => "shy",
            Self::Wink => "wink",
            Self::Surprised => "surprised",
            Self::Angry => "angry",
            Self::Sleepy => "sleepy",
        }
    }

    /// Returns the parameter overrides defined for this expression (`EXPR[name]`).
    #[must_use]
    pub const fn overrides(self) -> &'static [(ParamKey, f64)] {
        match self {
            Self::Normal => &[],
            Self::Smile => &[
                (ParamKey::EyeL, 0.0),
                (ParamKey::EyeR, 0.0),
                (ParamKey::MForm, 1.0),
                (ParamKey::Cheek, 0.55),
                (ParamKey::BrowY, 0.25),
            ],
            Self::Tsun => &[
                (ParamKey::BrowA, 0.55),
                (ParamKey::BrowY, -0.25),
                (ParamKey::MForm, -0.55),
                (ParamKey::Ebx, 0.8),
                (ParamKey::Eby, -0.15),
                (ParamKey::Cheek, 0.5),
                (ParamKey::Az, -5.0),
                (ParamKey::Ax, 0.32),
                (ParamKey::EyeL, 0.82),
                (ParamKey::EyeR, 0.82),
            ],
            Self::Wink => &[
                (ParamKey::EyeL, 1.0),
                (ParamKey::EyeR, 0.0),
                (ParamKey::MForm, 0.7),
                (ParamKey::BrowY, 0.15),
                (ParamKey::Az, 6.0),
            ],
            Self::Surprised => &[
                (ParamKey::EyeL, 1.18),
                (ParamKey::EyeR, 1.18),
                (ParamKey::BrowY, 1.0),
                (ParamKey::MOpen, 0.55),
                (ParamKey::MForm, -0.1),
            ],
            Self::Sleepy => &[
                (ParamKey::EyeL, 0.32),
                (ParamKey::EyeR, 0.32),
                (ParamKey::BrowY, -0.35),
                (ParamKey::MForm, 0.0),
                (ParamKey::Az, -8.0),
                (ParamKey::Ay, -0.2),
            ],
            Self::Angry => &[
                (ParamKey::BrowA, 1.0),
                (ParamKey::BrowY, -0.55),
                (ParamKey::MForm, -0.8),
                (ParamKey::EyeL, 0.85),
                (ParamKey::EyeR, 0.85),
            ],
            Self::Shy => &[
                (ParamKey::Cheek, 1.0),
                (ParamKey::Eby, -0.6),
                (ParamKey::Ebx, 0.55),
                (ParamKey::Ay, -0.35),
                (ParamKey::MForm, 0.35),
                (ParamKey::Az, 5.0),
            ],
        }
    }

    /// Returns the explicit value if this expression overrides `key`.
    #[must_use]
    pub fn override_for(self, key: ParamKey) -> Option<f64> {
        self.overrides()
            .iter()
            .find_map(|&(k, v)| (k == key).then_some(v))
    }

    /// Applies this expression's overrides onto `params`.
    pub fn apply_to(self, params: &mut RigParams) {
        for &(k, v) in self.overrides() {
            params.set(k, v);
        }
    }
}

/// Named motions (`MOTIONS` + `talk` toggle in `runtime.js`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionId {
    Nod,
    Tilt,
    Talk,
    Breeze,
    Hop,
}

impl MotionId {
    /// Ordered display list of all 5 motions.
    pub const ALL: [Self; 5] = [Self::Nod, Self::Tilt, Self::Talk, Self::Breeze, Self::Hop];

    /// Parses a motion name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "nod" => Some(Self::Nod),
            "tilt" => Some(Self::Tilt),
            "talk" => Some(Self::Talk),
            "breeze" => Some(Self::Breeze),
            "hop" => Some(Self::Hop),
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
        }
    }

    /// Returns the one-shot curve duration in seconds (`None` for continuous `Talk`).
    #[must_use]
    pub const fn duration(self) -> Option<f64> {
        match self {
            Self::Nod => Some(1.5),
            Self::Tilt => Some(2.4),
            Self::Breeze => Some(5.5),
            Self::Hop => Some(1.1),
            Self::Talk => None,
        }
    }
}

/// Additive parameter deltas and gust strength emitted by `eval_motion`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MotionDelta {
    pub d_ax: f64,
    pub d_ay: f64,
    pub d_az: f64,
    pub d_ebx: f64,
    pub d_eby: f64,
    pub d_m_form: f64,
    pub d_brow_y: f64,
    pub d_eye_l: f64,
    pub d_eye_r: f64,
    pub d_cheek: f64,
    pub gust: f64,
}

/// Evaluates a one-shot motion curve at normalized progress `u in [0, 1]`.
#[must_use]
pub fn eval_motion(id: MotionId, u: f64) -> MotionDelta {
    let mut out = MotionDelta::default();
    match id {
        MotionId::Nod => {
            let e = (u * std::f64::consts::PI * 4.0).sin().max(0.0) * (1.0 - u * 0.45);
            out.d_ay = -0.6 * e;
            out.d_eby = -0.25 * e;
            out.d_m_form = 0.3 * e;
        }
        MotionId::Tilt => {
            let e = (std::f64::consts::PI * u).sin().powf(0.7);
            out.d_az = 13.0 * e;
            out.d_ax = 0.12 * e;
            out.d_ebx = 0.3 * e;
            out.d_m_form = 0.35 * e;
            out.d_brow_y = 0.25 * e;
        }
        MotionId::Breeze => {
            let e = (std::f64::consts::PI * u).sin().powf(0.8);
            out.gust = 1.25 * e;
            out.d_az = 2.5 * e;
            out.d_eye_l = -0.12 * e;
            out.d_eye_r = -0.12 * e;
            out.d_m_form = 0.4 * e;
        }
        MotionId::Hop => {
            let e = (std::f64::consts::PI * u).sin();
            out.d_m_form = 0.8 * e;
            out.d_cheek = 0.3 * e;
        }
        MotionId::Talk => {}
    }
    out
}

/// Static grid resolution, depth, wireframe tint, and optional spring constants per role.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RoleDefaults {
    pub grid_cols: u16,
    pub grid_rows: u16,
    pub depth: f64,
    pub color: [f32; 3],
    pub spring: Option<(f64, f64)>,
}

/// Returns the default mesh grid, parallax depth, wireframe color, and spring constants for `role`.
#[must_use]
pub fn role_defaults(role: &PartRole) -> RoleDefaults {
    let (grid_cols, grid_rows) = match role {
        PartRole::Body => (28, 36),
        PartRole::BackHair => (26, 32),
        PartRole::FrontHair => (28, 28),
        PartRole::HeadBase => (24, 24),
        PartRole::EyeWhite => (24, 8),
        PartRole::Iris => (20, 10),
        PartRole::EyesClosed => (16, 6),
        PartRole::Brows => (16, 4),
        PartRole::MouthClosed => (12, 4),
        PartRole::MouthOpen => (12, 10),
        PartRole::Nose => (6, 6),
        PartRole::HairTail => (10, 30),
        PartRole::SideLock => (12, 34),
        PartRole::AccessoryHead => (12, 12),
        PartRole::AccessoryBody => (14, 20),
        PartRole::Arm => (12, 28),
        PartRole::Unknown(_) => (12, 12),
    };
    let depth = match role {
        PartRole::BackHair => -0.5,
        PartRole::HeadBase => 0.0,
        PartRole::EyeWhite | PartRole::Iris | PartRole::EyesClosed => 0.55,
        PartRole::Brows => 0.58,
        PartRole::MouthClosed | PartRole::MouthOpen => 0.5,
        PartRole::Nose => 0.62,
        PartRole::FrontHair => 0.35,
        PartRole::HairTail => -0.25,
        PartRole::SideLock => 0.3,
        PartRole::AccessoryHead => 0.25,
        _ => 0.0,
    };
    let color = match role {
        PartRole::BackHair => [0.55, 0.45, 1.0],
        PartRole::Body => [0.3, 0.7, 1.0],
        PartRole::HeadBase => [1.0, 0.7, 0.5],
        PartRole::EyeWhite => [0.4, 1.0, 0.9],
        PartRole::Iris => [0.2, 0.9, 0.6],
        PartRole::EyesClosed => [0.6, 1.0, 0.4],
        PartRole::Brows => [1.0, 0.85, 0.3],
        PartRole::MouthClosed => [1.0, 0.4, 0.5],
        PartRole::MouthOpen => [1.0, 0.3, 0.3],
        PartRole::Nose => [1.0, 0.55, 0.35],
        PartRole::FrontHair => [0.8, 0.5, 1.0],
        PartRole::HairTail => [0.7, 0.6, 1.0],
        PartRole::SideLock => [0.95, 0.55, 1.0],
        PartRole::AccessoryHead => [1.0, 0.6, 0.9],
        PartRole::AccessoryBody => [0.5, 0.8, 0.8],
        PartRole::Arm => [0.35, 0.85, 0.95],
        PartRole::Unknown(_) => [1.0, 1.0, 1.0],
    };
    let spring = match role {
        PartRole::BackHair => Some((30.0, 4.2)),
        PartRole::FrontHair => Some((46.0, 5.5)),
        PartRole::SideLock => Some((32.0, 4.0)),
        PartRole::HairTail => Some((24.0, 3.4)),
        PartRole::AccessoryHead => Some((64.0, 5.2)),
        PartRole::AccessoryBody => Some((38.0, 4.6)),
        PartRole::Arm => Some((20.0, 4.4)),
        _ => None,
    };
    RoleDefaults {
        grid_cols,
        grid_rows,
        depth,
        color,
        spring,
    }
}
