use crate::mesh::PartMesh;
use crate::params::RigParams;
use crate::presets::role_defaults;
use crate::types::{ModelMetrics, PartRole, Rect};

/// Per-frame physics inputs consumed by `deform_vertex` and `deform_part_mesh`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DeformPhys {
    pub t: f64,
    pub blink_f: f64,
    pub breath_v: f64,
    pub breath_setting: f64,
    pub hair_setting: f64,
    pub wind: f64,
    pub hair_sx: f64,
    pub hair_yx: f64,
    pub hop_x: f64,
    pub neck_dx: f64,
    pub neck_dy: f64,
}

/// Model & view flags consumed by `deform_vertex` and `deform_part_mesh`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DeformFlags {
    pub has_eye_white: bool,
    pub has_closed: bool,
    pub has_open: bool,
    pub explode: f64,
}

/// Camera projection result from `compute_view`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ViewTransform {
    pub base: f64,
    pub ox: f64,
    pub oy: f64,
}

impl ViewTransform {
    /// Projects a canvas point `(x, y)` into logical screen coordinates.
    #[must_use]
    pub fn to_screen(self, x: f64, y: f64) -> [f64; 2] {
        [self.ox + x * self.base, self.oy + y * self.base]
    }
}

#[inline]
fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// Clamps `v` to `[a, b]` matching JS `v < a ? a : v > b ? b : v`.
#[inline]
#[must_use]
pub fn clamp(v: f64, a: f64, b: f64) -> f64 {
    if v < a {
        a
    } else if v > b {
        b
    } else {
        v
    }
}

/// Smooth Hermite interpolation over `[e0, e1]`.
#[inline]
#[must_use]
pub fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Speech decay approaches rest openness asymptotically and stays slightly above it.
const MOUTH_EXCLUSIVE_SHUT: f64 = 0.01;

fn mouth_exclusive_open(m_open: f64) -> bool {
    m_open > MOUTH_EXCLUSIVE_SHUT
}

/// Torso lean, twist, breath rise, and hop displacement (`bodyXform` in `rig_core.mjs`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches verified rig_core.mjs bodyXform signature"
)]
#[must_use]
pub fn body_xform(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    neck_top: f64,
    bx: f64,
    bz: f64,
    breath_v: f64,
    breath_scale: f64,
    hop_x: f64,
) -> [f64; 2] {
    let t = clamp((height - y) / (height - neck_top).max(1.0), 0.0, 1.0);
    let mut big_x = x + bx * width * 0.014 * t * t + bz * width * 0.01 * t;
    let big_y = y - breath_v * height * 0.0045 * t * breath_scale;
    let dx = big_x - width * 0.5;
    big_x = width * 0.5
        + dx * (1.0
            + breath_v * 0.0035 * t * breath_scale
            + bz * 0.035 * t * js_sign(dx) * (dx.abs() / (width * 0.12)).min(1.0));
    [big_x, big_y + hop_x]
}

/// Smooth 3D head surface dome profile peaking at face center and tapering toward contour/ears.
fn face_dome(u: f64, v: f64) -> f64 {
    let zu = (-1.30 * u * u).exp();
    let v_coeff = if v < 0.0 { 0.42 } else { 0.28 };
    let zv = 1.0 / (1.0 + v_coeff * v * v);
    zu * zv
}

/// Native 2.5D head dome warp, 3/4 silhouette morphing, feature relief, roll, and neck translation.
#[expect(
    clippy::too_many_arguments,
    reason = "self-contained pure head transform matching deform_vertex inputs"
)]
#[must_use]
pub fn head_xform(
    x: f64,
    y: f64,
    depth: f64,
    hang: bool,
    is_head_base: bool,
    height: f64,
    hc_x: f64,
    hc_y: f64,
    rx: f64,
    ry: f64,
    pv_x: f64,
    pv_y: f64,
    ax: f64,
    ay: f64,
    az: f64,
    head_turn: f64,
    neck_dx: f64,
    neck_dy: f64,
) -> [f64; 2] {
    /// Global amplitude multiplier capping max yaw/pitch travel to half of the legacy range.
    const HEAD_TURN_SCALE: f64 = 0.5;
    let safe_rx = rx.max(1e-6);
    let safe_ry = ry.max(1e-6);
    let u = (x - hc_x) / safe_rx;
    let v = (y - hc_y) / safe_ry;
    let tx = ax * head_turn * HEAD_TURN_SCALE;
    let ty = ay * head_turn * HEAD_TURN_SCALE;

    let (ux, vy) = if !is_head_base && depth < 0.0 {
        // Behind-head layers (`back_hair`, `hair_tail`): mild counter-parallax for volume separation.
        let back_dome = 1.0 / (1.0 + 0.35 * (u * u + v * v));
        let scale = (-depth / 0.5).clamp(0.0, 2.0);
        (
            u * (1.0 - 0.02 * tx * tx) - tx * 0.045 * scale * back_dome,
            v * (1.0 - 0.015 * ty * ty) + ty * 0.030 * scale * back_dome,
        )
    } else {
        let dome = face_dome(u, v);
        let cos_x = 1.0 - 0.045 * tx * tx;
        let cos_y = 1.0 - 0.025 * ty * ty;

        // Relative 3D relief over the unified face surface (`eye_white` depth 0.55 is the 0.0 anchor
        // so `head_base` eye-socket shading stays locked to the eyes).
        let (rel_x, rel_y) = if is_head_base {
            (0.0, 0.0)
        } else if depth >= 0.60 {
            (0.040 + (depth - 0.62) * 0.20, 0.028 + (depth - 0.62) * 0.14)
        } else if depth >= 0.45 {
            ((depth - 0.55) * 0.18, (depth - 0.55) * 0.12)
        } else {
            (0.012 * (depth / 0.35), 0.008 * (depth / 0.35))
        };

        let mut ux = u * cos_x + tx * (0.205 + rel_x) * dome;
        let vy = v * cos_y - ty * (0.135 + rel_y) * dome;

        if is_head_base {
            let sign_x = if tx >= 0.0 { 1.0 } else { -1.0 };
            let atx = tx.abs();
            // `s > 0` on the turning-toward (far) side, `s < 0` on the near side.
            let s = u * sign_x;

            // Far-side 3/4 cheek roundness strictly below the eye band (zero eye-socket slip).
            let fc_u = smoothstep(0.50, 0.92, s) * (1.0 - smoothstep(1.00, 1.24, s));
            let fc_v = smoothstep(0.12, 0.36, v) * (1.0 - smoothstep(0.58, 0.90, v));
            ux += sign_x * atx * 0.042 * fc_u * fc_v;

            // Near-side 3/4 jawline sleek taper below the near eye.
            let nj_u = smoothstep(0.45, 0.92, -s) * (1.0 - smoothstep(1.02, 1.24, -s));
            let nj_v = smoothstep(0.18, 0.48, v) * (1.0 - smoothstep(0.78, 1.04, v));
            ux += sign_x * atx * 0.038 * nj_u * nj_v;

            // Far-side ear tuck outside the face contour.
            if s > 0.96 {
                let ear_v = smoothstep(-0.35, -0.05, v) * (1.0 - smoothstep(0.55, 0.85, v));
                ux -= sign_x * (s - 0.96) * 0.24 * atx * ear_v;
            }
        }

        (ux, vy)
    };

    let big_x = hc_x + ux * safe_rx;
    let big_y = hc_y + vy * safe_ry;
    let g = if hang {
        1.0 - 0.85 * clamp((y - (pv_y - ry * 0.6)) / (height * 0.22), 0.0, 1.0)
    } else {
        1.0
    };
    let a = (az * std::f64::consts::PI * g) / 180.0;
    let dx = big_x - pv_x;
    let dy = big_y - pv_y;
    let c = a.cos();
    let s = a.sin();
    [
        pv_x + dx * c - dy * s + neck_dx,
        pv_y + dx * s + dy * c + neck_dy,
    ]
}

/// Traveling hair wave + spring displacement (`hairSwing` in `rig_core.mjs`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches verified rig_core.mjs hairSwing signature"
)]
#[must_use]
pub fn hair_swing(
    x: f64,
    y: f64,
    root: f64,
    len: f64,
    gain: f64,
    sx: f64,
    hair_yx: f64,
    phase: f64,
    t: f64,
    wind: f64,
    hair_swing_tuning: f64,
    hair_setting: f64,
) -> [f64; 2] {
    let w = clamp((y - root) / len.max(1.0), 0.0, 1.0).powf(1.4);
    let wave = (t * (1.7 + wind * 3.2) + y * (0.012 + wind * 0.01) + phase).sin()
        * (0.03 + wind * 0.07)
        * w;
    [
        x + (sx + wave) * w * len * 0.2 * gain * hair_swing_tuning * hair_setting,
        y - sx.abs() * w * len * 0.02 * hair_setting + hair_yx * w * len * 0.04,
    ]
}

/// Vertical eyelid squash and widen-on-surprise transform (`blinkXform` in `rig_core.mjs`).
#[expect(
    clippy::too_many_arguments,
    reason = "matches verified rig_core.mjs blinkXform signature"
)]
#[must_use]
pub fn blink_xform(
    x: f64,
    y: f64,
    eye_x: f64,
    eye_y: f64,
    eye_w: f64,
    eye_h: f64,
    open: f64,
    blink_f: f64,
) -> [f64; 2] {
    let op = open * blink_f;
    let lid = eye_y + eye_h * 0.62;
    let f = 0.06 + 0.94 * clamp(op, 0.0, 1.0);
    let mut big_x = x;
    let mut big_y = lid + (y - lid) * f;
    if op > 1.0 {
        let cx = eye_x + eye_w * 0.5;
        let cy = eye_y + eye_h * 0.5;
        let s = 1.0 + (op - 1.0) * 0.5;
        big_x = cx + (big_x - cx) * s;
        big_y = cy + (big_y - cy) * s;
    }
    [big_x, big_y]
}

/// Inverse blink transform mapping shifted iris vertices into rest `eye_white` UVs.
#[expect(
    clippy::too_many_arguments,
    reason = "matches verified rig_core.mjs invBlinkXform signature"
)]
#[must_use]
pub fn inv_blink_xform(
    x: f64,
    y: f64,
    eye_x: f64,
    eye_y: f64,
    eye_w: f64,
    eye_h: f64,
    open: f64,
    blink_f: f64,
) -> [f64; 2] {
    let op = open * blink_f;
    let lid = eye_y + eye_h * 0.62;
    let f = 0.06 + 0.94 * clamp(op, 0.0, 1.0);
    let mut big_x = x;
    let mut big_y = y;
    if op > 1.0 {
        let cx = eye_x + eye_w * 0.5;
        let cy = eye_y + eye_h * 0.5;
        let s = 1.0 + (op - 1.0) * 0.5;
        big_x = cx + (big_x - cx) / s;
        big_y = cy + (big_y - cy) / s;
    }
    [big_x, lid + (big_y - lid) / f]
}

/// Crossfades open eye layers and `eyes_closed` layer (`eyeAlpha` in `rig_core.mjs`).
#[must_use]
pub fn eye_alpha(open: f64, blink_f: f64, has_closed: bool, closed_layer: bool) -> f64 {
    let op = open * blink_f;
    if !has_closed {
        return if closed_layer { 0.0 } else { 1.0 };
    }
    if closed_layer {
        1.0 - smoothstep(0.08, 0.2, op)
    } else {
        smoothstep(0.06, 0.18, op)
    }
}

/// Disk-normalized iris gaze offset (`computeIrisGaze` in `rig_core.mjs`).
#[must_use]
pub fn compute_iris_gaze(ebx: f64, eby: f64, eye_w: f64, eye_h: f64) -> [f64; 2] {
    let g_len = ebx.hypot(eby);
    let g_scale = if g_len > 1.0 { 1.0 / g_len } else { 1.0 };
    [ebx * g_scale * eye_w * 0.18, -eby * g_scale * eye_h * 0.18]
}

/// Diagonal layer breakdown offset (`explodeOffset` in `rig_core.mjs`).
#[must_use]
pub fn explode_offset(
    index: usize,
    count: usize,
    width: f64,
    height: f64,
    explode: f64,
) -> [f64; 2] {
    if count == 0 {
        return [0.0, 0.0];
    }
    let idx = index as f64;
    let cnt = count as f64;
    let k = idx - (cnt - 1.0) * 0.5;
    let f = (11.0 / cnt).min(1.0);
    [
        k * width * 0.17 * f * explode,
        -k * height * 0.075 * f * explode,
    ]
}

/// Computes camera scale and origin offset matching `runtime.js` `computeView`.
#[expect(
    clippy::too_many_arguments,
    reason = "matches verified rig_core.mjs computeView signature"
)]
#[must_use]
pub fn compute_view(
    vw: f64,
    vh: f64,
    width: f64,
    height: f64,
    hc_x: f64,
    hc_y: f64,
    inset_l: f64,
    inset_r: f64,
    inset_t: f64,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
    explode: f64,
) -> ViewTransform {
    let ex = 1.0 - 0.56 * explode;
    if vw / vh.max(1.0) < 0.8 {
        let base = (vw / width) * 1.7 * zoom * ex;
        let ox = vw * 0.5 - hc_x * base + pan_x;
        let oy = vh * (0.36 + 0.14 * explode) - hc_y * base + pan_y;
        return ViewTransform { base, ox, oy };
    }
    let aw = (vw - inset_l - inset_r).max(200.0);
    let ah = vh - inset_t;
    let fit = (aw / width).min(ah / height);
    let base = fit * zoom * ex;
    let ox = inset_l + aw * 0.5 - (width * 0.5) * base + pan_x;
    let oy = vh - height * base + pan_y - (ah - height * base) * 0.5 * explode;
    ViewTransform { base, ox, oy }
}

/// Computes camera scale and origin offset anchored flush to the bottom of the viewport
/// while fitting the entire `content` bounding box (including hats/accessories).
/// `bottom_bleed` tucks the bottom edge slightly past `vh` in canvas pixels so upward
/// breathing deformation never lifts shorter characters off the bottom border.
/// `hop_reserve` sinks the rest pose by the hop peak height so the upward hop stays
/// inside that reserved slack and the viewport bottom remains covered.
#[expect(
    clippy::too_many_arguments,
    reason = "matches compute_view framing parameter structure"
)]
#[must_use]
pub fn compute_framed_view(
    vw: f64,
    vh: f64,
    content: Rect,
    bottom_bleed: f64,
    hop_reserve: f64,
    inset_l: f64,
    inset_r: f64,
    inset_t: f64,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
    explode: f64,
) -> ViewTransform {
    let ex = 1.0 - 0.56 * explode;
    let aw = (vw - inset_l - inset_r).max(1.0);
    let ah = (vh - inset_t).max(1.0);
    let cw = content.w.max(1.0);
    let ch = content.h.max(1.0);
    let cx = content.x + cw * 0.5;
    let bottom = content.y + ch;
    let bleed = bottom_bleed.clamp(0.0, ch * 0.25);
    let hop = if hop_reserve.is_finite() {
        hop_reserve.max(0.0)
    } else {
        0.0
    };
    let fit_w = aw * 0.90;
    let fit_h = ah * 0.95;
    let fit = (fit_w / cw).min(fit_h / ch);
    let base = fit * zoom * ex;
    let ox = inset_l + aw * 0.5 - cx * base + pan_x;
    let oy_anchored = vh - (bottom - bleed - hop) * base + pan_y;
    let oy_center = inset_t + ah * 0.5 - (content.y + ch * 0.5) * base + pan_y;
    let oy = oy_anchored + (oy_center - oy_anchored) * explode;
    ViewTransform { base, ox, oy }
}

/// Builds the 4-component GPU view uniform mapping canvas coordinates to NDC.
#[must_use]
pub fn view_uniform(view: ViewTransform, vw: f64, vh: f64, dx: f64, dy: f64) -> [f32; 4] {
    let sx = (2.0 * view.base) / vw;
    let sy = (-2.0 * view.base) / vh;
    let tx = ((view.ox + dx * view.base) * 2.0) / vw - 1.0;
    let ty = 1.0 - ((view.oy + dy * view.base) * 2.0) / vh;
    [sx as f32, sy as f32, tx as f32, ty as f32]
}

/// Deforms a single rest vertex for a given part role and returns `(x, y, alpha, mu, mv)`.
#[expect(
    clippy::too_many_arguments,
    reason = "pure per-vertex deformation entry point taking explicit simulation state"
)]
#[must_use]
pub fn deform_vertex(
    role: &PartRole,
    x: f64,
    y: f64,
    depth: Option<f64>,
    swing: Option<f64>,
    crop: Rect,
    part_spring_x: f64,
    part_phase: f64,
    metrics: &ModelMetrics,
    params: &RigParams,
    phys: &DeformPhys,
    flags: &DeformFlags,
) -> (f64, f64, f64, f64, f64) {
    let eff_depth = if *role == PartRole::Iris && flags.has_eye_white {
        metrics.eye_white_depth
    } else if let Some(d) = depth {
        d
    } else {
        role_defaults(role).depth
    };
    let breath_scale = metrics.breath_tuning * phys.breath_setting;
    let mut vx = x;
    let mut vy = y;
    let mut alpha = 1.0;
    let mut mu = 0.0;
    let mut mv = 0.0;

    match role {
        PartRole::Body => {
            let [bx, by] = body_xform(
                vx,
                vy,
                metrics.width,
                metrics.height,
                metrics.neck_top,
                params.bx,
                params.bz,
                phys.breath_v,
                breath_scale,
                phys.hop_x,
            );
            return (bx, by, 1.0, 0.0, 0.0);
        }
        PartRole::AccessoryBody => {
            let [hx, hy] = hair_swing(
                vx,
                vy,
                crop.y,
                crop.h,
                swing.unwrap_or(1.2),
                part_spring_x,
                phys.hair_yx,
                part_phase,
                phys.t,
                phys.wind,
                metrics.hair_swing_tuning,
                phys.hair_setting,
            );
            let [bx, by] = body_xform(
                hx,
                hy,
                metrics.width,
                metrics.height,
                metrics.neck_top,
                params.bx,
                params.bz,
                phys.breath_v,
                breath_scale,
                phys.hop_x,
            );
            return (bx, by, 1.0, 0.0, 0.0);
        }
        PartRole::Arm => {
            let cx = crop.x + crop.w * 0.5;
            let cy = crop.y;
            let a = part_spring_x * 0.07 * swing.unwrap_or(1.0);
            let dx = vx - cx;
            let dy = vy - cy;
            let rx0 = cx + dx * a.cos() - dy * a.sin();
            let ry0 = cy + dx * a.sin() + dy * a.cos();
            let [bx, by] = body_xform(
                rx0,
                ry0,
                metrics.width,
                metrics.height,
                metrics.neck_top,
                params.bx,
                params.bz,
                phys.breath_v,
                breath_scale,
                phys.hop_x,
            );
            return (bx, by, 1.0, 0.0, 0.0);
        }
        PartRole::BackHair => {
            let [hx, hy] = hair_swing(
                vx,
                vy,
                metrics.back_hair_root,
                metrics.back_hair_len,
                swing.unwrap_or(0.8),
                part_spring_x,
                phys.hair_yx,
                part_phase,
                phys.t,
                phys.wind,
                metrics.hair_swing_tuning,
                phys.hair_setting,
            );
            vx = hx;
            vy = hy;
        }
        PartRole::FrontHair => {
            let [hx, hy] = hair_swing(
                vx,
                vy,
                metrics.front_hair_root,
                metrics.front_hair_len,
                swing.unwrap_or(1.0),
                part_spring_x,
                phys.hair_yx,
                part_phase,
                phys.t,
                phys.wind,
                metrics.hair_swing_tuning,
                phys.hair_setting,
            );
            vx = hx;
            vy = hy;
        }
        PartRole::HairTail => {
            let [hx, hy] = hair_swing(
                vx,
                vy,
                crop.y,
                crop.h,
                swing.unwrap_or(1.6),
                part_spring_x,
                phys.hair_yx,
                part_phase,
                phys.t,
                phys.wind,
                metrics.hair_swing_tuning,
                phys.hair_setting,
            );
            vx = hx;
            vy = hy;
        }
        PartRole::SideLock => {
            let [hx, hy] = hair_swing(
                vx,
                vy,
                crop.y + crop.h * 0.04,
                crop.h,
                swing.unwrap_or(1.35),
                part_spring_x,
                phys.hair_yx,
                part_phase,
                phys.t,
                phys.wind,
                metrics.hair_swing_tuning,
                phys.hair_setting,
            );
            vx = hx;
            vy = hy;
        }
        PartRole::AccessoryHead => {
            let cx = crop.x + crop.w * 0.5;
            let cy = crop.y + crop.h;
            let a = part_spring_x * 0.12 * swing.unwrap_or(1.0);
            let dx = vx - cx;
            let dy = vy - cy;
            vx = cx + dx * a.cos() - dy * a.sin();
            vy = cy + dx * a.sin() + dy * a.cos();
        }
        PartRole::EyeWhite => {
            let is_left = vx < metrics.hc_x;
            let eye = if is_left {
                metrics.eye_l
            } else {
                metrics.eye_r
            };
            let open = if is_left { params.eye_l } else { params.eye_r };
            if let Some(e) = eye {
                let [bx, by] = blink_xform(vx, vy, e.x, e.y, e.w, e.h, open, phys.blink_f);
                vx = bx;
                vy = by;
            }
            alpha = eye_alpha(open, phys.blink_f, flags.has_closed, false);
        }
        PartRole::Iris => {
            let is_left = vx < metrics.hc_x;
            let eye = if is_left {
                metrics.eye_l
            } else {
                metrics.eye_r
            };
            let open = if is_left { params.eye_l } else { params.eye_r };
            if let Some(e) = eye {
                if e.w > 0.0 && e.h > 0.0 {
                    let [gx, gy] = compute_iris_gaze(params.ebx, params.eby, e.w, e.h);
                    vx += gx;
                    vy += gy;
                }
                if flags.has_eye_white
                    && let Some(ewc) = metrics.eye_white_crop
                {
                    let [ix, iy] = inv_blink_xform(vx, vy, e.x, e.y, e.w, e.h, open, phys.blink_f);
                    mu = (ix - ewc.x) / ewc.w;
                    mv = (iy - ewc.y) / ewc.h;
                }
            } else if flags.has_eye_white
                && let Some(ewc) = metrics.eye_white_crop
            {
                mu = (vx - ewc.x) / ewc.w;
                mv = (vy - ewc.y) / ewc.h;
            }
            alpha = eye_alpha(open, phys.blink_f, flags.has_closed, false);
        }
        PartRole::EyesClosed => {
            let is_left = vx < metrics.hc_x;
            let open = if is_left { params.eye_l } else { params.eye_r };
            alpha = eye_alpha(open, phys.blink_f, flags.has_closed, true);
        }
        PartRole::Brows => {
            let is_left = vx < metrics.hc_x;
            let brow = if is_left {
                metrics.brow_l
            } else {
                metrics.brow_r
            };
            if let Some(b) = brow
                && b.w > 0.0
                && b.h > 0.0
            {
                let bc = b.center();
                let ang = params.brow_a * 0.2 * if is_left { 1.0 } else { -1.0 };
                let dx = vx - bc.x;
                let dy = vy - bc.y;
                let eye_h = metrics
                    .eye_l
                    .map_or(20.0, |e| if e.h > 0.0 { e.h } else { 20.0 });
                vx = bc.x + dx * ang.cos() - dy * ang.sin();
                vy = bc.y + dx * ang.sin() + dy * ang.cos() - params.brow_y * eye_h * 0.38;
            }
        }
        PartRole::MouthClosed => {
            if metrics.has_mouth && metrics.mouth_w > 0.0 {
                let u = (vx - metrics.mouth_cx) / (metrics.mouth_w * 0.5);
                vy -= params.m_form * metrics.mouth_w * 0.07 * (u * u - 0.35);
            }
            alpha = if flags.has_open && metrics.mouth_exclusive {
                if mouth_exclusive_open(params.m_open) {
                    0.0
                } else {
                    1.0
                }
            } else if flags.has_open {
                1.0 - smoothstep(0.06, 0.25, params.m_open)
            } else {
                1.0
            };
        }
        PartRole::MouthOpen => {
            if let Some(mo) = metrics.mouth_open
                && mo.w > 0.0
            {
                let top = mo.y + mo.h * 0.25;
                let op = clamp(params.m_open, 0.0, 1.0);
                vy = top + (vy - top) * (0.25 + 0.75 * op);
                vx = metrics.mouth_open_cx
                    + (vx - metrics.mouth_open_cx) * (0.82 + 0.18 * op + 0.08 * params.m_form);
                let u = (vx - metrics.mouth_open_cx) / (mo.w * 0.5);
                vy -= params.m_form * mo.w * 0.05 * (u * u - 0.35);
            }
            alpha = if metrics.mouth_exclusive {
                if mouth_exclusive_open(params.m_open) {
                    1.0
                } else {
                    0.0
                }
            } else {
                smoothstep(0.04, 0.2, params.m_open)
            };
        }
        PartRole::HeadBase | PartRole::Nose | PartRole::Unknown(_) => {}
    }

    if flags.explode > 0.02 {
        alpha += (1.0 - alpha) * flags.explode;
    }
    let [hx, hy] = head_xform(
        vx,
        vy,
        eff_depth,
        role.is_hanging(),
        *role == PartRole::HeadBase,
        metrics.height,
        metrics.hc_x,
        metrics.hc_y,
        metrics.rx,
        metrics.ry,
        metrics.pv_x,
        metrics.pv_y,
        params.ax,
        params.ay,
        params.az,
        metrics.head_turn,
        phys.neck_dx,
        phys.neck_dy,
    );
    (hx, hy, alpha, mu, mv)
}

/// Deforms every vertex of `mesh` in place without allocating.
pub fn deform_part_mesh(
    mesh: &mut PartMesh,
    metrics: &ModelMetrics,
    params: &RigParams,
    phys: &DeformPhys,
    flags: &DeformFlags,
) {
    let role = &mesh.spec.role;
    let depth = mesh.spec.depth;
    let swing = mesh.spec.swing;
    let crop = mesh.spec.crop;
    let spring_x = mesh.spring.map_or(phys.hair_sx, |s| s.x);
    let phase = mesh.phase;

    for (rest_v, out_v) in mesh.rest.iter().zip(mesh.deformed.iter_mut()) {
        let (hx, hy, alpha, mu, mv) = deform_vertex(
            role,
            f64::from(rest_v.rest[0]),
            f64::from(rest_v.rest[1]),
            depth,
            swing,
            crop,
            spring_x,
            phase,
            metrics,
            params,
            phys,
            flags,
        );
        out_v.pos = [hx as f32, hy as f32];
        out_v.muv = [mu as f32, mv as f32];
        out_v.alpha = alpha as f32;
    }
}
