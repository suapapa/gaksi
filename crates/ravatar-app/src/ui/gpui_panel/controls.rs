use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, SharedString, Styled, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use ravatar_core::RigCommand;
use ravatar_rig::{AutoFlags, ExpressionId, MotionId, ParamKey, RigMode, SettingKey};

use crate::i18n::{expr_label, motion_label, param_label, role_label, setting_label, tr};
use crate::ui::gpui_panel::components::{
    PillTone, SectionHeader, SettingRow, SettingsCard, StatusPill, choice_chip,
};
use crate::ui::gpui_panel::store::{PanelStore, StoreEvent};

const SLIDER_USER_GRACE: Duration = Duration::from_millis(200);
const SLIDER_EPSILON: f32 = 0.002;

#[derive(Clone, PartialEq, Eq)]
struct PoseSnapshotKey {
    expr: ExpressionId,
    active_motion: Option<MotionId>,
    talking: bool,
    mode: RigMode,
    ignore_mouse_follow: bool,
    auto: AutoFlags,
    wire: bool,
    layers: bool,
}

impl PoseSnapshotKey {
    fn from_store(store: &PanelStore) -> Self {
        let s = &store.state.snapshot;
        Self {
            expr: s.expr,
            active_motion: s.active_motion,
            talking: s.talking,
            mode: s.mode,
            ignore_mouse_follow: s.window.ignore_mouse_follow,
            auto: s.auto,
            wire: s.wire,
            layers: s.layers,
        }
    }
}

/// Expressions, Motions, and Behavior toggles pane.
pub struct PoseAndMoodView {
    store: Entity<PanelStore>,
    last_key: PoseSnapshotKey,
    _sub: Subscription,
}

impl PoseAndMoodView {
    pub fn new(store: Entity<PanelStore>, cx: &mut Context<Self>) -> Self {
        let last_key = PoseSnapshotKey::from_store(store.read(cx));
        let _sub = cx.subscribe(&store, |this, store, event: &StoreEvent, cx| match event {
            StoreEvent::StateChanged => {
                this.last_key = PoseSnapshotKey::from_store(store.read(cx));
                cx.notify();
            }
            StoreEvent::LiveTick => {
                let next = PoseSnapshotKey::from_store(store.read(cx));
                if next != this.last_key {
                    this.last_key = next;
                    cx.notify();
                }
            }
            StoreEvent::FocusRequested(_) => {}
        });
        Self {
            store,
            last_key,
            _sub,
        }
    }
}

impl Render for PoseAndMoodView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = &self.store.read(cx).state.snapshot;
        let lang = self.store.read(cx).lang();
        let active_expr = snap.expr;
        let talking = snap.talking;
        let active_motion = snap.active_motion;
        let follow_on = snap.mouse_follow_enabled();
        let auto = snap.auto;
        let wire = snap.wire;
        let layers_on = snap.layers;

        let store = self.store.clone();

        v_flex()
            .w_full()
            .gap_4()
            .child(SectionHeader::new(tr(lang, "nav_pose_mood")))
            .child(
                SettingsCard::new().title(tr(lang, "sec_expr")).children(
                    ExpressionId::ALL
                        .chunks(4)
                        .enumerate()
                        .map(|(row_ix, row)| {
                            h_flex().w_full().gap_2().children(row.iter().map(|&expr| {
                                let st = store.clone();
                                div().flex_1().min_w_0().child(
                                    choice_chip(
                                        ("expr", row_ix * 4 + expr_index(expr)),
                                        expr_label(lang, expr),
                                        active_expr == expr,
                                        false,
                                        move |_, _, cx| {
                                            st.read(cx)
                                                .send_command(RigCommand::ClearPins { keys: None });
                                            st.read(cx).send_command(RigCommand::SetExpression {
                                                expr,
                                                duration_ms: None,
                                            });
                                        },
                                    )
                                    .w_full(),
                                )
                            }))
                        }),
                ),
            )
            .child(SettingsCard::new().title(tr(lang, "sec_motion")).child(
                h_flex().w_full().flex_wrap().gap_2().children(
                    MotionId::ALL.into_iter().enumerate().map(|(ix, motion)| {
                        let active = if motion == MotionId::Talk {
                            talking
                        } else {
                            active_motion == Some(motion)
                        };
                        let st = store.clone();
                        choice_chip(
                            ("motion", ix),
                            motion_label(lang, motion),
                            active,
                            false,
                            move |_, _, cx| {
                                st.read(cx)
                                    .send_command(RigCommand::ClearPins { keys: None });
                                st.read(cx).send_command(RigCommand::PlayMotion { motion });
                            },
                        )
                    }),
                ),
            ))
            .child(
                SettingsCard::new()
                    .title(tr(lang, "sec_behavior"))
                    .header_right(
                        Button::new("reset-view-btn")
                            .small()
                            .outline()
                            .icon(Icon::new(IconName::RotateCw).xsmall())
                            .label(tr(lang, "tb_view"))
                            .on_click({
                                let st = store.clone();
                                move |_, _, cx| {
                                    st.read(cx).send_command(RigCommand::Reset {
                                        view: true,
                                        params: false,
                                    });
                                }
                            }),
                    )
                    .child(
                        SettingRow::new(tr(lang, "tb_follow")).control(
                            Switch::new("beh-follow")
                                .small()
                                .checked(follow_on)
                                .on_change({
                                    let st = store.clone();
                                    move |&on, _, cx| {
                                        st.read(cx).send_command(patch_toggle_cmd(
                                            Some(if on { RigMode::Follow } else { RigMode::Idle }),
                                            None,
                                            None,
                                            None,
                                            None,
                                            None,
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "tb_blink")).control(
                            Switch::new("beh-blink")
                                .small()
                                .checked(auto.blink)
                                .on_change({
                                    let st = store.clone();
                                    move |&on, _, cx| {
                                        st.read(cx).send_command(patch_toggle_cmd(
                                            None,
                                            Some(on),
                                            None,
                                            None,
                                            None,
                                            None,
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "tb_breath")).control(
                            Switch::new("beh-breath")
                                .small()
                                .checked(auto.breath)
                                .on_change({
                                    let st = store.clone();
                                    move |&on, _, cx| {
                                        st.read(cx).send_command(patch_toggle_cmd(
                                            None,
                                            None,
                                            Some(on),
                                            None,
                                            None,
                                            None,
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "tb_physics")).control(
                            Switch::new("beh-physics")
                                .small()
                                .checked(auto.physics)
                                .on_change({
                                    let st = store.clone();
                                    move |&on, _, cx| {
                                        st.read(cx).send_command(patch_toggle_cmd(
                                            None,
                                            None,
                                            None,
                                            Some(on),
                                            None,
                                            None,
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(SettingRow::new(tr(lang, "tb_wire")).control(
                        Switch::new("beh-wire").small().checked(wire).on_change({
                            let st = store.clone();
                            move |&on, _, cx| {
                                st.read(cx).send_command(patch_toggle_cmd(
                                    None,
                                    None,
                                    None,
                                    None,
                                    Some(on),
                                    None,
                                ));
                            }
                        }),
                    ))
                    .child(
                        SettingRow::new(tr(lang, "tb_layers")).control(
                            Switch::new("beh-layers")
                                .small()
                                .checked(layers_on)
                                .on_change({
                                    let st = store;
                                    move |&on, _, cx| {
                                        st.read(cx).send_command(patch_toggle_cmd(
                                            None,
                                            None,
                                            None,
                                            None,
                                            None,
                                            Some(on),
                                        ));
                                    }
                                }),
                        ),
                    ),
            )
    }
}

fn expr_index(expr: ExpressionId) -> usize {
    ExpressionId::ALL
        .iter()
        .position(|&e| e == expr)
        .unwrap_or(0)
}

fn patch_toggle_cmd(
    mode: Option<RigMode>,
    blink: Option<bool>,
    breath: Option<bool>,
    physics: Option<bool>,
    wire: Option<bool>,
    layers: Option<bool>,
) -> RigCommand {
    RigCommand::PatchToggles {
        mode,
        blink,
        breath,
        physics,
        idle: None,
        wire,
        layers,
        bg: None,
        global_cursor: None,
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
enum SliderTarget {
    Param(ParamKey),
    Setting(SettingKey),
}

/// Live 14 rig parameter sliders + 4 physics/wind setting sliders.
pub struct ParametersView {
    store: Entity<PanelStore>,
    param_sliders: BTreeMap<ParamKey, Entity<SliderState>>,
    setting_sliders: BTreeMap<SettingKey, Entity<SliderState>>,
    syncing_from_host: bool,
    last_user_edit: HashMap<SliderTarget, Instant>,
    _subs: Vec<Subscription>,
}

impl ParametersView {
    pub fn new(store: Entity<PanelStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut param_sliders = BTreeMap::new();
        let mut setting_sliders = BTreeMap::new();
        let mut subs = Vec::new();

        let (initial_params, initial_blink_f, initial_settings) = {
            let st = store.read(cx);
            (
                st.state.snapshot.params,
                st.state.blink_f,
                st.state.snapshot.settings,
            )
        };

        for key in ParamKey::ALL {
            let (lo, hi) = key.range();
            let val = effective_param_value(&initial_params, initial_blink_f, key).clamp(lo, hi);
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(lo as f32)
                    .max(hi as f32)
                    .step(0.01)
                    .default_value(val as f32)
            });
            let sub = cx.subscribe(&slider, move |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                if this.syncing_from_host {
                    return;
                }
                let val = f64::from(v.start());
                this.last_user_edit
                    .insert(SliderTarget::Param(key), Instant::now());
                this.store.update(cx, |s, _| {
                    s.state.snapshot.params.set(key, val);
                    s.state.snapshot.pins.insert(key.as_str().to_owned(), val);
                    s.send_command(RigCommand::PatchParams {
                        updates: vec![(key, Some(val))],
                        pin: Some(true),
                        mode: None,
                    });
                });
                cx.notify();
            });
            subs.push(sub);
            param_sliders.insert(key, slider);
        }

        for key in [
            SettingKey::Breath,
            SettingKey::Physics,
            SettingKey::Hair,
            SettingKey::Wind,
        ] {
            let (lo, hi) = key.slider_range();
            let val = initial_settings.get(key).clamp(lo, hi);
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(lo as f32)
                    .max(hi as f32)
                    .step(0.01)
                    .default_value(val as f32)
            });
            let sub = cx.subscribe(&slider, move |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                if this.syncing_from_host {
                    return;
                }
                let val = f64::from(v.start());
                this.last_user_edit
                    .insert(SliderTarget::Setting(key), Instant::now());
                this.store.update(cx, |s, _| {
                    s.state.snapshot.settings.set(key, val);
                    s.send_command(RigCommand::PatchSettings {
                        updates: vec![(key, val)],
                    });
                });
                cx.notify();
            });
            subs.push(sub);
            setting_sliders.insert(key, slider);
        }

        let store_sub = cx.subscribe_in(
            &store,
            window,
            |this, store, event: &StoreEvent, window, cx| {
                if matches!(event, StoreEvent::StateChanged | StoreEvent::LiveTick) {
                    this.sync_sliders_from_store(store, window, cx);
                    cx.notify();
                }
            },
        );
        subs.push(store_sub);

        Self {
            store,
            param_sliders,
            setting_sliders,
            syncing_from_host: false,
            last_user_edit: HashMap::new(),
            _subs: subs,
        }
    }

    fn sync_sliders_from_store(
        &mut self,
        store: &Entity<PanelStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (params, blink_f, settings) = {
            let st = store.read(cx);
            (
                st.state.snapshot.params,
                st.state.blink_f,
                st.state.snapshot.settings,
            )
        };
        let now = Instant::now();
        self.syncing_from_host = true;

        for (&key, slider) in &self.param_sliders {
            let recently_edited = self
                .last_user_edit
                .get(&SliderTarget::Param(key))
                .is_some_and(|t| now.duration_since(*t) < SLIDER_USER_GRACE);
            if recently_edited {
                continue;
            }
            let (lo, hi) = key.range();
            let target = effective_param_value(&params, blink_f, key).clamp(lo, hi) as f32;
            let current = slider.read(cx).value().start();
            if (current - target).abs() >= SLIDER_EPSILON {
                slider.update(cx, |s, cx| s.set_value(target, window, cx));
            }
        }

        for (&key, slider) in &self.setting_sliders {
            let recently_edited = self
                .last_user_edit
                .get(&SliderTarget::Setting(key))
                .is_some_and(|t| now.duration_since(*t) < SLIDER_USER_GRACE);
            if recently_edited {
                continue;
            }
            let (lo, hi) = key.slider_range();
            let target = settings.get(key).clamp(lo, hi) as f32;
            let current = slider.read(cx).value().start();
            if (current - target).abs() >= SLIDER_EPSILON {
                slider.update(cx, |s, cx| s.set_value(target, window, cx));
            }
        }

        self.syncing_from_host = false;
    }

    fn render_param_row(&self, key: ParamKey, cx: &Context<Self>) -> impl IntoElement {
        let store_ref = self.store.read(cx);
        let lang = store_ref.lang();
        let is_pinned = store_ref.is_pinned(key);
        let slider = self.param_sliders.get(&key).cloned();
        let val = slider
            .as_ref()
            .map_or(0.0, |s| f64::from(s.read(cx).value().start()));
        let value_text = if key == ParamKey::Az {
            format!("{val:.1}")
        } else {
            format!("{val:.2}")
        };
        let theme = cx.theme();
        let label_color = if is_pinned {
            theme.foreground
        } else {
            theme.muted_foreground
        };
        let store = self.store.clone();
        let view_entity = cx.entity();

        h_flex()
            .id(SharedString::from(format!("param-row-{}", key.as_str())))
            .w_full()
            .gap_3()
            .items_center()
            .py_0p5()
            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                if ev.click_count >= 2 && store.read(cx).is_pinned(key) {
                    view_entity.update(cx, |this, cx| {
                        this.last_user_edit.remove(&SliderTarget::Param(key));
                        this.store.update(cx, |s, _| {
                            s.state.snapshot.pins.remove(key.as_str());
                            s.send_command(RigCommand::ClearPins {
                                keys: Some(vec![key]),
                            });
                        });
                        cx.notify();
                    });
                }
            })
            .child(
                h_flex()
                    .w(px(156.))
                    .flex_shrink_0()
                    .gap_1p5()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(label_color)
                            .truncate()
                            .child(param_label(lang, key)),
                    )
                    .when(is_pinned, |this| {
                        let st = self.store.clone();
                        let ve = cx.entity();
                        this.child(
                            Button::new(SharedString::from(format!("unpin-{}", key.as_str())))
                                .xsmall()
                                .ghost()
                                .compact()
                                .tooltip(tr(lang, "status_pinned"))
                                .label("📌")
                                .on_click(move |_, _, cx| {
                                    ve.update(cx, |this, cx| {
                                        this.last_user_edit.remove(&SliderTarget::Param(key));
                                        st.update(cx, |s, _| {
                                            s.state.snapshot.pins.remove(key.as_str());
                                            s.send_command(RigCommand::ClearPins {
                                                keys: Some(vec![key]),
                                            });
                                        });
                                        cx.notify();
                                    });
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when_some(slider, |this, state| this.child(Slider::new(&state))),
            )
            .child(
                div()
                    .w(px(48.))
                    .flex_shrink_0()
                    .text_right()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.foreground)
                    .child(value_text),
            )
    }

    fn render_setting_row(&self, key: SettingKey, cx: &Context<Self>) -> impl IntoElement {
        let lang = self.store.read(cx).lang();
        let slider = self.setting_sliders.get(&key).cloned();
        let val = slider
            .as_ref()
            .map_or(0.0, |s| f64::from(s.read(cx).value().start()));
        let value_text = format!("{val:.2}");
        let theme = cx.theme();
        let view_entity = cx.entity();

        h_flex()
            .id(SharedString::from(format!("setting-row-{}", key.as_str())))
            .w_full()
            .gap_3()
            .items_center()
            .py_0p5()
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                if ev.click_count >= 2 {
                    let def = key.default_value();
                    view_entity.update(cx, |this, cx| {
                        this.last_user_edit.remove(&SliderTarget::Setting(key));
                        this.syncing_from_host = true;
                        if let Some(sl) = this.setting_sliders.get(&key) {
                            sl.update(cx, |s, cx| s.set_value(def as f32, window, cx));
                        }
                        this.syncing_from_host = false;
                        this.store.update(cx, |s, _| {
                            s.state.snapshot.settings.set(key, def);
                            s.send_command(RigCommand::PatchSettings {
                                updates: vec![(key, def)],
                            });
                        });
                        cx.notify();
                    });
                }
            })
            .child(
                div()
                    .w(px(156.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(setting_label(lang, key)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when_some(slider, |this, state| this.child(Slider::new(&state))),
            )
            .child(
                div()
                    .w(px(48.))
                    .flex_shrink_0()
                    .text_right()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.foreground)
                    .child(value_text),
            )
    }
}

impl Render for ParametersView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let lang = store.lang();
        let has_open = store.state.has_open;
        let pin_count = store.pin_count();

        let face_keys: Vec<ParamKey> = [
            ParamKey::EyeL,
            ParamKey::EyeR,
            ParamKey::Ebx,
            ParamKey::Eby,
            ParamKey::BrowY,
            ParamKey::BrowA,
            ParamKey::MOpen,
            ParamKey::MForm,
            ParamKey::Cheek,
        ]
        .into_iter()
        .filter(|&k| k != ParamKey::MOpen || has_open)
        .collect();

        let st = self.store.clone();
        let view_entity = cx.entity();
        let mut header = SectionHeader::new(tr(lang, "params")).subtitle(tr(lang, "pin_hint"));
        if pin_count > 0 {
            header = header.right(
                Button::new("clear-all-pins")
                    .small()
                    .outline()
                    .label(format!("{} ({pin_count})", tr(lang, "btn_clear_pins")))
                    .on_click(move |_, _, cx| {
                        view_entity.update(cx, |this, cx| {
                            this.last_user_edit.clear();
                            st.update(cx, |s, _| {
                                s.state.snapshot.pins.clear();
                                s.send_command(RigCommand::ClearPins { keys: None });
                            });
                            cx.notify();
                        });
                    }),
            );
        }

        v_flex()
            .w_full()
            .gap_4()
            .child(header)
            .child(
                SettingsCard::new().title(tr(lang, "g_angle")).children(
                    [ParamKey::Ax, ParamKey::Ay, ParamKey::Az]
                        .into_iter()
                        .map(|k| self.render_param_row(k, cx)),
                ),
            )
            .child(
                SettingsCard::new()
                    .title(tr(lang, "g_face"))
                    .children(face_keys.into_iter().map(|k| self.render_param_row(k, cx))),
            )
            .child(
                SettingsCard::new()
                    .title(tr(lang, "g_body"))
                    .children(
                        [ParamKey::Bx, ParamKey::Bz]
                            .into_iter()
                            .map(|k| self.render_param_row(k, cx)),
                    )
                    .children(
                        [
                            SettingKey::Breath,
                            SettingKey::Physics,
                            SettingKey::Hair,
                            SettingKey::Wind,
                        ]
                        .into_iter()
                        .map(|k| self.render_setting_row(k, cx)),
                    ),
            )
    }
}

fn effective_param_value(params: &ravatar_rig::RigParams, blink_f: f64, key: ParamKey) -> f64 {
    match key {
        ParamKey::EyeL | ParamKey::EyeR => params.get(key) * blink_f,
        _ => params.get(key),
    }
}

/// Part layer visibility toggles pane.
pub struct PartsView {
    store: Entity<PanelStore>,
    _sub: Subscription,
}

impl PartsView {
    pub fn new(store: Entity<PanelStore>, cx: &mut Context<Self>) -> Self {
        let _sub = cx.subscribe(&store, |_, _, event: &StoreEvent, cx| {
            if matches!(event, StoreEvent::StateChanged) {
                cx.notify();
            }
        });
        Self { store, _sub }
    }
}

fn render_part_row(
    ix: usize,
    part: ravatar_core::PartVisibilitySnapshot,
    lang: crate::i18n::Lang,
    store: &Entity<PanelStore>,
) -> SettingRow {
    let label = part
        .label
        .as_ref()
        .and_then(|l| l.pick(lang.code()))
        .unwrap_or_else(|| role_label(lang, &part.role))
        .to_owned();
    let part_id = part.id.clone();
    let st_handle = store.clone();

    SettingRow::new(label).control(
        Switch::new(("part-vis", ix))
            .small()
            .checked(part.visible)
            .on_change(move |&visible, _, cx| {
                st_handle.update(cx, |s, _| {
                    if let Some(p) = s.state.snapshot.parts.iter_mut().find(|p| p.id == part_id) {
                        p.visible = visible;
                    }
                    s.send_command(RigCommand::SetPartVisible {
                        part_id: part_id.clone(),
                        visible,
                    });
                });
            }),
    )
}

impl Render for PartsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.store.read(cx);
        let lang = st.lang();
        let parts = st.state.snapshot.parts.clone();
        let visible_count = parts.iter().filter(|p| p.visible).count();
        let total = parts.len();
        let summary_text = format!(
            "{visible_count}/{total} {}",
            tr(lang, "parts_visible_summary")
        );
        let store = self.store.clone();
        let has_optional = parts.iter().any(|p| p.optional);

        let mut root = v_flex().w_full().gap_4().child(
            SectionHeader::new(tr(lang, "g_parts"))
                .right(StatusPill::new(PillTone::Muted, summary_text)),
        );

        if has_optional {
            let mut optional_rows = Vec::new();
            let mut base_rows = Vec::new();
            for (ix, part) in parts.into_iter().rev().enumerate() {
                let is_optional = part.optional;
                let row = render_part_row(ix, part, lang, &store);
                if is_optional {
                    optional_rows.push(row);
                } else {
                    base_rows.push(row);
                }
            }
            root = root
                .child(
                    SettingsCard::new()
                        .title(tr(lang, "parts_optional_group"))
                        .child(v_flex().w_full().gap_1p5().children(optional_rows)),
                )
                .when(!base_rows.is_empty(), |this| {
                    this.child(
                        SettingsCard::new()
                            .title(tr(lang, "parts_base_group"))
                            .child(v_flex().w_full().gap_1p5().children(base_rows)),
                    )
                });
        } else {
            root = root.child(
                SettingsCard::new().child(
                    v_flex().w_full().gap_1p5().children(
                        parts
                            .into_iter()
                            .rev()
                            .enumerate()
                            .map(|(ix, part)| render_part_row(ix, part, lang, &store)),
                    ),
                ),
            );
        }

        root
    }
}
