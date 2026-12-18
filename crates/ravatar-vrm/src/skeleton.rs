use glam::{Mat4, Quat, Vec3};

use crate::error::VrmError;
use crate::types::{ConstraintKind, NodeConstraint, VrmModelData, VrmNode, VrmSkin};

/// Mutable local TRS transform for a scene graph node during frame evaluation.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LocalTransform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl LocalTransform {
    /// Initializes a `LocalTransform` from a node's rest pose.
    #[must_use]
    pub const fn from_node(node: &VrmNode) -> Self {
        Self {
            translation: node.translation,
            rotation: node.rotation,
            scale: node.scale,
        }
    }

    /// Converts this TRS transform into a 4x4 homogeneous matrix.
    #[must_use]
    pub fn to_mat4(self) -> Mat4 {
        let rot = if self.rotation.is_finite() && self.rotation.length_squared() > 1e-8 {
            self.rotation.normalize()
        } else {
            Quat::IDENTITY
        };
        Mat4::from_scale_rotation_translation(self.scale, rot, self.translation)
    }
}

/// Computes a parent-before-child topological ordering of `nodes` and rejects cycles.
pub fn compute_topo_order(nodes: &[VrmNode]) -> Result<Vec<usize>, VrmError> {
    let mut state = vec![0u8; nodes.len()];
    let mut order = Vec::with_capacity(nodes.len());

    fn visit(
        idx: usize,
        nodes: &[VrmNode],
        state: &mut [u8],
        order: &mut Vec<usize>,
    ) -> Result<(), VrmError> {
        match state[idx] {
            2 => return Ok(()),
            1 => return Err(VrmError::CyclicNodeHierarchy { node: idx }),
            _ => {}
        }
        state[idx] = 1;
        if let Some(parent) = nodes[idx].parent {
            if parent >= nodes.len() {
                return Err(VrmError::InvalidNodeIndex {
                    context: "node.parent",
                    index: parent,
                    node_count: nodes.len(),
                });
            }
            visit(parent, nodes, state, order)?;
        }
        state[idx] = 2;
        order.push(idx);
        Ok(())
    }

    for idx in 0..nodes.len() {
        visit(idx, nodes, &mut state, &mut order)?;
    }
    Ok(order)
}

/// Evaluates world matrices for every node in `topo_order`.
pub fn compute_world_transforms(
    nodes: &[VrmNode],
    topo_order: &[usize],
    locals: &[LocalTransform],
    out_world: &mut [Mat4],
) {
    for &idx in topo_order {
        let local_mat = locals[idx].to_mat4();
        let world = match nodes[idx].parent {
            Some(parent) => out_world[parent] * local_mat,
            None => local_mat,
        };
        out_world[idx] = if world.is_finite() {
            world
        } else {
            Mat4::IDENTITY
        };
    }
}

/// Recomputes world matrices for `root` and all its descendants.
pub fn update_subtree_world_transforms(
    nodes: &[VrmNode],
    root: usize,
    locals: &[LocalTransform],
    out_world: &mut [Mat4],
) {
    let mut stack = vec![root];
    while let Some(idx) = stack.pop() {
        let local_mat = locals[idx].to_mat4();
        let world = match nodes[idx].parent {
            Some(parent) => out_world[parent] * local_mat,
            None => local_mat,
        };
        out_world[idx] = if world.is_finite() {
            world
        } else {
            Mat4::IDENTITY
        };
        for &child in &nodes[idx].children {
            stack.push(child);
        }
    }
}

/// Converts a canonical character-space rotation (`+X` left, `+Y` up, `+Z` forward)
/// into raw local bone space using rest-pose world rotations.
///
/// Satisfies `L_raw(b) = W_rest(parent)^-1 * R_norm * W_rest(b)`, ensuring VRM 1.0,
/// VRM 0.x (`Ry(PI)` normalized), and non-identity bind poses rotate identically.
#[must_use]
pub fn normalized_to_raw_local_rotation(
    model: &VrmModelData,
    node_idx: usize,
    norm_rotation: Quat,
) -> Quat {
    let rest_world = model
        .humanoid
        .rest_world_rotations
        .get(node_idx)
        .copied()
        .unwrap_or(Quat::IDENTITY);
    let parent_rest_world = model
        .nodes
        .get(node_idx)
        .and_then(|n| n.parent)
        .and_then(|p| model.humanoid.rest_world_rotations.get(p).copied())
        .unwrap_or(Quat::IDENTITY);

    let norm = if norm_rotation.is_finite() && norm_rotation.length_squared() > 1e-8 {
        norm_rotation.normalize()
    } else {
        Quat::IDENTITY
    };
    (parent_rest_world.conjugate() * norm * rest_world).normalize()
}

/// Extracts world position and rotation from a 4x4 matrix safely.
#[must_use]
pub fn world_pos_rot(mat: Mat4) -> (Vec3, Quat) {
    let (_, rot, pos) = mat.to_scale_rotation_translation();
    let rot = if rot.is_finite() && rot.length_squared() > 1e-8 {
        rot.normalize()
    } else {
        Quat::IDENTITY
    };
    let pos = if pos.is_finite() { pos } else { Vec3::ZERO };
    (pos, rot)
}

/// Applies `VRMC_node_constraint` (`roll`, `aim`, `rotation`) in declaration order
/// and refreshes world transforms.
pub fn evaluate_constraints(
    model: &VrmModelData,
    constraints: &[NodeConstraint],
    locals: &mut [LocalTransform],
    world_transforms: &mut [Mat4],
) {
    if constraints.is_empty() {
        return;
    }
    for constraint in constraints {
        let dst = constraint.node;
        if dst >= model.nodes.len() {
            continue;
        }
        let dst_rest_local = model.nodes[dst].rotation;
        match constraint.kind {
            ConstraintKind::Rotation { source, weight } => {
                if source >= model.nodes.len() {
                    continue;
                }
                let w = weight.clamp(0.0, 1.0);
                let src_rest_local = model.nodes[source].rotation;
                let src_delta = (src_rest_local.conjugate() * locals[source].rotation).normalize();
                let src_delta = if src_delta.w < 0.0 {
                    -src_delta
                } else {
                    src_delta
                };
                let weighted = Quat::IDENTITY.slerp(src_delta, w).normalize();
                locals[dst].rotation = (dst_rest_local * weighted).normalize();
            }
            ConstraintKind::Roll {
                source,
                roll_axis,
                weight,
            } => {
                if source >= model.nodes.len() {
                    continue;
                }
                let w = weight.clamp(0.0, 1.0);
                let src_rest_local = model.nodes[source].rotation;
                let delta = (src_rest_local.conjugate() * locals[source].rotation).normalize();
                let axis = roll_axis.unit();
                let proj = axis * delta.xyz().dot(axis);
                let mut twist = Quat::from_xyzw(proj.x, proj.y, proj.z, delta.w);
                if twist.length_squared() <= 1e-10 {
                    twist = Quat::IDENTITY;
                } else {
                    twist = twist.normalize();
                    if twist.w < 0.0 {
                        twist = -twist;
                    }
                }
                let weighted = Quat::IDENTITY.slerp(twist, w).normalize();
                locals[dst].rotation = (dst_rest_local * weighted).normalize();
            }
            ConstraintKind::Aim {
                source,
                aim_axis,
                weight,
            } => {
                if source >= model.nodes.len() {
                    continue;
                }
                let w = weight.clamp(0.0, 1.0);
                let dst_pos = world_transforms[dst].w_axis.truncate();
                let src_pos = world_transforms[source].w_axis.truncate();
                let dir_world = (src_pos - dst_pos).normalize_or_zero();
                if dir_world.length_squared() <= 1e-8 {
                    continue;
                }
                let parent_world_rot = match model.nodes[dst].parent {
                    Some(p) => world_pos_rot(world_transforms[p]).1,
                    None => Quat::IDENTITY,
                };
                let rest_aim_in_parent = (dst_rest_local * aim_axis.unit()).normalize_or_zero();
                let target_in_parent =
                    (parent_world_rot.conjugate() * dir_world).normalize_or_zero();
                if rest_aim_in_parent.length_squared() <= 1e-8
                    || target_in_parent.length_squared() <= 1e-8
                {
                    continue;
                }
                let aim_delta = Quat::from_rotation_arc(rest_aim_in_parent, target_in_parent);
                let full_target = (aim_delta * dst_rest_local).normalize();
                locals[dst].rotation = dst_rest_local.slerp(full_target, w).normalize();
            }
        }
        update_subtree_world_transforms(&model.nodes, dst, locals, world_transforms);
    }
}

/// Computes linear blend skinning joint matrices (`world[joint] * inverse_bind_matrix[j]`).
pub fn compute_skin_matrices(
    skins: &[VrmSkin],
    world_transforms: &[Mat4],
    out_skins: &mut Vec<Vec<Mat4>>,
) {
    if out_skins.len() != skins.len() {
        out_skins.resize_with(skins.len(), Vec::new);
    }
    for (skin, dst) in skins.iter().zip(out_skins.iter_mut()) {
        dst.clear();
        dst.reserve(skin.joints.len());
        for (j_idx, &joint_node) in skin.joints.iter().enumerate() {
            let world = world_transforms
                .get(joint_node)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let ibm = skin
                .inverse_bind_matrices
                .get(j_idx)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            let mat = world * ibm;
            dst.push(if mat.is_finite() { mat } else { Mat4::IDENTITY });
        }
    }
}
