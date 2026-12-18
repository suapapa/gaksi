mod common;

use std::path::PathBuf;

use glam::Vec3;
use ravatar_vrm::{
    CameraFraming, ColliderShape, ConstraintKind, ExpressionPreset, HumanBone, Model3dSpec,
    OutlineWidthMode, RollAxis, VrmError, VrmVersion, parse_vrm_bytes, parse_vrma_bytes,
};

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

#[test]
fn parses_committed_vrm1_fixture_and_matches_builder() {
    let disk = std::fs::read(fixture_path("minimal_humanoid_vrm1.vrm"))
        .expect("read minimal_humanoid_vrm1.vrm");
    assert_eq!(disk, common::build_minimal_vrm1_glb());

    let model = parse_vrm_bytes(&disk).expect("parse VRM 1.0");
    assert_eq!(model.meta.version, VrmVersion::Vrm1);
    assert_eq!(model.meta.name, "Minimal Humanoid VRM1");
    assert_eq!(model.meta.authors, vec!["Ravatar Tests"]);

    for bone in HumanBone::REQUIRED {
        assert!(
            model.humanoid.bone_node(bone).is_some(),
            "missing required bone {:?}",
            bone
        );
    }
    assert!(model.humanoid.bone_node(HumanBone::Neck).is_some());
    assert!(model.humanoid.bone_node(HumanBone::LeftEye).is_some());
    assert!(model.humanoid.bone_node(HumanBone::RightEye).is_some());

    // MToon 1.0 material checks
    assert_eq!(model.materials.len(), 1);
    let mtoon = &model.materials[0].mtoon;
    assert!(mtoon.is_mtoon);
    assert_eq!(mtoon.outline_width_mode, OutlineWidthMode::WorldCoordinates);
    assert!((mtoon.outline_width_factor - 0.002).abs() < 1e-6);

    // Embedded 1x1 PNG image check
    assert_eq!(model.images.len(), 1);
    assert_eq!(model.images[0].mime_type, "image/png");
    assert!(model.images[0].bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]));

    // SpringBone sphere + capsule colliders & 3-joint hair chain
    assert_eq!(model.spring_bone.colliders.len(), 2);
    assert!(matches!(
        model.spring_bone.colliders[0].shape,
        ColliderShape::Sphere { .. }
    ));
    assert!(matches!(
        model.spring_bone.colliders[1].shape,
        ColliderShape::Capsule { .. }
    ));
    assert_eq!(model.spring_bone.chains.len(), 1);
    assert_eq!(model.spring_bone.chains[0].joints.len(), 3);

    // VRMC_node_constraint check
    assert_eq!(model.constraints.len(), 1);
    assert!(matches!(
        model.constraints[0].kind,
        ConstraintKind::Roll {
            source: 8,
            roll_axis: RollAxis::X,
            weight,
        } if (weight - 0.5).abs() < 1e-6
    ));

    // Smooth outline normal averaging check: vertices 1 and 3 share position with normals +Z and +X
    let prim = &model.meshes[0].primitives[0];
    let n1 = Vec3::from_array(prim.vertices[1].outline_normal);
    let n3 = Vec3::from_array(prim.vertices[3].outline_normal);
    let expected = Vec3::new(1.0, 0.0, 1.0).normalize();
    assert!((n1 - expected).length() < 1e-4, "n1={n1:?}");
    assert!((n3 - expected).length() < 1e-4, "n3={n3:?}");

    // Embedded extras.ravatar check
    let extras = model
        .ravatar_extras
        .as_ref()
        .expect("embedded extras.ravatar");
    assert_eq!(extras.camera.framing, CameraFraming::Bust);
    assert_eq!(extras.parts.len(), 2);
    assert!(extras.parts[1].optional);
}

#[test]
fn parses_committed_vrm0_fixture_and_normalizes_to_vrm1() {
    let disk = std::fs::read(fixture_path("minimal_humanoid_vrm0.vrm"))
        .expect("read minimal_humanoid_vrm0.vrm");
    assert_eq!(disk, common::build_minimal_vrm0_glb());

    let model = parse_vrm_bytes(&disk).expect("parse & normalize VRM 0.x");
    assert_eq!(model.meta.version, VrmVersion::Vrm0);
    assert_eq!(model.meta.name, "Minimal Humanoid VRM0");

    // +Z forward canonical orientation check after Ry(PI) root normalization
    let l_arm = model
        .humanoid
        .bone_rest_world_pos(HumanBone::LeftUpperArm)
        .expect("leftUpperArm");
    let r_arm = model
        .humanoid
        .bone_rest_world_pos(HumanBone::RightUpperArm)
        .expect("rightUpperArm");
    let l_eye = model
        .humanoid
        .bone_rest_world_pos(HumanBone::LeftEye)
        .expect("leftEye");
    let hair0 = model.humanoid.rest_world_positions[20];
    assert!(
        l_arm.x > 0.1,
        "normalized left arm must be +X, got {l_arm:?}"
    );
    assert!(
        r_arm.x < -0.1,
        "normalized right arm must be -X, got {r_arm:?}"
    );
    assert!(l_eye.z > 0.01, "normalized eye must face +Z, got {l_eye:?}");
    assert!(
        hair0.z < -0.01,
        "normalized back hair must be -Z, got {hair0:?}"
    );

    // VRM 0.x BlendShape preset normalization & 0..100 -> 0..1 weight scaling
    let happy = model.expressions.get("happy").expect("Joy -> happy");
    assert_eq!(happy.preset, Some(ExpressionPreset::Happy));
    assert_eq!(happy.morph_target_binds.len(), 1);
    assert!((happy.morph_target_binds[0].weight - 1.0).abs() < 1e-6);
    assert!(model.expressions.contains_key("sad"));
    assert!(model.expressions.contains_key("relaxed"));
    assert!(model.expressions.contains_key("aa"));
    assert!(model.expressions.contains_key("oh"));

    // VRM 0.x `stiffiness` typo & MToon material normalization
    assert_eq!(model.spring_bone.chains.len(), 1);
    assert_eq!(model.spring_bone.chains[0].joints.len(), 3);
    assert!((model.spring_bone.chains[0].joints[0].stiffness - 1.0).abs() < 1e-6);
    assert!(model.materials[0].mtoon.is_mtoon);
    assert!((model.materials[0].mtoon.outline_width_factor - 0.002).abs() < 1e-6);
}

#[test]
fn parses_committed_vrma_fixture_and_samples_tracks() {
    let disk = std::fs::read(fixture_path("wave.vrma")).expect("read wave.vrma");
    assert_eq!(disk, common::build_wave_vrma_glb());

    let clip = parse_vrma_bytes(&disk).expect("parse wave.vrma");
    assert_eq!(clip.name, "wave");
    assert!((clip.duration - 1.0).abs() < 1e-6);

    let arm_track = clip
        .bone_rotations
        .get(&HumanBone::RightUpperArm)
        .expect("rightUpperArm rotation track");
    let q_mid = arm_track.sample(0.5);
    let expected = glam::Quat::from_rotation_z(-0.8);
    assert!(q_mid.dot(expected).abs() > 0.999);

    let hips_mid = clip
        .hips_translation
        .as_ref()
        .expect("hips translation")
        .sample(0.5);
    assert!((hips_mid - Vec3::new(0.0, 0.04, 0.0)).length() < 1e-5);

    let happy_mid = clip
        .expressions
        .get("happy")
        .expect("happy expr")
        .sample(0.5);
    assert!((happy_mid - 1.0).abs() < 1e-5);
}

#[test]
fn parses_model3d_yaml_and_rejects_invalid_schema() {
    let yaml = std::fs::read_to_string(fixture_path("sample_model3d.yaml"))
        .expect("read sample_model3d.yaml");
    let spec = Model3dSpec::from_yaml_str(&yaml).expect("valid model3d.yaml");
    assert_eq!(spec.vrm, "minimal_humanoid_vrm1.vrm");
    assert_eq!(spec.camera.framing, CameraFraming::Bust);
    assert_eq!(
        spec.meta.name.as_ref().and_then(|n| n.pick("ko")),
        Some("테스트 아바타")
    );
    assert_eq!(
        spec.meta.name.as_ref().and_then(|n| n.pick("ja")),
        Some("テストアバター")
    );
    assert!((spec.blush.color[0] - 1.0).abs() < 1e-4);
    assert!(spec.parts[1].optional);
    assert!(!spec.motions[0].looping);

    let wrong_schema = yaml.replace("ravatar-3d/v1", "wrong-schema/v9");
    let err = Model3dSpec::from_yaml_str(&wrong_schema).expect_err("wrong schema must fail");
    assert!(matches!(err, VrmError::InvalidSchema { .. }));

    let empty_vrm = yaml.replace("minimal_humanoid_vrm1.vrm", "   ");
    let err = Model3dSpec::from_yaml_str(&empty_vrm).expect_err("empty vrm must fail");
    assert!(matches!(err, VrmError::Validation(_)));
}

#[test]
fn rejects_corrupt_or_incomplete_vrm_inputs() {
    assert!(parse_vrm_bytes(b"not a glb").is_err());
    assert!(parse_vrma_bytes(b"not a vrma").is_err());

    // Valid GLB without VRM/VRMC_vrm extensions
    let bare_glb = common::pack_glb(
        &serde_json::json!({
            "asset": { "version": "2.0" },
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "root" }]
        }),
        &[],
    );
    assert!(matches!(
        parse_vrm_bytes(&bare_glb),
        Err(VrmError::UnsupportedFormat(_))
    ));
    assert!(matches!(
        parse_vrma_bytes(&bare_glb),
        Err(VrmError::UnsupportedVrma(_))
    ));

    // Missing required `head` humanoid bone
    let missing_head = common::pack_glb(
        &serde_json::json!({
            "asset": { "version": "2.0" },
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "Hips" }],
            "extensions": {
                "VRMC_vrm": {
                    "specVersion": "1.0",
                    "humanoid": { "humanBones": { "hips": { "node": 0 } } }
                }
            }
        }),
        &[],
    );
    assert!(matches!(
        parse_vrm_bytes(&missing_head),
        Err(VrmError::MissingRequiredBone {
            bone: "spine" | "head"
        })
    ));

    // Cyclic node hierarchy
    let cyclic = common::pack_glb(
        &serde_json::json!({
            "asset": { "version": "2.0" },
            "scenes": [{ "nodes": [0] }],
            "nodes": [
                { "name": "A", "children": [1] },
                { "name": "B", "children": [0] }
            ],
            "extensions": {
                "VRMC_vrm": {
                    "specVersion": "1.0",
                    "humanoid": { "humanBones": { "hips": { "node": 0 } } }
                }
            }
        }),
        &[],
    );
    assert!(parse_vrm_bytes(&cyclic).is_err());
}
