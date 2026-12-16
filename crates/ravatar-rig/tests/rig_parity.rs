use std::path::PathBuf;

use ravatar_rig::{
    DeformFlags, DeformPhys, ExpressionId, ModelSpec, MotionId, ParamKey, PartRole, PointerInput,
    Rect, RigMode, RigParams, RigSimulation, Spring, blink_xform, body_xform, compute_iris_gaze,
    deform_vertex, inv_blink_xform, role_defaults,
};

fn load_gopher_model() -> ModelSpec {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let model_path = manifest_dir.join("../../assets/characters/go-gopher/model.yaml");
    let raw = std::fs::read_to_string(&model_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", model_path.display()));
    serde_yaml::from_str(&raw).expect("valid model.yaml")
}

#[test]
fn gopher_model_metrics_and_mesh_counts() {
    let model = load_gopher_model();
    assert_eq!(model.parts.len(), 10);
    assert_eq!(model.width, 1752.0);
    assert_eq!(model.height, 2336.0);

    let sim = RigSimulation::from_model(&model);
    assert_eq!(sim.parts.len(), 10);
    assert!(sim.metrics.has_eye_white);
    assert!(sim.metrics.has_closed);
    assert!(sim.metrics.has_open);
    assert_eq!(sim.metrics.eye_white_depth, 0.55);

    let nose = sim
        .parts
        .iter()
        .find(|p| p.spec.role == PartRole::Nose)
        .expect("nose part");
    assert_eq!(nose.spec.depth, Some(0.62));
    assert_eq!(role_defaults(&PartRole::Nose).depth, 0.62);
    assert_eq!(nose.cols, 6);
    assert_eq!(nose.rows, 6);
    assert_eq!(nose.rest.len(), 49);
    assert_eq!(nose.tri_indices.len(), 6 * 6 * 6);
    assert_eq!(nose.line_indices.len(), (6 * 6 * 2 + 6 + 6) * 2);
}

#[test]
fn blink_round_trip_and_iris_gaze_disk() {
    let model = load_gopher_model();
    let eye_l = model.landmarks.eye_l.expect("eyeL landmark");
    let pt_x = eye_l.x + eye_l.w * 0.42;
    let pt_y = eye_l.y + eye_l.h * 0.31;

    for open in [0.35, 0.65, 1.0, 1.18] {
        let [bx, by] = blink_xform(pt_x, pt_y, eye_l.x, eye_l.y, eye_l.w, eye_l.h, open, 0.8);
        let [rx, ry] = inv_blink_xform(bx, by, eye_l.x, eye_l.y, eye_l.w, eye_l.h, open, 0.8);
        assert!((rx - pt_x).abs() < 1e-9);
        assert!((ry - pt_y).abs() < 1e-9);
    }

    let [gx, gy] = compute_iris_gaze(1.0, 1.0, eye_l.w, eye_l.h);
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    assert!((gx - inv_sqrt2 * eye_l.w * 0.18).abs() < 1e-9);
    assert!((gy + inv_sqrt2 * eye_l.h * 0.18).abs() < 1e-9);
}

#[test]
fn nose_depth_and_iris_mask_uv_match_contract() {
    let model = load_gopher_model();
    let metrics = model.metrics();
    let mut params = RigParams::zero();
    params.ax = 0.4;
    params.ay = -0.25;
    params.az = 4.5;
    params.ebx = 0.8;
    params.eby = 0.6;
    let phys = DeformPhys {
        t: 1.25,
        blink_f: 0.85,
        breath_v: 0.6,
        breath_setting: 1.0,
        hair_setting: 1.0,
        wind: 0.3,
        hair_sx: 0.05,
        hair_yx: -0.02,
        hop_x: 0.0,
        neck_dx: 3.5,
        neck_dy: -2.1,
    };
    let flags = DeformFlags {
        has_eye_white: true,
        has_closed: true,
        has_open: true,
        explode: 0.0,
    };

    let iris = model
        .parts
        .iter()
        .find(|p| p.role == PartRole::Iris)
        .expect("iris part");
    let ic = iris.crop.center();
    let (_, _, alpha, mu, mv) = deform_vertex(
        &PartRole::Iris,
        ic.x,
        ic.y,
        iris.depth,
        iris.swing,
        iris.crop,
        0.0,
        0.0,
        &metrics,
        &params,
        &phys,
        &flags,
    );
    assert!((0.0..=1.0).contains(&alpha));
    assert!(mu > 0.0 && mu < 1.0, "mu out of bounds: {mu}");
    assert!(mv > 0.0 && mv < 1.0, "mv out of bounds: {mv}");
}

#[test]
fn exclusive_mouth_restores_closed_lips_after_speech_decay() {
    let model = load_gopher_model();
    let mut metrics = model.metrics();
    metrics.mouth_exclusive = true;
    let metrics = metrics;
    let mouth = model
        .parts
        .iter()
        .find(|p| p.role == PartRole::MouthOpen)
        .expect("open mouth part")
        .crop;
    let phys = DeformPhys {
        t: 0.0,
        blink_f: 1.0,
        breath_v: 0.0,
        breath_setting: 1.0,
        hair_setting: 1.0,
        wind: 0.0,
        hair_sx: 0.0,
        hair_yx: 0.0,
        hop_x: 0.0,
        neck_dx: 0.0,
        neck_dy: 0.0,
    };
    let flags = DeformFlags {
        has_eye_white: true,
        has_closed: true,
        has_open: true,
        explode: 0.0,
    };

    let alpha_at = |role: &PartRole, crop: Rect, m_open: f64| {
        let mut params = RigParams::zero();
        params.m_open = m_open;
        deform_vertex(
            role, crop.x, crop.y, None, None, crop, 0.0, 0.0, &metrics, &params, &phys, &flags,
        )
        .2
    };

    assert_eq!(alpha_at(&PartRole::MouthClosed, mouth, 0.0), 1.0);
    assert_eq!(alpha_at(&PartRole::MouthOpen, mouth, 0.0), 0.0);
    assert_eq!(alpha_at(&PartRole::MouthClosed, mouth, 0.001), 1.0);
    assert_eq!(alpha_at(&PartRole::MouthOpen, mouth, 0.001), 0.0);
    assert_eq!(alpha_at(&PartRole::MouthClosed, mouth, 0.12), 0.0);
    assert_eq!(alpha_at(&PartRole::MouthOpen, mouth, 0.12), 1.0);
}

#[test]
fn pin_overrides_expression_and_live_talk_decays_after_ttl() {
    let model = load_gopher_model();
    let mut sim = RigSimulation::from_model(&model);
    sim.auto.blink = false;
    sim.set_expression(ExpressionId::Smile);
    sim.pins.insert(ParamKey::EyeL, 0.95);
    sim.pointer = Some(PointerInput::Normalized([0.5, -0.2]));
    sim.set_live_talk(0.8, Some(0.3), 100);

    sim.settle(0.05, [520.0, 680.0], [0.0, 0.0, 0.0]);
    assert!(sim.live_talk.is_some());
    assert!(sim.params.m_open > 0.4);
    assert!(sim.targets.eye_l > 0.9);
    assert_eq!(sim.targets.eye_r, 0.0);

    sim.settle(0.4, [520.0, 680.0], [0.0, 0.0, 0.0]);
    assert!(sim.live_talk.is_none());
    assert!(sim.params.m_open < 0.05);
}

#[test]
fn spring_converges_and_motions_run_cleanly() {
    let mut sp = Spring::new(42.0, 5.5);
    for _ in 0..300 {
        sp.step(1.0, 1.0 / 60.0, 0.0);
    }
    assert!((sp.x - 1.0).abs() < 1e-3);
    assert!(sp.v.abs() < 1e-3);

    let model = load_gopher_model();
    let mut sim = RigSimulation::from_model(&model);
    sim.set_mode(RigMode::Idle);
    sim.play_motion(MotionId::Hop);
    sim.trigger_click_hop();
    sim.settle(1.2, [520.0, 680.0], [0.0, 0.0, 0.0]);
    assert!(sim.active_motion.is_none());
}

#[test]
fn gopher_framing_anchors_bottom_and_fits_santa_hat() {
    let model = load_gopher_model();
    let mut sim = RigSimulation::from_model(&model);

    assert_eq!(sim.metrics.content_bounds.x, 413.0);
    assert_eq!(sim.metrics.content_bounds.y, 491.0);
    assert_eq!(
        sim.metrics.content_bounds.x + sim.metrics.content_bounds.w,
        1375.0
    );
    assert_eq!(
        sim.metrics.content_bounds.y + sim.metrics.content_bounds.h,
        1797.0
    );

    let bounds = sim.metrics.content_bounds;
    assert!(
        sim.metrics.bottom_bleed > 0.0,
        "expected positive breathing bleed for short gopher torso"
    );
    let content_bottom = bounds.y + bounds.h;
    let [_, peak_inhale_y] = body_xform(
        bounds.x + bounds.w * 0.5,
        content_bottom,
        sim.metrics.width,
        sim.metrics.height,
        sim.metrics.neck_top,
        0.0,
        0.0,
        1.0,
        sim.metrics.breath_tuning * 2.0,
        0.0,
    );

    for (vw, vh) in [
        (400.0, 530.0),
        (520.0, 680.0),
        (720.0, 960.0),
        (800.0, 680.0),
    ] {
        let view = sim.compute_view_for([vw, vh], [0.0; 3]);
        let [left_x, top_y] = view.to_screen(bounds.x, bounds.y);
        let [right_x, bottom_y] = view.to_screen(bounds.x + bounds.w, content_bottom);
        let [_, inhale_bottom_y] = view.to_screen(bounds.x + bounds.w * 0.5, peak_inhale_y);
        assert!(
            top_y > 10.0,
            "expected top headroom for hat at {vw}x{vh}, got top_y={top_y}"
        );
        assert!(
            bottom_y >= vh,
            "expected rest bottom anchored at/past vh at {vw}x{vh}, got bottom_y={bottom_y}"
        );
        assert!(
            inhale_bottom_y >= vh,
            "expected peak-inhale bottom to stay anchored without gap at {vw}x{vh}, got {inhale_bottom_y}"
        );
        assert!(
            left_x >= 0.0 && right_x <= vw,
            "expected horizontal fit at {vw}x{vh}, got [{left_x}, {right_x}]"
        );
    }

    let base_view = sim.compute_view_for([520.0, 680.0], [0.0; 3]);
    let [bx, by] = base_view.to_screen(bounds.x, bounds.y);
    sim.pan_x = 12.5;
    sim.pan_y = -24.0;
    let panned_view = sim.compute_view_for([520.0, 680.0], [0.0; 3]);
    let [px, py] = panned_view.to_screen(bounds.x, bounds.y);
    assert!((px - (bx + 12.5)).abs() < 1e-6);
    assert!((py - (by - 24.0)).abs() < 1e-6);
}

#[test]
fn reset_params_clears_all_persisted_controls() {
    let model = load_gopher_model();
    let mut sim = RigSimulation::from_model(&model);

    sim.auto.blink = false;
    sim.auto.breath = false;
    sim.auto.physics = false;
    sim.auto.idle = false;
    sim.wire = true;
    sim.explode_target = 1.0;
    sim.settings.wind = 1.3;
    sim.settings.hair = 1.8;
    sim.set_expression(ExpressionId::Smile);
    sim.set_mode(RigMode::Manual);
    sim.pins.insert(ParamKey::Ax, 0.5);
    sim.manual.insert(ParamKey::Ay, -0.4);
    assert!(sim.set_part_visible("santa_hat", false));

    sim.reset_params();

    assert_eq!(sim.auto, ravatar_rig::AutoFlags::default());
    assert!(!sim.wire);
    assert_eq!(sim.explode_target, 0.0);
    assert_eq!(sim.settings, ravatar_rig::RigSettings::default());
    assert_eq!(sim.expr, ExpressionId::Normal);
    assert_eq!(sim.mode, RigMode::Follow);
    assert!(sim.pins.is_empty());
    assert!(sim.manual.is_empty());
    assert!(sim.parts.iter().all(|p| p.visible));
}

#[test]
fn optional_parts_default_hidden_until_selected_and_reset_restores_default() {
    let mut model = load_gopher_model();
    for part in &mut model.parts {
        if part.id == "santa_hat" {
            part.optional = true;
        }
    }

    let mut sim = RigSimulation::from_model(&model);
    let hat = sim
        .parts
        .iter()
        .find(|p| p.spec.id == "santa_hat")
        .expect("santa_hat part");
    assert!(hat.spec.optional);
    assert!(!hat.visible);
    assert!(
        sim.parts
            .iter()
            .filter(|p| p.spec.id != "santa_hat")
            .all(|p| !p.spec.optional && p.visible)
    );

    assert!(sim.set_part_visible("santa_hat", true));
    let hat = sim
        .parts
        .iter()
        .find(|p| p.spec.id == "santa_hat")
        .expect("santa_hat part");
    assert!(hat.visible);

    sim.reset_params();
    let hat = sim
        .parts
        .iter()
        .find(|p| p.spec.id == "santa_hat")
        .expect("santa_hat part");
    assert!(!hat.visible);
    assert!(
        sim.parts
            .iter()
            .filter(|p| p.spec.id != "santa_hat")
            .all(|p| p.visible)
    );
}
