use std::path::PathBuf;

use ravatar_model::{LoadedAvatar, load_avatar_from_path};
use ravatar_render::Vrm3DRenderer;
use ravatar_rig::BackgroundMode;
use ravatar_vrm::{CameraFraming, VrmExpressionId, VrmSimulation};

fn rs_homin_3d_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/rs-homin-3d")
}

fn pixel_diff_sum(a: &[u8], b: &[u8]) -> u64 {
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| u64::from(x.abs_diff(y)))
        .sum()
}

fn save_qa_png(name: &str, width: u32, height: u32, rgba: &[u8]) {
    let dir = PathBuf::from("/tmp/ravatar_3d_qa");
    let _ = std::fs::create_dir_all(&dir);
    if let Some(img) = image::RgbaImage::from_raw(width, height, rgba.to_vec()) {
        let _ = img.save(dir.join(name));
    }
}

#[test]
fn vrm_offscreen_render_front_angles_expressions_and_transparent_alpha() {
    let avatar = load_avatar_from_path(&rs_homin_3d_dir()).expect("load rs-homin-3d");
    let LoadedAvatar::Vrm3D(pkg) = avatar else {
        panic!("expected Vrm3D");
    };

    let mut sim = VrmSimulation::new(pkg.model.clone(), pkg.spec.clone());
    assert!(
        !sim.parts
            .iter()
            .find(|p| p.id == "Acc_SantaHat")
            .expect("Acc_SantaHat part")
            .visible,
        "Acc_SantaHat must start hidden by default"
    );

    // 1) Front Bust (Studio)
    sim.auto.blink = false;
    sim.set_camera_framing(CameraFraming::Bust);
    sim.settle(0.6, [640.0, 760.0]);
    let front_studio =
        Vrm3DRenderer::render_offscreen_vrm_rgba8(&pkg, &sim, 640, 760, BackgroundMode::Studio)
            .expect("offscreen front bust studio");
    save_qa_png("01_front_bust.png", 640, 760, &front_studio);

    // 2) Front Bust (Transparent)
    let front_trans = Vrm3DRenderer::render_offscreen_vrm_rgba8(
        &pkg,
        &sim,
        640,
        760,
        BackgroundMode::Transparent,
    )
    .expect("offscreen VRM front transparent render");
    assert_eq!(front_trans.len(), 640 * 760 * 4);
    assert_eq!(front_trans[3], 0, "top-left corner must be transparent");
    assert_eq!(
        front_trans[639 * 4 + 3],
        0,
        "top-right corner must be transparent"
    );

    let opaque_count = front_trans
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 200)
        .count();
    assert!(
        opaque_count > 35_000,
        "expected substantial 3D humanoid silhouette, got {opaque_count} opaque px"
    );
    save_qa_png("02_front_transparent.png", 640, 760, &front_trans);

    // 3) 3/4 view + Smile
    sim.camera.yaw_deg = 0.0;
    sim.camera.pitch_deg = 2.0;
    sim.camera.orbit(32.0, 2.0);
    sim.set_expression(VrmExpressionId::Smile);
    sim.settle(0.5, [640.0, 760.0]);
    let three_quarter =
        Vrm3DRenderer::render_offscreen_vrm_rgba8(&pkg, &sim, 640, 760, BackgroundMode::Studio)
            .expect("offscreen 3/4 render");
    assert!(pixel_diff_sum(&front_studio, &three_quarter) > 1_000_000);
    save_qa_png("03_three_quarter_smile.png", 640, 760, &three_quarter);

    // 4) 75-deg side profile
    sim.set_expression(VrmExpressionId::Normal);
    sim.set_camera_framing(CameraFraming::Bust);
    sim.camera.yaw_deg = 0.0;
    sim.camera.pitch_deg = 2.0;
    sim.camera.orbit(75.0, 2.0);
    sim.settle(0.4, [640.0, 760.0]);
    let side =
        Vrm3DRenderer::render_offscreen_vrm_rgba8(&pkg, &sim, 640, 760, BackgroundMode::Studio)
            .expect("offscreen side render");
    save_qa_png("04_side_profile.png", 640, 760, &side);

    // 5) 180-deg back view
    sim.set_camera_framing(CameraFraming::Bust);
    sim.camera.yaw_deg = 0.0;
    sim.camera.pitch_deg = 2.0;
    sim.camera.orbit(180.0, 3.0);
    sim.settle(0.4, [640.0, 760.0]);
    let back =
        Vrm3DRenderer::render_offscreen_vrm_rgba8(&pkg, &sim, 640, 760, BackgroundMode::Studio)
            .expect("offscreen back render");
    assert!(pixel_diff_sum(&front_studio, &back) > 1_000_000);
    save_qa_png("05_back_view.png", 640, 760, &back);

    // 6) Full body + Shy blush (slight 14-deg hero turn)
    sim.set_expression(VrmExpressionId::Shy);
    sim.set_camera_framing(CameraFraming::Full);
    sim.camera.yaw_deg = 0.0;
    sim.camera.pitch_deg = 2.0;
    sim.camera.orbit(14.0, 2.0);
    sim.settle(0.5, [640.0, 760.0]);
    let full =
        Vrm3DRenderer::render_offscreen_vrm_rgba8(&pkg, &sim, 640, 760, BackgroundMode::Studio)
            .expect("offscreen full render");
    save_qa_png("06_full_body.png", 640, 760, &full);

    // 7) Optional Acc_SantaHat toggle visibility check
    sim.set_expression(VrmExpressionId::Normal);
    sim.set_camera_framing(CameraFraming::Bust);
    sim.camera.yaw_deg = 0.0;
    sim.camera.pitch_deg = 3.0;
    assert!(sim.set_part_visible("Acc_SantaHat", true));
    sim.settle(0.4, [640.0, 760.0]);
    let with_hat =
        Vrm3DRenderer::render_offscreen_vrm_rgba8(&pkg, &sim, 640, 760, BackgroundMode::Studio)
            .expect("offscreen santa hat render");
    assert!(pixel_diff_sum(&front_studio, &with_hat) > 100_000);
    save_qa_png("07_santa_hat_toggle.png", 640, 760, &with_hat);
    assert!(sim.set_part_visible("Acc_SantaHat", false));
}
