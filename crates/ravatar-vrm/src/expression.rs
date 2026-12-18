use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::schema::ExpressionRecipe3d;
use crate::types::{ExpressionOverrideType, ExpressionPreset, VrmModelData};

/// The 8 canonical Ravatar emotion presets shared across 2.5D and 3D backends.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VrmExpressionId {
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

impl VrmExpressionId {
    /// Ordered list of all 8 Ravatar expression presets.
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

    /// Parses a lowercase preset name.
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

    /// Built-in default VRM 1.0 weight/head/blush recipe when `model3d.yaml` does not override it.
    #[must_use]
    pub fn default_recipe(self) -> ExpressionRecipe3d {
        let mut weights = BTreeMap::new();
        let mut head_delta_deg = [0.0, 0.0, 0.0];
        let mut cheek_blush = None;

        match self {
            Self::Normal => {}
            Self::Smile => {
                weights.insert("happy".to_owned(), 0.9);
                cheek_blush = Some(0.55);
            }
            Self::Tsun => {
                weights.insert("angry".to_owned(), 0.35);
                weights.insert("sad".to_owned(), 0.15);
                head_delta_deg = [10.0, -4.0, -5.0];
                cheek_blush = Some(0.5);
            }
            Self::Shy => {
                weights.insert("relaxed".to_owned(), 0.45);
                head_delta_deg = [4.0, -8.0, 5.0];
                cheek_blush = Some(1.0);
            }
            Self::Wink => {
                weights.insert("blinkLeft".to_owned(), 1.0);
                weights.insert("happy".to_owned(), 0.45);
                head_delta_deg = [0.0, 0.0, 6.0];
            }
            Self::Surprised => {
                weights.insert("surprised".to_owned(), 0.95);
            }
            Self::Angry => {
                weights.insert("angry".to_owned(), 0.95);
            }
            Self::Sleepy => {
                weights.insert("blink".to_owned(), 0.65);
                weights.insert("relaxed".to_owned(), 0.4);
                head_delta_deg = [0.0, -5.0, -8.0];
            }
        }

        ExpressionRecipe3d {
            weights,
            head_delta_deg,
            cheek_blush,
        }
    }
}

/// Five-vowel VRM 1.0 mouth viseme weights (`aa`, `ih`, `ou`, `ee`, `oh`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VrmVisemes {
    #[serde(default)]
    pub aa: f32,
    #[serde(default)]
    pub ih: f32,
    #[serde(default)]
    pub ou: f32,
    #[serde(default)]
    pub ee: f32,
    #[serde(default)]
    pub oh: f32,
}

impl VrmVisemes {
    /// Clamps every viseme weight to `[0.0, 1.0]`, replacing non-finite values with `0.0`.
    #[must_use]
    pub fn clamped(self) -> Self {
        let clean = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        Self {
            aa: clean(self.aa),
            ih: clean(self.ih),
            ou: clean(self.ou),
            ee: clean(self.ee),
            oh: clean(self.oh),
        }
    }

    /// Returns `true` if any viseme weight is strictly positive.
    #[must_use]
    pub fn is_active(self) -> bool {
        self.aa > 1e-4 || self.ih > 1e-4 || self.ou > 1e-4 || self.ee > 1e-4 || self.oh > 1e-4
    }
}

/// Synthesizes 5 VRM vowel visemes from Ravatar's legacy `{ open, form }` lip-sync parameters.
///
/// - `open` in `[0.0, 1.0]` controls overall jaw openness.
/// - `form` in `[-1.0, 1.0]` shifts from rounded (`oh`/`ou` when `< 0`) through open `aa`
///   to wide smile vowels (`ih`/`ee` when `> 0`).
#[must_use]
pub fn visemes_from_open_form(open: f32, form: f32) -> VrmVisemes {
    let o = if open.is_finite() {
        open.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if o <= 1e-4 {
        return VrmVisemes::default();
    }
    let f = if form.is_finite() {
        form.clamp(-1.0, 1.0)
    } else {
        0.0
    };

    if f < 0.0 {
        let r = -f;
        VrmVisemes {
            aa: o * (1.0 - r * 0.70),
            ih: 0.0,
            ou: o * r * 0.45,
            ee: 0.0,
            oh: o * r * 0.65,
        }
        .clamped()
    } else {
        let s = f;
        VrmVisemes {
            aa: o * (1.0 - s * 0.70),
            ih: o * s * 0.55,
            ou: 0.0,
            ee: o * s * 0.45,
            oh: 0.0,
        }
        .clamped()
    }
}

/// Evaluated expression weights and resulting per-mesh morph target weights for a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EvaluatedExpressions {
    pub weights: BTreeMap<String, f32>,
    pub mesh_morph_weights: Vec<Vec<f32>>,
}

/// Evaluates final VRM expression weights (honoring `is_binary` and VRM 1.0 `override*` rules)
/// and accumulates per-mesh morph target weights.
#[must_use]
pub fn evaluate_expressions(
    model: &VrmModelData,
    desired_weights: &BTreeMap<String, f32>,
) -> EvaluatedExpressions {
    let mut working: BTreeMap<String, f32> = BTreeMap::new();
    for (name, &w) in desired_weights {
        if w.is_finite() && w > 0.0 {
            working.insert(name.clone(), w.clamp(0.0, 1.0));
        }
    }

    // Fallback when a model provides only `blinkLeft`+`blinkRight` (no combined `blink`)
    // or only `blink` (no separate `blinkLeft`/`blinkRight`).
    if let Some(&blink_w) = working.get("blink")
        && !model.expressions.contains_key("blink")
    {
        for side in ["blinkLeft", "blinkRight"] {
            if model.expressions.contains_key(side) {
                let entry = working.entry(side.to_owned()).or_insert(0.0);
                *entry = entry.max(blink_w);
            }
        }
    }

    let mut blink_mul = 1.0_f32;
    let mut look_mul = 1.0_f32;
    let mut mouth_mul = 1.0_f32;

    for (name, def) in &model.expressions {
        let raw_w = working.get(name).copied().unwrap_or(0.0);
        if raw_w <= 0.0 {
            continue;
        }
        let effective_w = if def.is_binary {
            if raw_w >= 0.5 { 1.0 } else { 0.0 }
        } else {
            raw_w
        };
        if effective_w <= 0.0 {
            continue;
        }

        let is_blink = def.preset.is_some_and(ExpressionPreset::is_blink);
        let is_look = def.preset.is_some_and(ExpressionPreset::is_look_at);
        let is_mouth = def.preset.is_some_and(ExpressionPreset::is_mouth);

        if !is_blink {
            blink_mul = apply_override(blink_mul, def.override_blink, effective_w);
        }
        if !is_look {
            look_mul = apply_override(look_mul, def.override_look_at, effective_w);
        }
        if !is_mouth {
            mouth_mul = apply_override(mouth_mul, def.override_mouth, effective_w);
        }
    }

    let mut final_weights = BTreeMap::new();
    let mut mesh_morph_weights: Vec<Vec<f32>> = model
        .meshes
        .iter()
        .map(|mesh| {
            let max_targets = mesh
                .primitives
                .iter()
                .map(|p| p.morph_targets.len())
                .max()
                .unwrap_or(0);
            let mut weights = vec![0.0_f32; max_targets];
            for (i, &w) in mesh.default_morph_weights.iter().enumerate() {
                if i < weights.len() && w.is_finite() {
                    weights[i] = w.clamp(0.0, 1.0);
                }
            }
            weights
        })
        .collect();

    for (name, def) in &model.expressions {
        let mut w = working.get(name).copied().unwrap_or(0.0);
        if let Some(preset) = def.preset {
            if preset.is_blink() {
                w *= blink_mul;
            } else if preset.is_look_at() {
                w *= look_mul;
            } else if preset.is_mouth() {
                w *= mouth_mul;
            }
        }
        if def.is_binary {
            w = if w >= 0.5 { 1.0 } else { 0.0 };
        } else {
            w = w.clamp(0.0, 1.0);
        }
        final_weights.insert(name.clone(), w);

        if w <= 1e-6 {
            continue;
        }
        for bind in &def.morph_target_binds {
            let Some(mesh_idx) = model.nodes.get(bind.node).and_then(|n| n.mesh) else {
                continue;
            };
            if let Some(mesh_weights) = mesh_morph_weights.get_mut(mesh_idx)
                && let Some(slot) = mesh_weights.get_mut(bind.index)
            {
                *slot = (*slot + w * bind.weight).clamp(0.0, 1.0);
            }
        }
    }

    EvaluatedExpressions {
        weights: final_weights,
        mesh_morph_weights,
    }
}

fn apply_override(current_mul: f32, policy: ExpressionOverrideType, weight: f32) -> f32 {
    match policy {
        ExpressionOverrideType::None => current_mul,
        ExpressionOverrideType::Block => 0.0,
        ExpressionOverrideType::Blend => current_mul.min((1.0 - weight).clamp(0.0, 1.0)),
    }
}
