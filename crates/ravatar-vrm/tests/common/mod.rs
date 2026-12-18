#![allow(dead_code)]

use glam::{Mat4, Quat, Vec3};
use serde_json::{Value, json};

/// Minimal valid 1x1 white RGBA PNG image bytes.
const TINY_PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
    0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, // 1x1
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, // RGBA + CRC
    0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, // IDAT
    0x78, 0x9C, 0x63, 0xF8, 0xFF, 0xFF, 0xFF, 0x7F, 0x00, 0x09, 0xFB, 0x03,
    0xFD, // compressed white px
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, // IEND
    0xAE, 0x42, 0x60, 0x82,
];

/// Packs glTF JSON and binary buffer into a 4-byte aligned GLB v2 container.
pub fn pack_glb(json_val: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json_bytes = serde_json::to_vec(json_val).expect("serialize glTF JSON");
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }

    let mut bin_bytes = bin.to_vec();
    while !bin_bytes.len().is_multiple_of(4) {
        bin_bytes.push(0);
    }

    let has_bin = !bin_bytes.is_empty();
    let total_len = 12 + 8 + json_bytes.len() + if has_bin { 8 + bin_bytes.len() } else { 0 };

    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total_len as u32).to_le_bytes());

    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);

    if has_bin {
        out.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin_bytes);
    }

    out
}

struct BinBuilder {
    buf: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl BinBuilder {
    fn new() -> Self {
        Self {
            buf: Vec::new(),
            views: Vec::new(),
            accessors: Vec::new(),
        }
    }

    fn align4(&mut self) {
        while !self.buf.len().is_multiple_of(4) {
            self.buf.push(0);
        }
    }

    fn push_bytes_view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.align4();
        let byte_offset = self.buf.len();
        self.buf.extend_from_slice(bytes);
        let idx = self.views.len();
        let mut view = json!({
            "buffer": 0,
            "byteOffset": byte_offset,
            "byteLength": bytes.len(),
        });
        if let Some(t) = target {
            view["target"] = json!(t);
        }
        self.views.push(view);
        idx
    }

    fn push_f32_scalar(&mut self, data: &[f32], with_minmax: bool) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        let mut min_v = f32::INFINITY;
        let mut max_v = f32::NEG_INFINITY;
        for &v in data {
            min_v = min_v.min(v);
            max_v = max_v.max(v);
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let bv = self.push_bytes_view(&bytes, None);
        let idx = self.accessors.len();
        let mut acc = json!({
            "bufferView": bv,
            "componentType": 5126, // FLOAT
            "count": data.len(),
            "type": "SCALAR",
        });
        if with_minmax && !data.is_empty() {
            acc["min"] = json!([min_v]);
            acc["max"] = json!([max_v]);
        }
        self.accessors.push(acc);
        idx
    }

    fn push_vec2_f32(&mut self, data: &[[f32; 2]]) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 8);
        for &v in data {
            bytes.extend_from_slice(&v[0].to_le_bytes());
            bytes.extend_from_slice(&v[1].to_le_bytes());
        }
        let bv = self.push_bytes_view(&bytes, Some(34962));
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": 5126,
            "count": data.len(),
            "type": "VEC2",
        }));
        idx
    }

    fn push_vec3_f32(
        &mut self,
        data: &[[f32; 3]],
        target: Option<u32>,
        with_minmax: bool,
    ) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 12);
        let mut min_v = [f32::INFINITY; 3];
        let mut max_v = [f32::NEG_INFINITY; 3];
        for &v in data {
            for c in 0..3 {
                min_v[c] = min_v[c].min(v[c]);
                max_v[c] = max_v[c].max(v[c]);
            }
            bytes.extend_from_slice(&v[0].to_le_bytes());
            bytes.extend_from_slice(&v[1].to_le_bytes());
            bytes.extend_from_slice(&v[2].to_le_bytes());
        }
        let bv = self.push_bytes_view(&bytes, target);
        let idx = self.accessors.len();
        let mut acc = json!({
            "bufferView": bv,
            "componentType": 5126,
            "count": data.len(),
            "type": "VEC3",
        });
        if with_minmax && !data.is_empty() {
            acc["min"] = json!(min_v);
            acc["max"] = json!(max_v);
        }
        self.accessors.push(acc);
        idx
    }

    fn push_vec4_f32(&mut self, data: &[[f32; 4]], target: Option<u32>) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 16);
        for &v in data {
            for c in v {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let bv = self.push_bytes_view(&bytes, target);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": 5126,
            "count": data.len(),
            "type": "VEC4",
        }));
        idx
    }

    fn push_vec4_u16(&mut self, data: &[[u16; 4]]) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 8);
        for &v in data {
            for c in v {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let bv = self.push_bytes_view(&bytes, Some(34962));
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": 5123, // UNSIGNED_SHORT
            "count": data.len(),
            "type": "VEC4",
        }));
        idx
    }

    fn push_indices_u16(&mut self, data: &[u16]) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * 2);
        for &i in data {
            bytes.extend_from_slice(&i.to_le_bytes());
        }
        let bv = self.push_bytes_view(&bytes, Some(34963));
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": 5123,
            "count": data.len(),
            "type": "SCALAR",
        }));
        idx
    }

    fn push_mat4(&mut self, mats: &[Mat4]) -> usize {
        let mut bytes = Vec::with_capacity(mats.len() * 64);
        for m in mats {
            for f in m.to_cols_array() {
                bytes.extend_from_slice(&f.to_le_bytes());
            }
        }
        let bv = self.push_bytes_view(&bytes, None);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": 5126,
            "count": mats.len(),
            "type": "MAT4",
        }));
        idx
    }
}

struct SkeletonNodeSpec {
    name: &'static str,
    bone: Option<&'static str>,
    parent: Option<usize>,
    translation: [f32; 3],
}

fn humanoid_layout(vrm0_neg_z: bool) -> Vec<SkeletonNodeSpec> {
    let sx = if vrm0_neg_z { -1.0 } else { 1.0 };
    let sz = if vrm0_neg_z { -1.0 } else { 1.0 };
    vec![
        SkeletonNodeSpec {
            name: "Hips",
            bone: Some("hips"),
            parent: None,
            translation: [0.0, 0.90, 0.0],
        },
        SkeletonNodeSpec {
            name: "Spine",
            bone: Some("spine"),
            parent: Some(0),
            translation: [0.0, 0.12, 0.0],
        },
        SkeletonNodeSpec {
            name: "Chest",
            bone: Some("chest"),
            parent: Some(1),
            translation: [0.0, 0.14, 0.0],
        },
        SkeletonNodeSpec {
            name: "UpperChest",
            bone: Some("upperChest"),
            parent: Some(2),
            translation: [0.0, 0.12, 0.0],
        },
        SkeletonNodeSpec {
            name: "Neck",
            bone: Some("neck"),
            parent: Some(3),
            translation: [0.0, 0.10, 0.0],
        },
        SkeletonNodeSpec {
            name: "Head",
            bone: Some("head"),
            parent: Some(4),
            translation: [0.0, 0.10, 0.0],
        },
        SkeletonNodeSpec {
            name: "LeftEye",
            bone: Some("leftEye"),
            parent: Some(5),
            translation: [0.035 * sx, 0.06, 0.06 * sz],
        },
        SkeletonNodeSpec {
            name: "RightEye",
            bone: Some("rightEye"),
            parent: Some(5),
            translation: [-0.035 * sx, 0.06, 0.06 * sz],
        },
        SkeletonNodeSpec {
            name: "LeftUpperArm",
            bone: Some("leftUpperArm"),
            parent: Some(3),
            translation: [0.16 * sx, 0.06, 0.0],
        },
        SkeletonNodeSpec {
            name: "LeftLowerArm",
            bone: Some("leftLowerArm"),
            parent: Some(8),
            translation: [0.25 * sx, 0.0, 0.0],
        },
        SkeletonNodeSpec {
            name: "LeftHand",
            bone: Some("leftHand"),
            parent: Some(9),
            translation: [0.24 * sx, 0.0, 0.0],
        },
        SkeletonNodeSpec {
            name: "RightUpperArm",
            bone: Some("rightUpperArm"),
            parent: Some(3),
            translation: [-0.16 * sx, 0.06, 0.0],
        },
        SkeletonNodeSpec {
            name: "RightLowerArm",
            bone: Some("rightLowerArm"),
            parent: Some(11),
            translation: [-0.25 * sx, 0.0, 0.0],
        },
        SkeletonNodeSpec {
            name: "RightHand",
            bone: Some("rightHand"),
            parent: Some(12),
            translation: [-0.24 * sx, 0.0, 0.0],
        },
        SkeletonNodeSpec {
            name: "LeftUpperLeg",
            bone: Some("leftUpperLeg"),
            parent: Some(0),
            translation: [0.10 * sx, -0.04, 0.0],
        },
        SkeletonNodeSpec {
            name: "LeftLowerLeg",
            bone: Some("leftLowerLeg"),
            parent: Some(14),
            translation: [0.0, -0.40, 0.0],
        },
        SkeletonNodeSpec {
            name: "LeftFoot",
            bone: Some("leftFoot"),
            parent: Some(15),
            translation: [0.0, -0.40, 0.0],
        },
        SkeletonNodeSpec {
            name: "RightUpperLeg",
            bone: Some("rightUpperLeg"),
            parent: Some(0),
            translation: [-0.10 * sx, -0.04, 0.0],
        },
        SkeletonNodeSpec {
            name: "RightLowerLeg",
            bone: Some("rightLowerLeg"),
            parent: Some(17),
            translation: [0.0, -0.40, 0.0],
        },
        SkeletonNodeSpec {
            name: "RightFoot",
            bone: Some("rightFoot"),
            parent: Some(18),
            translation: [0.0, -0.40, 0.0],
        },
        SkeletonNodeSpec {
            name: "Hair_0",
            bone: None,
            parent: Some(5),
            translation: [0.0, 0.12, -0.17 * sz],
        },
        SkeletonNodeSpec {
            name: "Hair_1",
            bone: None,
            parent: Some(20),
            translation: [0.0, -0.18, 0.0],
        },
        SkeletonNodeSpec {
            name: "Hair_2",
            bone: None,
            parent: Some(21),
            translation: [0.0, -0.18, 0.0],
        },
        SkeletonNodeSpec {
            name: "TwistTarget",
            bone: None,
            parent: Some(8),
            translation: [0.08 * sx, 0.0, 0.0],
        },
    ]
}

const MORPH_NAMES: [&str; 17] = [
    "happy",
    "angry",
    "sad",
    "relaxed",
    "surprised",
    "blink",
    "blinkLeft",
    "blinkRight",
    "aa",
    "ih",
    "ou",
    "ee",
    "oh",
    "lookLeft",
    "lookRight",
    "lookUp",
    "lookDown",
];

fn build_geometry_and_skin(
    bb: &mut BinBuilder,
    layout: &[SkeletonNodeSpec],
    vrm0_neg_z: bool,
) -> (Value, Value, Vec<Value>, usize) {
    let sx = if vrm0_neg_z { -1.0 } else { 1.0 };
    let sz = if vrm0_neg_z { -1.0 } else { 1.0 };

    // 6 vertices: vertices 1 and 3 share position [0.0, 1.54, 0.10*sz] with divergent normals
    // to test smooth outline normal averaging!
    let positions = vec![
        [-0.12 * sx, 1.40, 0.08 * sz],
        [0.0, 1.54, 0.10 * sz],
        [0.12 * sx, 1.40, 0.08 * sz],
        [0.0, 1.54, 0.10 * sz],
        [0.12 * sx, 1.56, 0.02 * sz],
        [0.0, 0.06, 0.0],
    ];
    let normals = vec![
        [0.0, 0.0, 1.0 * sz],
        [0.0, 0.0, 1.0 * sz],
        [0.0, 0.0, 1.0 * sz],
        [1.0 * sx, 0.0, 0.0],
        [1.0 * sx, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let uvs = vec![
        [0.0, 0.0],
        [0.5, 1.0],
        [1.0, 0.0],
        [0.5, 1.0],
        [1.0, 1.0],
        [0.5, 0.5],
    ];
    // Bind face vertices to Head (node 5) and foot vertex to LeftFoot (node 16)
    let joints = vec![
        [5, 0, 0, 0],
        [5, 0, 0, 0],
        [5, 0, 0, 0],
        [5, 0, 0, 0],
        [5, 0, 0, 0],
        [16, 0, 0, 0],
    ];
    let weights = vec![
        [1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
    ];
    let indices = vec![0u16, 1, 2, 3, 4, 2];

    let acc_pos = bb.push_vec3_f32(&positions, Some(34962), true);
    let acc_norm = bb.push_vec3_f32(&normals, Some(34962), false);
    let acc_uv = bb.push_vec2_f32(&uvs);
    let acc_joints = bb.push_vec4_u16(&joints);
    let acc_weights = bb.push_vec4_f32(&weights, Some(34962));
    let acc_idx = bb.push_indices_u16(&indices);

    let mut targets = Vec::with_capacity(MORPH_NAMES.len());
    for (m_idx, _) in MORPH_NAMES.iter().enumerate() {
        let delta_y = 0.005 * ((m_idx + 1) as f32);
        let p_deltas = vec![
            [0.0, delta_y, 0.0],
            [0.0, delta_y, 0.0],
            [0.0, delta_y, 0.0],
            [0.0, delta_y, 0.0],
            [0.0, delta_y, 0.0],
            [0.0, 0.0, 0.0],
        ];
        let d_acc = bb.push_vec3_f32(&p_deltas, Some(34962), true);
        targets.push(json!({ "POSITION": d_acc }));
    }

    // Accessory mesh (Santa hat triangle)
    let hat_pos = vec![
        [-0.08 * sx, 0.0, 0.0],
        [0.08 * sx, 0.0, 0.0],
        [0.0, 0.16, 0.0],
    ];
    let hat_norm = vec![[0.0, 0.0, 1.0 * sz]; 3];
    let hat_idx = vec![0u16, 1, 2];
    let acc_hat_pos = bb.push_vec3_f32(&hat_pos, Some(34962), true);
    let acc_hat_norm = bb.push_vec3_f32(&hat_norm, Some(34962), false);
    let acc_hat_idx = bb.push_indices_u16(&hat_idx);

    // Compute world positions for inverse bind matrices
    let mut world_pos = vec![Vec3::ZERO; layout.len()];
    for (i, n) in layout.iter().enumerate() {
        let t = Vec3::from_array(n.translation);
        world_pos[i] = match n.parent {
            Some(p) => world_pos[p] + t,
            None => t,
        };
    }
    let ibms: Vec<Mat4> = world_pos
        .iter()
        .map(|&p| Mat4::from_translation(-p))
        .collect();
    let acc_ibm = bb.push_mat4(&ibms);

    let img_bv = bb.push_bytes_view(TINY_PNG_1X1, None);

    let meshes_json = vec![
        json!({
            "name": "BodyMesh",
            "weights": vec![0.0_f32; MORPH_NAMES.len()],
            "extras": { "targetNames": MORPH_NAMES },
            "primitives": [{
                "attributes": {
                    "POSITION": acc_pos,
                    "NORMAL": acc_norm,
                    "TEXCOORD_0": acc_uv,
                    "JOINTS_0": acc_joints,
                    "WEIGHTS_0": acc_weights,
                },
                "indices": acc_idx,
                "material": 0,
                "targets": targets,
            }]
        }),
        json!({
            "name": "SantaHatMesh",
            "primitives": [{
                "attributes": {
                    "POSITION": acc_hat_pos,
                    "NORMAL": acc_hat_norm,
                },
                "indices": acc_hat_idx,
                "material": 0,
            }]
        }),
    ];

    let skin_joints: Vec<usize> = (0..layout.len()).collect();
    let skin_json = json!({
        "name": "BodySkin",
        "inverseBindMatrices": acc_ibm,
        "joints": skin_joints,
        "skeleton": 0,
    });

    let image_json = json!({
        "name": "base_tex",
        "mimeType": "image/png",
        "bufferView": img_bv,
    });

    (json!(meshes_json), skin_json, vec![image_json], 0)
}

fn build_nodes_json(
    layout: &[SkeletonNodeSpec],
    mesh_node_idx: usize,
    hat_node_idx: usize,
) -> Vec<Value> {
    let mut children_map: Vec<Vec<usize>> = vec![Vec::new(); layout.len() + 2];
    for (i, spec) in layout.iter().enumerate() {
        if let Some(p) = spec.parent {
            children_map[p].push(i);
        }
    }
    // Parent Acc_SantaHat under Head (5)
    children_map[5].push(hat_node_idx);

    let mut nodes = Vec::with_capacity(layout.len() + 2);
    for (i, spec) in layout.iter().enumerate() {
        let mut obj = json!({
            "name": spec.name,
            "translation": spec.translation,
            "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0],
        });
        if !children_map[i].is_empty() {
            obj["children"] = json!(children_map[i]);
        }
        nodes.push(obj);
    }

    // Node 24: BodyMesh (root mesh node)
    nodes.push(json!({
        "name": "Body_Outfit",
        "mesh": 0,
        "skin": 0,
    }));
    // Node 25: Acc_SantaHat (child of Head)
    nodes.push(json!({
        "name": "Acc_SantaHat",
        "translation": [0.0, 0.22, 0.0],
        "mesh": 1,
    }));
    let _ = mesh_node_idx;
    nodes
}

/// Builds a deterministic VRM 1.0 humanoid fixture (`+Z` forward, 20+ bones, Sphere+Capsule colliders,
/// `VRMC_node_constraint`, MToon 1.0 material, embedded PNG, and `extras.ravatar`).
pub fn build_minimal_vrm1_glb() -> Vec<u8> {
    let layout = humanoid_layout(false);
    let mut bb = BinBuilder::new();
    let (meshes_json, skin_json, images_json, _) = build_geometry_and_skin(&mut bb, &layout, false);
    let mesh_node_idx = layout.len();
    let hat_node_idx = layout.len() + 1;
    let mut nodes_json = build_nodes_json(&layout, mesh_node_idx, hat_node_idx);

    // Add VRMC_node_constraint Roll on node 23 (TwistTarget <- LeftUpperArm 8)
    nodes_json[23]["extensions"] = json!({
        "VRMC_node_constraint": {
            "specVersion": "1.0",
            "constraint": {
                "roll": {
                    "source": 8,
                    "rollAxis": "X",
                    "weight": 0.5,
                }
            }
        }
    });

    let mut human_bones = serde_json::Map::new();
    for (i, spec) in layout.iter().enumerate() {
        if let Some(bone) = spec.bone {
            human_bones.insert(bone.to_owned(), json!({ "node": i }));
        }
    }

    let mut preset_exprs = serde_json::Map::new();
    for (idx, name) in MORPH_NAMES.iter().enumerate() {
        preset_exprs.insert(
            (*name).to_owned(),
            json!({
                "isBinary": false,
                "overrideBlink": "none",
                "overrideLookAt": "none",
                "overrideMouth": "none",
                "morphTargetBinds": [{
                    "node": mesh_node_idx,
                    "index": idx,
                    "weight": 1.0
                }]
            }),
        );
    }

    let custom_exprs = json!({
        "wideBlock": {
            "isBinary": false,
            "overrideBlink": "block",
            "overrideLookAt": "none",
            "overrideMouth": "none",
            "morphTargetBinds": [{
                "node": mesh_node_idx,
                "index": 4,
                "weight": 0.8
            }]
        }
    });

    let doc_json = json!({
        "asset": { "version": "2.0", "generator": "ravatar-vrm-test-fixture" },
        "extensionsUsed": [
            "VRMC_vrm",
            "VRMC_springBone",
            "VRMC_materials_mtoon",
            "VRMC_node_constraint"
        ],
        "extras": {
            "ravatar": {
                "schema": "ravatar-3d/v1",
                "camera": { "framing": "bust", "fovDeg": 28.0 },
                "blush": { "enabled": true, "color": "#ff6b80", "intensity": 0.55 },
                "parts": [
                    {
                        "id": "outfit_main",
                        "role": "body",
                        "nodes": ["Body_Outfit"],
                        "optional": false
                    },
                    {
                        "id": "santa_hat",
                        "role": "accessory_head",
                        "nodes": ["Acc_SantaHat"],
                        "optional": true
                    }
                ]
            }
        },
        "scene": 0,
        "scenes": [{ "nodes": [0, mesh_node_idx] }],
        "nodes": nodes_json,
        "meshes": meshes_json,
        "skins": [skin_json],
        "images": images_json,
        "samplers": [{ "magFilter": 9729, "minFilter": 9729 }],
        "textures": [{ "source": 0, "sampler": 0 }],
        "materials": [{
            "name": "FaceMToon",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 0.95, 0.92, 1.0],
                "baseColorTexture": { "index": 0 }
            },
            "extensions": {
                "VRMC_materials_mtoon": {
                    "specVersion": "1.0",
                    "shadeColorFactor": [0.82, 0.72, 0.76],
                    "shadingShiftFactor": -0.05,
                    "shadingToonyFactor": 0.92,
                    "parametricRimColorFactor": [1.0, 0.9, 0.85],
                    "parametricRimFresnelPowerFactor": 4.0,
                    "outlineWidthMode": "worldCoordinates",
                    "outlineWidthFactor": 0.002,
                    "outlineColorFactor": [0.15, 0.12, 0.14]
                }
            }
        }],
        "buffers": [{ "byteLength": bb.buf.len() }],
        "bufferViews": bb.views,
        "accessors": bb.accessors,
        "extensions": {
            "VRMC_vrm": {
                "specVersion": "1.0",
                "meta": {
                    "name": "Minimal Humanoid VRM1",
                    "authors": ["Ravatar Tests"],
                    "licenseUrl": "https://creativecommons.org/publicdomain/zero/1.0/",
                    "avatarPermission": "everyone",
                    "commercialUsage": "personalProfit",
                    "thumbnailImage": 0
                },
                "humanoid": {
                    "humanBones": human_bones
                },
                "expressions": {
                    "preset": preset_exprs,
                    "custom": custom_exprs
                },
                "lookAt": {
                    "offsetFromHeadBone": [0.0, 0.06, 0.0],
                    "type": "bone",
                    "rangeMapHorizontalInner": { "inputMaxValue": 90.0, "outputScale": 12.0 },
                    "rangeMapHorizontalOuter": { "inputMaxValue": 90.0, "outputScale": 15.0 },
                    "rangeMapVerticalDown": { "inputMaxValue": 90.0, "outputScale": 10.0 },
                    "rangeMapVerticalUp": { "inputMaxValue": 90.0, "outputScale": 10.0 }
                }
            },
            "VRMC_springBone": {
                "specVersion": "1.0",
                "colliders": [
                    {
                        "node": 5,
                        "shape": {
                            "sphere": { "offset": [0.0, 0.04, 0.0], "radius": 0.13 }
                        }
                    },
                    {
                        "node": 3,
                        "shape": {
                            "capsule": {
                                "offset": [0.0, -0.06, 0.0],
                                "tail": [0.0, 0.10, 0.0],
                                "radius": 0.14
                            }
                        }
                    }
                ],
                "colliderGroups": [
                    { "name": "HeadAndChest", "colliders": [0, 1] }
                ],
                "springs": [
                    {
                        "name": "BackHair",
                        "colliderGroups": [0],
                        "joints": [
                            {
                                "node": 20,
                                "hitRadius": 0.025,
                                "stiffness": 1.0,
                                "gravityPower": 0.5,
                                "gravityDir": [0.0, -1.0, 0.0],
                                "dragForce": 0.4
                            },
                            {
                                "node": 21,
                                "hitRadius": 0.025,
                                "stiffness": 0.8,
                                "gravityPower": 0.6,
                                "gravityDir": [0.0, -1.0, 0.0],
                                "dragForce": 0.4
                            },
                            {
                                "node": 22,
                                "hitRadius": 0.02,
                                "stiffness": 0.6,
                                "gravityPower": 0.6,
                                "gravityDir": [0.0, -1.0, 0.0],
                                "dragForce": 0.4
                            }
                        ]
                    }
                ]
            }
        }
    });

    pack_glb(&doc_json, &bb.buf)
}

/// Builds an equivalent VRM 0.x humanoid fixture facing `-Z` forward with `VRM` extension,
/// `blendShapeGroups` (`Joy`, `Sorrow`, `Fun`, `A..O` weighted 0..100), `stiffiness` typo, and `VRM/MToon`.
pub fn build_minimal_vrm0_glb() -> Vec<u8> {
    let layout = humanoid_layout(true);
    let mut bb = BinBuilder::new();
    let (meshes_json, skin_json, images_json, _) = build_geometry_and_skin(&mut bb, &layout, true);
    let mesh_node_idx = layout.len();
    let hat_node_idx = layout.len() + 1;
    let nodes_json = build_nodes_json(&layout, mesh_node_idx, hat_node_idx);

    let human_bones: Vec<Value> = layout
        .iter()
        .enumerate()
        .filter_map(|(i, spec)| {
            spec.bone.map(|bone| {
                json!({
                    "bone": bone,
                    "node": i,
                    "useDefaultValues": true
                })
            })
        })
        .collect();

    let vrm0_presets = [
        ("Joy", "joy", 0usize),
        ("Angry", "angry", 1),
        ("Sorrow", "sorrow", 2),
        ("Fun", "fun", 3),
        ("Surprised", "surprised", 4),
        ("Blink", "blink", 5),
        ("Blink_L", "blink_l", 6),
        ("Blink_R", "blink_r", 7),
        ("A", "a", 8),
        ("I", "i", 9),
        ("U", "u", 10),
        ("E", "e", 11),
        ("O", "o", 12),
        ("LookLeft", "lookleft", 13),
        ("LookRight", "lookright", 14),
        ("LookUp", "lookup", 15),
        ("LookDown", "lookdown", 16),
    ];

    let blend_groups: Vec<Value> = vrm0_presets
        .iter()
        .map(|&(name, preset, idx)| {
            json!({
                "name": name,
                "presetName": preset,
                "isBinary": false,
                "binds": [{
                    "mesh": 0,
                    "index": idx,
                    "weight": 100.0
                }],
                "materialValues": []
            })
        })
        .collect();

    let doc_json = json!({
        "asset": { "version": "2.0", "generator": "ravatar-vrm0-test-fixture" },
        "extensionsUsed": ["VRM"],
        "scene": 0,
        "scenes": [{ "nodes": [0, mesh_node_idx] }],
        "nodes": nodes_json,
        "meshes": meshes_json,
        "skins": [skin_json],
        "images": images_json,
        "samplers": [{ "magFilter": 9729, "minFilter": 9729 }],
        "textures": [{ "source": 0, "sampler": 0 }],
        "materials": [{
            "name": "FaceMToon0",
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 0.95, 0.92, 1.0],
                "baseColorTexture": { "index": 0 }
            }
        }],
        "buffers": [{ "byteLength": bb.buf.len() }],
        "bufferViews": bb.views,
        "accessors": bb.accessors,
        "extensions": {
            "VRM": {
                "exporterVersion": "UniVRM-0.99",
                "specVersion": "0.0",
                "meta": {
                    "title": "Minimal Humanoid VRM0",
                    "author": "Ravatar Tests",
                    "allowedUserName": "Everyone",
                    "commercialUssageName": "Allow",
                    "licenseName": "CC0",
                    "texture": 0
                },
                "humanoid": {
                    "humanBones": human_bones
                },
                "firstPerson": {
                    "firstPersonBone": 5,
                    "firstPersonBoneOffset": { "x": 0.0, "y": 0.06, "z": 0.0 },
                    "lookAtTypeName": "Bone",
                    "lookAtHorizontalInner": { "xRange": 90.0, "yRange": 12.0 },
                    "lookAtHorizontalOuter": { "xRange": 90.0, "yRange": 15.0 },
                    "lookAtVerticalDown": { "xRange": 90.0, "yRange": 10.0 },
                    "lookAtVerticalUp": { "xRange": 90.0, "yRange": 10.0 }
                },
                "blendShapeMaster": {
                    "blendShapeGroups": blend_groups
                },
                "secondaryAnimation": {
                    "colliderGroups": [
                        {
                            "node": 5,
                            "colliders": [{
                                "offset": { "x": 0.0, "y": 0.04, "z": 0.0 },
                                "radius": 0.13
                            }]
                        }
                    ],
                    "boneGroups": [
                        {
                            "comment": "BackHair0",
                            "stiffiness": 1.0,
                            "gravityPower": 0.5,
                            "gravityDir": { "x": 0.0, "y": -1.0, "z": 0.0 },
                            "dragForce": 0.4,
                            "center": -1,
                            "hitRadius": 0.025,
                            "bones": [20],
                            "colliderGroups": [0]
                        }
                    ]
                },
                "materialProperties": [{
                    "name": "FaceMToon0",
                    "shader": "VRM/MToon",
                    "vectorProperties": {
                        "_Color": [1.0, 0.95, 0.92, 1.0],
                        "_ShadeColor": [0.80, 0.70, 0.75, 1.0],
                        "_OutlineColor": [0.15, 0.12, 0.14, 1.0]
                    },
                    "floatProperties": {
                        "_ShadeShift": -0.05,
                        "_ShadeToony": 0.92,
                        "_OutlineWidthMode": 1.0,
                        "_OutlineWidth": 0.2
                    },
                    "textureProperties": {
                        "_MainTex": 0
                    }
                }]
            }
        }
    });

    pack_glb(&doc_json, &bb.buf)
}

/// Builds a deterministic `.vrma` (`VRMC_vrm_animation`) wave + happy clip.
pub fn build_wave_vrma_glb() -> Vec<u8> {
    let mut bb = BinBuilder::new();
    let times = vec![0.0_f32, 0.5, 1.0];
    let acc_times = bb.push_f32_scalar(&times, true);

    let arm_rots = vec![
        Quat::from_rotation_z(0.0).to_array(),
        Quat::from_rotation_z(-0.8).to_array(),
        Quat::from_rotation_z(0.0).to_array(),
    ];
    let acc_arm = bb.push_vec4_f32(&arm_rots, None);

    let hips_pos = vec![[0.0, 0.0, 0.0], [0.0, 0.04, 0.0], [0.0, 0.0, 0.0]];
    let acc_hips = bb.push_vec3_f32(&hips_pos, None, false);

    let happy_vals = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
    let acc_happy = bb.push_vec3_f32(&happy_vals, None, false);

    let doc_json = json!({
        "asset": { "version": "2.0", "generator": "ravatar-vrma-test-fixture" },
        "extensionsUsed": ["VRMC_vrm_animation"],
        "scene": 0,
        "scenes": [{ "nodes": [0, 1, 2] }],
        "nodes": [
            { "name": "Hips" },
            { "name": "RightUpperArm" },
            { "name": "Expr_happy" }
        ],
        "animations": [{
            "name": "wave",
            "samplers": [
                { "input": acc_times, "output": acc_arm, "interpolation": "LINEAR" },
                { "input": acc_times, "output": acc_hips, "interpolation": "LINEAR" },
                { "input": acc_times, "output": acc_happy, "interpolation": "LINEAR" }
            ],
            "channels": [
                { "sampler": 0, "target": { "node": 1, "path": "rotation" } },
                { "sampler": 1, "target": { "node": 0, "path": "translation" } },
                { "sampler": 2, "target": { "node": 2, "path": "translation" } }
            ]
        }],
        "buffers": [{ "byteLength": bb.buf.len() }],
        "bufferViews": bb.views,
        "accessors": bb.accessors,
        "extensions": {
            "VRMC_vrm_animation": {
                "specVersion": "1.0",
                "humanoid": {
                    "humanBones": {
                        "hips": { "node": 0 },
                        "rightUpperArm": { "node": 1 }
                    }
                },
                "expressions": {
                    "preset": {
                        "happy": { "node": 2 }
                    }
                }
            }
        }
    });

    pack_glb(&doc_json, &bb.buf)
}
