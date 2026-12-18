use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

use crate::schema::{Camera3dSpec, CameraFraming};
use crate::types::{HumanBone, VrmModelData};

/// Orbiting perspective camera with humanoid auto-framing and cursor ray-unprojection.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera3D {
    pub framing: CameraFraming,
    pub fov_deg: f32,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub target_offset: [f32; 3],
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            framing: CameraFraming::Bust,
            fov_deg: 28.0,
            yaw_deg: 0.0,
            pitch_deg: 4.0,
            distance: 1.35,
            target: [0.0, 1.35, 0.0],
            target_offset: [0.0, 0.0, 0.0],
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }
}

impl Camera3D {
    /// Computes an automatically framed camera from the character's humanoid landmarks
    /// and optional `model3d.yaml` camera specification.
    #[must_use]
    pub fn from_humanoid(model: &VrmModelData, spec: Option<&Camera3dSpec>) -> Self {
        let base_spec = spec.copied().unwrap_or_default();
        let (target, auto_distance) =
            framing_target_and_distance(model, base_spec.framing, base_spec.fov_deg);
        let distance = base_spec
            .distance
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(auto_distance)
            .clamp(0.25, 12.0);

        Self {
            framing: base_spec.framing,
            fov_deg: base_spec.fov_deg.clamp(10.0, 90.0),
            yaw_deg: base_spec.yaw_deg,
            pitch_deg: base_spec.pitch_deg.clamp(-80.0, 80.0),
            distance,
            target: target.to_array(),
            target_offset: base_spec.target_offset,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }

    /// Updates framing preset and recomputes target + distance while preserving FOV/angles.
    pub fn set_framing(&mut self, model: &VrmModelData, framing: CameraFraming) {
        self.framing = framing;
        let (target, distance) = framing_target_and_distance(model, framing, self.fov_deg);
        self.target = target.to_array();
        self.distance = distance.clamp(0.25, 12.0);
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    /// Resets the camera to `spec` (or humanoid `Bust` framing if `spec` is `None`).
    pub fn reset(&mut self, model: &VrmModelData, spec: Option<&Camera3dSpec>) {
        *self = Self::from_humanoid(model, spec);
    }

    /// Orbits the camera horizontally (`d_yaw_deg`) and vertically (`d_pitch_deg`).
    pub fn orbit(&mut self, d_yaw_deg: f32, d_pitch_deg: f32) {
        if d_yaw_deg.is_finite() {
            self.yaw_deg = (self.yaw_deg + d_yaw_deg).rem_euclid(360.0);
            if self.yaw_deg > 180.0 {
                self.yaw_deg -= 360.0;
            }
        }
        if d_pitch_deg.is_finite() {
            self.pitch_deg = (self.pitch_deg + d_pitch_deg).clamp(-80.0, 80.0);
        }
    }

    /// Scales camera distance multiplicatively (`scale > 1.0` zooms out, `< 1.0` zooms in).
    pub fn dolly(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            self.distance = (self.distance * scale).clamp(0.25, 12.0);
        }
    }

    /// Translates the look target in camera-relative horizontal/vertical space.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() {
            self.pan_x = (self.pan_x + dx).clamp(-2.0, 2.0);
        }
        if dy.is_finite() {
            self.pan_y = (self.pan_y + dy).clamp(-2.0, 2.0);
        }
    }

    /// Returns the world-space look target including offset and pan.
    #[must_use]
    pub fn focus_point(&self) -> Vec3 {
        let base = Vec3::from_array(self.target) + Vec3::from_array(self.target_offset);
        let yaw = self.yaw_deg.to_radians();
        let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
        base + right * self.pan_x + Vec3::Y * self.pan_y
    }

    /// Returns the world-space camera eye position on the orbit sphere.
    #[must_use]
    pub fn eye_position(&self) -> Vec3 {
        let focus = self.focus_point();
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.to_radians();
        let cp = pitch.cos();
        let offset = Vec3::new(
            self.distance * cp * yaw.sin(),
            self.distance * pitch.sin(),
            self.distance * cp * yaw.cos(),
        );
        focus + offset
    }

    /// Computes the right-handed view matrix looking at [`Self::focus_point`].
    #[must_use]
    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.eye_position(), self.focus_point(), Vec3::Y)
    }

    /// Computes the right-handed `wgpu` perspective projection matrix (`[0, 1]` NDC Z).
    #[must_use]
    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        let fov_rad = self.fov_deg.clamp(10.0, 90.0).to_radians();
        Mat4::perspective_rh(fov_rad, aspect.max(0.01), 0.05, 50.0)
    }

    /// Intersects a screen NDC ray (`[-1, 1]` left->right, bottom->top) against the camera-facing
    /// head plane, then projects `plane_distance_from_head` meters toward the viewer for 3D LookAt.
    #[must_use]
    pub fn unproject_look_target(
        &self,
        ndc_xy: [f32; 2],
        aspect: f32,
        plane_distance_from_head: f32,
        head_pos: Vec3,
    ) -> Vec3 {
        let vp = self.projection_matrix(aspect) * self.view_matrix();
        let inv_vp = vp.inverse();
        let ndc_x = ndc_xy[0].clamp(-1.0, 1.0);
        let ndc_y = ndc_xy[1].clamp(-1.0, 1.0);

        let near = inv_vp.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
        let far = inv_vp.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
        let dir = (far - near).normalize_or(Vec3::NEG_Z);
        let view_forward = (self.focus_point() - self.eye_position()).normalize_or(Vec3::NEG_Z);

        let denom = dir.dot(view_forward);
        let hit_on_head_plane = if denom.abs() > 1e-4 {
            let t = (head_pos - near).dot(view_forward) / denom;
            if t.is_finite() && t > 0.0 {
                near + dir * t
            } else {
                head_pos
            }
        } else {
            head_pos
        };
        hit_on_head_plane - view_forward * plane_distance_from_head.max(0.1)
    }
}

fn framing_target_and_distance(
    model: &VrmModelData,
    framing: CameraFraming,
    fov_deg: f32,
) -> (Vec3, f32) {
    let head_pos = model
        .humanoid
        .bone_rest_world_pos(HumanBone::Head)
        .unwrap_or_else(|| Vec3::new(0.0, model.bounds_max.y - 0.20, 0.0));
    let chest_pos = model
        .humanoid
        .bone_rest_world_pos(HumanBone::UpperChest)
        .or_else(|| model.humanoid.bone_rest_world_pos(HumanBone::Chest))
        .or_else(|| model.humanoid.bone_rest_world_pos(HumanBone::Spine))
        .unwrap_or_else(|| Vec3::new(head_pos.x, head_pos.y - 0.26, head_pos.z));
    let hips_pos = model
        .humanoid
        .bone_rest_world_pos(HumanBone::Hips)
        .unwrap_or_else(|| {
            Vec3::new(
                head_pos.x,
                (model.bounds_min.y + model.bounds_max.y) * 0.5,
                head_pos.z,
            )
        });

    let top_y = model.bounds_max.y.max(head_pos.y + 0.18);
    let bot_y = model.bounds_min.y.min(hips_pos.y - 0.60);
    let center_x = head_pos.x;
    let center_z = head_pos.z;

    let (target_y, visible_height) = match framing {
        CameraFraming::Face => {
            let h = (top_y - (head_pos.y - 0.12)).max(0.35);
            (head_pos.y + 0.05, h)
        }
        CameraFraming::Bust => {
            let h = (top_y - (chest_pos.y - 0.12)).max(0.55);
            (chest_pos.y * 0.35 + (head_pos.y + 0.06) * 0.65, h)
        }
        CameraFraming::Waist => {
            let h = (top_y - hips_pos.y + 0.18).max(0.85);
            ((hips_pos.y + top_y) * 0.5, h)
        }
        CameraFraming::Full => {
            let h = ((top_y - bot_y) * 1.12).max(1.20);
            ((bot_y + top_y) * 0.5, h)
        }
    };

    let half_fov = (fov_deg.clamp(10.0, 90.0) * 0.5).to_radians();
    let distance = (visible_height * 0.5) / half_fov.tan().max(0.05);
    (Vec3::new(center_x, target_y, center_z), distance)
}
