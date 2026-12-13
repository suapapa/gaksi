use std::path::PathBuf;

use ravartar_app::renderer::AvatarRenderer;
use ravartar_core::CharacterModel;
use ravartar_rig::{BackgroundMode, ExpressionId, RigSimulation};

fn gopher_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/go-gopher")
}

fn render_expr(expr: ExpressionId, bg: BackgroundMode) -> Vec<u8> {
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let mut sim = RigSimulation::from_model(&model.spec);
    sim.auto.blink = false;
    sim.bg = bg;
    sim.set_expression(expr);
    sim.settle(1.0, [520.0, 680.0], [0.0, 0.0, 0.0]);
    AvatarRenderer::render_offscreen_rgba8(&model, &mut sim, 520, 680)
        .expect("offscreen wgpu render succeeds")
}

fn pixel_diff_sum(a: &[u8], b: &[u8]) -> u64 {
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| u64::from(x.abs_diff(y)))
        .sum()
}

#[test]
fn offscreen_transparent_silhouette_and_expressions_render_distinctly() {
    let normal = render_expr(ExpressionId::Normal, BackgroundMode::Transparent);
    assert_eq!(normal.len(), 520 * 680 * 4);

    // Top corners must be completely transparent outside the character silhouette.
    let top_left_alpha = normal[3];
    let top_right_alpha = normal[(519 * 4) + 3];
    assert_eq!(top_left_alpha, 0);
    assert_eq!(top_right_alpha, 0);

    let opaque_count = normal
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 200)
        .count();
    assert!(
        opaque_count > 30_000,
        "expected substantial character silhouette, got {opaque_count} opaque pixels"
    );

    let wink = render_expr(ExpressionId::Wink, BackgroundMode::Transparent);
    let surprised = render_expr(ExpressionId::Surprised, BackgroundMode::Transparent);
    let smile = render_expr(ExpressionId::Smile, BackgroundMode::Transparent);

    assert!(pixel_diff_sum(&normal, &wink) > 50_000);
    assert!(pixel_diff_sum(&normal, &surprised) > 50_000);
    assert!(pixel_diff_sum(&normal, &smile) > 50_000);
}
