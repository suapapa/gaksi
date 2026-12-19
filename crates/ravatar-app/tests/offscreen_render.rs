use std::path::PathBuf;

use ravatar_app::renderer::AvatarRenderer;
use ravatar_core::CharacterModel;
use ravatar_rig::{BackgroundMode, ExpressionId, RigSimulation};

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

    // Top row must remain transparent (hat not clipped at top edge).
    let top_row_opaque = normal[..520 * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 10)
        .count();
    assert_eq!(
        top_row_opaque, 0,
        "expected top row to be empty so hat is not clipped"
    );

    // Rest pose is sunk by the hop reserve, and the torso still covers the viewport floor.
    let max_opaque_y = (0..680usize)
        .rev()
        .find(|&y| {
            let row = &normal[y * 520 * 4..(y + 1) * 520 * 4];
            row.as_chunks::<4>().0.iter().any(|px| px[3] > 200)
        })
        .unwrap_or(0);
    assert!(
        max_opaque_y >= 675,
        "expected character bottom to cover y=679, got max_opaque_y={max_opaque_y}"
    );

    // Even at peak inhale (t = 0.9s -> breath_v = 1.0) with max breath strength (2.0),
    // the character's bottom edge must stay flush against the bottom row (y = 679).
    let model = CharacterModel::load(gopher_dir()).expect("load go-gopher");
    let mut peak_sim = RigSimulation::from_model(&model.spec);
    peak_sim.auto.blink = false;
    peak_sim.settings.breath = 2.0;
    peak_sim.settle(0.9, [520.0, 680.0], [0.0, 0.0, 0.0]);
    let peak = AvatarRenderer::render_offscreen_rgba8(&model, &mut peak_sim, 520, 680)
        .expect("offscreen peak-inhale render succeeds");
    let bottom_row_opaque = peak[679 * 520 * 4..680 * 520 * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 200)
        .count();
    assert!(
        bottom_row_opaque > 100,
        "expected bottom row to stay grounded during peak inhale, got {bottom_row_opaque} opaque px"
    );

    // Click-hop peak must not open a transparent gap under the silhouette.
    let rest_top = (0..680usize)
        .find(|&y| {
            let row = &normal[y * 520 * 4..(y + 1) * 520 * 4];
            row.as_chunks::<4>().0.iter().any(|px| px[3] > 200)
        })
        .expect("rest silhouette has an opaque top");
    let mut hop_sim = RigSimulation::from_model(&model.spec);
    hop_sim.auto.blink = false;
    hop_sim.settle(1.0, [520.0, 680.0], [0.0, 0.0, 0.0]);
    hop_sim.trigger_click_hop();
    let mut hop_peak = Vec::new();
    let mut hop_peak_lift = f64::NEG_INFINITY;
    for _ in 0..16 {
        hop_sim.update(1.0 / 60.0, [520.0, 680.0], [0.0, 0.0, 0.0]);
        hop_sim.deform_all_visible();
        let frame = AvatarRenderer::render_offscreen_rgba8(&model, &mut hop_sim, 520, 680)
            .expect("offscreen hop render succeeds");
        let top_opaque = (0..680usize).find(|&y| {
            let row = &frame[y * 520 * 4..(y + 1) * 520 * 4];
            row.as_chunks::<4>().0.iter().any(|px| px[3] > 200)
        });
        if let Some(top) = top_opaque {
            let lift = rest_top as f64 - top as f64;
            if lift > hop_peak_lift {
                hop_peak_lift = lift;
                hop_peak = frame;
            }
        }
    }
    assert!(
        !hop_peak.is_empty(),
        "expected a hop frame with an opaque silhouette"
    );
    let hop_bottom_opaque = hop_peak[679 * 520 * 4..680 * 520 * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 200)
        .count();
    assert!(
        hop_peak_lift > 4.0,
        "expected click hop to lift the silhouette, got lift={hop_peak_lift}"
    );
    assert!(
        hop_bottom_opaque > 100,
        "expected hop peak to keep the bottom row covered, got {hop_bottom_opaque} opaque px"
    );

    let wink = render_expr(ExpressionId::Wink, BackgroundMode::Transparent);
    let surprised = render_expr(ExpressionId::Surprised, BackgroundMode::Transparent);
    let smile = render_expr(ExpressionId::Smile, BackgroundMode::Transparent);

    assert!(pixel_diff_sum(&normal, &wink) > 50_000);
    assert!(pixel_diff_sum(&normal, &surprised) > 50_000);
    assert!(pixel_diff_sum(&normal, &smile) > 50_000);
}
