use serde::{Deserialize, Serialize};

/// The 14 animatable rig parameters (`KEYS` in `runtime.js`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ParamKey {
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

impl ParamKey {
    /// Ordered slice of all 14 parameters matching `runtime.js` `KEYS`.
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

    /// Parses a camelCase parameter key name.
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

    /// Returns the inclusive `(min, max)` range for this parameter.
    #[must_use]
    pub const fn range(self) -> (f64, f64) {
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

    /// Returns the exponential smoothing rate (`RATE[k]`).
    #[must_use]
    pub const fn rate(self) -> f64 {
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

    /// Returns the resting neutral value (`ZERO[k]`).
    #[must_use]
    pub const fn zero_value(self) -> f64 {
        match self {
            Self::EyeL | Self::EyeR => 1.0,
            Self::MForm => 0.15,
            _ => 0.0,
        }
    }
}

/// Complete 14-parameter pose state (`P` / `TG` / `ZERO` in `runtime.js`).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigParams {
    pub ax: f64,
    pub ay: f64,
    pub az: f64,
    pub bx: f64,
    pub bz: f64,
    #[serde(rename = "eyeL")]
    pub eye_l: f64,
    #[serde(rename = "eyeR")]
    pub eye_r: f64,
    pub ebx: f64,
    pub eby: f64,
    #[serde(rename = "browY")]
    pub brow_y: f64,
    #[serde(rename = "browA")]
    pub brow_a: f64,
    #[serde(rename = "mOpen")]
    pub m_open: f64,
    #[serde(rename = "mForm")]
    pub m_form: f64,
    pub cheek: f64,
}

impl Default for RigParams {
    fn default() -> Self {
        Self::zero()
    }
}

impl RigParams {
    /// Returns the resting neutral pose (`ZERO`).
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
    pub const fn get(&self, key: ParamKey) -> f64 {
        match key {
            ParamKey::Ax => self.ax,
            ParamKey::Ay => self.ay,
            ParamKey::Az => self.az,
            ParamKey::Bx => self.bx,
            ParamKey::Bz => self.bz,
            ParamKey::EyeL => self.eye_l,
            ParamKey::EyeR => self.eye_r,
            ParamKey::Ebx => self.ebx,
            ParamKey::Eby => self.eby,
            ParamKey::BrowY => self.brow_y,
            ParamKey::BrowA => self.brow_a,
            ParamKey::MOpen => self.m_open,
            ParamKey::MForm => self.m_form,
            ParamKey::Cheek => self.cheek,
        }
    }

    /// Writes a parameter by key.
    pub fn set(&mut self, key: ParamKey, val: f64) {
        match key {
            ParamKey::Ax => self.ax = val,
            ParamKey::Ay => self.ay = val,
            ParamKey::Az => self.az = val,
            ParamKey::Bx => self.bx = val,
            ParamKey::Bz => self.bz = val,
            ParamKey::EyeL => self.eye_l = val,
            ParamKey::EyeR => self.eye_r = val,
            ParamKey::Ebx => self.ebx = val,
            ParamKey::Eby => self.eby = val,
            ParamKey::BrowY => self.brow_y = val,
            ParamKey::BrowA => self.brow_a = val,
            ParamKey::MOpen => self.m_open = val,
            ParamKey::MForm => self.m_form = val,
            ParamKey::Cheek => self.cheek = val,
        }
    }
}

/// Non-eased user tuning settings (`S` / `S0` in `runtime.js`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKey {
    Breath,
    Physics,
    Hair,
    Wind,
}

impl SettingKey {
    /// Parses a setting name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "breath" => Some(Self::Breath),
            "physics" => Some(Self::Physics),
            "hair" => Some(Self::Hair),
            "wind" => Some(Self::Wind),
            _ => None,
        }
    }

    /// Returns the canonical string identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Breath => "breath",
            Self::Physics => "physics",
            Self::Hair => "hair",
            Self::Wind => "wind",
        }
    }

    /// Returns the UI slider `(min, max)` bounds.
    #[must_use]
    pub const fn slider_range(self) -> (f64, f64) {
        match self {
            Self::Wind => (0.0, 1.5),
            Self::Breath | Self::Physics | Self::Hair => (0.0, 2.0),
        }
    }

    /// Returns the validated API `(min, max)` bounds (`0..=2` per `DESIGN.md`).
    #[must_use]
    pub const fn api_range(self) -> (f64, f64) {
        (0.0, 2.0)
    }

    /// Returns the default setting value (`S0[k]`).
    #[must_use]
    pub const fn default_value(self) -> f64 {
        match self {
            Self::Wind => 0.0,
            Self::Breath | Self::Physics | Self::Hair => 1.0,
        }
    }
}

/// User settings (`S` / `S0` in `runtime.js`).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RigSettings {
    pub breath: f64,
    pub physics: f64,
    pub hair: f64,
    pub wind: f64,
}

impl Default for RigSettings {
    fn default() -> Self {
        Self {
            breath: 1.0,
            physics: 1.0,
            hair: 1.0,
            wind: 0.0,
        }
    }
}

impl RigSettings {
    /// Reads a setting by key.
    #[must_use]
    pub const fn get(&self, key: SettingKey) -> f64 {
        match key {
            SettingKey::Breath => self.breath,
            SettingKey::Physics => self.physics,
            SettingKey::Hair => self.hair,
            SettingKey::Wind => self.wind,
        }
    }

    /// Writes a setting by key.
    pub fn set(&mut self, key: SettingKey, val: f64) {
        match key {
            SettingKey::Breath => self.breath = val,
            SettingKey::Physics => self.physics = val,
            SettingKey::Hair => self.hair = val,
            SettingKey::Wind => self.wind = val,
        }
    }
}

/// Autonomous rig behavior flags (`state.auto` in `runtime.js`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoFlags {
    pub blink: bool,
    pub breath: bool,
    pub idle: bool,
    pub physics: bool,
}

impl Default for AutoFlags {
    fn default() -> Self {
        Self {
            blink: true,
            breath: true,
            idle: true,
            physics: true,
        }
    }
}

/// Rig tracking / manual mode (`state.mode` in `runtime.js`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigMode {
    #[default]
    Follow,
    Idle,
    Manual,
}

impl RigMode {
    /// Parses a mode string.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "follow" => Some(Self::Follow),
            "idle" => Some(Self::Idle),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }

    /// Returns the canonical lowercase string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Follow => "follow",
            Self::Idle => "idle",
            Self::Manual => "manual",
        }
    }
}

/// Avatar canvas background mode.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundMode {
    #[default]
    Transparent,
    Dark,
    Studio,
    Green,
}

impl BackgroundMode {
    /// Ordered cycle list of background modes.
    pub const ALL: [Self; 4] = [Self::Transparent, Self::Dark, Self::Studio, Self::Green];

    /// Parses a background mode string (accepting `"clear"` as alias for `"transparent"`).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "transparent" | "clear" => Some(Self::Transparent),
            "dark" => Some(Self::Dark),
            "studio" => Some(Self::Studio),
            "green" => Some(Self::Green),
            _ => None,
        }
    }

    /// Returns the canonical lowercase string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transparent => "transparent",
            Self::Dark => "dark",
            Self::Studio => "studio",
            Self::Green => "green",
        }
    }

    /// Returns the next background mode in cycle order.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Transparent => Self::Dark,
            Self::Dark => Self::Studio,
            Self::Studio => Self::Green,
            Self::Green => Self::Transparent,
        }
    }
}
