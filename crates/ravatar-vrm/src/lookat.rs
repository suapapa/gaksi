use glam::{EulerRot, Quat, Vec3};

use crate::types::{ExpressionPreset, LookAtConfig, LookAtRangeMap, LookAtType};

/// Output of 3D eye LookAt evaluation for either `bone` or `expression` mode.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LookAtOutput {
    pub left_eye_norm_rot: Option<Quat>,
    pub right_eye_norm_rot: Option<Quat>,
    pub expr_weights: [(ExpressionPreset, f32); 4],
}

/// Evaluates VRM 1.0 `lookAt` toward `target_world` in either `bone` or `expression` mode.
///
/// `head_rest_world_rot` maps raw node orientation to canonical `+Z` forward, `+X` left,
/// `+Y` up space so VRM 0.x and arbitrary bind poses behave identically to VRM 1.0.
#[must_use]
pub fn compute_look_at(
    config: &LookAtConfig,
    has_eye_bones: bool,
    head_world_pos: Vec3,
    head_world_rot: Quat,
    head_rest_world_rot: Quat,
    target_world: Vec3,
) -> LookAtOutput {
    let head_canonical_rot = (head_world_rot * head_rest_world_rot.conjugate()).normalize();
    let origin_world = head_world_pos + head_canonical_rot * config.offset_from_head_bone;
    let dir_world = (target_world - origin_world).normalize_or(head_canonical_rot * Vec3::Z);
    let local_dir = (head_canonical_rot.conjugate() * dir_world).normalize_or(Vec3::Z);

    // +X = character left (positive yaw), +Y = up (positive pitch), +Z = forward.
    let yaw_deg = local_dir.x.atan2(local_dir.z).to_degrees();
    let pitch_deg = local_dir
        .y
        .atan2(local_dir.x.hypot(local_dir.z))
        .to_degrees();

    let pitch_deg_mapped = if pitch_deg >= 0.0 {
        eval_range(pitch_deg, config.vertical_up)
    } else {
        -eval_range(-pitch_deg, config.vertical_down)
    };

    if config.look_at_type == LookAtType::Bone && has_eye_bones {
        // Looking left (yaw > 0): LeftEye moves outward, RightEye moves inward.
        // Looking right (yaw < 0): LeftEye moves inward, RightEye moves outward.
        let left_yaw_deg = if yaw_deg >= 0.0 {
            eval_range(yaw_deg, config.horizontal_outer)
        } else {
            -eval_range(-yaw_deg, config.horizontal_inner)
        };
        let right_yaw_deg = if yaw_deg >= 0.0 {
            eval_range(yaw_deg, config.horizontal_inner)
        } else {
            -eval_range(-yaw_deg, config.horizontal_outer)
        };

        let left_rot = Quat::from_euler(
            EulerRot::YXZ,
            left_yaw_deg.to_radians(),
            -pitch_deg_mapped.to_radians(),
            0.0,
        );
        let right_rot = Quat::from_euler(
            EulerRot::YXZ,
            right_yaw_deg.to_radians(),
            -pitch_deg_mapped.to_radians(),
            0.0,
        );

        LookAtOutput {
            left_eye_norm_rot: Some(left_rot.normalize()),
            right_eye_norm_rot: Some(right_rot.normalize()),
            expr_weights: [
                (ExpressionPreset::LookLeft, 0.0),
                (ExpressionPreset::LookRight, 0.0),
                (ExpressionPreset::LookUp, 0.0),
                (ExpressionPreset::LookDown, 0.0),
            ],
        }
    } else {
        let left_w = if yaw_deg > 0.0 {
            eval_range(yaw_deg, config.horizontal_outer).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let right_w = if yaw_deg < 0.0 {
            eval_range(-yaw_deg, config.horizontal_outer).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let up_w = if pitch_deg > 0.0 {
            eval_range(pitch_deg, config.vertical_up).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let down_w = if pitch_deg < 0.0 {
            eval_range(-pitch_deg, config.vertical_down).clamp(0.0, 1.0)
        } else {
            0.0
        };

        LookAtOutput {
            left_eye_norm_rot: None,
            right_eye_norm_rot: None,
            expr_weights: [
                (ExpressionPreset::LookLeft, left_w),
                (ExpressionPreset::LookRight, right_w),
                (ExpressionPreset::LookUp, up_w),
                (ExpressionPreset::LookDown, down_w),
            ],
        }
    }
}

fn eval_range(angle_abs_deg: f32, map: LookAtRangeMap) -> f32 {
    let max_in = if map.input_max_value.is_finite() && map.input_max_value > 1e-3 {
        map.input_max_value
    } else {
        90.0
    };
    let scale = if map.output_scale.is_finite() {
        map.output_scale
    } else {
        1.0
    };
    (angle_abs_deg.abs() / max_in).clamp(0.0, 1.0) * scale
}
