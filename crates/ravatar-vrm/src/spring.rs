use glam::{Mat4, Quat, Vec3};

use crate::skeleton::{LocalTransform, update_subtree_world_transforms, world_pos_rot};
use crate::types::{ColliderShape, VrmModelData};

#[derive(Copy, Clone, Debug)]
struct SpringSegmentRuntime {
    node: usize,
    bone_length: f32,
    bone_axis_local: Vec3,
    hit_radius: f32,
    stiffness: f32,
    gravity_power: f32,
    gravity_dir: Vec3,
    drag_force: f32,
    prev_tail: Vec3,
    curr_tail: Vec3,
}

#[derive(Clone, Debug)]
struct SpringChainRuntime {
    center: Option<usize>,
    collider_indices: Vec<usize>,
    segments: Vec<SpringSegmentRuntime>,
}

#[derive(Copy, Clone, Debug)]
enum WorldCollider {
    Sphere { center: Vec3, radius: f32 },
    Capsule { head: Vec3, tail: Vec3, radius: f32 },
}

/// Stateful 4-substep Verlet SpringBone solver with sphere and capsule collision handling.
#[derive(Clone, Debug, Default)]
pub struct SpringBoneState {
    chains: Vec<SpringChainRuntime>,
    world_colliders: Vec<WorldCollider>,
}

impl SpringBoneState {
    /// Initializes Verlet tail positions in rest pose from `model`.
    #[must_use]
    pub fn from_model(model: &VrmModelData) -> Self {
        let mut chains = Vec::with_capacity(model.spring_bone.chains.len());

        for chain in &model.spring_bone.chains {
            if chain.joints.is_empty() {
                continue;
            }
            let center_inv = chain.center.and_then(|c_idx| {
                let pos = model.humanoid.rest_world_positions.get(c_idx).copied()?;
                let rot = model.humanoid.rest_world_rotations.get(c_idx).copied()?;
                Some(Mat4::from_rotation_translation(rot, pos).inverse())
            });

            let mut collider_indices = Vec::new();
            for &group_idx in &chain.collider_groups {
                if let Some(group) = model.spring_bone.collider_groups.get(group_idx) {
                    for &c_idx in &group.colliders {
                        if c_idx < model.spring_bone.colliders.len()
                            && !collider_indices.contains(&c_idx)
                        {
                            collider_indices.push(c_idx);
                        }
                    }
                }
            }

            let mut segments = Vec::new();
            if chain.joints.len() >= 2 {
                for pair in chain.joints.windows(2) {
                    let head = pair[0];
                    let tail = pair[1];
                    let Some(head_pos) =
                        model.humanoid.rest_world_positions.get(head.node).copied()
                    else {
                        continue;
                    };
                    let Some(tail_pos) =
                        model.humanoid.rest_world_positions.get(tail.node).copied()
                    else {
                        continue;
                    };
                    let head_rot = model
                        .humanoid
                        .rest_world_rotations
                        .get(head.node)
                        .copied()
                        .unwrap_or(Quat::IDENTITY);
                    let rest_vec = tail_pos - head_pos;
                    let bone_length = rest_vec.length();
                    if !bone_length.is_finite() || bone_length < 1e-5 {
                        continue;
                    }
                    let bone_axis_local =
                        (head_rot.conjugate() * rest_vec).normalize_or(Vec3::NEG_Y);
                    let stored_tail = match center_inv {
                        Some(inv) => inv.transform_point3(tail_pos),
                        None => tail_pos,
                    };
                    segments.push(SpringSegmentRuntime {
                        node: head.node,
                        bone_length,
                        bone_axis_local,
                        hit_radius: head.hit_radius.max(0.0),
                        stiffness: head.stiffness.max(0.0),
                        gravity_power: head.gravity_power,
                        gravity_dir: head.gravity_dir.normalize_or(Vec3::NEG_Y),
                        drag_force: head.drag_force.clamp(0.0, 1.0),
                        prev_tail: stored_tail,
                        curr_tail: stored_tail,
                    });
                }
            } else if let Some(offset) = chain.virtual_tail_offset {
                let head = chain.joints[0];
                let bone_length = offset.length();
                if bone_length.is_finite()
                    && bone_length >= 1e-5
                    && let Some(head_pos) =
                        model.humanoid.rest_world_positions.get(head.node).copied()
                {
                    let head_rot = model
                        .humanoid
                        .rest_world_rotations
                        .get(head.node)
                        .copied()
                        .unwrap_or(Quat::IDENTITY);
                    let bone_axis_local = offset.normalize_or(Vec3::NEG_Y);
                    let tail_pos = head_pos + (head_rot * bone_axis_local) * bone_length;
                    let stored_tail = match center_inv {
                        Some(inv) => inv.transform_point3(tail_pos),
                        None => tail_pos,
                    };
                    segments.push(SpringSegmentRuntime {
                        node: head.node,
                        bone_length,
                        bone_axis_local,
                        hit_radius: head.hit_radius.max(0.0),
                        stiffness: head.stiffness.max(0.0),
                        gravity_power: head.gravity_power,
                        gravity_dir: head.gravity_dir.normalize_or(Vec3::NEG_Y),
                        drag_force: head.drag_force.clamp(0.0, 1.0),
                        prev_tail: stored_tail,
                        curr_tail: stored_tail,
                    });
                }
            }

            if !segments.is_empty() {
                chains.push(SpringChainRuntime {
                    center: chain.center,
                    collider_indices,
                    segments,
                });
            }
        }

        let world_colliders = vec![
            WorldCollider::Sphere {
                center: Vec3::ZERO,
                radius: 0.0,
            };
            model.spring_bone.colliders.len()
        ];

        Self {
            chains,
            world_colliders,
        }
    }

    /// Resets all spring chains back to their current FK rest pose.
    pub fn reset_to_rest(
        &mut self,
        model: &VrmModelData,
        locals: &mut [LocalTransform],
        world_transforms: &mut [Mat4],
    ) {
        for chain in &mut self.chains {
            let center_inv = chain
                .center
                .and_then(|c| world_transforms.get(c).copied())
                .map(|m| m.inverse());
            for seg in &mut chain.segments {
                locals[seg.node].rotation = model.nodes[seg.node].rotation;
                update_subtree_world_transforms(&model.nodes, seg.node, locals, world_transforms);
                let (head_pos, head_rot) = world_pos_rot(world_transforms[seg.node]);
                let rest_tail = head_pos + (head_rot * seg.bone_axis_local) * seg.bone_length;
                let stored = match center_inv {
                    Some(inv) => inv.transform_point3(rest_tail),
                    None => rest_tail,
                };
                seg.prev_tail = stored;
                seg.curr_tail = stored;
            }
        }
    }

    /// Advances all SpringBone chains by `dt_raw` seconds using 4 Verlet substeps.
    #[expect(
        clippy::too_many_arguments,
        reason = "SpringBone simulation step reads explicit physics parameters without hidden state"
    )]
    pub fn step(
        &mut self,
        model: &VrmModelData,
        dt_raw: f32,
        wind_world: Vec3,
        physics_scale: f32,
        hair_scale: f32,
        enabled: bool,
        locals: &mut [LocalTransform],
        world_transforms: &mut [Mat4],
    ) {
        if self.chains.is_empty() {
            return;
        }
        if !enabled {
            self.reset_to_rest(model, locals, world_transforms);
            return;
        }
        if !dt_raw.is_finite() || dt_raw <= 0.0 {
            self.apply_current_tails(model, locals, world_transforms);
            return;
        }

        let dt = dt_raw.clamp(0.0, 0.05);
        const SUBSTEPS: usize = 4;
        let dt_sub = dt / (SUBSTEPS as f32);
        let phys_mul = if physics_scale.is_finite() {
            physics_scale.clamp(0.0, 4.0)
        } else {
            1.0
        };
        let hair_mul = if hair_scale.is_finite() {
            hair_scale.clamp(0.0, 4.0)
        } else {
            1.0
        };
        let wind = if wind_world.is_finite() {
            wind_world
        } else {
            Vec3::ZERO
        };

        self.refresh_world_colliders(model, world_transforms);

        for _ in 0..SUBSTEPS {
            for chain in &mut self.chains {
                let (center_mat, center_inv) = match chain.center {
                    Some(c_idx) if c_idx < world_transforms.len() => {
                        let m = world_transforms[c_idx];
                        (Some(m), Some(m.inverse()))
                    }
                    _ => (None, None),
                };

                for seg in &mut chain.segments {
                    let head_pos = world_transforms[seg.node].w_axis.truncate();
                    let parent_world_rot = match model.nodes[seg.node].parent {
                        Some(p) => world_pos_rot(world_transforms[p]).1,
                        None => Quat::IDENTITY,
                    };
                    let rest_local_rot = model.nodes[seg.node].rotation;
                    let rest_dir_world = (parent_world_rot * rest_local_rot * seg.bone_axis_local)
                        .normalize_or(Vec3::NEG_Y);

                    let curr_w = match center_mat {
                        Some(m) => m.transform_point3(seg.curr_tail),
                        None => seg.curr_tail,
                    };
                    let prev_w = match center_mat {
                        Some(m) => m.transform_point3(seg.prev_tail),
                        None => seg.prev_tail,
                    };

                    let inertia = (curr_w - prev_w) * (1.0 - seg.drag_force);
                    let stiffness_force = rest_dir_world * (seg.stiffness * phys_mul * dt_sub);
                    let external_force =
                        (seg.gravity_dir * seg.gravity_power + wind * hair_mul) * dt_sub;

                    let mut next_w = curr_w + inertia + stiffness_force + external_force;
                    if !next_w.is_finite() {
                        next_w = head_pos + rest_dir_world * seg.bone_length;
                    }

                    // Enforce segment length and resolve sphere/capsule collider penetrations iteratively.
                    next_w = head_pos
                        + (next_w - head_pos).normalize_or(rest_dir_world) * seg.bone_length;

                    for _ in 0..3 {
                        for &col_idx in &chain.collider_indices {
                            if let Some(&col) = self.world_colliders.get(col_idx) {
                                next_w = push_out_of_collider(next_w, seg.hit_radius, col);
                            }
                        }
                        next_w = head_pos
                            + (next_w - head_pos).normalize_or(rest_dir_world) * seg.bone_length;
                    }

                    let stored_curr = match center_inv {
                        Some(inv) => inv.transform_point3(curr_w),
                        None => curr_w,
                    };
                    let stored_next = match center_inv {
                        Some(inv) => inv.transform_point3(next_w),
                        None => next_w,
                    };
                    seg.prev_tail = stored_curr;
                    seg.curr_tail = stored_next;

                    orient_segment_to_tail(
                        model,
                        seg.node,
                        head_pos,
                        next_w,
                        parent_world_rot,
                        rest_local_rot,
                        rest_dir_world,
                        locals,
                        world_transforms,
                    );
                }
            }
        }
    }

    /// Orients joints to match the current `curr_tail` positions without advancing physics time.
    fn apply_current_tails(
        &mut self,
        model: &VrmModelData,
        locals: &mut [LocalTransform],
        world_transforms: &mut [Mat4],
    ) {
        for chain in &mut self.chains {
            let (center_mat, center_inv) = match chain.center {
                Some(c_idx) if c_idx < world_transforms.len() => {
                    let m = world_transforms[c_idx];
                    (Some(m), Some(m.inverse()))
                }
                _ => (None, None),
            };
            for seg in &mut chain.segments {
                let head_pos = world_transforms[seg.node].w_axis.truncate();
                let parent_world_rot = match model.nodes[seg.node].parent {
                    Some(p) => world_pos_rot(world_transforms[p]).1,
                    None => Quat::IDENTITY,
                };
                let rest_local_rot = model.nodes[seg.node].rotation;
                let rest_dir_world = (parent_world_rot * rest_local_rot * seg.bone_axis_local)
                    .normalize_or(Vec3::NEG_Y);
                let curr_w = match center_mat {
                    Some(m) => m.transform_point3(seg.curr_tail),
                    None => seg.curr_tail,
                };
                let clamped_w =
                    head_pos + (curr_w - head_pos).normalize_or(rest_dir_world) * seg.bone_length;
                seg.curr_tail = match center_inv {
                    Some(inv) => inv.transform_point3(clamped_w),
                    None => clamped_w,
                };
                orient_segment_to_tail(
                    model,
                    seg.node,
                    head_pos,
                    clamped_w,
                    parent_world_rot,
                    rest_local_rot,
                    rest_dir_world,
                    locals,
                    world_transforms,
                );
            }
        }
    }

    fn refresh_world_colliders(&mut self, model: &VrmModelData, world_transforms: &[Mat4]) {
        self.world_colliders.clear();
        for col in &model.spring_bone.colliders {
            let mat = world_transforms
                .get(col.node)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let (scale, _, _) = mat.to_scale_rotation_translation();
            let scale_max = scale.abs().max_element().max(1e-4);
            let world_col = match col.shape {
                ColliderShape::Sphere { offset, radius } => WorldCollider::Sphere {
                    center: mat.transform_point3(offset),
                    radius: radius * scale_max,
                },
                ColliderShape::Capsule {
                    offset,
                    tail,
                    radius,
                } => WorldCollider::Capsule {
                    head: mat.transform_point3(offset),
                    tail: mat.transform_point3(tail),
                    radius: radius * scale_max,
                },
            };
            self.world_colliders.push(world_col);
        }
    }

    /// Returns current world-space tail positions of every active spring segment for diagnostics/tests.
    #[must_use]
    pub fn tail_world_positions(&self, world_transforms: &[Mat4]) -> Vec<(usize, Vec3, f32)> {
        let mut out = Vec::new();
        for chain in &self.chains {
            let center_mat = chain.center.and_then(|c| world_transforms.get(c).copied());
            for seg in &chain.segments {
                let tail_w = match center_mat {
                    Some(m) => m.transform_point3(seg.curr_tail),
                    None => seg.curr_tail,
                };
                out.push((seg.node, tail_w, seg.bone_length));
            }
        }
        out
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Internal rotation alignment helper taking explicit precomputed parent/rest transforms"
)]
fn orient_segment_to_tail(
    model: &VrmModelData,
    node: usize,
    head_pos: Vec3,
    tail_pos: Vec3,
    parent_world_rot: Quat,
    rest_local_rot: Quat,
    rest_dir_world: Vec3,
    locals: &mut [LocalTransform],
    world_transforms: &mut [Mat4],
) {
    let aim_world = (tail_pos - head_pos).normalize_or(rest_dir_world);
    let delta_world = Quat::from_rotation_arc(rest_dir_world, aim_world);
    let new_world_rot = (delta_world * (parent_world_rot * rest_local_rot)).normalize();
    locals[node].rotation = (parent_world_rot.conjugate() * new_world_rot).normalize();
    update_subtree_world_transforms(&model.nodes, node, locals, world_transforms);
}

fn push_out_of_collider(pos: Vec3, hit_radius: f32, collider: WorldCollider) -> Vec3 {
    match collider {
        WorldCollider::Sphere { center, radius } => {
            let min_dist = radius + hit_radius;
            let diff = pos - center;
            let dist = diff.length();
            if dist < min_dist {
                let dir = if dist > 1e-6 { diff / dist } else { Vec3::Y };
                center + dir * min_dist
            } else {
                pos
            }
        }
        WorldCollider::Capsule { head, tail, radius } => {
            let ab = tail - head;
            let ab_len_sq = ab.length_squared();
            let t = if ab_len_sq > 1e-10 {
                ((pos - head).dot(ab) / ab_len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let closest = head + ab * t;
            let min_dist = radius + hit_radius;
            let diff = pos - closest;
            let dist = diff.length();
            if dist < min_dist {
                let dir = if dist > 1e-6 { diff / dist } else { Vec3::Y };
                closest + dir * min_dist
            } else {
                pos
            }
        }
    }
}
