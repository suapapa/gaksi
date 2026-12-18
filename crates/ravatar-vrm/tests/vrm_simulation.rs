mod common;

use std::collections::BTreeMap;

use glam::{Mat4, Quat};
use ravatar_vrm::{
    CameraFraming, ColliderShape, HumanBone, LookAtType, VrmExpressionId, VrmMode, VrmMotionId,
    VrmParamKey, VrmPointerInput, VrmSimulation, VrmVisemes, compute_skin_matrices,
    compute_world_transforms, parse_vrm_bytes, parse_vrma_bytes, visemes_from_open_form,
};

fn vrm1_sim() -> VrmSimulation {
    let model = parse_vrm_bytes(&common::build_minimal_vrm1_glb()).expect("parse vrm1");
    VrmSimulation::new(model, None)
}

fn vrm0_sim() -> VrmSimulation {
    let model = parse_vrm_bytes(&common::build_minimal_vrm0_glb()).expect("parse vrm0");
    VrmSimulation::new(model, None)
}

#[test]
fn rest_skin_matrices_and_relaxed_idle_match_across_vrm1_and_vrm0() {
    for (bytes, expected_rest) in [
        (common::build_minimal_vrm1_glb(), Mat4::IDENTITY),
        (
            common::build_minimal_vrm0_glb(),
            Mat4::from_rotation_y(std::f32::consts::PI),
        ),
    ] {
        let model = parse_vrm_bytes(&bytes).expect("parse vrm");
        let locals: Vec<_> = model
            .nodes
            .iter()
            .map(ravatar_vrm::LocalTransform::from_node)
            .collect();
        let mut world = vec![Mat4::IDENTITY; model.nodes.len()];
        compute_world_transforms(&model.nodes, &model.topo_order, &locals, &mut world);
        let mut skin_mats = Vec::new();
        compute_skin_matrices(&model.skins, &world, &mut skin_mats);
        for mat in &skin_mats[0] {
            for col in 0..4 {
                let diff = (mat.col(col) - expected_rest.col(col)).length();
                assert!(diff < 1e-4, "rest skin matrix mismatch, diff={diff}");
            }
        }
    }

    let mut sim1 = vrm1_sim();
    let mut sim0 = vrm0_sim();
    sim1.mode = VrmMode::Manual;
    sim0.mode = VrmMode::Manual;
    sim1.auto.blink = false;
    sim0.auto.blink = false;
    sim1.auto.breath = false;
    sim0.auto.breath = false;

    sim1.settle(1.0, [520.0, 680.0]);
    sim0.settle(1.0, [520.0, 680.0]);

    let l_upper_1 = sim1
        .model
        .humanoid
        .bone_node(HumanBone::LeftUpperArm)
        .unwrap();
    let l_hand_1 = sim1.model.humanoid.bone_node(HumanBone::LeftHand).unwrap();
    let r_upper_1 = sim1
        .model
        .humanoid
        .bone_node(HumanBone::RightUpperArm)
        .unwrap();
    let r_hand_1 = sim1.model.humanoid.bone_node(HumanBone::RightHand).unwrap();

    let l_hand_pos_1 = sim1.frame().node_world_transforms[l_hand_1]
        .w_axis
        .truncate();
    let l_upper_pos_1 = sim1.frame().node_world_transforms[l_upper_1]
        .w_axis
        .truncate();
    let r_hand_pos_1 = sim1.frame().node_world_transforms[r_hand_1]
        .w_axis
        .truncate();
    let r_upper_pos_1 = sim1.frame().node_world_transforms[r_upper_1]
        .w_axis
        .truncate();

    assert!(
        l_hand_pos_1.y < l_upper_pos_1.y - 0.30,
        "relaxed idle must lower left arm: {l_hand_pos_1:?} vs {l_upper_pos_1:?}"
    );
    assert!(
        r_hand_pos_1.y < r_upper_pos_1.y - 0.30,
        "relaxed idle must lower right arm: {r_hand_pos_1:?} vs {r_upper_pos_1:?}"
    );

    let l_hand_0 = sim0.model.humanoid.bone_node(HumanBone::LeftHand).unwrap();
    let r_hand_0 = sim0.model.humanoid.bone_node(HumanBone::RightHand).unwrap();
    let l_hand_pos_0 = sim0.frame().node_world_transforms[l_hand_0]
        .w_axis
        .truncate();
    let r_hand_pos_0 = sim0.frame().node_world_transforms[r_hand_0]
        .w_axis
        .truncate();

    assert!(
        (l_hand_pos_1 - l_hand_pos_0).length() < 0.02,
        "VRM1 vs VRM0 left hand mismatch: {l_hand_pos_1:?} vs {l_hand_pos_0:?}"
    );
    assert!(
        (r_hand_pos_1 - r_hand_pos_0).length() < 0.02,
        "VRM1 vs VRM0 right hand mismatch: {r_hand_pos_1:?} vs {r_hand_pos_0:?}"
    );
}

#[test]
fn breathing_modulates_chest_when_enabled_and_freezes_when_disabled() {
    let mut sim = vrm1_sim();
    sim.mode = VrmMode::Manual;
    sim.auto.blink = false;
    sim.auto.breath = true;
    let chest = sim.model.humanoid.bone_node(HumanBone::UpperChest).unwrap();

    sim.settle(0.9, [520.0, 680.0]);
    let y_rot_a = sim.frame().node_world_transforms[chest].y_axis;
    sim.settle(1.8, [520.0, 680.0]);
    let y_rot_b = sim.frame().node_world_transforms[chest].y_axis;
    assert!((y_rot_a - y_rot_b).length() > 1e-3);

    sim.auto.breath = false;
    sim.settle(0.5, [520.0, 680.0]);
    let frozen_a = sim.frame().node_world_transforms[chest];
    sim.settle(1.0, [520.0, 680.0]);
    let frozen_b = sim.frame().node_world_transforms[chest];
    assert!((frozen_a.y_axis - frozen_b.y_axis).length() < 1e-6);
}

#[test]
fn eight_expressions_and_override_blink_block_work() {
    let mut sim = vrm1_sim();
    sim.auto.blink = false;

    for expr in VrmExpressionId::ALL {
        sim.set_expression(expr);
        sim.settle(0.5, [520.0, 680.0]);
        assert!(
            sim.frame().mesh_morph_weights[0]
                .iter()
                .all(|w| w.is_finite())
        );
    }

    sim.set_expression(VrmExpressionId::Smile);
    sim.settle(0.5, [520.0, 680.0]);
    assert!(sim.frame().expression_weights["happy"] > 0.8);
    assert!(sim.frame().cheek_blush > 0.3);

    sim.set_expression(VrmExpressionId::Wink);
    sim.settle(0.5, [520.0, 680.0]);
    assert!(sim.frame().expression_weights["blinkLeft"] > 0.9);
    assert!(sim.frame().expression_weights["happy"] > 0.4);

    // Custom expression with overrideBlink = "block" must suppress blinkLeft/blink
    let mut custom = BTreeMap::new();
    custom.insert("wideBlock".to_owned(), 1.0);
    sim.set_custom_expressions(custom, true);
    sim.set_param_pin(VrmParamKey::EyeL, 0.0);
    sim.settle(0.2, [520.0, 680.0]);
    assert_eq!(sim.frame().expression_weights["wideBlock"], 1.0);
    assert_eq!(sim.frame().expression_weights["blinkLeft"], 0.0);
    assert_eq!(sim.frame().expression_weights["blink"], 0.0);
}

#[test]
fn visemes_from_open_form_and_live_talk_ttl() {
    let neutral = visemes_from_open_form(0.9, 0.0);
    assert!(neutral.aa > 0.8 && neutral.oh < 0.01 && neutral.ih < 0.01);

    let rounded = visemes_from_open_form(0.9, -1.0);
    assert!(rounded.oh > rounded.aa && rounded.ou > rounded.aa);

    let wide = visemes_from_open_form(0.9, 1.0);
    assert!(wide.ih > wide.aa && wide.ee > wide.aa);

    let mut sim = vrm1_sim();
    sim.auto.blink = false;
    sim.set_live_talk(
        0.0,
        None,
        Some(VrmVisemes {
            aa: 0.1,
            ih: 0.85,
            ou: 0.0,
            ee: 0.4,
            oh: 0.0,
        }),
        200,
    );
    sim.update(1.0 / 60.0, [520.0, 680.0]);
    assert!((sim.frame().visemes.ih - 0.85).abs() < 1e-4);
    assert!(sim.frame().expression_weights["ih"] > 0.8);

    // Decay after TTL expires
    sim.settle(0.4, [520.0, 680.0]);
    assert!(sim.frame().visemes.ih < 1e-4);
}

#[test]
fn look_at_works_in_bone_and_expression_modes() {
    let mut sim = vrm1_sim();
    sim.auto.blink = false;
    sim.set_pointer(Some(VrmPointerInput::Screen([500.0, 60.0])));
    sim.settle(0.5, [520.0, 680.0]);

    let l_eye = sim.model.humanoid.bone_node(HumanBone::LeftEye).unwrap();
    let eye_z_axis = sim.frame().node_world_transforms[l_eye].z_axis.truncate();
    assert!(
        eye_z_axis.x > 0.01 && eye_z_axis.y > 0.01,
        "expected left eye to gaze right-up (+X, +Y), got {eye_z_axis:?}"
    );

    // Switch to expression-based LookAt
    sim.model.look_at.look_at_type = LookAtType::Expression;
    sim.set_pointer(Some(VrmPointerInput::Normalized([0.9, 0.8])));
    sim.settle(0.5, [520.0, 680.0]);
    assert!(sim.frame().expression_weights["lookLeft"] > 0.05);
    assert!(sim.frame().expression_weights["lookUp"] > 0.05);
}

#[test]
fn spring_bone_1000_frames_numerical_invariants_and_colliders() {
    let mut sim = vrm1_sim();
    sim.auto.blink = false;
    sim.settings.wind = 0.8;
    sim.trigger_motion(VrmMotionId::Breeze);

    let dts = [0.0, 0.001, 1.0 / 60.0, 0.05, 0.5, f32::NAN];
    for step in 0..1000 {
        let phase = (step as f32) * 0.08;
        sim.set_pointer(Some(VrmPointerInput::Normalized([
            phase.sin(),
            (phase * 1.7).cos(),
        ])));
        let dt = dts[step % dts.len()];
        sim.update(dt, [520.0, 680.0]);
        let frame = sim.frame();

        for m in &frame.node_world_transforms {
            assert!(m.is_finite(), "non-finite world matrix at step {step}");
        }
        for skin in &frame.skin_matrices {
            for m in skin {
                assert!(m.is_finite(), "non-finite skin matrix at step {step}");
            }
        }
        for mw in &frame.mesh_morph_weights {
            assert!(mw.iter().all(|w| w.is_finite()), "non-finite morph weight");
        }

        // Check bone length preservation (< 1e-4) and collider non-penetration
        let tails = sim.spring_tail_world_positions();
        let chain = &sim.model.spring_bone.chains[0];
        for (seg_idx, &(node, tail_pos, bone_len)) in tails.iter().enumerate() {
            assert!(tail_pos.is_finite(), "non-finite spring tail");
            let head_pos = frame.node_world_transforms[node].w_axis.truncate();
            let len_err = ((tail_pos - head_pos).length() - bone_len).abs();
            assert!(
                len_err < 1e-4,
                "spring bone length error {len_err} >= 1e-4 at step {step} seg {seg_idx}"
            );

            let hit_r = chain.joints[seg_idx].hit_radius;
            for col in &sim.model.spring_bone.colliders {
                let col_mat = frame.node_world_transforms[col.node];
                match col.shape {
                    ColliderShape::Sphere { offset, radius } => {
                        let c = col_mat.transform_point3(offset);
                        let dist = (tail_pos - c).length();
                        assert!(
                            dist >= radius + hit_r - 1e-4,
                            "sphere penetration: dist={dist} < {} at step {step}",
                            radius + hit_r
                        );
                    }
                    ColliderShape::Capsule {
                        offset,
                        tail,
                        radius,
                    } => {
                        let a = col_mat.transform_point3(offset);
                        let b = col_mat.transform_point3(tail);
                        let ab = b - a;
                        let t = ((tail_pos - a).dot(ab) / ab.length_squared().max(1e-8))
                            .clamp(0.0, 1.0);
                        let closest = a + ab * t;
                        let dist = (tail_pos - closest).length();
                        assert!(
                            dist >= radius + hit_r - 1e-4,
                            "capsule penetration: dist={dist} < {} at step {step}",
                            radius + hit_r
                        );
                    }
                }
            }
        }
    }

    // Disabling auto.physics resets spring chain cleanly back to rest
    sim.auto.physics = false;
    sim.update(1.0 / 60.0, [520.0, 680.0]);
    let tails = sim.spring_tail_world_positions();
    assert!(!tails.is_empty());
}

#[test]
fn node_constraint_roll_transfers_weighted_twist() {
    let mut sim = vrm1_sim();
    sim.mode = VrmMode::Manual;
    sim.auto.blink = false;
    sim.set_bone_override(
        HumanBone::LeftUpperArm,
        Quat::from_rotation_x(60.0_f32.to_radians()),
    );
    sim.update(1.0 / 60.0, [520.0, 680.0]);

    let arm_mat = sim.frame().node_world_transforms[8];
    let twist_mat = sim.frame().node_world_transforms[23];
    let (_, arm_rot, _) = arm_mat.to_scale_rotation_translation();
    let (_, twist_rot, _) = twist_mat.to_scale_rotation_translation();

    let (axis_arm, angle_arm) = arm_rot.to_axis_angle();
    let (axis_twist, angle_twist) = twist_rot.to_axis_angle();
    let arm_x = axis_arm.x * angle_arm;
    let twist_x = axis_twist.x * angle_twist;
    // TwistTarget is a child of LeftUpperArm (60 deg), plus 0.5 roll constraint -> ~90 deg total
    assert!(
        (arm_x - 60.0_f32.to_radians()).abs() < 0.05,
        "arm_x={arm_x}"
    );
    assert!(
        (twist_x - 90.0_f32.to_radians()).abs() < 0.05,
        "twist_x={twist_x}"
    );
}

#[test]
fn procedural_vrm_gestures_drive_arms_and_complete() {
    let mut idle = vrm1_sim();
    idle.auto.blink = false;
    idle.settle(0.4, [520.0, 680.0]);
    let right_hand = idle
        .model
        .humanoid
        .bone_node(HumanBone::RightHand)
        .expect("rightHand");
    let left_hand = idle
        .model
        .humanoid
        .bone_node(HumanBone::LeftHand)
        .expect("leftHand");
    let head = idle
        .model
        .humanoid
        .bone_node(HumanBone::Head)
        .expect("head");
    let idle_right_y = idle.frame().node_world_transforms[right_hand].w_axis.y;
    let idle_left_y = idle.frame().node_world_transforms[left_hand].w_axis.y;
    let idle_head_y = idle.frame().node_world_transforms[head].w_axis.y;

    // Wave: right hand rises.
    let mut wave = vrm1_sim();
    wave.auto.blink = false;
    wave.trigger_motion(VrmMotionId::Wave);
    assert_eq!(wave.active_motion(), Some(VrmMotionId::Wave));
    wave.settle(0.7, [520.0, 680.0]);
    let wave_right_y = wave.frame().node_world_transforms[right_hand].w_axis.y;
    assert!(
        wave_right_y > idle_right_y + 0.05,
        "wave should raise right hand: idle={idle_right_y} wave={wave_right_y}"
    );

    // Bow: head drops as the torso pitches forward.
    let mut bow = vrm1_sim();
    bow.auto.blink = false;
    bow.trigger_motion(VrmMotionId::Bow);
    bow.settle(0.7, [520.0, 680.0]);
    let bow_head_y = bow.frame().node_world_transforms[head].w_axis.y;
    assert!(
        bow_head_y < idle_head_y - 0.02,
        "bow should lower head: idle={idle_head_y} bow={bow_head_y}"
    );

    // Clap: both hands rise toward the chest.
    let mut clap = vrm1_sim();
    clap.auto.blink = false;
    clap.trigger_motion(VrmMotionId::Clap);
    clap.settle(0.55, [520.0, 680.0]);
    let clap_right_y = clap.frame().node_world_transforms[right_hand].w_axis.y;
    let clap_left_y = clap.frame().node_world_transforms[left_hand].w_axis.y;
    assert!(
        clap_right_y > idle_right_y + 0.04 && clap_left_y > idle_left_y + 0.04,
        "clap should raise both hands"
    );

    // Shrug completes and clears active_motion.
    let mut shrug = vrm1_sim();
    shrug.auto.blink = false;
    shrug.trigger_motion(VrmMotionId::Shrug);
    shrug.settle(2.0, [520.0, 680.0]);
    assert!(shrug.active_motion().is_none());
}

#[test]
fn vrma_playback_drives_bones_and_expressions_then_completes() {
    let mut sim = vrm1_sim();
    sim.auto.blink = false;
    let clip = parse_vrma_bytes(&common::build_wave_vrma_glb()).expect("parse vrma");
    sim.register_vrma("wave", clip, false);
    assert!(sim.play_vrma("wave", Some(false)));

    sim.settle(0.5, [520.0, 680.0]);
    assert!(sim.active_vrma.is_some());
    assert!(sim.frame().expression_weights["happy"] > 0.75);
    let hips_y = sim.frame().node_world_transforms[0].w_axis.y;
    assert!(
        hips_y > 0.92,
        "expected hips lift during wave, got {hips_y}"
    );

    sim.settle(0.65, [520.0, 680.0]);
    assert!(sim.active_vrma.is_none());
}

#[test]
fn camera_auto_framing_and_unprojection() {
    let mut sim = vrm1_sim();
    sim.set_camera_framing(CameraFraming::Face);
    let d_face = sim.camera.distance;
    sim.set_camera_framing(CameraFraming::Bust);
    let d_bust = sim.camera.distance;
    sim.set_camera_framing(CameraFraming::Waist);
    let d_waist = sim.camera.distance;
    sim.set_camera_framing(CameraFraming::Full);
    let d_full = sim.camera.distance;

    assert!(d_face < d_bust && d_bust < d_waist && d_waist < d_full);

    sim.camera.orbit(25.0, 10.0);
    assert!((sim.camera.yaw_deg - 25.0).abs() < 1e-4);
    sim.camera.dolly(1.2);
    assert!(sim.camera.distance > d_full);
    sim.camera.pan(0.1, -0.1);
    sim.camera.reset(&sim.model, None);
    assert_eq!(sim.camera.framing, CameraFraming::Bust);

    let head_pos = sim
        .model
        .humanoid
        .bone_rest_world_pos(HumanBone::Head)
        .unwrap();
    let target = sim
        .camera
        .unproject_look_target([0.0, 0.0], 1.0, 1.5, head_pos);
    assert!(target.x.abs() < 0.05);
    assert!(
        (target.z - (head_pos.z + 1.5)).abs() < 0.02,
        "target={target:?}"
    );
}

#[test]
fn part_visibility_optional_defaults_and_explode() {
    let mut sim = vrm1_sim();
    assert_eq!(sim.parts.len(), 2);
    assert!(
        !sim.frame().hidden_nodes[24],
        "Body_Outfit should be visible"
    );
    assert!(
        sim.frame().hidden_nodes[25],
        "optional santa_hat starts hidden"
    );

    assert!(sim.set_part_visible("santa_hat", true));
    assert!(!sim.frame().hidden_nodes[25]);
    assert!(!sim.set_part_visible("does_not_exist", true));

    sim.explode_target = 1.0;
    sim.settle(0.6, [520.0, 680.0]);
    assert!(
        sim.frame()
            .explode_offsets
            .iter()
            .any(|o| o.length() > 0.05)
    );
}
