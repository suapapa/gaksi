use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    Context, Entity, IntoElement, ParentElement as _, Render, Styled, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::i18n::{expr_label, tr};
use crate::ui::gpui_panel::components::{PillTone, StatusPill};
use crate::ui::gpui_panel::store::{PanelStore, StoreEvent};

/// Persistent live character summary header rendered above the active pane.
pub struct LiveHeaderBar {
    store: Entity<PanelStore>,
    _sub: Subscription,
}

impl LiveHeaderBar {
    pub fn new(store: Entity<PanelStore>, cx: &mut Context<Self>) -> Self {
        let _sub = cx.subscribe(&store, |_, _, event: &StoreEvent, cx| {
            if matches!(event, StoreEvent::StateChanged | StoreEvent::LiveTick) {
                cx.notify();
            }
        });
        Self { store, _sub }
    }
}

impl Render for LiveHeaderBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let store = self.store.read(cx);
        let lang = store.lang();
        let char_name = store.char_name().to_owned();
        let char_intro = store.char_intro().to_owned();
        let expr_text = format!(
            "{}: {}",
            tr(lang, "sec_expr"),
            expr_label(lang, store.state.snapshot.expr)
        );
        let motion_text = format!(
            "{}: {}",
            tr(lang, "sec_motion"),
            store.active_motion_label()
        );
        let motion_active =
            store.state.snapshot.talking || store.state.snapshot.active_motion.is_some();
        let fps_text = format!("{:>3.0} FPS", store.state.snapshot.fps);

        let header_bg = if theme.is_dark() {
            theme.background
        } else {
            theme.group_box.opacity(0.45)
        };

        h_flex()
            .w_full()
            .flex_shrink_0()
            .justify_between()
            .items_center()
            .gap_3()
            .px_5()
            .py_3()
            .bg(header_bg)
            .border_b_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(char_name),
                    )
                    .when(!char_intro.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(char_intro),
                        )
                    }),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_1p5()
                    .items_center()
                    .child(StatusPill::new(PillTone::Accent, expr_text))
                    .child(StatusPill::new(
                        if motion_active {
                            PillTone::Success
                        } else {
                            PillTone::Muted
                        },
                        motion_text,
                    ))
                    .child(
                        div()
                            .px_2()
                            .py(px(3.))
                            .rounded(theme.radius)
                            .bg(theme.secondary.opacity(0.65))
                            .border_1()
                            .border_color(theme.border)
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.muted_foreground)
                            .child(fps_text),
                    ),
            )
    }
}
