use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex,
    v_flex,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Hsla, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::FluentBuilder as _, px,
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BannerTone {
    Info,
    Success,
    Warning,
    Danger,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PillTone {
    Success,
    Muted,
    Accent,
}

/// Top header for an individual detail pane.
#[derive(IntoElement)]
pub struct SectionHeader {
    title: SharedString,
    subtitle: Option<SharedString>,
    right: Option<AnyElement>,
}

impl SectionHeader {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            right: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn right(mut self, el: impl IntoElement) -> Self {
        self.right = Some(el.into_any_element());
        self
    }
}

impl RenderOnce for SectionHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        h_flex()
            .w_full()
            .justify_between()
            .items_start()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child(self.title),
                    )
                    .when_some(self.subtitle, |this, sub| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(sub),
                        )
                    }),
            )
            .when_some(self.right, |this, right| this.child(right))
    }
}

/// Elevated rounded card grouping related controls or settings rows.
#[derive(IntoElement)]
pub struct SettingsCard {
    title: Option<SharedString>,
    right: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl SettingsCard {
    pub fn new() -> Self {
        Self {
            title: None,
            right: None,
            children: Vec::new(),
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn header_right(mut self, el: impl IntoElement) -> Self {
        self.right = Some(el.into_any_element());
        self
    }
}

impl Default for SettingsCard {
    fn default() -> Self {
        Self::new()
    }
}

impl ParentElement for SettingsCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SettingsCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let card_bg = if theme.is_dark() {
            theme.muted.opacity(0.32)
        } else {
            theme.group_box.opacity(0.65)
        };

        v_flex()
            .w_full()
            .rounded(theme.radius_lg)
            .bg(card_bg)
            .border_1()
            .border_color(theme.border)
            .p_3p5()
            .gap_3()
            .when(self.title.is_some() || self.right.is_some(), |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .when_some(self.title, |row, title| {
                            row.child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.muted_foreground)
                                    .child(title),
                            )
                        })
                        .when_some(self.right, |row, right| row.child(right)),
                )
            })
            .children(self.children)
    }
}

/// Horizontal macOS Settings style row with left label/caption and right control.
#[derive(IntoElement)]
pub struct SettingRow {
    label: SharedString,
    caption: Option<SharedString>,
    disabled: bool,
    control: Option<AnyElement>,
}

impl SettingRow {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            caption: None,
            disabled: false,
            control: None,
        }
    }

    pub fn caption(mut self, caption: impl Into<SharedString>) -> Self {
        self.caption = Some(caption.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn control(mut self, el: impl IntoElement) -> Self {
        self.control = Some(el.into_any_element());
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let fg = if self.disabled {
            theme.muted_foreground
        } else {
            theme.foreground
        };

        h_flex()
            .w_full()
            .min_h(px(28.))
            .justify_between()
            .items_center()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(div().text_sm().text_color(fg).child(self.label))
                    .when_some(self.caption, |this, cap| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(cap),
                        )
                    }),
            )
            .when_some(self.control, |this, control| {
                this.child(div().flex_shrink_0().child(control))
            })
    }
}

/// Small live status dot + label (+ optional monospace value).
#[derive(IntoElement)]
pub struct StatusPill {
    tone: PillTone,
    label: SharedString,
    detail: Option<SharedString>,
}

impl StatusPill {
    pub fn new(tone: PillTone, label: impl Into<SharedString>) -> Self {
        Self {
            tone,
            label: label.into(),
            detail: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl RenderOnce for StatusPill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (dot_color, text_color): (Hsla, Hsla) = match self.tone {
            PillTone::Success => (theme.success, theme.foreground),
            PillTone::Accent => (theme.primary, theme.foreground),
            PillTone::Muted => (theme.muted_foreground, theme.muted_foreground),
        };

        h_flex()
            .gap_1p5()
            .items_center()
            .px_2()
            .py_0p5()
            .rounded(theme.radius)
            .bg(theme.secondary.opacity(0.65))
            .border_1()
            .border_color(theme.border)
            .child(div().size(px(7.)).rounded_full().bg(dot_color))
            .child(div().text_xs().text_color(text_color).child(self.label))
            .when_some(self.detail, |this, detail| {
                this.child(
                    div()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(theme.muted_foreground)
                        .child(detail),
                )
            })
    }
}

/// Inline contextual alert banner for errors, warnings, and save confirmations.
#[derive(IntoElement)]
pub struct NoticeBanner {
    tone: BannerTone,
    message: SharedString,
}

impl NoticeBanner {
    pub fn new(tone: BannerTone, message: impl Into<SharedString>) -> Self {
        Self {
            tone,
            message: message.into(),
        }
    }
}

impl RenderOnce for NoticeBanner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, icon) = match self.tone {
            BannerTone::Info => (theme.info, IconName::Info),
            BannerTone::Success => (theme.success, IconName::CircleCheck),
            BannerTone::Warning => (theme.warning, IconName::TriangleAlert),
            BannerTone::Danger => (theme.danger, IconName::CircleX),
        };

        h_flex()
            .w_full()
            .items_start()
            .gap_2()
            .px_3()
            .py_2()
            .rounded(theme.radius)
            .bg(accent.opacity(0.12))
            .border_1()
            .border_color(accent.opacity(0.45))
            .child(
                div()
                    .pt(px(2.))
                    .flex_shrink_0()
                    .child(Icon::new(icon).small().text_color(accent)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.foreground)
                    .child(self.message),
            )
    }
}

/// Selectable chip button built atop `gpui-component` [`Button`].
pub fn choice_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let mut btn = Button::new(id).small().label(label).disabled(disabled);
    btn = if active { btn.primary() } else { btn.outline() };
    btn.on_click(on_click)
}

/// Thin horizontal hairline divider using theme border color.
pub fn hairline_divider(cx: &App) -> impl IntoElement {
    div().w_full().h(px(1.)).bg(cx.theme().border)
}
