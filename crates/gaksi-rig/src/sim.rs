use std::collections::BTreeMap;

use crate::deform::{
    DeformFlags, DeformPhys, ViewTransform, compute_framed_view, deform_part_mesh, view_uniform,
};
use crate::mesh::{PartMesh, build_part_mesh};
use crate::params::{AutoFlags, BackgroundMode, ParamKey, RigMode, RigParams, RigSettings};
use crate::physics::Spring;
use crate::presets::{ExpressionId, MotionId, eval_motion};
use crate::types::{ModelMetrics, ModelSpec, PartRole};

/// Small deterministic SplitMix64 PRNG so idle gaze, blinks, and click reactions need no external crates.
#[derive(Clone, Debug)]
struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) / ((1u64 << 53) as f64)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }
}

/// Cursor input supplied either in logical viewport pixels or normalized `[-1, 1]` coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PointerInput {
    Screen([f64; 2]),
    Normalized([f64; 2]),
}

/// Active one-shot motion curve playback state.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ActiveMotion {
    pub id: MotionId,
    pub t0: f64,
}

/// External TTS lip-sync openness override with automatic TTL decay.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LiveTalk {
    pub open: f64,
    pub form: Option<f64>,
    pub remaining_secs: f64,
}

#[derive(Copy, Clone, Debug)]
struct BlinkState {
    next: f64,
    t: f64,
}

#[derive(Copy, Clone, Debug)]
struct TalkState {
    next: f64,
    target: f64,
    form: f64,
}

#[derive(Copy, Clone, Debug)]
struct LookState {
    next: f64,
    x: f64,
    y: f64,
}

/// Complete frame-accurate Live2D-style simulation matching `runtime.js`.
#[derive(Clone, Debug)]
pub struct RigSimulation {
    pub metrics: ModelMetrics,
    pub parts: Vec<PartMesh>,
    part_index_by_id: BTreeMap<String, usize>,
    pub params: RigParams,
    pub targets: RigParams,
    pub settings: RigSettings,
    pub auto: AutoFlags,
    pub mode: RigMode,
    pub expr: ExpressionId,
    pub react_expr: Option<(ExpressionId, f64)>,
    pub active_motion: Option<ActiveMotion>,
    pub talking: bool,
    pub live_talk: Option<LiveTalk>,
    pub pins: BTreeMap<ParamKey, f64>,
    pub manual: BTreeMap<ParamKey, f64>,
    pub pointer: Option<PointerInput>,
    pub wire: bool,
    pub explode_target: f64,
    pub explode: f64,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
    pub bg: BackgroundMode,
    pub t: f64,
    pub blink_f: f64,
    hair_s: Spring,
    hair_y: Spring,
    hop: Spring,
    prev_ax: f64,
    prev_ay: f64,
    prev_bx: f64,
    prev_bz: f64,
    blink: BlinkState,
    talk: TalkState,
    look: LookState,
    breath_v: f64,
    neck_dx: f64,
    neck_dy: f64,
    gust: f64,
    rng: SplitMix64,
}

impl RigSimulation {
    /// Builds a `RigSimulation` from a `ModelSpec`, sorting parts by ascending `z`.
    #[must_use]
    pub fn from_model(model: &ModelSpec) -> Self {
        let metrics = model.metrics();
        let mut sorted_specs = model.parts.clone();
        sorted_specs.sort_by(|a, b| a.z.total_cmp(&b.z));
        let mut parts = Vec::with_capacity(sorted_specs.len());
        let mut part_index_by_id = BTreeMap::new();
        for (idx, spec) in sorted_specs.into_iter().enumerate() {
            part_index_by_id.insert(spec.id.clone(), idx);
            parts.push(build_part_mesh(spec));
        }
        Self {
            metrics,
            parts,
            part_index_by_id,
            params: RigParams::zero(),
            targets: RigParams::zero(),
            settings: RigSettings::default(),
            auto: AutoFlags::default(),
            mode: RigMode::Follow,
            expr: ExpressionId::Normal,
            react_expr: None,
            active_motion: None,
            talking: false,
            live_talk: None,
            pins: BTreeMap::new(),
            manual: BTreeMap::new(),
            pointer: None,
            wire: false,
            explode_target: 0.0,
            explode: 0.0,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            bg: BackgroundMode::Transparent,
            t: 0.0,
            blink_f: 1.0,
            hair_s: Spring::new(42.0, 5.5),
            hair_y: Spring::new(60.0, 7.0),
            hop: Spring::new(crate::physics::HOP_SPRING_K, crate::physics::HOP_SPRING_C),
            prev_ax: 0.0,
            prev_ay: 0.0,
            prev_bx: 0.0,
            prev_bz: 0.0,
            blink: BlinkState { next: 2.0, t: -1.0 },
            talk: TalkState {
                next: 0.0,
                target: 0.0,
                form: 0.0,
            },
            look: LookState {
                next: 0.0,
                x: 0.0,
                y: 0.0,
            },
            breath_v: 0.0,
            neck_dx: 0.0,
            neck_dy: 0.0,
            gust: 0.0,
            rng: SplitMix64::new(0x5241_5641_5254_4152),
        }
    }

    /// Computes effective wind strength (`windAmt()` in `runtime.js`).
    #[must_use]
    pub fn wind_amt(&self) -> f64 {
        if self.auto.physics {
            (self.settings.wind + self.gust).clamp(0.0, 2.0)
        } else {
            0.0
        }
    }

    /// Computes camera transform for the current viewport and panel insets.
    #[must_use]
    pub fn compute_view_for(&self, viewport: [f64; 2], insets: [f64; 3]) -> ViewTransform {
        compute_framed_view(
            viewport[0].max(1.0),
            viewport[1].max(1.0),
            self.metrics.content_bounds,
            self.metrics.bottom_bleed,
            crate::physics::hop_rest_reserve(self.metrics.height),
            insets[0],
            insets[1],
            insets[2],
            self.zoom,
            self.pan_x,
            self.pan_y,
            self.explode,
        )
    }

    /// Computes the shader view uniform for a part index at `viewport` and `insets`.
    #[must_use]
    pub fn part_view_uniform(
        &self,
        part_index: usize,
        viewport: [f64; 2],
        insets: [f64; 3],
    ) -> [f32; 4] {
        let view = self.compute_view_for(viewport, insets);
        let [dx, dy] = crate::deform::explode_offset(
            part_index,
            self.parts.len(),
            self.metrics.width,
            self.metrics.height,
            self.explode,
        );
        view_uniform(view, viewport[0].max(1.0), viewport[1].max(1.0), dx, dy)
    }

    /// Advances parameters, procedural animations, and 4-substep spring physics by `dt_raw` seconds.
    pub fn update(&mut self, dt_raw: f64, viewport: [f64; 2], insets: [f64; 3]) {
        let dt = dt_raw.clamp(0.0, 0.05);
        self.t += dt;
        let t = self.t;

        let mut ex = RigParams::zero();
        self.expr.apply_to(&mut ex);
        if let Some((react, until)) = self.react_expr {
            if t < until {
                react.apply_to(&mut ex);
            } else {
                self.react_expr = None;
            }
        }
        self.targets = ex;

        let view = self.compute_view_for(viewport, insets);
        match (self.mode, self.pointer) {
            (RigMode::Follow, Some(ptr)) => {
                let (nx, ny) = match ptr {
                    PointerInput::Screen([px, py]) => {
                        let [hx, hy] = view.to_screen(self.metrics.hc_x, self.metrics.hc_y);
                        let vw = viewport[0].max(1.0);
                        let vh = viewport[1].max(1.0);
                        (
                            ((px - hx) / (vw * 0.42)).clamp(-1.0, 1.0),
                            ((hy - py) / (vh * 0.42)).clamp(-1.0, 1.0),
                        )
                    }
                    PointerInput::Normalized([nx, ny]) => {
                        (nx.clamp(-1.0, 1.0), ny.clamp(-1.0, 1.0))
                    }
                };
                let def_ax = self.expr.override_for(ParamKey::Ax).unwrap_or(0.0);
                self.targets.ax = (nx * 0.9 + def_ax).clamp(-1.0, 1.0);
                self.targets.ay = ny + ex.ay;
                self.targets.ebx = self
                    .expr
                    .override_for(ParamKey::Ebx)
                    .unwrap_or_else(|| (nx * 1.3).clamp(-1.0, 1.0));
                self.targets.eby = self
                    .expr
                    .override_for(ParamKey::Eby)
                    .unwrap_or_else(|| (ny * 1.3).clamp(-1.0, 1.0));
                self.targets.az = ex.az - nx * 3.0;
                self.targets.bx = nx * 0.4;
                self.targets.bz = nx * 0.22;
            }
            (RigMode::Idle, _) | (RigMode::Follow, None) => {
                let amp = if self.mode == RigMode::Follow {
                    0.35
                } else {
                    1.0
                };
                let def_ax = self.expr.override_for(ParamKey::Ax).unwrap_or(0.0);
                self.targets.ax =
                    amp * (0.35 * (t * 0.37).sin() + 0.12 * (t * 0.91 + 1.0).sin()) + def_ax;
                self.targets.ay = amp * 0.18 * (t * 0.29 + 2.0).sin() + ex.ay;
                self.targets.az = amp * 4.0 * (t * 0.23).sin() + ex.az;
                self.targets.bx = self.targets.ax * 0.45;
                self.targets.bz = amp * 0.3 * (t * 0.19 + 1.0).sin();
                if t > self.look.next {
                    self.look.next = t + 1.2 + self.rng.next_f64() * 2.2;
                    self.look.x = (self.rng.next_f64() * 2.0 - 1.0) * 0.7;
                    self.look.y = (self.rng.next_f64() * 2.0 - 1.0) * 0.45;
                }
                if self.expr.override_for(ParamKey::Ebx).is_none() {
                    self.targets.ebx = self.look.x * amp + self.targets.ax * 0.5;
                    self.targets.eby = self.look.y * amp + self.targets.ay * 0.5;
                }
            }
            (RigMode::Manual, _) => {}
        }

        if let Some(lt) = &mut self.live_talk {
            if lt.remaining_secs > 0.0 {
                if self.mode != RigMode::Manual {
                    self.targets.m_open = self.targets.m_open.max(lt.open.clamp(0.0, 1.0));
                    if let Some(form) = lt.form {
                        self.targets.m_form = form.clamp(-1.0, 1.0);
                    }
                }
                lt.remaining_secs -= dt;
            }
            if lt.remaining_secs <= 0.0 {
                self.live_talk = None;
            }
        } else if self.talking && self.mode != RigMode::Manual {
            if t > self.talk.next {
                let pause = self.rng.next_f64() < 0.12;
                self.talk.next = t + if pause {
                    0.28 + self.rng.next_f64() * 0.3
                } else {
                    0.08 + self.rng.next_f64() * 0.09
                };
                self.talk.target = if pause {
                    0.0
                } else {
                    0.2 + self.rng.next_f64() * 0.75
                };
                self.talk.form = self.rng.next_f64() * 0.8 - 0.2;
            }
            self.targets.m_open = self.targets.m_open.max(self.talk.target);
            self.targets.m_form += self.talk.form * 0.5;
            self.targets.ay += 0.07 * (t * 5.3).sin();
            self.targets.brow_y += 0.15 * (t * 2.1).sin().max(0.0);
        }

        self.gust = 0.0;
        if let Some(active) = self.active_motion {
            if let Some(dur) = active.id.duration() {
                let u = (t - active.t0) / dur;
                if u >= 1.0 {
                    self.active_motion = None;
                } else {
                    let delta = eval_motion(active.id, u);
                    self.targets.ax += delta.d_ax;
                    self.targets.ay += delta.d_ay;
                    self.targets.az += delta.d_az;
                    self.targets.ebx += delta.d_ebx;
                    self.targets.eby += delta.d_eby;
                    self.targets.m_form += delta.d_m_form;
                    self.targets.brow_y += delta.d_brow_y;
                    self.targets.eye_l += delta.d_eye_l;
                    self.targets.eye_r += delta.d_eye_r;
                    self.targets.cheek += delta.d_cheek;
                    self.gust = delta.gust;
                }
            } else {
                self.active_motion = None;
            }
        }

        if self.mode == RigMode::Manual {
            for (&k, &v) in &self.manual {
                self.targets.set(k, v);
            }
        }
        for (&k, &v) in &self.pins {
            self.targets.set(k, v);
        }

        if self.auto.blink
            && self.mode != RigMode::Manual
            && !self.pins.contains_key(&ParamKey::EyeL)
            && !self.pins.contains_key(&ParamKey::EyeR)
        {
            if self.blink.t < 0.0 && t > self.blink.next {
                self.blink.t = 0.0;
            }
            if self.blink.t >= 0.0 {
                self.blink.t += dt;
                let d = 0.16;
                self.blink_f = if self.blink.t < d * 0.5 {
                    1.0 - self.blink.t / (d * 0.5)
                } else if self.blink.t < d {
                    (self.blink.t - d * 0.5) / (d * 0.5)
                } else {
                    1.0
                };
                if self.blink.t >= d {
                    self.blink.t = -1.0;
                    self.blink.next = t + if self.rng.next_f64() < 0.15 {
                        0.25
                    } else {
                        2.2 + self.rng.next_f64() * 3.2
                    };
                }
            }
        } else {
            self.blink_f = 1.0;
        }

        for k in ParamKey::ALL {
            let cur = self.params.get(k);
            let tgt = self.targets.get(k);
            let alpha = 1.0 - (-dt * k.rate()).exp();
            self.params.set(k, cur + (tgt - cur) * alpha);
        }

        self.breath_v = if self.auto.breath {
            0.5 + 0.5 * ((t * std::f64::consts::TAU) / 3.6).sin()
        } else {
            0.0
        };

        let inv = 1.0 / dt.max(1e-3);
        let vax = (self.params.ax - self.prev_ax) * inv;
        let vay = (self.params.ay - self.prev_ay) * inv;
        let vbx = (self.params.bx - self.prev_bx) * inv;
        let vbz = (self.params.bz - self.prev_bz) * inv;
        self.prev_ax = self.params.ax;
        self.prev_ay = self.params.ay;
        self.prev_bx = self.params.bx;
        self.prev_bz = self.params.bz;

        let physics_on = self.auto.physics;
        let ph = if physics_on {
            self.settings.physics
        } else {
            0.0
        };
        let wa = self.wind_amt();
        let sub = 4usize;
        let h = dt / (sub as f64);
        let hair_t = -(self.params.ax * 0.18
            + self.params.bx * 0.15
            + self.params.az / 30.0
            + self.params.bz * 0.12);
        let canvas_w = self.metrics.width;
        let canvas_h = self.metrics.height;

        for _ in 0..sub {
            let hop_f = self.hop.v / canvas_h;
            self.hair_s.step(hair_t, h, (-vax * 2.2 - vbx * 1.5) * ph);
            self.hair_y.step(0.0, h, (-vay * 1.2 - hop_f * 64.0) * ph);
            self.hop.step(0.0, h, 0.0);
            for p in &mut self.parts {
                let Some(sp) = p.spring.as_mut() else {
                    continue;
                };
                if !physics_on {
                    sp.x *= 0.85;
                    sp.v = 0.0;
                    continue;
                }
                let gust = wa
                    * sp.k
                    * 0.22
                    * (0.65
                        + 0.35 * (t * 1.9 + p.phase).sin()
                        + 0.2 * (t * 4.3 + p.phase * 1.7).sin());
                match p.spec.role {
                    PartRole::Arm => {
                        let side = if p.spec.crop.x + p.spec.crop.w * 0.5 < canvas_w * 0.5 {
                            1.0
                        } else {
                            -1.0
                        };
                        sp.step(
                            -(self.params.bx * 0.35 + self.params.bz * 0.25 * side),
                            h,
                            (-vbx * 1.6 - vbz * 1.1 * side - hop_f * 6.0 * side) * ph + gust * 0.15,
                        );
                    }
                    PartRole::AccessoryHead => {
                        sp.step(
                            -self.params.ax * 0.2 - self.params.az / 45.0,
                            h,
                            (-vax * 3.0 - hop_f * 18.0) * ph + gust * 0.6,
                        );
                    }
                    _ => {
                        sp.step(hair_t, h, (-vax * 2.2 - vbx * 1.5 - vbz * 1.2) * ph + gust);
                    }
                }
            }
        }

        if !physics_on {
            self.hair_s.x *= 0.85;
            self.hair_y.x *= 0.85;
        }
        self.neck_dx = self.params.bx * canvas_w * 0.014 + self.params.bz * canvas_w * 0.01;
        self.neck_dy =
            -self.breath_v * canvas_h * 0.0045 * self.metrics.breath_tuning * self.settings.breath
                + self.hop.x;
        self.explode += (self.explode_target - self.explode) * (1.0 - (-dt * 5.0).exp());
    }

    /// Deforms all visible part meshes for the current frame.
    pub fn deform_all_visible(&mut self) {
        let phys = DeformPhys {
            t: self.t,
            blink_f: self.blink_f,
            breath_v: self.breath_v,
            breath_setting: self.settings.breath,
            hair_setting: self.settings.hair,
            wind: self.wind_amt(),
            hair_sx: self.hair_s.x,
            hair_yx: self.hair_y.x,
            hop_x: self.hop.x,
            neck_dx: self.neck_dx,
            neck_dy: self.neck_dy,
        };
        let flags = DeformFlags {
            has_eye_white: self.metrics.has_eye_white,
            has_closed: self.metrics.has_closed,
            has_open: self.metrics.has_open,
            explode: self.explode,
        };
        for p in &mut self.parts {
            if p.visible {
                deform_part_mesh(p, &self.metrics, &self.params, &phys, &flags);
            }
        }
    }

    /// Runs `seconds` of 60Hz ticks to settle springs and smoothing (used in tests/snapshots).
    pub fn settle(&mut self, seconds: f64, viewport: [f64; 2], insets: [f64; 3]) {
        let steps = (seconds * 60.0).round().max(1.0) as usize;
        for _ in 0..steps {
            self.update(1.0 / 60.0, viewport, insets);
        }
        self.deform_all_visible();
    }

    /// Sets the active expression preset and optionally clears temporary reaction.
    pub fn set_expression(&mut self, expr: ExpressionId) {
        self.expr = expr;
        self.react_expr = None;
        if self.mode == RigMode::Manual {
            self.mode = RigMode::Follow;
        }
    }

    /// Triggers a temporary reaction expression override for `duration_ms` milliseconds.
    pub fn trigger_react_expression(&mut self, expr: ExpressionId, duration_ms: u64) {
        let dur_secs = (duration_ms as f64) / 1000.0;
        self.react_expr = Some((expr, self.t + dur_secs));
    }

    /// Sets the rig mode (`follow` / `idle` / `manual`).
    pub fn set_mode(&mut self, mode: RigMode) {
        self.mode = mode;
        if mode != RigMode::Manual {
            self.talking = false;
        }
    }

    /// Plays a one-shot motion or toggles procedural `talk`.
    pub fn play_motion(&mut self, motion: MotionId) {
        if motion == MotionId::Talk {
            self.talking = !self.talking;
            if self.mode == RigMode::Manual {
                self.mode = RigMode::Follow;
            }
        } else {
            self.active_motion = Some(ActiveMotion {
                id: motion,
                t0: self.t,
            });
            if motion == MotionId::Hop {
                self.hop.v -= self.metrics.height * crate::physics::HOP_MOTION_IMPULSE;
            }
        }
    }

    /// Triggers click-hop physics impulse plus a 1.3s reaction expression (`runtime.js` lines 706-708).
    pub fn trigger_click_hop(&mut self) {
        self.hop.v -= self.metrics.height * crate::physics::HOP_CLICK_IMPULSE;
        const PICKS: [ExpressionId; 4] = [
            ExpressionId::Wink,
            ExpressionId::Smile,
            ExpressionId::Surprised,
            ExpressionId::Shy,
        ];
        let pick = PICKS[self.rng.next_usize(PICKS.len())];
        self.react_expr = Some((pick, self.t + 1.3));
    }

    /// Updates live TTS lip-sync openness with `ttl_ms` auto-decay.
    pub fn set_live_talk(&mut self, open: f64, form: Option<f64>, ttl_ms: u64) {
        let clamped_open = open.clamp(0.0, 1.0);
        let clamped_form = form.map(|f| f.clamp(-1.0, 1.0));
        self.live_talk = Some(LiveTalk {
            open: clamped_open,
            form: clamped_form,
            remaining_secs: (ttl_ms as f64) / 1000.0,
        });
    }

    /// Looks up a part index by string ID.
    #[must_use]
    pub fn part_index(&self, id: &str) -> Option<usize> {
        self.part_index_by_id.get(id).copied()
    }

    /// Looks up the first part index matching `role`.
    #[must_use]
    pub fn first_part_by_role(&self, role: &PartRole) -> Option<usize> {
        self.parts.iter().position(|p| p.spec.role == *role)
    }

    /// Sets visibility for `part_id`; returns `false` if no part has that ID.
    pub fn set_part_visible(&mut self, part_id: &str, visible: bool) -> bool {
        let Some(idx) = self.part_index(part_id) else {
            return false;
        };
        self.parts[idx].visible = visible;
        true
    }

    /// Returns `true` when `iris` should sample `eye_white` as its alpha/luma mask.
    #[must_use]
    pub fn should_mask_iris(&self) -> bool {
        self.first_part_by_role(&PartRole::EyeWhite)
            .is_some_and(|i| self.parts[i].visible)
            && self.explode < 0.05
    }

    /// Returns the index of `brows` if the secondary brows-through-bangs pass (`alpha = 0.5`) should draw.
    #[must_use]
    pub fn secondary_brows_index(&self) -> Option<usize> {
        if self.explode >= 0.05 {
            return None;
        }
        let brows_idx = self.first_part_by_role(&PartRole::Brows)?;
        let fh_idx = self.first_part_by_role(&PartRole::FrontHair)?;
        (self.parts[brows_idx].visible && self.parts[fh_idx].visible).then_some(brows_idx)
    }

    /// Resets view zoom and pan to defaults.
    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    /// Resets pins, manual parameters, settings, expressions, motions, and part visibility (`resetAll`).
    pub fn reset_params(&mut self) {
        self.pins.clear();
        self.manual.clear();
        self.settings = RigSettings::default();
        self.auto = AutoFlags::default();
        self.wire = false;
        self.explode_target = 0.0;
        self.active_motion = None;
        self.talking = false;
        self.live_talk = None;
        self.react_expr = None;
        self.expr = ExpressionId::Normal;
        self.mode = RigMode::Follow;
        for p in &mut self.parts {
            p.visible = !p.spec.optional;
        }
    }
}
