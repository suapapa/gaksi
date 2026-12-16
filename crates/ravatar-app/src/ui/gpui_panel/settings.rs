use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, IndexPath, Sizable as _, StyledExt as _,
    h_flex, v_flex,
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, IntoElement, ParentElement as _, Render,
    SharedString, Styled, Subscription, Window, div, prelude::FluentBuilder as _,
};
use ravatar_core::{
    ApiConfig, CharacterEntry, RigCommand, WindowDragMode, WindowPatch, WindowState,
    is_zip_character_path,
};
use ravatar_rig::BackgroundMode;

use crate::i18n::{Lang, bg_label, character_display_name, tr};
use crate::ui::gpui_panel::components::{
    BannerTone, NoticeBanner, PillTone, SectionHeader, SettingRow, SettingsCard, StatusPill,
    choice_chip,
};
use crate::ui::gpui_panel::store::{PanelStore, StoreEvent, ThemePreference};
use crate::ui::ipc::ServerNotice;

/// General & Startup settings pane (Language, startup control panel, panel theme).
pub struct GeneralSettingsView {
    store: Entity<PanelStore>,
    _sub: Subscription,
}

impl GeneralSettingsView {
    pub fn new(store: Entity<PanelStore>, cx: &mut Context<Self>) -> Self {
        let _sub = cx.subscribe(&store, |_, _, event: &StoreEvent, cx| {
            if matches!(event, StoreEvent::StateChanged) {
                cx.notify();
            }
        });
        Self { store, _sub }
    }
}

impl Render for GeneralSettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.store.read(cx);
        let lang = st.lang();
        let open_on_startup = st.state.snapshot.window.open_control_panel_on_startup;
        let theme_pref = st.theme_pref;
        let store = self.store.clone();

        v_flex()
            .w_full()
            .gap_4()
            .child(SectionHeader::new(tr(lang, "sec_startup")))
            .child(
                SettingsCard::new()
                    .child(
                        SettingRow::new(tr(lang, "set_language")).control(
                            h_flex()
                                .gap_1p5()
                                .children(Lang::ALL.into_iter().enumerate().map(
                                    |(ix, candidate)| {
                                        let s = store.clone();
                                        choice_chip(
                                            ("lang", ix),
                                            candidate.button_label(),
                                            candidate == lang,
                                            false,
                                            move |_, _, cx| {
                                                s.read(cx).send_command(RigCommand::SetLanguage(
                                                    candidate.code().to_owned(),
                                                ));
                                            },
                                        )
                                    },
                                )),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "set_open_panel_startup")).control(
                            Switch::new("open-panel-startup")
                                .small()
                                .checked(open_on_startup)
                                .on_change({
                                    let s = store.clone();
                                    move |&on, _, cx| {
                                        s.read(cx).send_command(RigCommand::PatchWindow(
                                            WindowPatch {
                                                open_control_panel_on_startup: Some(on),
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "set_theme")).control(
                            h_flex().gap_1p5().children(
                                ThemePreference::ALL
                                    .into_iter()
                                    .enumerate()
                                    .map(|(ix, pref)| {
                                        let s = store.clone();
                                        choice_chip(
                                            ("theme-pref", ix),
                                            tr(lang, pref.label_key()),
                                            theme_pref == pref,
                                            false,
                                            move |_, window, cx| {
                                                s.update(cx, |store, cx| {
                                                    store.set_theme_pref(pref, window, cx);
                                                });
                                            },
                                        )
                                    }),
                            ),
                        ),
                    ),
            )
    }
}

#[derive(Clone, PartialEq)]
struct OverlaySnapshotKey {
    bg: BackgroundMode,
    window: WindowState,
}

impl OverlaySnapshotKey {
    fn from_store(store: &PanelStore) -> Self {
        Self {
            bg: store.state.snapshot.bg,
            window: store.state.snapshot.window.clone(),
        }
    }
}

/// Overlay display, sizing, background, and input interaction settings pane.
pub struct OverlaySettingsView {
    store: Entity<PanelStore>,
    last_key: OverlaySnapshotKey,
    _sub: Subscription,
}

impl OverlaySettingsView {
    pub fn new(store: Entity<PanelStore>, cx: &mut Context<Self>) -> Self {
        let last_key = OverlaySnapshotKey::from_store(store.read(cx));
        let _sub = cx.subscribe(&store, |this, store, event: &StoreEvent, cx| match event {
            StoreEvent::StateChanged => {
                this.last_key = OverlaySnapshotKey::from_store(store.read(cx));
                cx.notify();
            }
            StoreEvent::LiveTick => {
                let next = OverlaySnapshotKey::from_store(store.read(cx));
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

impl Render for OverlaySettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.store.read(cx);
        let lang = st.lang();
        let bg_current = st.state.snapshot.bg;
        let win = st.state.snapshot.window.clone();
        let store = self.store.clone();

        v_flex()
            .w_full()
            .gap_4()
            .child(SectionHeader::new(tr(lang, "sec_overlay")))
            .child(
                SettingsCard::new()
                    .title(tr(lang, "ov_group_display"))
                    .child(
                        SettingRow::new(tr(lang, "ov_show_avatar")).control(
                            Switch::new("ov-visible")
                                .small()
                                .checked(win.visible)
                                .on_change({
                                    let s = store.clone();
                                    move |&v, _, cx| {
                                        s.read(cx).send_command(RigCommand::PatchWindow(
                                            WindowPatch {
                                                visible: Some(v),
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "ov_always_on_top")).control(
                            Switch::new("ov-top")
                                .small()
                                .checked(win.always_on_top)
                                .on_change({
                                    let s = store.clone();
                                    move |&v, _, cx| {
                                        s.read(cx).send_command(RigCommand::PatchWindow(
                                            WindowPatch {
                                                always_on_top: Some(v),
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "ov_transparent")).control(
                            Switch::new("ov-transparent")
                                .small()
                                .checked(win.transparent_overlay)
                                .on_change({
                                    let s = store.clone();
                                    move |&v, _, cx| {
                                        s.read(cx).send_command(RigCommand::PatchWindow(
                                            WindowPatch {
                                                transparent_overlay: Some(v),
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(SettingRow::new(tr(lang, "tb_bg")).control(
                        h_flex().flex_wrap().gap_1p5().children(
                            BackgroundMode::ALL.into_iter().enumerate().map(|(ix, bg)| {
                                let s = store.clone();
                                choice_chip(
                                    ("ov-bg", ix),
                                    bg_label(lang, bg),
                                    bg_current == bg,
                                    false,
                                    move |_, _, cx| {
                                        s.read(cx).send_command(RigCommand::PatchToggles {
                                            mode: None,
                                            blink: None,
                                            breath: None,
                                            physics: None,
                                            idle: None,
                                            wire: None,
                                            layers: None,
                                            bg: Some(bg),
                                            global_cursor: None,
                                        });
                                    },
                                )
                            }),
                        ),
                    ))
                    .child(
                        SettingRow::new(tr(lang, "ov_size")).control(
                            h_flex().flex_wrap().gap_1p5().children(
                                [
                                    ("ov_compact", 400u32, 530u32),
                                    ("ov_default", 520u32, 680u32),
                                    ("ov_large", 720u32, 960u32),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(ix, (label_key, w, h))| {
                                    let active = win.width == w && win.height == h;
                                    let s = store.clone();
                                    choice_chip(
                                        ("ov-size", ix),
                                        tr(lang, label_key),
                                        active,
                                        false,
                                        move |_, _, cx| {
                                            s.read(cx).send_command(RigCommand::PatchWindow(
                                                WindowPatch {
                                                    width: Some(w),
                                                    height: Some(h),
                                                    ..Default::default()
                                                },
                                            ));
                                        },
                                    )
                                }),
                            ),
                        ),
                    ),
            )
            .child(
                SettingsCard::new()
                    .title(tr(lang, "ov_group_input"))
                    .child(
                        SettingRow::new(tr(lang, "ov_click_through")).control(
                            Switch::new("ov-click-through")
                                .small()
                                .checked(win.click_through)
                                .on_change({
                                    let s = store.clone();
                                    move |&v, _, cx| {
                                        s.read(cx).send_command(RigCommand::PatchWindow(
                                            WindowPatch {
                                                click_through: Some(v),
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "ov_ignore_mouse_follow")).control(
                            Switch::new("ov-ignore-mouse")
                                .small()
                                .checked(win.ignore_mouse_follow)
                                .on_change({
                                    let s = store.clone();
                                    move |&v, _, cx| {
                                        s.read(cx).send_command(RigCommand::PatchWindow(
                                            WindowPatch {
                                                ignore_mouse_follow: Some(v),
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "ov_global_cursor"))
                            .disabled(win.ignore_mouse_follow)
                            .control(
                                Switch::new("ov-global-cursor")
                                    .small()
                                    .disabled(win.ignore_mouse_follow)
                                    .checked(win.global_cursor)
                                    .on_change({
                                        let s = store.clone();
                                        move |&v, _, cx| {
                                            s.read(cx).send_command(RigCommand::PatchWindow(
                                                WindowPatch {
                                                    global_cursor: Some(v),
                                                    ..Default::default()
                                                },
                                            ));
                                        }
                                    }),
                            ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "ov_ignore_keyboard")).control(
                            Switch::new("ov-ignore-kb")
                                .small()
                                .checked(win.ignore_keyboard)
                                .on_change({
                                    let s = store.clone();
                                    move |&v, _, cx| {
                                        s.read(cx).send_command(RigCommand::PatchWindow(
                                            WindowPatch {
                                                ignore_keyboard: Some(v),
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "set_drag_mode")).control(
                            h_flex().gap_1p5().children(
                                [
                                    (WindowDragMode::Window, "drag_window"),
                                    (WindowDragMode::Pan, "drag_pan"),
                                ]
                                .into_iter()
                                .enumerate()
                                .map(|(ix, (mode, label_key))| {
                                    let s = store.clone();
                                    choice_chip(
                                        ("ov-drag", ix),
                                        tr(lang, label_key),
                                        win.window_drag_mode == mode,
                                        false,
                                        move |_, _, cx| {
                                            s.read(cx).send_command(RigCommand::PatchWindow(
                                                WindowPatch {
                                                    window_drag_mode: Some(mode),
                                                    ..Default::default()
                                                },
                                            ));
                                        },
                                    )
                                }),
                            ),
                        ),
                    ),
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CharacterOption {
    dir: String,
    label: SharedString,
}

impl SelectItem for CharacterOption {
    type Value = String;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.dir
    }
}

const INSTALL_CHARACTER_SKILL: &str = "npx skills add suapapa/ravatar --skill ravatar-character";

/// Character selector, custom path loader, and user characters folder pane.
pub struct CharacterSettingsView {
    store: Entity<PanelStore>,
    select_state: Entity<SelectState<SearchableVec<CharacterOption>>>,
    path_input: Entity<InputState>,
    last_synced_char_dir: String,
    command_copied: bool,
    last_characters: Vec<CharacterEntry>,
    last_model_slug: String,
    last_lang: Lang,
    syncing_from_host: bool,
    _subs: Vec<Subscription>,
}

impl CharacterSettingsView {
    fn copy_install_command(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(
            INSTALL_CHARACTER_SKILL.to_owned(),
        ));
        self.store.read(cx).copy_text(INSTALL_CHARACTER_SKILL);
        self.command_copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            _ = this.update(cx, |view, cx| {
                view.command_copied = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn new(store: Entity<PanelStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (lang, initial_dir, initial_slug, initial_chars) = {
            let st = store.read(cx);
            (
                st.lang(),
                st.state.model_dir.to_string_lossy().into_owned(),
                st.state.model_slug.clone(),
                st.state.characters.clone(),
            )
        };

        let (options, selected_ix) =
            build_character_options(&initial_chars, &initial_slug, Path::new(&initial_dir), lang);

        let select_state =
            cx.new(|cx| SelectState::new(SearchableVec::new(options), selected_ix, window, cx));

        let hint = tr(lang, "set_character_path_hint");
        let dir_for_input = initial_dir.clone();
        let path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .default_value(dir_for_input)
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe(
            &select_state,
            |this, _, event: &SelectEvent<SearchableVec<CharacterOption>>, cx| {
                if this.syncing_from_host {
                    return;
                }
                if let SelectEvent::Confirm(Some(dir)) = event {
                    let current_dir = this.store.read(cx).state.model_dir.to_string_lossy();
                    if *dir != *current_dir {
                        this.store
                            .read(cx)
                            .send_command(RigCommand::SwitchCharacter {
                                character: dir.clone(),
                            });
                    }
                }
            },
        ));

        subs.push(
            cx.subscribe(&path_input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let text = input.read(cx).value();
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        this.store.read(cx).load_character_path(trimmed.to_owned());
                    }
                }
            }),
        );

        subs.push(cx.subscribe_in(
            &store,
            window,
            |this, store, event: &StoreEvent, window, cx| {
                if matches!(event, StoreEvent::StateChanged) {
                    this.sync_from_store(store, window, cx);
                    cx.notify();
                }
            },
        ));

        Self {
            store,
            select_state,
            path_input,
            last_synced_char_dir: initial_dir,
            command_copied: false,
            last_characters: initial_chars,
            last_model_slug: initial_slug,
            last_lang: lang,
            syncing_from_host: false,
            _subs: subs,
        }
    }

    fn sync_from_store(
        &mut self,
        store: &Entity<PanelStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (lang, model_dir, model_slug, characters) = {
            let st = store.read(cx);
            (
                st.lang(),
                st.state.model_dir.clone(),
                st.state.model_slug.clone(),
                st.state.characters.clone(),
            )
        };
        let dir_str = model_dir.to_string_lossy().into_owned();

        if lang != self.last_lang {
            self.path_input.update(cx, |input, cx| {
                input.set_placeholder(tr(lang, "set_character_path_hint"), window, cx);
            });
        }

        let dir_changed = dir_str != self.last_synced_char_dir;
        if dir_changed {
            self.last_synced_char_dir = dir_str.clone();
            let next_val = dir_str;
            self.path_input.update(cx, |input, cx| {
                input.set_value(next_val, window, cx);
            });
        }

        if characters != self.last_characters
            || model_slug != self.last_model_slug
            || lang != self.last_lang
            || dir_changed
        {
            let (options, selected_ix) =
                build_character_options(&characters, &model_slug, &model_dir, lang);
            self.syncing_from_host = true;
            self.select_state.update(cx, |sel, cx| {
                sel.set_items(SearchableVec::new(options), window, cx);
                sel.set_selected_index(selected_ix, window, cx);
            });
            self.syncing_from_host = false;
            self.last_characters = characters;
            self.last_model_slug = model_slug;
            self.last_lang = lang;
        }
    }
}

impl Render for CharacterSettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.store.read(cx);
        let lang = st.lang();
        let view = cx.entity();
        let has_chars = !st.state.characters.is_empty();
        let char_error = st.state.character_error.clone();
        let user_dir = st
            .state
            .user_characters_dir
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        let theme = cx.theme();
        let store = self.store.clone();
        let path_input = self.path_input.clone();

        v_flex()
            .w_full()
            .gap_4()
            .child(SectionHeader::new(tr(lang, "sec_character")))
            .child(
                SettingsCard::new()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                div().flex_1().min_w_0().child(
                                    Select::new(&self.select_state)
                                        .disabled(!has_chars)
                                        .placeholder(if has_chars {
                                            st.char_name().to_owned()
                                        } else {
                                            tr(lang, "no_characters_found").to_owned()
                                        }),
                                ),
                            )
                            .child(
                                Button::new("refresh-characters")
                                    .outline()
                                    .icon(Icon::new(IconName::RefreshCw).small())
                                    .tooltip(tr(lang, "refresh_characters"))
                                    .on_click({
                                        let s = store.clone();
                                        move |_, _, cx| {
                                            s.read(cx).refresh_characters();
                                        }
                                    }),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr(lang, "set_character_path")),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Input::new(&self.path_input)),
                                    )
                                    .child(
                                        Button::new("load-character")
                                            .outline()
                                            .label(tr(lang, "btn_load_character"))
                                            .on_click({
                                                let s = store.clone();
                                                move |_, _, cx| {
                                                    let raw = path_input.read(cx).value();
                                                    let trimmed = raw.trim();
                                                    if !trimmed.is_empty() {
                                                        s.read(cx).load_character_path(
                                                            trimmed.to_owned(),
                                                        );
                                                    }
                                                }
                                            }),
                                    ),
                            ),
                    )
                    .when_some(char_error, |card, err| {
                        card.child(NoticeBanner::new(BannerTone::Danger, err))
                    }),
            )
            .when_some(user_dir, |col, dir_str| {
                let s = store.clone();
                col.child(
                    SettingsCard::new()
                        .child(
                            SettingRow::new(tr(lang, "set_user_chars_dir"))
                                .caption(dir_str)
                                .control(
                                    Button::new("open-user-chars-dir")
                                        .small()
                                        .outline()
                                        .icon(Icon::new(IconName::FolderOpen).xsmall())
                                        .label(tr(lang, "btn_open_folder"))
                                        .on_click(move |_, _, cx| {
                                            s.read(cx).open_characters_dir();
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr(lang, "set_user_chars_dir_hint")),
                        ),
                )
            })
            .child(
                SettingsCard::new()
                    .child(
                        SettingRow::new("ravatar-character")
                            .caption(tr(lang, "character_skill_desc"))
                            .control(
                                Button::new("copy-character-skill")
                                    .small()
                                    .outline()
                                    .disabled(self.command_copied)
                                    .icon(
                                        Icon::new(if self.command_copied {
                                            IconName::Check
                                        } else {
                                            IconName::Copy
                                        })
                                        .xsmall(),
                                    )
                                    .label(tr(
                                        lang,
                                        if self.command_copied {
                                            "copied"
                                        } else {
                                            "copy_install_command"
                                        },
                                    ))
                                    .on_click(move |_, _, cx| {
                                        view.update(cx, |this, cx| this.copy_install_command(cx));
                                    }),
                            ),
                    )
                    .child(div().text_xs().child(INSTALL_CHARACTER_SKILL)),
            )
    }
}

fn build_character_options(
    characters: &[CharacterEntry],
    active_slug: &str,
    active_dir: &Path,
    lang: Lang,
) -> (Vec<CharacterOption>, Option<IndexPath>) {
    let base_labels: Vec<String> = characters
        .iter()
        .map(|entry| character_display_name(&entry.slug, entry.name.as_ref(), lang).to_owned())
        .collect();
    let mut label_counts: HashMap<&str, usize> = HashMap::with_capacity(base_labels.len());
    for label in &base_labels {
        *label_counts.entry(label.as_str()).or_insert(0) += 1;
    }

    let active_canon = std::fs::canonicalize(active_dir).ok();
    let mut selected_ix = None;
    let options = characters
        .iter()
        .zip(&base_labels)
        .enumerate()
        .map(|(ix, (entry, base_label))| {
            let has_duplicate = label_counts.get(base_label.as_str()).copied().unwrap_or(0) > 1;
            let label = if has_duplicate && is_zip_character_path(&entry.dir) {
                format!("{base_label} (.zip)")
            } else {
                base_label.clone()
            };
            let is_selected = entry.slug == active_slug
                && (entry.dir == active_dir
                    || active_canon.as_ref().is_some_and(|c| {
                        std::fs::canonicalize(&entry.dir).ok().as_ref() == Some(c)
                    }));
            if is_selected {
                selected_ix = Some(IndexPath::default().row(ix));
            }
            CharacterOption {
                dir: entry.dir.to_string_lossy().into_owned(),
                label: label.into(),
            }
        })
        .collect();
    (options, selected_ix)
}

/// REST API, gRPC API, shared Bearer token, and save/reset pane.
pub struct ApiSettingsView {
    store: Entity<PanelStore>,
    rest_enabled: bool,
    rest_cors: bool,
    grpc_enabled: bool,
    rest_bind_input: Entity<InputState>,
    grpc_bind_input: Entity<InputState>,
    token_input: Entity<InputState>,
    copied_endpoint: Option<String>,
    copy_seq: u64,
    last_lang: Lang,
    _subs: Vec<Subscription>,
}

impl ApiSettingsView {
    pub fn new(store: Entity<PanelStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (lang, active_api) = {
            let st = store.read(cx);
            (st.lang(), st.state.active_api.clone())
        };

        let rest_bind_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("127.0.0.1:7780")
                .default_value(active_api.bind_addr.clone())
        });
        let grpc_bind_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("127.0.0.1:7781")
                .default_value(active_api.grpc_bind_addr.clone())
        });
        let token_hint = tr(lang, "set_api_token_hint");
        let initial_token = active_api.api_token.clone().unwrap_or_default();
        let token_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(token_hint)
                .default_value(initial_token)
                .masked(true)
        });

        let mut subs = Vec::new();
        for input in [&rest_bind_input, &grpc_bind_input, &token_input] {
            subs.push(cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }

        subs.push(cx.subscribe_in(
            &store,
            window,
            |this, store, event: &StoreEvent, window, cx| {
                if matches!(event, StoreEvent::StateChanged) {
                    let next_lang = store.read(cx).lang();
                    if next_lang != this.last_lang {
                        this.last_lang = next_lang;
                        this.token_input.update(cx, |input, cx| {
                            input.set_placeholder(tr(next_lang, "set_api_token_hint"), window, cx);
                        });
                    }
                    cx.notify();
                }
            },
        ));

        Self {
            store,
            rest_enabled: active_api.enabled,
            rest_cors: active_api.cors_enabled,
            grpc_enabled: active_api.grpc_enabled,
            rest_bind_input,
            grpc_bind_input,
            token_input,
            copied_endpoint: None,
            copy_seq: 0,
            last_lang: lang,
            _subs: subs,
        }
    }

    fn draft_config(&self, cx: &App) -> ApiConfig {
        let rest_bind = self.rest_bind_input.read(cx).value();
        let grpc_bind = self.grpc_bind_input.read(cx).value();
        let token = self.token_input.read(cx).value();
        let trimmed_token = token.trim();
        ApiConfig {
            enabled: self.rest_enabled,
            bind_addr: rest_bind.trim().to_owned(),
            cors_enabled: self.rest_cors,
            api_token: (!trimmed_token.is_empty()).then(|| trimmed_token.to_owned()),
            grpc_enabled: self.grpc_enabled,
            grpc_bind_addr: grpc_bind.trim().to_owned(),
        }
    }

    fn reset_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let def = ApiConfig::default();
        self.rest_enabled = def.enabled;
        self.rest_cors = def.cors_enabled;
        self.grpc_enabled = def.grpc_enabled;
        self.rest_bind_input
            .update(cx, |s, cx| s.set_value(def.bind_addr.clone(), window, cx));
        self.grpc_bind_input.update(cx, |s, cx| {
            s.set_value(def.grpc_bind_addr.clone(), window, cx)
        });
        self.token_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.store.read(cx).apply_api_config(def);
        cx.notify();
    }

    fn copy_endpoint(&mut self, endpoint: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(endpoint.clone()));
        self.store.read(cx).copy_text(endpoint.clone());
        self.copied_endpoint = Some(endpoint);
        self.copy_seq = self.copy_seq.wrapping_add(1);
        let expected_seq = self.copy_seq;
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            _ = this.update(cx, |view, cx| {
                if view.copy_seq == expected_seq {
                    view.copied_endpoint = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn render_status_row(
        &self,
        id: &'static str,
        lang: Lang,
        endpoint: Option<&str>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        if let Some(addr) = endpoint {
            let is_copied = self.copied_endpoint.as_deref() == Some(addr);
            let addr_owned = addr.to_owned();
            let view = cx.entity();
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_2()
                .child(
                    StatusPill::new(PillTone::Success, tr(lang, "status_running"))
                        .detail(addr.to_owned()),
                )
                .child(
                    Button::new(id)
                        .small()
                        .outline()
                        .icon(
                            Icon::new(if is_copied {
                                IconName::Check
                            } else {
                                IconName::Copy
                            })
                            .xsmall(),
                        )
                        .label(if is_copied {
                            tr(lang, "copied")
                        } else {
                            tr(lang, "copy_addr")
                        })
                        .on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| {
                                this.copy_endpoint(addr_owned.clone(), cx);
                            });
                        }),
                )
        } else {
            h_flex()
                .w_full()
                .items_center()
                .child(StatusPill::new(PillTone::Muted, tr(lang, "status_stopped")))
        }
    }
}

impl Render for ApiSettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let draft = self.draft_config(cx);
        let st = self.store.read(cx);
        let lang = st.lang();
        let api_url = st.state.api_url.clone();
        let grpc_addr = st.state.grpc_addr.clone();
        let env_token_override = st.state.env_token_override;
        let has_pending = draft != st.state.active_api;
        let notice = st.state.notice.clone();
        let non_loopback_exposed = ((draft.enabled && is_non_loopback(&draft.bind_addr))
            || (draft.grpc_enabled && is_non_loopback(&draft.grpc_bind_addr)))
            && draft.api_token.is_none()
            && !env_token_override;
        let theme = cx.theme();
        let view = cx.entity();

        v_flex()
            .w_full()
            .gap_4()
            .child(SectionHeader::new(tr(lang, "sec_api_server")))
            .child(
                SettingsCard::new()
                    .title(tr(lang, "sec_rest_api"))
                    .child(self.render_status_row("copy-rest", lang, api_url.as_deref(), cx))
                    .child(
                        SettingRow::new(tr(lang, "set_rest_enabled")).control(
                            Switch::new("api-rest-enabled")
                                .small()
                                .checked(self.rest_enabled)
                                .on_change({
                                    let v = view.clone();
                                    move |&on, _, cx| {
                                        v.update(cx, |this, cx| {
                                            this.rest_enabled = on;
                                            cx.notify();
                                        });
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "set_bind_addr"))
                            .disabled(!self.rest_enabled)
                            .control(div().w(gpui_kit::px(220.)).child(
                                Input::new(&self.rest_bind_input).disabled(!self.rest_enabled),
                            )),
                    )
                    .child(
                        SettingRow::new(tr(lang, "set_api_cors"))
                            .disabled(!self.rest_enabled)
                            .control(
                                Switch::new("api-rest-cors")
                                    .small()
                                    .disabled(!self.rest_enabled)
                                    .checked(self.rest_cors)
                                    .on_change({
                                        let v = view.clone();
                                        move |&on, _, cx| {
                                            v.update(cx, |this, cx| {
                                                this.rest_cors = on;
                                                cx.notify();
                                            });
                                        }
                                    }),
                            ),
                    ),
            )
            .child(
                SettingsCard::new()
                    .title(tr(lang, "sec_grpc_api"))
                    .child(self.render_status_row("copy-grpc", lang, grpc_addr.as_deref(), cx))
                    .child(
                        SettingRow::new(tr(lang, "set_grpc_enabled")).control(
                            Switch::new("api-grpc-enabled")
                                .small()
                                .checked(self.grpc_enabled)
                                .on_change({
                                    let v = view.clone();
                                    move |&on, _, cx| {
                                        v.update(cx, |this, cx| {
                                            this.grpc_enabled = on;
                                            cx.notify();
                                        });
                                    }
                                }),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "set_grpc_bind_addr"))
                            .disabled(!self.grpc_enabled)
                            .control(div().w(gpui_kit::px(220.)).child(
                                Input::new(&self.grpc_bind_input).disabled(!self.grpc_enabled),
                            )),
                    ),
            )
            .child(
                SettingsCard::new()
                    .title(tr(lang, "set_api_auth_group"))
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr(lang, "set_api_token")),
                            )
                            .child(Input::new(&self.token_input).mask_toggle()),
                    )
                    .when(env_token_override, |card| {
                        card.child(NoticeBanner::new(
                            BannerTone::Warning,
                            tr(lang, "set_env_token_override"),
                        ))
                    })
                    .when(non_loopback_exposed, |card| {
                        card.child(NoticeBanner::new(
                            BannerTone::Warning,
                            tr(lang, "warn_non_loopback_no_token"),
                        ))
                    }),
            )
            .when(has_pending, |col| {
                col.child(NoticeBanner::new(
                    BannerTone::Warning,
                    tr(lang, "settings_unsaved_hint"),
                ))
            })
            .when_some(notice, |col, n| match n {
                ServerNotice::Saved => col.child(NoticeBanner::new(
                    BannerTone::Success,
                    tr(lang, "settings_saved"),
                )),
                ServerNotice::Error(err) => col.child(NoticeBanner::new(BannerTone::Danger, err)),
            })
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        Button::new("apply-save-api")
                            .primary()
                            .label(tr(lang, "btn_apply_save"))
                            .on_click({
                                let st = self.store.clone();
                                let draft_to_apply = draft;
                                move |_, _, cx| {
                                    st.read(cx).apply_api_config(draft_to_apply.clone());
                                }
                            }),
                    )
                    .child(
                        Button::new("reset-api-defaults")
                            .outline()
                            .label(tr(lang, "btn_reset_defaults"))
                            .on_click(move |_, window, cx| {
                                view.update(cx, |this, cx| {
                                    this.reset_defaults(window, cx);
                                });
                            }),
                    ),
            )
    }
}

fn is_non_loopback(raw: &str) -> bool {
    raw.trim()
        .parse::<SocketAddr>()
        .is_ok_and(|addr| !addr.ip().is_loopback())
}

/// Application version, config file location, and Nano Banana 3 attribution pane.
pub struct AppInfoView {
    store: Entity<PanelStore>,
    _sub: Subscription,
}

impl AppInfoView {
    pub fn new(store: Entity<PanelStore>, cx: &mut Context<Self>) -> Self {
        let _sub = cx.subscribe(&store, |_, _, event: &StoreEvent, cx| {
            if matches!(event, StoreEvent::StateChanged) {
                cx.notify();
            }
        });
        Self { store, _sub }
    }
}

impl Render for AppInfoView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.store.read(cx);
        let lang = st.lang();
        let version = st.state.version.clone();
        let cfg_path = st
            .state
            .config_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        let theme = cx.theme();
        let store = self.store.clone();

        v_flex()
            .w_full()
            .gap_4()
            .child(SectionHeader::new(tr(lang, "sec_app_info")))
            .child(
                SettingsCard::new()
                    .child(
                        SettingRow::new(tr(lang, "set_app_name")).control(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child("Ravatar"),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "set_author")).control(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child("Homin Lee <i@homin.dev>"),
                        ),
                    )
                    .child(
                        SettingRow::new(tr(lang, "set_version")).control(
                            div()
                                .text_xs()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.foreground)
                                .child(version),
                        ),
                    )
                    .when_some(cfg_path, |card, path| {
                        card.child(
                            SettingRow::new(tr(lang, "set_config_file"))
                                .caption(path)
                                .control(
                                    Button::new("reveal-config")
                                        .small()
                                        .outline()
                                        .icon(Icon::new(IconName::ExternalLink).xsmall())
                                        .label(tr(lang, "btn_reveal_file"))
                                        .on_click(move |_, _, cx| {
                                            store.read(cx).reveal_config_file();
                                        }),
                                ),
                        )
                    }),
            )
            .child(NoticeBanner::new(BannerTone::Info, tr(lang, "credit")))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ravatar_rig::LocalizedText;

    use super::*;

    #[test]
    fn build_character_options_disambiguates_only_duplicate_zip_labels() {
        let shared_name = Some(LocalizedText {
            ko: Some("고퍼".to_owned()),
            en: Some("Go Gopher".to_owned()),
            ja: None,
            zh: None,
        });
        let unique_name = Some(LocalizedText {
            ko: Some("고양이".to_owned()),
            en: Some("Cat".to_owned()),
            ja: None,
            zh: None,
        });
        let dir_path = PathBuf::from("/tmp/chars/go-gopher");
        let zip_dup_path = PathBuf::from("/tmp/chars/go-gopher.zip");
        let zip_unique_path = PathBuf::from("/tmp/chars/my-cat.zip");

        let characters = vec![
            CharacterEntry {
                slug: "go-gopher".to_owned(),
                dir: dir_path.clone(),
                name: shared_name.clone(),
                intro: None,
            },
            CharacterEntry {
                slug: "go-gopher".to_owned(),
                dir: zip_dup_path.clone(),
                name: shared_name,
                intro: None,
            },
            CharacterEntry {
                slug: "my-cat".to_owned(),
                dir: zip_unique_path.clone(),
                name: unique_name,
                intro: None,
            },
        ];

        let (opts_zip_active, selected_zip) =
            build_character_options(&characters, "go-gopher", &zip_dup_path, Lang::En);
        assert_eq!(opts_zip_active.len(), 3);
        assert_eq!(opts_zip_active[0].label.as_ref(), "Go Gopher");
        assert_eq!(opts_zip_active[1].label.as_ref(), "Go Gopher (.zip)");
        assert_eq!(opts_zip_active[2].label.as_ref(), "Cat");
        assert_eq!(selected_zip, Some(IndexPath::default().row(1)));

        let (_, selected_dir) =
            build_character_options(&characters, "go-gopher", &dir_path, Lang::Ko);
        assert_eq!(selected_dir, Some(IndexPath::default().row(0)));

        let (opts_ko, selected_unique) =
            build_character_options(&characters, "my-cat", &zip_unique_path, Lang::Ko);
        assert_eq!(opts_ko[1].label.as_ref(), "고퍼 (.zip)");
        assert_eq!(opts_ko[2].label.as_ref(), "고양이");
        assert_eq!(selected_unique, Some(IndexPath::default().row(2)));
    }
}
