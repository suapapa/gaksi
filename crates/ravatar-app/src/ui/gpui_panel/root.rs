use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _, TitleBar, WindowExt as _,
    h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Styled, Subscription, Window, div, px,
};
use ravatar_core::{RigCommand, WindowPatch};

use crate::i18n::{Lang, tr};
use crate::ui::gpui_panel::actions::{
    ClosePanel, FocusControls, FocusSettings, PANEL_KEY_CONTEXT, PlayHop, ResetAll, ResetView,
    ToggleClickThrough, ToggleLayers, ToggleWire,
};
use crate::ui::gpui_panel::controls::{ParametersView, PartsView, PoseAndMoodView};
use crate::ui::gpui_panel::header::LiveHeaderBar;
use crate::ui::gpui_panel::settings::{
    ApiSettingsView, AppInfoView, CharacterSettingsView, GeneralSettingsView, OverlaySettingsView,
};
use crate::ui::gpui_panel::store::{
    PanelStore, StoreEvent, ThemePreference, apply_theme_preference,
};
use crate::ui::ipc::{PanelSection, PanelTab};

const CONTROLS_SECTIONS: [(PanelSection, &str, IconName); 3] = [
    (
        PanelSection::PoseAndMood,
        "nav_pose_mood",
        IconName::Palette,
    ),
    (
        PanelSection::Parameters,
        "nav_parameters",
        IconName::Settings2,
    ),
    (
        PanelSection::Parts,
        "nav_parts",
        IconName::GalleryVerticalEnd,
    ),
];

const SETTINGS_SECTIONS: [(PanelSection, &str, IconName); 5] = [
    (PanelSection::Overlay, "nav_overlay", IconName::Frame),
    (
        PanelSection::Character,
        "nav_character",
        IconName::CircleUser,
    ),
    (PanelSection::ApiServers, "nav_api_servers", IconName::Globe),
    (PanelSection::General, "nav_general", IconName::Settings),
    (PanelSection::AppInfo, "nav_app_info", IconName::Info),
];

/// Top-level master-detail GPUI window root hosting the Control & Settings views.
pub struct RavatarPanelRoot {
    store: Entity<PanelStore>,
    active_section: PanelSection,
    focus_handle: FocusHandle,
    last_lang: Lang,
    header: Entity<LiveHeaderBar>,
    pose_view: Entity<PoseAndMoodView>,
    params_view: Entity<ParametersView>,
    parts_view: Entity<PartsView>,
    general_view: Entity<GeneralSettingsView>,
    overlay_view: Entity<OverlaySettingsView>,
    character_view: Entity<CharacterSettingsView>,
    api_view: Entity<ApiSettingsView>,
    info_view: Entity<AppInfoView>,
    _subs: Vec<Subscription>,
}

impl RavatarPanelRoot {
    /// Constructs the GPUI panel root view and mounts child section views.
    pub fn new(
        store: Entity<PanelStore>,
        initial_tab: PanelTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let active_section = PanelSection::default_for_tab(initial_tab);
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let last_lang = store.read(cx).lang();
        window.set_window_title(tr(last_lang, "app_title"));

        let header = cx.new(|cx| LiveHeaderBar::new(store.clone(), cx));
        let pose_view = cx.new(|cx| PoseAndMoodView::new(store.clone(), cx));
        let params_view = cx.new(|cx| ParametersView::new(store.clone(), window, cx));
        let parts_view = cx.new(|cx| PartsView::new(store.clone(), cx));
        let general_view = cx.new(|cx| GeneralSettingsView::new(store.clone(), cx));
        let overlay_view = cx.new(|cx| OverlaySettingsView::new(store.clone(), cx));
        let character_view = cx.new(|cx| CharacterSettingsView::new(store.clone(), window, cx));
        let api_view = cx.new(|cx| ApiSettingsView::new(store.clone(), window, cx));
        let info_view = cx.new(|cx| AppInfoView::new(store.clone(), cx));

        let store_sub = cx.subscribe_in(
            &store,
            window,
            |this, store, event: &StoreEvent, window, cx| match event {
                StoreEvent::StateChanged => {
                    let next_lang = store.read(cx).lang();
                    if next_lang != this.last_lang {
                        this.last_lang = next_lang;
                        window.set_window_title(tr(next_lang, "app_title"));
                    }
                    cx.notify();
                }
                StoreEvent::FocusRequested(tab) => {
                    if let Some(tab) = tab
                        && this.active_section.group() != *tab
                    {
                        this.active_section = PanelSection::default_for_tab(*tab);
                    }
                    window.activate_window();
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }
                StoreEvent::LiveTick => {}
            },
        );

        let appearance_sub = cx.observe_window_appearance(window, |this, window, cx| {
            if this.store.read(cx).theme_pref == ThemePreference::System {
                apply_theme_preference(ThemePreference::System, Some(window), cx);
                cx.notify();
            }
        });

        Self {
            store,
            active_section,
            focus_handle,
            last_lang,
            header,
            pose_view,
            params_view,
            parts_view,
            general_view,
            overlay_view,
            character_view,
            api_view,
            info_view,
            _subs: vec![store_sub, appearance_sub],
        }
    }

    fn sidebar_group(
        &self,
        title: &'static str,
        entries: &[(PanelSection, &str, IconName)],
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> SidebarGroup<SidebarMenu> {
        let active = self.active_section;
        SidebarGroup::new(title).child(SidebarMenu::new().children(entries.iter().map(
            |(section, label_key, icon)| {
                let target = *section;
                let id_str = format!("nav-{}", target_id(target));
                SidebarMenuItem::new(tr(lang, label_key))
                    .id(id_str)
                    .icon(Icon::new(icon.clone()))
                    .active(active == target)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active_section = target;
                        cx.notify();
                    }))
            },
        )))
    }

    fn on_close_panel(&mut self, _: &ClosePanel, window: &mut Window, cx: &mut Context<Self>) {
        self.store.read(cx).notify_closed();
        window.remove_window();
    }

    fn on_focus_controls(
        &mut self,
        _: &FocusControls,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_section.group() != PanelTab::Controls {
            self.active_section = PanelSection::default_for_tab(PanelTab::Controls);
            cx.notify();
        }
    }

    fn on_focus_settings(
        &mut self,
        _: &FocusSettings,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_section.group() != PanelTab::Settings {
            self.active_section = PanelSection::default_for_tab(PanelTab::Settings);
            cx.notify();
        }
    }

    fn on_toggle_click_through(
        &mut self,
        _: &ToggleClickThrough,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = !self.store.read(cx).state.snapshot.window.click_through;
        self.store
            .read(cx)
            .send_command(RigCommand::PatchWindow(WindowPatch {
                click_through: Some(next),
                ..Default::default()
            }));
    }

    fn on_toggle_wire(&mut self, _: &ToggleWire, window: &mut Window, cx: &mut Context<Self>) {
        let (ignore_kb, next) = {
            let st = self.store.read(cx);
            (
                st.state.snapshot.window.ignore_keyboard,
                !st.state.snapshot.wire,
            )
        };
        if window.has_focused_input(cx) || ignore_kb {
            return;
        }
        self.store.read(cx).send_command(RigCommand::PatchToggles {
            mode: None,
            blink: None,
            breath: None,
            physics: None,
            idle: None,
            wire: Some(next),
            layers: None,
            bg: None,
            global_cursor: None,
        });
    }

    fn on_toggle_layers(&mut self, _: &ToggleLayers, window: &mut Window, cx: &mut Context<Self>) {
        let (ignore_kb, next) = {
            let st = self.store.read(cx);
            (
                st.state.snapshot.window.ignore_keyboard,
                !st.state.snapshot.layers,
            )
        };
        if window.has_focused_input(cx) || ignore_kb {
            return;
        }
        self.store.read(cx).send_command(RigCommand::PatchToggles {
            mode: None,
            blink: None,
            breath: None,
            physics: None,
            idle: None,
            wire: None,
            layers: Some(next),
            bg: None,
            global_cursor: None,
        });
    }

    fn on_play_hop(&mut self, _: &PlayHop, window: &mut Window, cx: &mut Context<Self>) {
        let ignore_kb = self.store.read(cx).state.snapshot.window.ignore_keyboard;
        if window.has_focused_input(cx) || ignore_kb {
            return;
        }
        self.store.read(cx).send_command(RigCommand::ClickHop);
    }

    fn on_reset_view(&mut self, _: &ResetView, _window: &mut Window, cx: &mut Context<Self>) {
        self.store.read(cx).send_command(RigCommand::Reset {
            view: true,
            params: false,
        });
    }

    fn on_reset_all(&mut self, _: &ResetAll, _window: &mut Window, cx: &mut Context<Self>) {
        self.store.read(cx).send_command(RigCommand::Reset {
            view: true,
            params: true,
        });
    }
}

impl Render for RavatarPanelRoot {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (lang, char_name) = {
            let st = self.store.read(cx);
            (st.lang(), st.char_name().to_owned())
        };

        let store_for_reset = self.store.clone();
        let active_view: AnyElement = match self.active_section {
            PanelSection::PoseAndMood => self.pose_view.clone().into_any_element(),
            PanelSection::Parameters => self.params_view.clone().into_any_element(),
            PanelSection::Parts => self.parts_view.clone().into_any_element(),
            PanelSection::General => self.general_view.clone().into_any_element(),
            PanelSection::Overlay => self.overlay_view.clone().into_any_element(),
            PanelSection::Character => self.character_view.clone().into_any_element(),
            PanelSection::ApiServers => self.api_view.clone().into_any_element(),
            PanelSection::AppInfo => self.info_view.clone().into_any_element(),
        };

        v_flex()
            .size_full()
            .key_context(PANEL_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .bg(theme.background)
            .text_color(theme.foreground)
            .on_action(cx.listener(Self::on_close_panel))
            .on_action(cx.listener(Self::on_focus_controls))
            .on_action(cx.listener(Self::on_focus_settings))
            .on_action(cx.listener(Self::on_toggle_click_through))
            .on_action(cx.listener(Self::on_toggle_wire))
            .on_action(cx.listener(Self::on_toggle_layers))
            .on_action(cx.listener(Self::on_play_hop))
            .on_action(cx.listener(Self::on_reset_view))
            .on_action(cx.listener(Self::on_reset_all))
            .child(
                TitleBar::new().child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .pr_3()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.foreground)
                                        .child(tr(lang, "app_title")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("·"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(char_name),
                                ),
                        ),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        Sidebar::new("ravatar-sidebar")
                            .w(px(210.))
                            .h_full()
                            .collapsible(SidebarCollapsible::None)
                            .child(self.sidebar_group(
                                tr(lang, "tab_controls"),
                                &CONTROLS_SECTIONS,
                                lang,
                                cx,
                            ))
                            .child(self.sidebar_group(
                                tr(lang, "tab_settings"),
                                &SETTINGS_SECTIONS,
                                lang,
                                cx,
                            ))
                            .footer(
                                div().w_full().child(
                                    Button::new("sidebar-reset-all")
                                        .small()
                                        .outline()
                                        .w_full()
                                        .icon(Icon::new(IconName::RotateCw).xsmall())
                                        .label(tr(lang, "reset_all"))
                                        .on_click(move |_, _, cx| {
                                            store_for_reset.read(cx).send_command(
                                                RigCommand::Reset {
                                                    view: true,
                                                    params: true,
                                                },
                                            );
                                        }),
                                ),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .min_h_0()
                            .child(self.header.clone())
                            .child(
                                div()
                                    .id("panel-content-scroll")
                                    .flex_1()
                                    .w_full()
                                    .min_h_0()
                                    .overflow_y_scrollbar()
                                    .child(div().w_full().p_5().child(active_view)),
                            ),
                    ),
            )
    }
}

const fn target_id(section: PanelSection) -> &'static str {
    match section {
        PanelSection::PoseAndMood => "pose-mood",
        PanelSection::Parameters => "parameters",
        PanelSection::Parts => "parts",
        PanelSection::General => "general",
        PanelSection::Overlay => "overlay",
        PanelSection::Character => "character",
        PanelSection::ApiServers => "api-servers",
        PanelSection::AppInfo => "app-info",
    }
}
