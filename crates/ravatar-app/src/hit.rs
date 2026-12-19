//! Cursor hit-testing against the live deformed character silhouette.

use ravatar_core::LoadedPart;
use ravatar_rig::{RigSimulation, explode_offset};
use winit::window::CursorIcon;

const HIT_ALPHA: f32 = 0.08;
const BARY_EPS: f64 = 1e-4;

/// Picks the overlay cursor for the current click-through / drag / hover state.
#[must_use]
pub fn overlay_cursor(click_through: bool, dragging: bool, over_character: bool) -> CursorIcon {
    if click_through {
        CursorIcon::Default
    } else if dragging {
        CursorIcon::Grabbing
    } else if over_character {
        CursorIcon::Pointer
    } else {
        CursorIcon::Default
    }
}

/// Returns `true` when logical viewport coordinates land on an opaque character pixel.
#[must_use]
pub fn character_contains_point(
    sim: &RigSimulation,
    parts: &[LoadedPart],
    logical: [f64; 2],
    viewport: [f64; 2],
    insets: [f64; 3],
) -> bool {
    let view = sim.compute_view_for(viewport, insets);
    if view.base.abs() < f64::EPSILON {
        return false;
    }

    for (idx, mesh) in sim.parts.iter().enumerate() {
        if !mesh.visible {
            continue;
        }
        let Some(loaded) = parts.iter().find(|part| part.spec.id == mesh.spec.id) else {
            continue;
        };
        let [dx, dy] = explode_offset(
            idx,
            sim.parts.len(),
            sim.metrics.width,
            sim.metrics.height,
            sim.explode,
        );
        let canvas = [
            (logical[0] - view.ox) / view.base - dx,
            (logical[1] - view.oy) / view.base - dy,
        ];
        if part_contains_canvas_point(mesh, loaded, canvas) {
            return true;
        }
    }
    false
}

fn part_contains_canvas_point(
    mesh: &ravatar_rig::PartMesh,
    loaded: &LoadedPart,
    canvas: [f64; 2],
) -> bool {
    for tri in mesh.tri_indices.as_chunks::<3>().0 {
        let ia = usize::from(tri[0]);
        let ib = usize::from(tri[1]);
        let ic = usize::from(tri[2]);
        let Some(a) = mesh.deformed.get(ia) else {
            continue;
        };
        let Some(b) = mesh.deformed.get(ib) else {
            continue;
        };
        let Some(c) = mesh.deformed.get(ic) else {
            continue;
        };
        let Some([wa, wb, wc]) = barycentric(
            canvas,
            [f64::from(a.pos[0]), f64::from(a.pos[1])],
            [f64::from(b.pos[0]), f64::from(b.pos[1])],
            [f64::from(c.pos[0]), f64::from(c.pos[1])],
        ) else {
            continue;
        };
        let Some(ra) = mesh.rest.get(ia) else {
            continue;
        };
        let Some(rb) = mesh.rest.get(ib) else {
            continue;
        };
        let Some(rc) = mesh.rest.get(ic) else {
            continue;
        };
        let u = ra.uv[0] * wa as f32 + rb.uv[0] * wb as f32 + rc.uv[0] * wc as f32;
        let v = ra.uv[1] * wa as f32 + rb.uv[1] * wb as f32 + rc.uv[1] * wc as f32;
        let vertex_alpha = a.alpha * wa as f32 + b.alpha * wb as f32 + c.alpha * wc as f32;
        if sample_alpha(&loaded.texture, u, v) * vertex_alpha >= HIT_ALPHA {
            return true;
        }
    }
    false
}

fn barycentric(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<[f64; 3]> {
    let v0 = [c[0] - a[0], c[1] - a[1]];
    let v1 = [b[0] - a[0], b[1] - a[1]];
    let v2 = [p[0] - a[0], p[1] - a[1]];
    let dot00 = v0[0] * v0[0] + v0[1] * v0[1];
    let dot01 = v0[0] * v1[0] + v0[1] * v1[1];
    let dot02 = v0[0] * v2[0] + v0[1] * v2[1];
    let dot11 = v1[0] * v1[0] + v1[1] * v1[1];
    let dot12 = v1[0] * v2[0] + v1[1] * v2[1];
    let denom = dot00 * dot11 - dot01 * dot01;
    if denom.abs() < 1e-12 {
        return None;
    }
    let wc = (dot11 * dot02 - dot01 * dot12) / denom;
    let wb = (dot00 * dot12 - dot01 * dot02) / denom;
    let wa = 1.0 - wb - wc;
    if wa >= -BARY_EPS && wb >= -BARY_EPS && wc >= -BARY_EPS {
        Some([wa, wb, wc])
    } else {
        None
    }
}

fn sample_alpha(tex: &ravatar_core::DecodedTexture, u: f32, v: f32) -> f32 {
    if tex.width == 0 || tex.height == 0 || tex.premul_rgba8.len() < 4 {
        return 0.0;
    }
    let max_x = (tex.width - 1) as f32;
    let max_y = (tex.height - 1) as f32;
    let x = u.clamp(0.0, 1.0) * max_x;
    let y = v.clamp(0.0, 1.0) * max_y;
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(tex.width - 1);
    let y1 = (y0 + 1).min(tex.height - 1);
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;
    let a00 = texel_alpha(tex, x0, y0);
    let a10 = texel_alpha(tex, x1, y0);
    let a01 = texel_alpha(tex, x0, y1);
    let a11 = texel_alpha(tex, x1, y1);
    let top = a00 + (a10 - a00) * tx;
    let bot = a01 + (a11 - a01) * tx;
    top + (bot - top) * ty
}

fn texel_alpha(tex: &ravatar_core::DecodedTexture, x: u32, y: u32) -> f32 {
    let idx = ((y * tex.width + x) * 4 + 3) as usize;
    tex.premul_rgba8
        .get(idx)
        .copied()
        .map_or(0.0, |a| f32::from(a) / 255.0)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ravatar_core::CharacterModel;
    use ravatar_rig::RigSimulation;
    use winit::window::CursorIcon;

    use super::{character_contains_point, overlay_cursor};

    fn gopher() -> (CharacterModel, RigSimulation) {
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/go-gopher");
        let model = CharacterModel::load(dir).expect("load go-gopher");
        let mut sim = RigSimulation::from_model(&model.spec);
        sim.auto.blink = false;
        sim.settle(0.5, [520.0, 680.0], [0.0, 0.0, 0.0]);
        (model, sim)
    }

    #[test]
    fn overlay_cursor_uses_pointer_when_hovering_character() {
        assert_eq!(overlay_cursor(false, false, true), CursorIcon::Pointer);
    }

    #[test]
    fn overlay_cursor_uses_grabbing_while_dragging() {
        assert_eq!(overlay_cursor(false, true, true), CursorIcon::Grabbing);
    }

    #[test]
    fn overlay_cursor_keeps_grabbing_when_drag_leaves_silhouette() {
        assert_eq!(overlay_cursor(false, true, false), CursorIcon::Grabbing);
    }

    #[test]
    fn overlay_cursor_stays_default_during_click_through() {
        assert_eq!(overlay_cursor(true, true, true), CursorIcon::Default);
        assert_eq!(overlay_cursor(true, false, true), CursorIcon::Default);
    }

    #[test]
    fn character_contains_point_hits_head_center() {
        let (model, sim) = gopher();
        let view = sim.compute_view_for([520.0, 680.0], [0.0; 3]);
        let head = view.to_screen(sim.metrics.hc_x, sim.metrics.hc_y);
        assert!(character_contains_point(
            &sim,
            &model.parts,
            head,
            [520.0, 680.0],
            [0.0; 3]
        ));
    }

    #[test]
    fn character_contains_point_misses_transparent_corner() {
        let (model, sim) = gopher();
        assert!(!character_contains_point(
            &sim,
            &model.parts,
            [2.0, 2.0],
            [520.0, 680.0],
            [0.0; 3]
        ));
    }
}
