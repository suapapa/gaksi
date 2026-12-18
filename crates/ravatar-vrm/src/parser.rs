use std::collections::{BTreeMap, HashMap};

use glam::{Mat4, Quat, Vec3};
use serde_json::Value;

use crate::error::VrmError;
use crate::schema::Model3dSpec;
use crate::skeleton::{
    LocalTransform, compute_topo_order, compute_world_transforms, world_pos_rot,
};
use crate::types::{
    AimAxis, AlphaMode, ColliderShape, ConstraintKind, ExpressionDef, ExpressionOverrideType,
    ExpressionPreset, HumanBone, HumanoidSkeleton, LookAtConfig, LookAtRangeMap, LookAtType,
    MToonParams, MaterialColorBind, MorphTargetBind, MorphTargetData, NodeConstraint,
    OutlineWidthMode, RollAxis, SpringBoneConfig, SpringChain, SpringCollider, SpringColliderGroup,
    SpringJoint, VrmFilter, VrmImage, VrmMaterial, VrmMesh, VrmMeta, VrmModelData, VrmNode,
    VrmPrimitive, VrmSampler, VrmSkin, VrmTexture, VrmTextureRef, VrmVersion, VrmVertexData,
    VrmWrap, VrmaClip, VrmaInterpolation, VrmaQuatTrack, VrmaScalarTrack, VrmaVec3Track,
};

/// Parses and normalizes a binary `.vrm` file (VRM 1.0 or VRM 0.x) into [`VrmModelData`].
pub fn parse_vrm_bytes(bytes: &[u8]) -> Result<VrmModelData, VrmError> {
    let glb = gltf::Glb::from_slice(bytes)?;
    let raw_json: Value = serde_json::from_slice(&glb.json)?;
    let gltf = gltf::Gltf::from_slice(bytes)?;
    let blob = gltf.blob.as_deref();

    let images = extract_images(&gltf.document, blob)?;
    let samplers = extract_samplers(&gltf.document);
    let textures = extract_textures(&gltf.document);
    let mut materials = extract_materials(&gltf.document, &raw_json);
    let meshes = extract_meshes(&gltf.document, blob)?;
    let skins = extract_skins(&gltf.document, blob)?;
    let (mut nodes, mut scene_roots) = extract_nodes(&gltf.document)?;

    let root_extensions = raw_json.get("extensions").and_then(Value::as_object);
    let is_vrm1 = root_extensions.is_some_and(|ext| ext.contains_key("VRMC_vrm"));
    let is_vrm0 = root_extensions.is_some_and(|ext| ext.contains_key("VRM"));

    if !is_vrm1 && !is_vrm0 {
        return Err(VrmError::UnsupportedFormat(
            "glTF binary contains neither `VRMC_vrm` (1.0) nor `VRM` (0.x) extension".to_owned(),
        ));
    }

    let ravatar_extras = raw_json
        .get("extras")
        .map(Model3dSpec::from_ravatar_extras)
        .transpose()?
        .flatten();

    let (meta, mut humanoid, expressions, look_at, spring_bone, constraints) = if is_vrm1 {
        let vrm1 = root_extensions
            .and_then(|ext| ext.get("VRMC_vrm"))
            .ok_or_else(|| VrmError::UnsupportedFormat("missing `VRMC_vrm` object".to_owned()))?;

        let meta = parse_vrm1_meta(vrm1);
        let humanoid = parse_vrm1_humanoid(vrm1, nodes.len())?;
        let expressions = parse_vrm1_expressions(vrm1);
        let look_at = parse_vrm1_look_at(vrm1);
        let spring_bone = root_extensions
            .and_then(|ext| ext.get("VRMC_springBone"))
            .map(|sb| parse_vrm1_spring_bone(sb, nodes.len()))
            .transpose()?
            .unwrap_or_default();
        parse_vrm1_mtoon_materials(&raw_json, &mut materials);
        let constraints = parse_vrm1_constraints(&raw_json, nodes.len())?;

        (
            meta,
            humanoid,
            expressions,
            look_at,
            spring_bone,
            constraints,
        )
    } else {
        // VRM 0.x normalization: rotate the entire scene by Ry(PI) so -Z forward becomes +Z forward.
        normalize_vrm0_root(&mut nodes, &mut scene_roots);

        let vrm0 = root_extensions
            .and_then(|ext| ext.get("VRM"))
            .ok_or_else(|| VrmError::UnsupportedFormat("missing `VRM` object".to_owned()))?;

        let meta = parse_vrm0_meta(vrm0, &textures);
        let humanoid = parse_vrm0_humanoid(vrm0, nodes.len())?;
        let expressions = parse_vrm0_expressions(vrm0, &nodes, &materials);
        let look_at = parse_vrm0_look_at(vrm0);
        let spring_bone = parse_vrm0_spring_bone(vrm0, &nodes)?;
        parse_vrm0_mtoon_materials(vrm0, &mut materials);

        (
            meta,
            humanoid,
            expressions,
            look_at,
            spring_bone,
            Vec::new(),
        )
    };

    let topo_order = compute_topo_order(&nodes)?;
    let locals: Vec<LocalTransform> = nodes.iter().map(LocalTransform::from_node).collect();
    let mut rest_world = vec![Mat4::IDENTITY; nodes.len()];
    compute_world_transforms(&nodes, &topo_order, &locals, &mut rest_world);

    humanoid.rest_world_rotations = Vec::with_capacity(nodes.len());
    humanoid.rest_world_positions = Vec::with_capacity(nodes.len());
    humanoid.rest_local_rotations = nodes.iter().map(|n| n.rotation).collect();
    for &world in &rest_world {
        let (pos, rot) = world_pos_rot(world);
        humanoid.rest_world_positions.push(pos);
        humanoid.rest_world_rotations.push(rot);
    }

    let (bounds_min, bounds_max) = compute_model_bounds(&nodes, &meshes, &rest_world);

    let model = VrmModelData {
        meta,
        nodes,
        scene_roots,
        topo_order,
        meshes,
        skins,
        materials,
        textures,
        samplers,
        images,
        humanoid,
        expressions,
        look_at,
        spring_bone,
        constraints,
        ravatar_extras,
        bounds_min,
        bounds_max,
    };

    validate_vrm_model(&model)?;
    Ok(model)
}

/// Parses a `VRMC_vrm_animation` (`.vrma`) clip into normalized humanoid and expression tracks.
pub fn parse_vrma_bytes(bytes: &[u8]) -> Result<VrmaClip, VrmError> {
    let glb = gltf::Glb::from_slice(bytes)?;
    let raw_json: Value = serde_json::from_slice(&glb.json)?;
    let gltf = gltf::Gltf::from_slice(bytes)?;
    let blob = gltf.blob.as_deref();

    let vrma = raw_json
        .get("extensions")
        .and_then(|e| e.get("VRMC_vrm_animation"))
        .ok_or_else(|| {
            VrmError::UnsupportedVrma("missing `extensions.VRMC_vrm_animation`".to_owned())
        })?;

    let mut node_to_bone: HashMap<usize, HumanBone> = HashMap::new();
    if let Some(bones) = vrma
        .get("humanoid")
        .and_then(|h| h.get("humanBones"))
        .and_then(Value::as_object)
    {
        for (name, val) in bones {
            if let (Some(bone), Some(node_idx)) = (
                HumanBone::parse_vrm1(name),
                val.get("node").and_then(Value::as_u64).map(|u| u as usize),
            ) {
                node_to_bone.insert(node_idx, bone);
            }
        }
    }

    let mut node_to_expr: HashMap<usize, String> = HashMap::new();
    if let Some(exprs) = vrma.get("expressions").and_then(Value::as_object) {
        for group_key in ["preset", "custom"] {
            if let Some(group) = exprs.get(group_key).and_then(Value::as_object) {
                for (name, val) in group {
                    if let Some(node_idx) = val.get("node").and_then(Value::as_u64) {
                        node_to_expr.insert(node_idx as usize, name.clone());
                    }
                }
            }
        }
    }

    let Some(anim) = gltf.document.animations().next() else {
        return Err(VrmError::UnsupportedVrma(
            "VRMA file contains no glTF animation".to_owned(),
        ));
    };

    let mut clip = VrmaClip {
        name: anim.name().unwrap_or("clip").to_owned(),
        ..VrmaClip::default()
    };

    for channel in anim.channels() {
        let target_node = channel.target().node().index();
        let interp = match channel.sampler().interpolation() {
            gltf::animation::Interpolation::Step => VrmaInterpolation::Step,
            gltf::animation::Interpolation::Linear => VrmaInterpolation::Linear,
            gltf::animation::Interpolation::CubicSpline => VrmaInterpolation::CubicSpline,
        };
        let reader = channel.reader(|buf| match buf.source() {
            gltf::buffer::Source::Bin => blob,
            gltf::buffer::Source::Uri(_) => None,
        });
        let Some(inputs) = reader.read_inputs() else {
            continue;
        };
        let times: Vec<f32> = inputs.collect();
        if let Some(&last_t) = times.last() {
            clip.duration = clip.duration.max(last_t);
        }
        let Some(outputs) = reader.read_outputs() else {
            continue;
        };

        match outputs {
            gltf::animation::util::ReadOutputs::Rotations(rots) => {
                if let Some(&bone) = node_to_bone.get(&target_node) {
                    let values: Vec<Quat> = rots
                        .into_f32()
                        .map(|q| Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize())
                        .collect();
                    clip.bone_rotations.insert(
                        bone,
                        VrmaQuatTrack {
                            times,
                            values,
                            interpolation: interp,
                        },
                    );
                }
            }
            gltf::animation::util::ReadOutputs::Translations(trans) => {
                let raw_vecs: Vec<Vec3> = trans.map(Vec3::from_array).collect();
                if node_to_bone.get(&target_node) == Some(&HumanBone::Hips) {
                    clip.hips_translation = Some(VrmaVec3Track {
                        times,
                        values: raw_vecs,
                        interpolation: interp,
                    });
                } else if let Some(expr_name) = node_to_expr.get(&target_node) {
                    let values: Vec<f32> = raw_vecs.into_iter().map(|v| v.x).collect();
                    clip.expressions.insert(
                        expr_name.clone(),
                        VrmaScalarTrack {
                            times,
                            values,
                            interpolation: interp,
                        },
                    );
                }
            }
            _ => {}
        }
    }

    Ok(clip)
}

fn read_buffer_slice<'a>(buffer: gltf::Buffer<'_>, blob: Option<&'a [u8]>) -> Option<&'a [u8]> {
    match buffer.source() {
        gltf::buffer::Source::Bin => blob,
        gltf::buffer::Source::Uri(_) => None,
    }
}

fn extract_images(doc: &gltf::Document, blob: Option<&[u8]>) -> Result<Vec<VrmImage>, VrmError> {
    let mut images = Vec::with_capacity(doc.images().len());
    for img in doc.images() {
        let name = img.name().unwrap_or("").to_owned();
        let (mime_type, bytes) = match img.source() {
            gltf::image::Source::View { view, mime_type } => {
                let buf = read_buffer_slice(view.buffer(), blob).ok_or_else(|| {
                    VrmError::InvalidGlb("image references missing binary buffer".to_owned())
                })?;
                let start = view.offset();
                let end = start.saturating_add(view.length());
                if end > buf.len() {
                    return Err(VrmError::InvalidGlb(format!(
                        "image bufferView [{start}..{end}] exceeds BIN chunk length {}",
                        buf.len()
                    )));
                }
                (mime_type.to_owned(), buf[start..end].to_vec())
            }
            gltf::image::Source::Uri { uri, mime_type } => {
                let decoded = decode_data_uri(uri).unwrap_or_default();
                (
                    mime_type.unwrap_or("application/octet-stream").to_owned(),
                    decoded,
                )
            }
        };
        images.push(VrmImage {
            name,
            mime_type,
            bytes,
        });
    }
    Ok(images)
}

fn decode_data_uri(uri: &str) -> Option<Vec<u8>> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.ends_with(";base64") {
        return None;
    }
    decode_base64(payload)
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() || byte == b'=' {
            continue;
        }
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

fn extract_samplers(doc: &gltf::Document) -> Vec<VrmSampler> {
    doc.samplers()
        .map(|s| VrmSampler {
            mag_filter: match s.mag_filter() {
                Some(gltf::texture::MagFilter::Nearest) => VrmFilter::Nearest,
                _ => VrmFilter::Linear,
            },
            min_filter: match s.min_filter() {
                Some(
                    gltf::texture::MinFilter::Nearest
                    | gltf::texture::MinFilter::NearestMipmapNearest
                    | gltf::texture::MinFilter::NearestMipmapLinear,
                ) => VrmFilter::Nearest,
                _ => VrmFilter::Linear,
            },
            wrap_s: convert_wrap(s.wrap_s()),
            wrap_t: convert_wrap(s.wrap_t()),
        })
        .collect()
}

fn convert_wrap(wrap: gltf::texture::WrappingMode) -> VrmWrap {
    match wrap {
        gltf::texture::WrappingMode::ClampToEdge => VrmWrap::ClampToEdge,
        gltf::texture::WrappingMode::MirroredRepeat => VrmWrap::MirroredRepeat,
        gltf::texture::WrappingMode::Repeat => VrmWrap::Repeat,
    }
}

fn extract_textures(doc: &gltf::Document) -> Vec<VrmTexture> {
    doc.textures()
        .map(|t| VrmTexture {
            name: t.name().unwrap_or("").to_owned(),
            image_index: t.source().index(),
            sampler_index: t.sampler().index(),
        })
        .collect()
}

fn texture_ref_from_info(info: gltf::texture::Info<'_>) -> VrmTextureRef {
    let mut r = VrmTextureRef::new(info.texture().index(), info.tex_coord());
    if let Some(xform) = info.texture_transform() {
        r.offset = xform.offset();
        r.scale = xform.scale();
        r.rotation = xform.rotation();
    }
    r
}

fn extract_materials(doc: &gltf::Document, raw_json: &Value) -> Vec<VrmMaterial> {
    let raw_materials = raw_json.get("materials").and_then(Value::as_array);
    doc.materials()
        .enumerate()
        .map(|(idx, mat)| {
            let pbr = mat.pbr_metallic_roughness();
            let alpha_mode = match mat.alpha_mode() {
                gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
                gltf::material::AlphaMode::Mask => AlphaMode::Mask {
                    cutoff: mat.alpha_cutoff().unwrap_or(0.5),
                },
                gltf::material::AlphaMode::Blend => AlphaMode::Blend,
            };
            let base_color_factor = pbr.base_color_factor();
            let base_color_texture = pbr.base_color_texture().map(texture_ref_from_info);
            let normal_texture = raw_materials
                .and_then(|arr| arr.get(idx))
                .and_then(|m| m.get("normalTexture"))
                .and_then(json_texture_ref)
                .or_else(|| {
                    mat.normal_texture()
                        .map(|n| VrmTextureRef::new(n.texture().index(), n.tex_coord()))
                });
            let emissive_texture = mat.emissive_texture().map(texture_ref_from_info);
            let emissive_strength = mat.emissive_strength().unwrap_or_else(|| {
                raw_materials
                    .and_then(|arr| arr.get(idx))
                    .and_then(|m| m.get("extensions"))
                    .and_then(|e| e.get("KHR_materials_emissive_strength"))
                    .and_then(|k| k.get("emissiveStrength"))
                    .and_then(Value::as_f64)
                    .map_or(1.0, |v| v as f32)
            });

            VrmMaterial {
                name: mat.name().unwrap_or("").to_owned(),
                base_color_factor,
                base_color_texture,
                normal_texture,
                emissive_factor: mat.emissive_factor(),
                emissive_strength,
                emissive_texture,
                alpha_mode,
                double_sided: mat.double_sided(),
                unlit: mat.unlit(),
                mtoon: MToonParams {
                    lit_color: base_color_factor,
                    ..MToonParams::default()
                },
            }
        })
        .collect()
}

fn extract_meshes(doc: &gltf::Document, blob: Option<&[u8]>) -> Result<Vec<VrmMesh>, VrmError> {
    let mut meshes = Vec::with_capacity(doc.meshes().len());
    for mesh in doc.meshes() {
        let mut target_names: Vec<String> = Vec::new();
        if let Some(extras) = mesh.extras().as_ref()
            && let Ok(val) = serde_json::from_str::<Value>(extras.get())
            && let Some(names) = val.get("targetNames").and_then(Value::as_array)
        {
            target_names = names
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
        }

        let default_morph_weights: Vec<f32> =
            mesh.weights().map(|w| w.to_vec()).unwrap_or_default();

        let mut primitives = Vec::with_capacity(mesh.primitives().len());
        for prim in mesh.primitives() {
            let reader = prim.reader(|b| read_buffer_slice(b, blob));
            let positions: Vec<[f32; 3]> = reader
                .read_positions()
                .ok_or_else(|| {
                    VrmError::Validation("mesh primitive is missing POSITION attribute".to_owned())
                })?
                .collect();
            let vcount = positions.len();

            let indices: Vec<u32> = match reader.read_indices() {
                Some(idx_iter) => idx_iter.into_u32().collect(),
                None => (0..vcount as u32).collect(),
            };

            let normals: Vec<[f32; 3]> = match reader.read_normals() {
                Some(n_iter) => n_iter.collect(),
                None => compute_fallback_normals(&positions, &indices),
            };
            let uvs: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
                Some(uv_iter) => uv_iter.into_f32().collect(),
                None => vec![[0.0, 0.0]; vcount],
            };
            let joints: Vec<[u32; 4]> = match reader.read_joints(0) {
                Some(j_iter) => j_iter
                    .into_u16()
                    .map(|j| {
                        [
                            u32::from(j[0]),
                            u32::from(j[1]),
                            u32::from(j[2]),
                            u32::from(j[3]),
                        ]
                    })
                    .collect(),
                None => vec![[0, 0, 0, 0]; vcount],
            };
            let weights: Vec<[f32; 4]> = match reader.read_weights(0) {
                Some(w_iter) => w_iter.into_f32().map(normalize_skin_weight).collect(),
                None => vec![[1.0, 0.0, 0.0, 0.0]; vcount],
            };

            let outline_normals = compute_smooth_outline_normals(&positions, &normals);

            let mut vertices = Vec::with_capacity(vcount);
            for i in 0..vcount {
                vertices.push(VrmVertexData {
                    position: positions[i],
                    normal: normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                    outline_normal: outline_normals[i],
                    uv0: uvs.get(i).copied().unwrap_or([0.0, 0.0]),
                    joints_0: joints.get(i).copied().unwrap_or([0, 0, 0, 0]),
                    weights_0: weights.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]),
                });
            }

            let mut morph_targets = Vec::new();
            for (t_idx, (pos_deltas, norm_deltas, _)) in reader.read_morph_targets().enumerate() {
                let p_deltas = pos_deltas
                    .map(|iter| iter.collect())
                    .unwrap_or_else(|| vec![[0.0, 0.0, 0.0]; vcount]);
                let n_deltas = norm_deltas
                    .map(|iter| iter.collect())
                    .unwrap_or_else(|| vec![[0.0, 0.0, 0.0]; vcount]);
                morph_targets.push(MorphTargetData {
                    name: target_names.get(t_idx).cloned(),
                    position_deltas: p_deltas,
                    normal_deltas: n_deltas,
                });
            }

            primitives.push(VrmPrimitive {
                material: prim.material().index(),
                vertices,
                indices,
                morph_targets,
            });
        }

        meshes.push(VrmMesh {
            name: mesh.name().unwrap_or("").to_owned(),
            primitives,
            default_morph_weights,
            target_names,
        });
    }
    Ok(meshes)
}

fn normalize_skin_weight(w: [f32; 4]) -> [f32; 4] {
    if !w.iter().all(|v| v.is_finite()) {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let clamped = [w[0].max(0.0), w[1].max(0.0), w[2].max(0.0), w[3].max(0.0)];
    let sum = clamped[0] + clamped[1] + clamped[2] + clamped[3];
    if sum > 1e-6 {
        [
            clamped[0] / sum,
            clamped[1] / sum,
            clamped[2] / sum,
            clamped[3] / sum,
        ]
    } else {
        [0.0, 0.0, 0.0, 0.0]
    }
}

fn compute_fallback_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut accum = vec![Vec3::ZERO; positions.len()];
    for tri in indices.as_chunks::<3>().0 {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a < positions.len() && b < positions.len() && c < positions.len() {
            let va = Vec3::from_array(positions[a]);
            let vb = Vec3::from_array(positions[b]);
            let vc = Vec3::from_array(positions[c]);
            let fn_vec = (vb - va).cross(vc - va);
            accum[a] += fn_vec;
            accum[b] += fn_vec;
            accum[c] += fn_vec;
        }
    }
    accum
        .into_iter()
        .map(|n| n.normalize_or(Vec3::Y).to_array())
        .collect()
}

/// Averages normals across coincident vertices (0.1mm spatial buckets) to eliminate
/// hard-edge cracks when MToon inverted-hull outlines extrude vertices outward.
fn compute_smooth_outline_normals(positions: &[[f32; 3]], normals: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let mut buckets: HashMap<(i64, i64, i64), Vec3> = HashMap::with_capacity(positions.len());
    for (i, &pos) in positions.iter().enumerate() {
        let key = quantize_pos(pos);
        let n = normals
            .get(i)
            .copied()
            .map(Vec3::from_array)
            .unwrap_or(Vec3::Y)
            .normalize_or(Vec3::Y);
        *buckets.entry(key).or_insert(Vec3::ZERO) += n;
    }

    positions
        .iter()
        .enumerate()
        .map(|(i, &pos)| {
            let key = quantize_pos(pos);
            let sum = buckets.get(&key).copied().unwrap_or(Vec3::ZERO);
            if sum.length_squared() > 1e-8 {
                sum.normalize().to_array()
            } else {
                normals
                    .get(i)
                    .copied()
                    .map(Vec3::from_array)
                    .unwrap_or(Vec3::Y)
                    .normalize_or(Vec3::Y)
                    .to_array()
            }
        })
        .collect()
}

fn quantize_pos(pos: [f32; 3]) -> (i64, i64, i64) {
    let scale = 10_000.0_f32;
    let q = |v: f32| {
        if v.is_finite() {
            (v * scale).round() as i64
        } else {
            0
        }
    };
    (q(pos[0]), q(pos[1]), q(pos[2]))
}

fn extract_skins(doc: &gltf::Document, blob: Option<&[u8]>) -> Result<Vec<VrmSkin>, VrmError> {
    let mut skins = Vec::with_capacity(doc.skins().len());
    for skin in doc.skins() {
        let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
        let reader = skin.reader(|b| read_buffer_slice(b, blob));
        let inverse_bind_matrices: Vec<Mat4> = match reader.read_inverse_bind_matrices() {
            Some(iter) => iter.map(|m| Mat4::from_cols_array_2d(&m)).collect(),
            None => vec![Mat4::IDENTITY; joints.len()],
        };
        if inverse_bind_matrices.len() != joints.len() {
            return Err(VrmError::Validation(format!(
                "skin `{}` joint count ({}) does not match inverseBindMatrices count ({})",
                skin.name().unwrap_or(""),
                joints.len(),
                inverse_bind_matrices.len()
            )));
        }
        skins.push(VrmSkin {
            name: skin.name().unwrap_or("").to_owned(),
            joints,
            inverse_bind_matrices,
            skeleton_root: skin.skeleton().map(|n| n.index()),
        });
    }
    Ok(skins)
}

fn extract_nodes(doc: &gltf::Document) -> Result<(Vec<VrmNode>, Vec<usize>), VrmError> {
    let node_count = doc.nodes().len();
    let mut nodes = Vec::with_capacity(node_count);
    for node in doc.nodes() {
        let (t, r, s) = node.transform().decomposed();
        let children: Vec<usize> = node.children().map(|c| c.index()).collect();
        for &child in &children {
            if child >= node_count {
                return Err(VrmError::InvalidNodeIndex {
                    context: "node.children",
                    index: child,
                    node_count,
                });
            }
        }
        nodes.push(VrmNode {
            name: node.name().unwrap_or("").to_owned(),
            parent: None,
            children,
            translation: Vec3::from_array(t),
            rotation: Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize(),
            scale: Vec3::from_array(s),
            mesh: node.mesh().map(|m| m.index()),
            skin: node.skin().map(|sk| sk.index()),
        });
    }

    for parent_idx in 0..node_count {
        let children = nodes[parent_idx].children.clone();
        for child_idx in children {
            if nodes[child_idx].parent.is_some() {
                return Err(VrmError::Validation(format!(
                    "node {child_idx} has multiple parents in scene graph"
                )));
            }
            nodes[child_idx].parent = Some(parent_idx);
        }
    }

    let scene_roots: Vec<usize> = doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .map(|scene| scene.nodes().map(|n| n.index()).collect())
        .unwrap_or_else(|| {
            nodes
                .iter()
                .enumerate()
                .filter_map(|(idx, n)| n.parent.is_none().then_some(idx))
                .collect()
        });

    Ok((nodes, scene_roots))
}

fn normalize_vrm0_root(nodes: &mut Vec<VrmNode>, scene_roots: &mut Vec<usize>) {
    let orig_len = nodes.len();
    let mut children = Vec::new();
    let norm_idx = orig_len;

    for (idx, node) in nodes.iter_mut().enumerate() {
        if node.parent.is_none() {
            node.parent = Some(norm_idx);
            children.push(idx);
        }
    }

    nodes.push(VrmNode {
        name: "__vrm0_root_norm__".to_owned(),
        parent: None,
        children,
        translation: Vec3::ZERO,
        rotation: Quat::from_rotation_y(std::f32::consts::PI),
        scale: Vec3::ONE,
        mesh: None,
        skin: None,
    });
    *scene_roots = vec![norm_idx];
}

fn parse_vrm1_meta(vrm1: &Value) -> VrmMeta {
    let Some(meta) = vrm1.get("meta") else {
        return VrmMeta::default();
    };
    let authors = meta
        .get("authors")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    VrmMeta {
        version: VrmVersion::Vrm1,
        name: json_str(meta, "name").unwrap_or_default(),
        authors,
        license_url: json_str(meta, "licenseUrl"),
        avatar_permission: json_str(meta, "avatarPermission"),
        commercial_usage: json_str(meta, "commercialUsage"),
        thumbnail_image: meta
            .get("thumbnailImage")
            .and_then(Value::as_u64)
            .map(|u| u as usize),
    }
}

fn parse_vrm1_humanoid(vrm1: &Value, node_count: usize) -> Result<HumanoidSkeleton, VrmError> {
    let mut bones = BTreeMap::new();
    let Some(human_bones) = vrm1
        .get("humanoid")
        .and_then(|h| h.get("humanBones"))
        .and_then(Value::as_object)
    else {
        return Err(VrmError::Validation(
            "`VRMC_vrm.humanoid.humanBones` is missing".to_owned(),
        ));
    };

    for (key, val) in human_bones {
        if let Some(bone) = HumanBone::parse_vrm1(key)
            && let Some(node_idx) = val.get("node").and_then(Value::as_u64).map(|u| u as usize)
        {
            if node_idx >= node_count {
                return Err(VrmError::InvalidNodeIndex {
                    context: "VRMC_vrm.humanoid.humanBones",
                    index: node_idx,
                    node_count,
                });
            }
            bones.insert(bone, node_idx);
        }
    }

    Ok(HumanoidSkeleton {
        bones,
        ..HumanoidSkeleton::default()
    })
}

fn parse_vrm1_expressions(vrm1: &Value) -> BTreeMap<String, ExpressionDef> {
    let mut out = BTreeMap::new();
    let Some(exprs) = vrm1.get("expressions").and_then(Value::as_object) else {
        return out;
    };

    if let Some(preset_obj) = exprs.get("preset").and_then(Value::as_object) {
        for (name, val) in preset_obj {
            if let Some(def) = parse_vrm1_expr_def(name, ExpressionPreset::parse(name), val) {
                out.insert(name.clone(), def);
            }
        }
    }
    if let Some(custom_obj) = exprs.get("custom").and_then(Value::as_object) {
        for (name, val) in custom_obj {
            if let Some(def) = parse_vrm1_expr_def(name, None, val) {
                out.insert(name.clone(), def);
            }
        }
    }
    out
}

fn parse_vrm1_expr_def(
    name: &str,
    preset: Option<ExpressionPreset>,
    val: &Value,
) -> Option<ExpressionDef> {
    if !val.is_object() {
        return None;
    }
    let morph_target_binds = val
        .get("morphTargetBinds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|b| {
                    Some(MorphTargetBind {
                        node: b.get("node")?.as_u64()? as usize,
                        index: b.get("index")?.as_u64()? as usize,
                        weight: b.get("weight").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let material_color_binds = val
        .get("materialColorBinds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|b| {
                    Some(MaterialColorBind {
                        material: b.get("material")?.as_u64()? as usize,
                        bind_type: json_str(b, "type")?,
                        target_value: json_vec4(b.get("targetValue")?, [1.0; 4]),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Some(ExpressionDef {
        name: name.to_owned(),
        preset,
        is_binary: val
            .get("isBinary")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        override_blink: parse_override_type(val.get("overrideBlink")),
        override_look_at: parse_override_type(val.get("overrideLookAt")),
        override_mouth: parse_override_type(val.get("overrideMouth")),
        morph_target_binds,
        material_color_binds,
    })
}

fn parse_override_type(val: Option<&Value>) -> ExpressionOverrideType {
    match val.and_then(Value::as_str) {
        Some("block") => ExpressionOverrideType::Block,
        Some("blend") => ExpressionOverrideType::Blend,
        _ => ExpressionOverrideType::None,
    }
}

fn parse_vrm1_look_at(vrm1: &Value) -> LookAtConfig {
    let Some(la) = vrm1.get("lookAt") else {
        return LookAtConfig::default();
    };
    let offset = la
        .get("offsetFromHeadBone")
        .map(|v| Vec3::from_array(json_vec3(v, [0.0, 0.0, 0.0])))
        .unwrap_or(Vec3::ZERO);
    let look_at_type = match json_str(la, "type").as_deref() {
        Some("expression") => LookAtType::Expression,
        _ => LookAtType::Bone,
    };

    LookAtConfig {
        offset_from_head_bone: offset,
        look_at_type,
        horizontal_inner: parse_vrm1_range_map(la.get("rangeMapHorizontalInner")),
        horizontal_outer: parse_vrm1_range_map(la.get("rangeMapHorizontalOuter")),
        vertical_down: parse_vrm1_range_map(la.get("rangeMapVerticalDown")),
        vertical_up: parse_vrm1_range_map(la.get("rangeMapVerticalUp")),
    }
}

fn parse_vrm1_range_map(val: Option<&Value>) -> LookAtRangeMap {
    let Some(v) = val else {
        return LookAtRangeMap::default();
    };
    LookAtRangeMap {
        input_max_value: json_f32(v, "inputMaxValue", 90.0),
        output_scale: json_f32(v, "outputScale", 10.0),
    }
}

fn parse_vrm1_spring_bone(sb: &Value, node_count: usize) -> Result<SpringBoneConfig, VrmError> {
    let mut colliders = Vec::new();
    if let Some(arr) = sb.get("colliders").and_then(Value::as_array) {
        for c in arr {
            let Some(node) = c.get("node").and_then(Value::as_u64).map(|u| u as usize) else {
                continue;
            };
            if node >= node_count {
                return Err(VrmError::InvalidNodeIndex {
                    context: "VRMC_springBone.colliders",
                    index: node,
                    node_count,
                });
            }
            let Some(shape_obj) = c.get("shape") else {
                continue;
            };
            let shape = if let Some(sp) = shape_obj.get("sphere") {
                ColliderShape::Sphere {
                    offset: Vec3::from_array(
                        sp.get("offset")
                            .map(|v| json_vec3(v, [0.0; 3]))
                            .unwrap_or([0.0; 3]),
                    ),
                    radius: json_f32(sp, "radius", 0.05),
                }
            } else if let Some(cap) = shape_obj.get("capsule") {
                ColliderShape::Capsule {
                    offset: Vec3::from_array(
                        cap.get("offset")
                            .map(|v| json_vec3(v, [0.0; 3]))
                            .unwrap_or([0.0; 3]),
                    ),
                    tail: Vec3::from_array(
                        cap.get("tail")
                            .map(|v| json_vec3(v, [0.0, 0.1, 0.0]))
                            .unwrap_or([0.0, 0.1, 0.0]),
                    ),
                    radius: json_f32(cap, "radius", 0.05),
                }
            } else {
                continue;
            };
            colliders.push(SpringCollider { node, shape });
        }
    }

    let collider_groups = sb
        .get("colliderGroups")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|g| SpringColliderGroup {
                    name: json_str(g, "name").unwrap_or_default(),
                    colliders: g
                        .get("colliders")
                        .and_then(Value::as_array)
                        .map(|c| {
                            c.iter()
                                .filter_map(|v| v.as_u64().map(|u| u as usize))
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();

    let mut chains = Vec::new();
    if let Some(springs) = sb.get("springs").and_then(Value::as_array) {
        for sp in springs {
            let mut joints = Vec::new();
            if let Some(j_arr) = sp.get("joints").and_then(Value::as_array) {
                for j in j_arr {
                    let Some(node) = j.get("node").and_then(Value::as_u64).map(|u| u as usize)
                    else {
                        continue;
                    };
                    if node >= node_count {
                        return Err(VrmError::InvalidNodeIndex {
                            context: "VRMC_springBone.springs.joints",
                            index: node,
                            node_count,
                        });
                    }
                    let g_dir = j
                        .get("gravityDir")
                        .map(|v| json_vec3(v, [0.0, -1.0, 0.0]))
                        .unwrap_or([0.0, -1.0, 0.0]);
                    joints.push(SpringJoint {
                        node,
                        hit_radius: json_f32(j, "hitRadius", 0.0),
                        stiffness: json_f32(j, "stiffness", 1.0),
                        gravity_power: json_f32(j, "gravityPower", 0.0),
                        gravity_dir: Vec3::from_array(g_dir).normalize_or(Vec3::NEG_Y),
                        drag_force: json_f32(j, "dragForce", 0.5),
                    });
                }
            }
            let collider_groups = sp
                .get("colliderGroups")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_u64().map(|u| u as usize))
                        .collect()
                })
                .unwrap_or_default();
            chains.push(SpringChain {
                name: json_str(sp, "name").unwrap_or_default(),
                joints,
                collider_groups,
                center: sp.get("center").and_then(Value::as_u64).map(|u| u as usize),
                virtual_tail_offset: None,
            });
        }
    }

    Ok(SpringBoneConfig {
        colliders,
        collider_groups,
        chains,
    })
}

fn parse_vrm1_mtoon_materials(raw_json: &Value, materials: &mut [VrmMaterial]) {
    let Some(raw_mats) = raw_json.get("materials").and_then(Value::as_array) else {
        return;
    };
    for (idx, raw_mat) in raw_mats.iter().enumerate() {
        let Some(dst) = materials.get_mut(idx) else {
            break;
        };
        let Some(mt) = raw_mat
            .get("extensions")
            .and_then(|e| e.get("VRMC_materials_mtoon"))
        else {
            continue;
        };
        dst.mtoon.is_mtoon = true;
        dst.mtoon.lit_color = dst.base_color_factor;
        if let Some(sc) = mt.get("shadeColorFactor") {
            dst.mtoon.shade_color = json_vec3(sc, dst.mtoon.shade_color);
        }
        if let Some(st) = mt.get("shadeMultiplyTexture") {
            dst.mtoon.shade_texture = json_texture_ref(st);
        }
        dst.mtoon.shading_shift_factor =
            json_f32(mt, "shadingShiftFactor", dst.mtoon.shading_shift_factor);
        if let Some(sst) = mt.get("shadingShiftTexture") {
            dst.mtoon.shading_shift_texture = json_texture_ref(sst);
            dst.mtoon.shading_shift_texture_scale = json_f32(sst, "scale", 1.0);
        }
        dst.mtoon.shading_toony_factor =
            json_f32(mt, "shadingToonyFactor", dst.mtoon.shading_toony_factor);
        dst.mtoon.gi_equalization_factor =
            json_f32(mt, "giEqualizationFactor", dst.mtoon.gi_equalization_factor);
        if let Some(mc) = mt.get("matcapFactor") {
            dst.mtoon.matcap_factor = json_vec3(mc, dst.mtoon.matcap_factor);
        }
        if let Some(mct) = mt.get("matcapTexture") {
            dst.mtoon.matcap_texture = json_texture_ref(mct);
        }
        if let Some(rc) = mt.get("parametricRimColorFactor") {
            dst.mtoon.parametric_rim_color = json_vec3(rc, dst.mtoon.parametric_rim_color);
        }
        dst.mtoon.parametric_rim_fresnel_power = json_f32(
            mt,
            "parametricRimFresnelPowerFactor",
            dst.mtoon.parametric_rim_fresnel_power,
        );
        dst.mtoon.parametric_rim_lift =
            json_f32(mt, "parametricRimLiftFactor", dst.mtoon.parametric_rim_lift);
        dst.mtoon.rim_lighting_mix_factor = json_f32(
            mt,
            "rimLightingMixFactor",
            dst.mtoon.rim_lighting_mix_factor,
        );
        if let Some(rmt) = mt.get("rimMultiplyTexture") {
            dst.mtoon.rim_multiply_texture = json_texture_ref(rmt);
        }
        dst.mtoon.outline_width_mode = match json_str(mt, "outlineWidthMode").as_deref() {
            Some("worldCoordinates") => OutlineWidthMode::WorldCoordinates,
            Some("screenCoordinates") => OutlineWidthMode::ScreenCoordinates,
            _ => OutlineWidthMode::None,
        };
        dst.mtoon.outline_width_factor =
            json_f32(mt, "outlineWidthFactor", dst.mtoon.outline_width_factor);
        if let Some(owt) = mt.get("outlineWidthMultiplyTexture") {
            dst.mtoon.outline_width_multiply_texture = json_texture_ref(owt);
        }
        if let Some(oc) = mt.get("outlineColorFactor") {
            dst.mtoon.outline_color = json_vec3(oc, dst.mtoon.outline_color);
        }
        dst.mtoon.outline_lighting_mix_factor = json_f32(
            mt,
            "outlineLightingMixFactor",
            dst.mtoon.outline_lighting_mix_factor,
        );
        if let Some(uvt) = mt.get("uvAnimationMaskTexture") {
            dst.mtoon.uv_animation_mask_texture = json_texture_ref(uvt);
        }
        dst.mtoon.uv_animation_scroll_x_speed = json_f32(mt, "uvAnimationScrollXSpeedFactor", 0.0);
        dst.mtoon.uv_animation_scroll_y_speed = json_f32(mt, "uvAnimationScrollYSpeedFactor", 0.0);
        dst.mtoon.uv_animation_rotation_speed = json_f32(mt, "uvAnimationRotationSpeedFactor", 0.0);
        dst.mtoon.transparent_with_z_write = mt
            .get("transparentWithZWrite")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        dst.mtoon.render_queue_offset = mt
            .get("renderQueueOffsetNumber")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32;
    }
}

fn parse_vrm1_constraints(
    raw_json: &Value,
    node_count: usize,
) -> Result<Vec<NodeConstraint>, VrmError> {
    let mut constraints = Vec::new();
    let Some(raw_nodes) = raw_json.get("nodes").and_then(Value::as_array) else {
        return Ok(constraints);
    };
    for (node_idx, raw_node) in raw_nodes.iter().enumerate() {
        let Some(c_obj) = raw_node
            .get("extensions")
            .and_then(|e| e.get("VRMC_node_constraint"))
            .and_then(|nc| nc.get("constraint"))
        else {
            continue;
        };

        let kind = if let Some(roll) = c_obj.get("roll") {
            let source = roll
                .get("source")
                .and_then(Value::as_u64)
                .map(|u| u as usize)
                .unwrap_or(usize::MAX);
            if source >= node_count {
                return Err(VrmError::InvalidNodeIndex {
                    context: "VRMC_node_constraint.roll.source",
                    index: source,
                    node_count,
                });
            }
            let roll_axis = match json_str(roll, "rollAxis").as_deref() {
                Some("X") => RollAxis::X,
                Some("Y") => RollAxis::Y,
                _ => RollAxis::Z,
            };
            ConstraintKind::Roll {
                source,
                roll_axis,
                weight: json_f32(roll, "weight", 1.0),
            }
        } else if let Some(aim) = c_obj.get("aim") {
            let source = aim
                .get("source")
                .and_then(Value::as_u64)
                .map(|u| u as usize)
                .unwrap_or(usize::MAX);
            if source >= node_count {
                return Err(VrmError::InvalidNodeIndex {
                    context: "VRMC_node_constraint.aim.source",
                    index: source,
                    node_count,
                });
            }
            let aim_axis = match json_str(aim, "aimAxis").as_deref() {
                Some("PositiveX") => AimAxis::PositiveX,
                Some("NegativeX") => AimAxis::NegativeX,
                Some("PositiveY") => AimAxis::PositiveY,
                Some("NegativeY") => AimAxis::NegativeY,
                Some("NegativeZ") => AimAxis::NegativeZ,
                _ => AimAxis::PositiveZ,
            };
            ConstraintKind::Aim {
                source,
                aim_axis,
                weight: json_f32(aim, "weight", 1.0),
            }
        } else if let Some(rot) = c_obj.get("rotation") {
            let source = rot
                .get("source")
                .and_then(Value::as_u64)
                .map(|u| u as usize)
                .unwrap_or(usize::MAX);
            if source >= node_count {
                return Err(VrmError::InvalidNodeIndex {
                    context: "VRMC_node_constraint.rotation.source",
                    index: source,
                    node_count,
                });
            }
            ConstraintKind::Rotation {
                source,
                weight: json_f32(rot, "weight", 1.0),
            }
        } else {
            continue;
        };

        constraints.push(NodeConstraint {
            node: node_idx,
            kind,
        });
    }
    Ok(constraints)
}

fn parse_vrm0_meta(vrm0: &Value, textures: &[VrmTexture]) -> VrmMeta {
    let Some(meta) = vrm0.get("meta") else {
        return VrmMeta {
            version: VrmVersion::Vrm0,
            ..VrmMeta::default()
        };
    };
    let authors = json_str(meta, "author")
        .filter(|a| !a.trim().is_empty())
        .into_iter()
        .collect();
    let thumbnail_image = meta
        .get("texture")
        .and_then(Value::as_u64)
        .and_then(|t_idx| textures.get(t_idx as usize))
        .map(|tex| tex.image_index);

    VrmMeta {
        version: VrmVersion::Vrm0,
        name: json_str(meta, "title").unwrap_or_default(),
        authors,
        license_url: json_str(meta, "otherLicenseUrl").or_else(|| json_str(meta, "licenseName")),
        avatar_permission: json_str(meta, "allowedUserName"),
        commercial_usage: json_str(meta, "commercialUssageName")
            .or_else(|| json_str(meta, "commercialUsageName")),
        thumbnail_image,
    }
}

fn parse_vrm0_humanoid(vrm0: &Value, node_count: usize) -> Result<HumanoidSkeleton, VrmError> {
    let mut bones = BTreeMap::new();
    let Some(arr) = vrm0
        .get("humanoid")
        .and_then(|h| h.get("humanBones"))
        .and_then(Value::as_array)
    else {
        return Err(VrmError::Validation(
            "`VRM.humanoid.humanBones` is missing".to_owned(),
        ));
    };

    for entry in arr {
        let Some(name) = json_str(entry, "bone") else {
            continue;
        };
        let Some(node_idx) = entry
            .get("node")
            .and_then(Value::as_u64)
            .map(|u| u as usize)
        else {
            continue;
        };
        if node_idx >= node_count {
            return Err(VrmError::InvalidNodeIndex {
                context: "VRM.humanoid.humanBones",
                index: node_idx,
                node_count,
            });
        }
        if let Some(bone) = HumanBone::parse_vrm0(&name) {
            bones.insert(bone, node_idx);
        }
    }

    Ok(HumanoidSkeleton {
        bones,
        ..HumanoidSkeleton::default()
    })
}

fn parse_vrm0_expressions(
    vrm0: &Value,
    nodes: &[VrmNode],
    materials: &[VrmMaterial],
) -> BTreeMap<String, ExpressionDef> {
    let mut out = BTreeMap::new();
    let Some(groups) = vrm0
        .get("blendShapeMaster")
        .and_then(|b| b.get("blendShapeGroups"))
        .and_then(Value::as_array)
    else {
        return out;
    };

    let mut mesh_to_node: HashMap<usize, usize> = HashMap::new();
    for (n_idx, node) in nodes.iter().enumerate() {
        if let Some(m_idx) = node.mesh {
            mesh_to_node.entry(m_idx).or_insert(n_idx);
        }
    }
    let mat_by_name: HashMap<&str, usize> = materials
        .iter()
        .enumerate()
        .map(|(idx, m)| (m.name.as_str(), idx))
        .collect();

    for group in groups {
        let raw_name = json_str(group, "name").unwrap_or_default();
        let preset = json_str(group, "presetName")
            .and_then(|p| ExpressionPreset::parse_vrm0(&p))
            .or_else(|| ExpressionPreset::parse_vrm0(&raw_name));
        let key = preset
            .map(|p| p.as_str().to_owned())
            .unwrap_or_else(|| raw_name.clone());
        if key.is_empty() {
            continue;
        }

        let morph_target_binds = group
            .get("binds")
            .and_then(Value::as_array)
            .map(|binds| {
                binds
                    .iter()
                    .filter_map(|b| {
                        let mesh_idx = b.get("mesh")?.as_u64()? as usize;
                        let node = *mesh_to_node.get(&mesh_idx)?;
                        let index = b.get("index")?.as_u64()? as usize;
                        let raw_w = b.get("weight").and_then(Value::as_f64).unwrap_or(100.0) as f32;
                        Some(MorphTargetBind {
                            node,
                            index,
                            weight: (raw_w / 100.0).clamp(0.0, 1.0),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let material_color_binds = group
            .get("materialValues")
            .and_then(Value::as_array)
            .map(|vals| {
                vals.iter()
                    .filter_map(|mv| {
                        let mat_name = json_str(mv, "materialName")?;
                        let material = *mat_by_name.get(mat_name.as_str())?;
                        let prop = json_str(mv, "propertyName")?;
                        let bind_type = match prop.as_str() {
                            "_Color" => "color",
                            "_EmissionColor" => "emissionColor",
                            "_ShadeColor" => "shadeColor",
                            "_RimColor" => "rimColor",
                            "_OutlineColor" => "outlineColor",
                            other => other,
                        }
                        .to_owned();
                        Some(MaterialColorBind {
                            material,
                            bind_type,
                            target_value: json_vec4(mv.get("targetValue")?, [1.0; 4]),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        out.insert(
            key.clone(),
            ExpressionDef {
                name: key,
                preset,
                is_binary: group
                    .get("isBinary")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                override_blink: ExpressionOverrideType::None,
                override_look_at: ExpressionOverrideType::None,
                override_mouth: ExpressionOverrideType::None,
                morph_target_binds,
                material_color_binds,
            },
        );
    }

    out
}

fn parse_vrm0_look_at(vrm0: &Value) -> LookAtConfig {
    let Some(fp) = vrm0.get("firstPerson") else {
        return LookAtConfig::default();
    };
    let raw_off = fp
        .get("firstPersonBoneOffset")
        .map(json_xyz_or_array)
        .unwrap_or(Vec3::ZERO);
    // Rotate by Ry(PI) to match canonical +Z forward space.
    let offset = Vec3::new(-raw_off.x, raw_off.y, -raw_off.z);
    let look_at_type = match json_str(fp, "lookAtTypeName").as_deref() {
        Some("BlendShape") | Some("blendShape") => LookAtType::Expression,
        _ => LookAtType::Bone,
    };

    LookAtConfig {
        offset_from_head_bone: offset,
        look_at_type,
        horizontal_inner: parse_vrm0_curve(fp.get("lookAtHorizontalInner")),
        horizontal_outer: parse_vrm0_curve(fp.get("lookAtHorizontalOuter")),
        vertical_down: parse_vrm0_curve(fp.get("lookAtVerticalDown")),
        vertical_up: parse_vrm0_curve(fp.get("lookAtVerticalUp")),
    }
}

fn parse_vrm0_curve(val: Option<&Value>) -> LookAtRangeMap {
    let Some(v) = val else {
        return LookAtRangeMap::default();
    };
    LookAtRangeMap {
        input_max_value: json_f32(v, "xRange", 90.0),
        output_scale: json_f32(v, "yRange", 10.0),
    }
}

fn parse_vrm0_spring_bone(vrm0: &Value, nodes: &[VrmNode]) -> Result<SpringBoneConfig, VrmError> {
    let node_count = nodes.len();
    let Some(sec) = vrm0.get("secondaryAnimation") else {
        return Ok(SpringBoneConfig::default());
    };

    let mut colliders = Vec::new();
    let mut collider_groups = Vec::new();
    if let Some(groups) = sec.get("colliderGroups").and_then(Value::as_array) {
        for g in groups {
            let node = g
                .get("node")
                .and_then(Value::as_u64)
                .map(|u| u as usize)
                .unwrap_or(usize::MAX);
            if node >= node_count {
                return Err(VrmError::InvalidNodeIndex {
                    context: "VRM.secondaryAnimation.colliderGroups",
                    index: node,
                    node_count,
                });
            }
            let mut group_indices = Vec::new();
            if let Some(c_arr) = g.get("colliders").and_then(Value::as_array) {
                for c in c_arr {
                    let offset = c.get("offset").map(json_xyz_or_array).unwrap_or(Vec3::ZERO);
                    let radius = json_f32(c, "radius", 0.05);
                    let c_idx = colliders.len();
                    colliders.push(SpringCollider {
                        node,
                        shape: ColliderShape::Sphere { offset, radius },
                    });
                    group_indices.push(c_idx);
                }
            }
            collider_groups.push(SpringColliderGroup {
                name: nodes[node].name.clone(),
                colliders: group_indices,
            });
        }
    }

    let mut chains = Vec::new();
    if let Some(bone_groups) = sec.get("boneGroups").and_then(Value::as_array) {
        for bg in bone_groups {
            // VRM 0.x spec notably misspelled `stiffness` as `stiffiness`.
            let stiffness = bg
                .get("stiffiness")
                .or_else(|| bg.get("stiffness"))
                .and_then(Value::as_f64)
                .unwrap_or(1.0) as f32;
            let gravity_power = json_f32(bg, "gravityPower", 0.0);
            let raw_gdir = bg
                .get("gravityDir")
                .map(json_xyz_or_array)
                .unwrap_or(Vec3::NEG_Y);
            // Rotate gravity vector from -Z forward world into +Z forward canonical space.
            let gravity_dir =
                Vec3::new(-raw_gdir.x, raw_gdir.y, -raw_gdir.z).normalize_or(Vec3::NEG_Y);
            let drag_force = json_f32(bg, "dragForce", 0.5);
            let hit_radius = json_f32(bg, "hitRadius", 0.02);
            let center = bg
                .get("center")
                .and_then(Value::as_i64)
                .filter(|&c| c >= 0)
                .map(|c| c as usize);
            let group_refs: Vec<usize> = bg
                .get("colliderGroups")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_u64().map(|u| u as usize))
                        .collect()
                })
                .unwrap_or_default();
            let comment = json_str(bg, "comment").unwrap_or_default();

            if let Some(roots) = bg.get("bones").and_then(Value::as_array) {
                for r in roots {
                    let Some(root_node) = r.as_u64().map(|u| u as usize) else {
                        continue;
                    };
                    if root_node >= node_count {
                        return Err(VrmError::InvalidNodeIndex {
                            context: "VRM.secondaryAnimation.boneGroups.bones",
                            index: root_node,
                            node_count,
                        });
                    }
                    let mut chain_nodes = vec![root_node];
                    let mut curr = root_node;
                    while let Some(&next) = nodes[curr].children.first() {
                        if chain_nodes.contains(&next) {
                            break;
                        }
                        chain_nodes.push(next);
                        curr = next;
                    }
                    let virtual_tail_offset = if chain_nodes.len() == 1 {
                        Some(Vec3::new(0.0, -0.07, 0.0))
                    } else {
                        None
                    };
                    let joints = chain_nodes
                        .into_iter()
                        .map(|n| SpringJoint {
                            node: n,
                            hit_radius,
                            stiffness,
                            gravity_power,
                            gravity_dir,
                            drag_force,
                        })
                        .collect();
                    chains.push(SpringChain {
                        name: comment.clone(),
                        joints,
                        collider_groups: group_refs.clone(),
                        center,
                        virtual_tail_offset,
                    });
                }
            }
        }
    }

    Ok(SpringBoneConfig {
        colliders,
        collider_groups,
        chains,
    })
}

fn parse_vrm0_mtoon_materials(vrm0: &Value, materials: &mut [VrmMaterial]) {
    let Some(props_arr) = vrm0.get("materialProperties").and_then(Value::as_array) else {
        return;
    };
    for (idx, prop) in props_arr.iter().enumerate() {
        let Some(dst) = materials.get_mut(idx) else {
            break;
        };
        let shader = json_str(prop, "shader").unwrap_or_default();
        if !shader.contains("MToon") {
            continue;
        }
        dst.mtoon.is_mtoon = true;
        if let Some(vecs) = prop.get("vectorProperties").and_then(Value::as_object) {
            if let Some(c) = vecs.get("_Color") {
                let c4 = json_vec4(c, dst.base_color_factor);
                dst.base_color_factor = c4;
                dst.mtoon.lit_color = c4;
            }
            if let Some(sc) = vecs.get("_ShadeColor") {
                let c4 = json_vec4(sc, [0.85, 0.85, 0.9, 1.0]);
                dst.mtoon.shade_color = [c4[0], c4[1], c4[2]];
            }
            if let Some(rc) = vecs.get("_RimColor") {
                let c4 = json_vec4(rc, [0.0, 0.0, 0.0, 1.0]);
                dst.mtoon.parametric_rim_color = [c4[0], c4[1], c4[2]];
            }
            if let Some(oc) = vecs.get("_OutlineColor") {
                let c4 = json_vec4(oc, [0.0, 0.0, 0.0, 1.0]);
                dst.mtoon.outline_color = [c4[0], c4[1], c4[2]];
            }
            if let Some(ec) = vecs.get("_EmissionColor") {
                let c4 = json_vec4(ec, [0.0, 0.0, 0.0, 1.0]);
                dst.emissive_factor = [c4[0], c4[1], c4[2]];
            }
        }
        if let Some(floats) = prop.get("floatProperties").and_then(Value::as_object) {
            if let Some(v) = floats.get("_ShadeShift").and_then(Value::as_f64) {
                dst.mtoon.shading_shift_factor = v as f32;
            }
            if let Some(v) = floats.get("_ShadeToony").and_then(Value::as_f64) {
                dst.mtoon.shading_toony_factor = v as f32;
            }
            if let Some(v) = floats.get("_RimFresnelPower").and_then(Value::as_f64) {
                dst.mtoon.parametric_rim_fresnel_power = v as f32;
            }
            if let Some(v) = floats.get("_RimLift").and_then(Value::as_f64) {
                dst.mtoon.parametric_rim_lift = v as f32;
            }
            if let Some(mode) = floats.get("_OutlineWidthMode").and_then(Value::as_f64) {
                dst.mtoon.outline_width_mode = match mode.round() as i32 {
                    1 => OutlineWidthMode::WorldCoordinates,
                    2 => OutlineWidthMode::ScreenCoordinates,
                    _ => OutlineWidthMode::None,
                };
            }
            if let Some(w) = floats.get("_OutlineWidth").and_then(Value::as_f64) {
                let w_f32 = w as f32;
                dst.mtoon.outline_width_factor = match dst.mtoon.outline_width_mode {
                    OutlineWidthMode::WorldCoordinates => w_f32 * 0.01,
                    _ => w_f32,
                };
            }
            if let Some(v) = floats.get("_OutlineLightingMix").and_then(Value::as_f64) {
                dst.mtoon.outline_lighting_mix_factor = v as f32;
            }
            if let Some(v) = floats.get("_ZWrite").and_then(Value::as_f64) {
                dst.mtoon.transparent_with_z_write = v >= 0.5;
            }
            if let Some(cutoff) = floats.get("_Cutoff").and_then(Value::as_f64)
                && matches!(dst.alpha_mode, AlphaMode::Mask { .. })
            {
                dst.alpha_mode = AlphaMode::Mask {
                    cutoff: cutoff as f32,
                };
            }
        }
        if let Some(texs) = prop.get("textureProperties").and_then(Value::as_object) {
            if let Some(idx) = texs.get("_MainTex").and_then(Value::as_u64) {
                dst.base_color_texture = Some(VrmTextureRef::new(idx as usize, 0));
            }
            if let Some(idx) = texs.get("_ShadeTexture").and_then(Value::as_u64) {
                dst.mtoon.shade_texture = Some(VrmTextureRef::new(idx as usize, 0));
            }
            if let Some(idx) = texs.get("_RimTexture").and_then(Value::as_u64) {
                dst.mtoon.rim_multiply_texture = Some(VrmTextureRef::new(idx as usize, 0));
            }
            if let Some(idx) = texs.get("_SphereAdd").and_then(Value::as_u64) {
                dst.mtoon.matcap_texture = Some(VrmTextureRef::new(idx as usize, 0));
                dst.mtoon.matcap_factor = [1.0, 1.0, 1.0];
            }
            if let Some(idx) = texs.get("_OutlineWidthTexture").and_then(Value::as_u64) {
                dst.mtoon.outline_width_multiply_texture =
                    Some(VrmTextureRef::new(idx as usize, 0));
            }
            if let Some(idx) = texs.get("_EmissionMap").and_then(Value::as_u64) {
                dst.emissive_texture = Some(VrmTextureRef::new(idx as usize, 0));
            }
        }
    }
}

fn compute_model_bounds(
    nodes: &[VrmNode],
    meshes: &[VrmMesh],
    rest_world: &[Mat4],
) -> (Vec3, Vec3) {
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    let mut found = false;

    for (n_idx, node) in nodes.iter().enumerate() {
        let Some(m_idx) = node.mesh else {
            continue;
        };
        let Some(mesh) = meshes.get(m_idx) else {
            continue;
        };
        let world = rest_world.get(n_idx).copied().unwrap_or(Mat4::IDENTITY);
        for prim in &mesh.primitives {
            for v in &prim.vertices {
                let p = world.transform_point3(Vec3::from_array(v.position));
                if p.is_finite() {
                    bmin = bmin.min(p);
                    bmax = bmax.max(p);
                    found = true;
                }
            }
        }
    }

    if !found {
        for &w in rest_world {
            let p = w.w_axis.truncate();
            if p.is_finite() {
                bmin = bmin.min(p);
                bmax = bmax.max(p);
                found = true;
            }
        }
    }

    if found {
        (bmin, bmax)
    } else {
        (Vec3::new(-0.4, 0.0, -0.4), Vec3::new(0.4, 1.6, 0.4))
    }
}

fn validate_vrm_model(model: &VrmModelData) -> Result<(), VrmError> {
    for &req in &HumanBone::REQUIRED {
        let Some(node_idx) = model.humanoid.bone_node(req) else {
            return Err(VrmError::MissingRequiredBone { bone: req.as_str() });
        };
        if node_idx >= model.nodes.len() {
            return Err(VrmError::InvalidNodeIndex {
                context: "humanoid.bone",
                index: node_idx,
                node_count: model.nodes.len(),
            });
        }
    }

    for mesh in &model.meshes {
        for prim in &mesh.primitives {
            for v in &prim.vertices {
                if !v.position.iter().all(|x| x.is_finite())
                    || !v.normal.iter().all(|x| x.is_finite())
                    || !v.outline_normal.iter().all(|x| x.is_finite())
                    || !v.weights_0.iter().all(|x| x.is_finite())
                {
                    return Err(VrmError::Validation(format!(
                        "mesh `{}` contains non-finite vertex attribute",
                        mesh.name
                    )));
                }
            }
        }
    }

    for col in &model.spring_bone.colliders {
        if col.node >= model.nodes.len() {
            return Err(VrmError::InvalidNodeIndex {
                context: "springBone.collider",
                index: col.node,
                node_count: model.nodes.len(),
            });
        }
        let radius = match col.shape {
            ColliderShape::Sphere { radius, .. } | ColliderShape::Capsule { radius, .. } => radius,
        };
        if !radius.is_finite() || radius <= 0.0 {
            return Err(VrmError::Validation(format!(
                "spring collider radius must be positive and finite, got {radius}"
            )));
        }
    }

    for chain in &model.spring_bone.chains {
        for j in &chain.joints {
            if j.node >= model.nodes.len() {
                return Err(VrmError::InvalidNodeIndex {
                    context: "springBone.joint",
                    index: j.node,
                    node_count: model.nodes.len(),
                });
            }
            if !j.hit_radius.is_finite()
                || j.hit_radius < 0.0
                || !j.stiffness.is_finite()
                || !j.drag_force.is_finite()
            {
                return Err(VrmError::Validation(format!(
                    "spring joint in chain `{}` has invalid physical parameters",
                    chain.name
                )));
            }
        }
    }

    for expr in model.expressions.values() {
        for bind in &expr.morph_target_binds {
            if bind.node >= model.nodes.len() {
                return Err(VrmError::InvalidNodeIndex {
                    context: "expression.morphTargetBind",
                    index: bind.node,
                    node_count: model.nodes.len(),
                });
            }
        }
        for bind in &expr.material_color_binds {
            if bind.material >= model.materials.len() {
                return Err(VrmError::Validation(format!(
                    "expression `{}` references invalid material index {}",
                    expr.name, bind.material
                )));
            }
        }
    }

    Ok(())
}

fn json_str(obj: &Value, key: &str) -> Option<String> {
    obj.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn json_f32(obj: &Value, key: &str, default: f32) -> f32 {
    obj.get(key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map_or(default, |v| v as f32)
}

fn json_vec3(val: &Value, default: [f32; 3]) -> [f32; 3] {
    let Some(arr) = val.as_array() else {
        return default;
    };
    if arr.len() < 3 {
        return default;
    }
    [
        arr[0].as_f64().unwrap_or(f64::from(default[0])) as f32,
        arr[1].as_f64().unwrap_or(f64::from(default[1])) as f32,
        arr[2].as_f64().unwrap_or(f64::from(default[2])) as f32,
    ]
}

fn json_vec4(val: &Value, default: [f32; 4]) -> [f32; 4] {
    let Some(arr) = val.as_array() else {
        return default;
    };
    if arr.len() < 4 {
        return default;
    }
    [
        arr[0].as_f64().unwrap_or(f64::from(default[0])) as f32,
        arr[1].as_f64().unwrap_or(f64::from(default[1])) as f32,
        arr[2].as_f64().unwrap_or(f64::from(default[2])) as f32,
        arr[3].as_f64().unwrap_or(f64::from(default[3])) as f32,
    ]
}

fn json_xyz_or_array(val: &Value) -> Vec3 {
    if let Some(arr) = val.as_array()
        && arr.len() >= 3
    {
        return Vec3::new(
            arr[0].as_f64().unwrap_or(0.0) as f32,
            arr[1].as_f64().unwrap_or(0.0) as f32,
            arr[2].as_f64().unwrap_or(0.0) as f32,
        );
    }
    if val.is_object() {
        return Vec3::new(
            json_f32(val, "x", 0.0),
            json_f32(val, "y", 0.0),
            json_f32(val, "z", 0.0),
        );
    }
    Vec3::ZERO
}

fn json_texture_ref(val: &Value) -> Option<VrmTextureRef> {
    let index = val.get("index").and_then(Value::as_u64)? as usize;
    let tex_coord = val.get("texCoord").and_then(Value::as_u64).unwrap_or(0) as u32;
    let mut tr = VrmTextureRef::new(index, tex_coord);
    if let Some(xform) = val
        .get("extensions")
        .and_then(|e| e.get("KHR_texture_transform"))
    {
        if let Some(off) = xform.get("offset").and_then(Value::as_array)
            && off.len() >= 2
        {
            tr.offset = [
                off[0].as_f64().unwrap_or(0.0) as f32,
                off[1].as_f64().unwrap_or(0.0) as f32,
            ];
        }
        if let Some(sc) = xform.get("scale").and_then(Value::as_array)
            && sc.len() >= 2
        {
            tr.scale = [
                sc[0].as_f64().unwrap_or(1.0) as f32,
                sc[1].as_f64().unwrap_or(1.0) as f32,
            ];
        }
        tr.rotation = json_f32(xform, "rotation", 0.0);
    }
    Some(tr)
}
