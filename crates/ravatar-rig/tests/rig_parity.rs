use std::path::PathBuf;

use ravatar_rig::{
    DeformFlags, DeformPhys, ExpressionId, HOP_MOTION_IMPULSE, HOP_SPRING_C, HOP_SPRING_K,
    ModelSpec, MotionId, ParamKey, PartRole, PointerInput, Rect, RigMode, RigParams, RigSimulation,
    Spring, blink_xform, body_xform, compute_iris_gaze, deform_vertex, head_xform,
    hop_rest_reserve, inv_blink_xform, role_defaults,
};

fn load_character_model(slug: &str) -> ModelSpec {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let model_path = manifest_dir.join(format!("../../assets/characters/{slug}/model.yaml"));
    let raw = std::fs::read_to_string(&model_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", model_path.display()));
    serde_yaml_ng::from_str(&raw).expect("valid model.yaml")
}

fn load_gopher_model() -> ModelSpec {
    load_character_model("go-gopher")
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
        let hop_reserve = hop_rest_reserve(sim.metrics.height);
        assert!(
            bottom_y >= vh + hop_reserve * view.base,
            "expected rest bottom sunk by hop reserve at {vw}x{vh}, got bottom_y={bottom_y}"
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

fn deformed_bottom_screen_y(sim: &RigSimulation, viewport: [f64; 2]) -> f64 {
    let view = sim.compute_view_for(viewport, [0.0; 3]);
    let mut max_y = f64::NEG_INFINITY;
    for part in &sim.parts {
        if !part.visible {
            continue;
        }
        for vertex in &part.deformed {
            max_y = max_y.max(f64::from(vertex.pos[1]));
        }
    }
    view.oy + max_y * view.base
}

fn hop_peak_lift_fraction(impulse: f64, dt: f64) -> f64 {
    let mut spring = Spring::new(HOP_SPRING_K, HOP_SPRING_C);
    spring.v = -impulse;
    let mut peak = 0.0_f64;
    let h = dt / 4.0;
    for _ in 0..240 {
        for _ in 0..4 {
            spring.step(0.0, h, 0.0);
        }
        peak = peak.max(-spring.x);
    }
    peak
}

#[test]
fn hop_rest_reserve_covers_motion_peak_lift() {
    let mut peak = 0.0_f64;
    let mut dt = 0.001;
    while dt <= 0.05 {
        peak = peak.max(hop_peak_lift_fraction(HOP_MOTION_IMPULSE, dt));
        dt += 0.001;
    }
    let reserve = hop_rest_reserve(2336.0) / 2336.0;
    assert!(
        reserve > peak,
        "hop reserve fraction {reserve} must exceed measured peak lift {peak}"
    );
}

#[test]
fn hop_peak_keeps_deformed_bottom_on_viewport_floor() {
    let model = load_gopher_model();
    let mut sim = RigSimulation::from_model(&model);
    sim.auto.blink = false;
    let viewport = [520.0, 680.0];
    sim.settle(1.0, viewport, [0.0; 3]);
    let rest_bottom = deformed_bottom_screen_y(&sim, viewport);
    assert!(
        rest_bottom >= viewport[1],
        "expected rest silhouette to cover the viewport floor, got {rest_bottom}"
    );

    sim.play_motion(MotionId::Hop);
    let mut peak_bottom = rest_bottom;
    for _ in 0..24 {
        sim.update(1.0 / 60.0, viewport, [0.0; 3]);
        sim.deform_all_visible();
        peak_bottom = peak_bottom.min(deformed_bottom_screen_y(&sim, viewport));
    }
    assert!(
        peak_bottom >= viewport[1] - 1.0,
        "expected hop peak to keep the bottom covered, got {peak_bottom}"
    );
    assert!(
        peak_bottom < rest_bottom - 4.0,
        "expected hop to lift the silhouette, rest={rest_bottom} peak={peak_bottom}"
    );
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
    assert!(sim.set_part_visible("santa_hat", true));

    sim.reset_params();

    assert_eq!(sim.auto, ravatar_rig::AutoFlags::default());
    assert!(!sim.wire);
    assert_eq!(sim.explode_target, 0.0);
    assert_eq!(sim.settings, ravatar_rig::RigSettings::default());
    assert_eq!(sim.expr, ExpressionId::Normal);
    assert_eq!(sim.mode, RigMode::Follow);
    assert!(sim.pins.is_empty());
    assert!(sim.manual.is_empty());
    // Required parts stay visible; optional parts restore to hidden default.
    assert!(sim.parts.iter().all(|p| p.visible == !p.spec.optional));
}

#[test]
fn optional_parts_default_hidden_until_selected_and_reset_restores_default() {
    let model = load_gopher_model();
    let optional_ids: Vec<_> = model
        .parts
        .iter()
        .filter(|p| p.optional)
        .map(|p| p.id.clone())
        .collect();
    assert!(
        !optional_ids.is_empty(),
        "expected at least one optional part on go-gopher"
    );

    let mut sim = RigSimulation::from_model(&model);
    assert!(
        sim.parts
            .iter()
            .filter(|p| p.spec.optional)
            .all(|p| !p.visible)
    );
    assert!(
        sim.parts
            .iter()
            .filter(|p| !p.spec.optional)
            .all(|p| p.visible)
    );

    let sample_id = optional_ids[0].as_str();
    assert!(sim.set_part_visible(sample_id, true));
    let sample = sim
        .parts
        .iter()
        .find(|p| p.spec.id == sample_id)
        .expect("optional sample part");
    assert!(sample.visible);

    sim.reset_params();
    assert!(
        sim.parts
            .iter()
            .filter(|p| p.spec.optional)
            .all(|p| !p.visible)
    );
    assert!(
        sim.parts
            .iter()
            .filter(|p| !p.spec.optional)
            .all(|p| p.visible)
    );
}

#[test]
fn head_xform_rest_pose_is_identity_and_mirrored() {
    let hc_x = 880.0;
    let hc_y = 630.0;
    let rx = 200.0;
    let ry = 280.0;
    let pv_x = 880.0;
    let pv_y = 900.0;
    let height = 2336.0;

    for &is_head_base in &[false, true] {
        for &depth in &[-0.5, 0.0, 0.35, 0.55, 0.62] {
            for iv in -4..=4 {
                for iu in -5..=5 {
                    let x = hc_x + (iu as f64) * 0.25 * rx;
                    let y = hc_y + (iv as f64) * 0.25 * ry;
                    let [hx, hy] = head_xform(
                        x,
                        y,
                        depth,
                        depth < 0.0,
                        is_head_base,
                        height,
                        hc_x,
                        hc_y,
                        rx,
                        ry,
                        pv_x,
                        pv_y,
                        0.0,
                        0.0,
                        0.0,
                        1.0,
                        0.0,
                        0.0,
                    );
                    assert!(
                        (hx - x).abs() < 1e-12 && (hy - y).abs() < 1e-12,
                        "rest pose drifted for head_base={is_head_base}, depth={depth}: ({hx}, {hy}) vs ({x}, {y})"
                    );
                }
            }
        }
    }

    for &is_head_base in &[false, true] {
        for &depth in &[-0.5, 0.0, 0.35, 0.55, 0.62] {
            for iv in -4..=4 {
                for iu in 0..=5 {
                    let du = (iu as f64) * 0.24 * rx;
                    let y = hc_y + (iv as f64) * 0.24 * ry;
                    let [rx_pos, ry_pos] = head_xform(
                        hc_x + du,
                        y,
                        depth,
                        false,
                        is_head_base,
                        height,
                        hc_x,
                        hc_y,
                        rx,
                        ry,
                        pv_x,
                        pv_y,
                        0.85,
                        0.4,
                        0.0,
                        1.0,
                        0.0,
                        0.0,
                    );
                    let [lx_neg, ly_neg] = head_xform(
                        hc_x - du,
                        y,
                        depth,
                        false,
                        is_head_base,
                        height,
                        hc_x,
                        hc_y,
                        rx,
                        ry,
                        pv_x,
                        pv_y,
                        -0.85,
                        0.4,
                        0.0,
                        1.0,
                        0.0,
                        0.0,
                    );
                    let dx_pos = rx_pos - (hc_x + du);
                    let dx_neg = lx_neg - (hc_x - du);
                    assert!(
                        (dx_pos + dx_neg).abs() < 1e-10 && (ry_pos - ly_neg).abs() < 1e-10,
                        "mirror asymmetry at depth={depth}, du={du}: dx=({dx_pos}, {dx_neg}), y=({ry_pos}, {ly_neg})"
                    );
                }
            }
        }
    }
}

#[test]
fn head_base_jacobian_stays_strictly_positive_across_extremes() {
    let hc_x = 880.0;
    let hc_y = 630.0;
    let rx = 200.0;
    let ry = 280.0;
    let pv_x = 880.0;
    let pv_y = 900.0;
    let height = 2336.0;
    let step = 0.05;

    for &(ax, ay) in &[(-1.0, 0.0), (1.0, 0.0), (1.0, 1.0), (1.0, -1.0)] {
        for iv in -22..=22 {
            let v = f64::from(iv) * step;
            let y = hc_y + v * ry;
            for iu in -26..26 {
                let u0 = f64::from(iu) * step;
                let u1 = f64::from(iu + 1) * step;
                let [x0, _] = head_xform(
                    hc_x + u0 * rx,
                    y,
                    0.0,
                    false,
                    true,
                    height,
                    hc_x,
                    hc_y,
                    rx,
                    ry,
                    pv_x,
                    pv_y,
                    ax,
                    ay,
                    0.0,
                    1.0,
                    0.0,
                    0.0,
                );
                let [x1, _] = head_xform(
                    hc_x + u1 * rx,
                    y,
                    0.0,
                    false,
                    true,
                    height,
                    hc_x,
                    hc_y,
                    rx,
                    ry,
                    pv_x,
                    pv_y,
                    ax,
                    ay,
                    0.0,
                    1.0,
                    0.0,
                    0.0,
                );
                let d_x_du = (x1 - x0) / (step * rx);
                assert!(
                    d_x_du > 0.25,
                    "dX/du folded or compressed too much ({d_x_du}) at ax={ax}, ay={ay}, u={u0}, v={v}"
                );
            }
        }

        for iu in -26..=26 {
            let u = f64::from(iu) * step;
            let x = hc_x + u * rx;
            for iv in -22..22 {
                let v0 = f64::from(iv) * step;
                let v1 = f64::from(iv + 1) * step;
                let [_, y0] = head_xform(
                    x,
                    hc_y + v0 * ry,
                    0.0,
                    false,
                    true,
                    height,
                    hc_x,
                    hc_y,
                    rx,
                    ry,
                    pv_x,
                    pv_y,
                    ax,
                    ay,
                    0.0,
                    1.0,
                    0.0,
                    0.0,
                );
                let [_, y1] = head_xform(
                    x,
                    hc_y + v1 * ry,
                    0.0,
                    false,
                    true,
                    height,
                    hc_x,
                    hc_y,
                    rx,
                    ry,
                    pv_x,
                    pv_y,
                    ax,
                    ay,
                    0.0,
                    1.0,
                    0.0,
                    0.0,
                );
                let d_y_dv = (y1 - y0) / (step * ry);
                assert!(
                    d_y_dv > 0.85,
                    "dY/dv folded or compressed too much ({d_y_dv}) at ax={ax}, ay={ay}, u={u}, v={v0}"
                );
            }
        }
    }
}

#[test]
fn face_morph_locks_eye_socket_foreshortens_far_eye_and_tracks_chin() {
    for slug in ["rs-homin"] {
        let model = load_character_model(slug);
        let metrics = model.metrics();
        let eye_l = model.landmarks.eye_l.expect("eyeL landmark");
        let eye_r = model.landmarks.eye_r.expect("eyeR landmark");
        let nose = model.landmarks.nose.expect("nose landmark");

        let hb_mesh = role_defaults(&PartRole::HeadBase);
        assert_eq!((hb_mesh.grid_cols, hb_mesh.grid_rows), (32, 32));

        let warp_point = |x: f64, y: f64, depth: f64, is_head_base: bool, ax: f64, ay: f64| {
            head_xform(
                x,
                y,
                depth,
                false,
                is_head_base,
                metrics.height,
                metrics.hc_x,
                metrics.hc_y,
                metrics.rx,
                metrics.ry,
                metrics.pv_x,
                metrics.pv_y,
                ax,
                ay,
                0.0,
                metrics.head_turn,
                0.0,
                0.0,
            )
        };

        // 1. Eye-socket lock across all extreme horizontal/vertical turns.
        for &(ax, ay) in &[(-1.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            for eye in [eye_l, eye_r] {
                let ec = eye.center();
                let [ex, ey] = warp_point(ec.x, ec.y, 0.55, false, ax, ay);
                let [hx, hy] = warp_point(ec.x, ec.y, 0.0, true, ax, ay);
                assert!(
                    (ex - hx).abs() < 1.0 && (ey - hy).abs() < 1.0,
                    "{slug} eye-socket slip at (ax={ax}, ay={ay}): eye=({ex},{ey}) vs head_base=({hx},{hy})"
                );
            }
        }

        // 2. Far-eye foreshortening + inside-contour clearance when looking right (ax = 1.0).
        let er_in = warp_point(eye_r.x, eye_r.center().y, 0.55, false, 1.0, 0.0)[0];
        let er_out = warp_point(eye_r.x + eye_r.w, eye_r.center().y, 0.55, false, 1.0, 0.0)[0];
        let far_eye_ratio = (er_out - er_in) / eye_r.w;
        assert!(
            far_eye_ratio < 0.94,
            "{slug} expected far eye foreshortening < 0.94, got {far_eye_ratio}"
        );
        let contour_r = warp_point(
            metrics.hc_x + metrics.rx,
            eye_r.center().y,
            0.0,
            true,
            1.0,
            0.0,
        )[0];
        assert!(
            contour_r > er_out + 5.0,
            "{slug} far eye outer corner ({er_out}) crowded contour ({contour_r})"
        );

        // 3. Chin tip tracks mouth closely and stays within the halved max-travel envelope.
        let mouth_dx = warp_point(metrics.mouth_cx, metrics.mouth_cy, 0.50, false, 1.0, 0.0)[0]
            - metrics.mouth_cx;
        let chin_dx =
            warp_point(metrics.hc_x, model.landmarks.neck_y, 0.0, true, 1.0, 0.0)[0] - metrics.hc_x;
        assert!(
            mouth_dx < metrics.rx * 0.12,
            "{slug} expected halved max horizontal travel (< 0.12*rx), got {mouth_dx}"
        );
        assert!(
            (mouth_dx - chin_dx).abs() < 6.0,
            "{slug} chin drifted from mouth: mouth_dx={mouth_dx}, chin_dx={chin_dx}"
        );

        // 4. Nose maintains crisp foreground relief relative to underlying skin.
        let nc = nose.center();
        let nose_x = warp_point(nc.x, nc.y, 0.62, false, 1.0, 0.0)[0];
        let skin_x = warp_point(nc.x, nc.y, 0.0, true, 1.0, 0.0)[0];
        assert!(
            nose_x - skin_x >= 2.0,
            "{slug} nose relief too small: nose_x={nose_x}, skin_x={skin_x}"
        );
    }
}

#[test]
fn blush_landmarks_and_tuning_override_defaults() {
    let mut model = load_gopher_model();

    // Verify go-gopher's configured cheekL/cheekR & tuning.blush produce elliptical cheeks above chin.
    let gm = model.metrics();
    assert!((gm.cheek[0] - 650.0).abs() < 1e-3);
    assert!((gm.cheek[1] - 1246.0).abs() < 1e-3);
    assert!((gm.cheek[2] - 1103.0).abs() < 1e-3);
    assert!((gm.cheek[3] - 1246.0).abs() < 1e-3);
    assert_eq!(gm.cheek_radii, [68.0, 41.0, 68.0, 41.0]);
    assert!((gm.blush_angle - (-6.0_f64.to_radians() as f32)).abs() < 1e-6);
    assert!((gm.blush_intensity - 1.35).abs() < 1e-6);
    assert_eq!(gm.blush_color, [1.0, 0.44, 0.56]);
    assert!(
        f64::from(gm.cheek[1]) < model.landmarks.neck_y - 100.0,
        "cheek blush y ({}) should stay well above neckY ({})",
        gm.cheek[1],
        model.landmarks.neck_y
    );

    // Stripping cheekL/cheekR and blush tuning restores the original eye-derived fallback.
    model.landmarks.cheek_l = None;
    model.landmarks.cheek_r = None;
    model.tuning.blush = ravatar_rig::BlushTuning::default();
    let fallback = model.metrics();
    let eye_l = model.landmarks.eye_l.expect("eyeL");
    let eye_r = model.landmarks.eye_r.expect("eyeR");
    assert!((fallback.cheek[0] - eye_l.center().x as f32).abs() < 1e-3);
    assert!((fallback.cheek[1] - (eye_l.y + eye_l.h * 1.75) as f32).abs() < 1e-3);
    assert!((fallback.cheek[2] - eye_r.center().x as f32).abs() < 1e-3);
    assert!((fallback.cheek[3] - (eye_r.y + eye_r.h * 1.75) as f32).abs() < 1e-3);
    let expected_r = (eye_l.w * 0.6) as f32;
    assert_eq!(
        fallback.cheek_radii,
        [expected_r, expected_r, expected_r, expected_r]
    );
    assert_eq!(fallback.blush_angle, 0.0);
    assert!((fallback.blush_softness - 2.2).abs() < 1e-6);
    assert!((fallback.blush_intensity - 1.0).abs() < 1e-6);
    assert_eq!(fallback.blush_color, [1.0, 0.42, 0.5]);

    // YAML tuning.blush supports offsets, elliptical rx/ry, angle, softness, intensity, and hex color.
    let yaml = r##"
headTurn: 1.0
hairSwing: 1.0
breath: 1.0
blush:
  offsetX: 12.0
  offsetY: -8.0
  rx: 55.0
  ry: 30.0
  angle: 10.0
  softness: 3.0
  intensity: 0.8
  color: "#ff8099"
"##;
    let parsed: ravatar_rig::Tuning = serde_yaml_ng::from_str(yaml).expect("valid blush tuning");
    model.tuning = parsed;
    let custom = model.metrics();
    assert!((custom.cheek[0] - (eye_l.center().x - 12.0) as f32).abs() < 1e-3);
    assert!((custom.cheek[1] - (eye_l.y + eye_l.h * 1.75 - 8.0) as f32).abs() < 1e-3);
    assert!((custom.cheek[2] - (eye_r.center().x + 12.0) as f32).abs() < 1e-3);
    assert!((custom.cheek[3] - (eye_r.y + eye_r.h * 1.75 - 8.0) as f32).abs() < 1e-3);
    assert_eq!(custom.cheek_radii, [55.0, 30.0, 55.0, 30.0]);
    assert!((custom.blush_angle - (10.0_f64.to_radians() as f32)).abs() < 1e-6);
    assert!((custom.blush_softness - 3.0).abs() < 1e-6);
    assert!((custom.blush_intensity - 0.8).abs() < 1e-6);
    assert!((custom.blush_color[0] - 1.0).abs() < 1e-5);
    assert!((custom.blush_color[1] - (128.0 / 255.0)).abs() < 1e-5);
    assert!((custom.blush_color[2] - (153.0 / 255.0)).abs() < 1e-5);
}
