use std::sync::Arc;

use anyhow::{Context, Result};
use muda::accelerator::{Accelerator, CMD_OR_CTRL, Code, Modifiers};
use muda::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use ravatar_core::{CharacterEntry, RigCommand, RigSnapshot, WindowPatch};
use ravatar_rig::{LocalizedText, RigMode};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::EventLoopProxy;

use crate::AppEvent;
use crate::i18n::{Lang, character_display_name, tr};

/// Actions emitted when the user interacts with a menu bar tray item.
#[derive(Clone, Debug)]
pub enum TrayAction {
    Command(RigCommand),
    OpenPanel,
}

/// Main-thread macOS/desktop system tray icon and synchronized menu.
pub struct RavatarTray {
    tray_icon: TrayIcon,
    header_item: MenuItem,
    rest_status_item: MenuItem,
    grpc_status_item: MenuItem,
    show_item: CheckMenuItem,
    transparent_item: CheckMenuItem,
    click_through_item: CheckMenuItem,
    always_on_top_item: CheckMenuItem,
    global_cursor_item: CheckMenuItem,
    mouse_follow_item: CheckMenuItem,
    ignore_keyboard_item: CheckMenuItem,
    open_panel_item: MenuItem,
    character_submenu: Submenu,
    character_items: Vec<(CharacterEntry, CheckMenuItem, MenuId)>,
    reset_view_item: MenuItem,
    reset_all_item: MenuItem,
    quit_item: MenuItem,
    show_id: MenuId,
    transparent_id: MenuId,
    click_through_id: MenuId,
    always_on_top_id: MenuId,
    global_cursor_id: MenuId,
    mouse_follow_id: MenuId,
    ignore_keyboard_id: MenuId,
    open_panel_id: MenuId,
    reset_view_id: MenuId,
    reset_all_id: MenuId,
    quit_id: MenuId,
    last_lang: Lang,
    last_api_url: Option<String>,
    last_grpc_addr: Option<String>,
    active_char_slug: String,
    active_char_name: Option<LocalizedText>,
}

impl RavatarTray {
    /// Creates the system tray icon and wires `muda` / `tray-icon` events to `proxy`.
    #[expect(
        clippy::too_many_arguments,
        reason = "initializes tray icon, character switcher, and localized menu items"
    )]
    pub fn new(
        proxy: EventLoopProxy<AppEvent>,
        icon_rgba: (u32, u32, Vec<u8>),
        char_slug: &str,
        char_localized_name: Option<LocalizedText>,
        characters: &[CharacterEntry],
        api_url: Option<&str>,
        grpc_addr: Option<&str>,
        snap: &RigSnapshot,
        lang: Lang,
    ) -> Result<Self> {
        let menu_proxy = proxy.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |ev| {
            let _ = menu_proxy.send_event(AppEvent::Menu(ev));
        })));
        let tray_proxy = proxy;
        TrayIconEvent::set_event_handler(Some(move |ev| {
            let _ = tray_proxy.send_event(AppEvent::Tray(ev));
        }));

        let menu = Menu::new();

        let char_name = character_display_name(char_slug, char_localized_name.as_ref(), lang);
        let title_text = format!("Ravatar — {char_name}");
        let header_item = MenuItem::new(&title_text, false, None);
        let rest_status_item = MenuItem::new(format_rest_status(api_url, lang), false, None);
        let grpc_status_item = MenuItem::new(format_grpc_status(grpc_addr, lang), false, None);

        let show_item =
            CheckMenuItem::new(tr(lang, "ov_show_avatar"), true, snap.window.visible, None);
        let transparent_item = CheckMenuItem::new(
            tr(lang, "ov_transparent"),
            true,
            snap.window.transparent_overlay,
            None,
        );
        let click_through_item = CheckMenuItem::new(
            tr(lang, "ov_click_through"),
            true,
            snap.window.click_through,
            Some(Accelerator::new(CMD_OR_CTRL | Modifiers::SHIFT, Code::KeyT)),
        );
        let always_on_top_item = CheckMenuItem::new(
            tr(lang, "ov_always_on_top"),
            true,
            snap.window.always_on_top,
            None,
        );
        let follow_on = snap.mouse_follow_enabled();
        let global_cursor_item = CheckMenuItem::new(
            tr(lang, "ov_global_cursor"),
            follow_on,
            snap.window.global_cursor,
            None,
        );
        let mouse_follow_item = CheckMenuItem::new(tr(lang, "tb_follow"), true, follow_on, None);
        let ignore_keyboard_item = CheckMenuItem::new(
            tr(lang, "ov_ignore_keyboard"),
            true,
            snap.window.ignore_keyboard,
            None,
        );

        let open_panel_item = MenuItem::new(
            tr(lang, "tray_open_panel"),
            true,
            Some(Accelerator::new(CMD_OR_CTRL, Code::Comma)),
        );
        let character_submenu = Submenu::new(tr(lang, "tray_characters"), true);
        let character_items =
            populate_character_submenu(&character_submenu, characters, char_slug, lang)?;
        let reset_view_item = MenuItem::new(tr(lang, "tb_view"), true, None);
        let reset_all_item = MenuItem::new(tr(lang, "reset_all"), true, None);
        let quit_item = MenuItem::new(
            tr(lang, "tray_quit"),
            true,
            Some(Accelerator::new(CMD_OR_CTRL, Code::KeyQ)),
        );

        let show_id = show_item.id().clone();
        let transparent_id = transparent_item.id().clone();
        let click_through_id = click_through_item.id().clone();
        let always_on_top_id = always_on_top_item.id().clone();
        let global_cursor_id = global_cursor_item.id().clone();
        let mouse_follow_id = mouse_follow_item.id().clone();
        let ignore_keyboard_id = ignore_keyboard_item.id().clone();
        let open_panel_id = open_panel_item.id().clone();
        let reset_view_id = reset_view_item.id().clone();
        let reset_all_id = reset_all_item.id().clone();
        let quit_id = quit_item.id().clone();

        menu.append_items(&[
            &header_item,
            &rest_status_item,
            &grpc_status_item,
            &PredefinedMenuItem::separator(),
            &show_item,
            &transparent_item,
            &click_through_item,
            &always_on_top_item,
            &global_cursor_item,
            &mouse_follow_item,
            &ignore_keyboard_item,
            &PredefinedMenuItem::separator(),
            &open_panel_item,
            &character_submenu,
            &PredefinedMenuItem::separator(),
            &reset_view_item,
            &reset_all_item,
            &quit_item,
        ])
        .context("populate tray menu")?;

        let (icon_w, icon_h, icon_bytes) = icon_rgba;
        let icon = Icon::from_rgba(icon_bytes, icon_w, icon_h).context("create tray icon")?;
        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(title_text)
            .with_icon(icon)
            .build()
            .context("build system tray icon")?;

        Ok(Self {
            tray_icon,
            header_item,
            rest_status_item,
            grpc_status_item,
            show_item,
            transparent_item,
            click_through_item,
            always_on_top_item,
            global_cursor_item,
            mouse_follow_item,
            ignore_keyboard_item,
            open_panel_item,
            character_submenu,
            character_items,
            reset_view_item,
            reset_all_item,
            quit_item,
            show_id,
            transparent_id,
            click_through_id,
            always_on_top_id,
            global_cursor_id,
            mouse_follow_id,
            ignore_keyboard_id,
            open_panel_id,
            reset_view_id,
            reset_all_id,
            quit_id,
            last_lang: lang,
            last_api_url: api_url.map(str::to_owned),
            last_grpc_addr: grpc_addr.map(str::to_owned),
            active_char_slug: char_slug.to_owned(),
            active_char_name: char_localized_name,
        })
    }

    /// Updates tray header, tooltip, icon image, and character checkmarks after switching characters.
    pub fn update_character(
        &mut self,
        icon_rgba: (u32, u32, Vec<u8>),
        char_slug: &str,
        char_localized_name: Option<LocalizedText>,
        lang: Lang,
    ) {
        self.active_char_slug = char_slug.to_owned();
        self.active_char_name = char_localized_name;
        let char_name =
            character_display_name(&self.active_char_slug, self.active_char_name.as_ref(), lang);
        let title = format!("Ravatar — {char_name}");
        self.header_item.set_text(&title);
        if let Err(err) = self.tray_icon.set_tooltip(Some(title)) {
            tracing::warn!(error = %err, "failed to update tray tooltip");
        }
        let (w, h, bytes) = icon_rgba;
        match Icon::from_rgba(bytes, w, h) {
            Ok(icon) => {
                if let Err(err) = self.tray_icon.set_icon(Some(icon)) {
                    tracing::warn!(error = %err, "failed to update tray icon");
                }
            }
            Err(err) => tracing::warn!(error = %err, "failed to build updated tray icon"),
        }
        for (entry, item, _) in &self.character_items {
            item.set_checked(entry.slug == char_slug);
        }
    }

    /// Rebuilds the tray character submenu items from the latest discovered character list.
    pub fn sync_characters(
        &mut self,
        characters: &[CharacterEntry],
        active_slug: &str,
        lang: Lang,
    ) {
        for (_, item, _) in self.character_items.drain(..) {
            if let Err(err) = self.character_submenu.remove(&item) {
                tracing::warn!(error = %err, "failed to remove old tray character item");
            }
        }
        match populate_character_submenu(&self.character_submenu, characters, active_slug, lang) {
            Ok(items) => self.character_items = items,
            Err(err) => tracing::warn!(error = %err, "failed to repopulate tray character submenu"),
        }
    }

    /// Updates REST/gRPC server status lines after a live reload.
    pub fn sync_server_status(
        &mut self,
        api_url: Option<&str>,
        grpc_addr: Option<&str>,
        lang: Lang,
    ) {
        self.last_api_url = api_url.map(str::to_owned);
        self.last_grpc_addr = grpc_addr.map(str::to_owned);
        self.rest_status_item
            .set_text(format_rest_status(api_url, lang));
        self.grpc_status_item
            .set_text(format_grpc_status(grpc_addr, lang));
    }

    /// Synchronizes checkmarks and localized labels with the latest `RigSnapshot`.
    pub fn sync_state(&mut self, snap: &RigSnapshot, lang: Lang) {
        self.show_item.set_checked(snap.window.visible);
        self.transparent_item
            .set_checked(snap.window.transparent_overlay);
        self.click_through_item
            .set_checked(snap.window.click_through);
        self.always_on_top_item
            .set_checked(snap.window.always_on_top);
        self.global_cursor_item
            .set_checked(snap.window.global_cursor);
        let follow_on = snap.mouse_follow_enabled();
        self.global_cursor_item.set_enabled(follow_on);
        self.mouse_follow_item.set_checked(follow_on);
        self.ignore_keyboard_item
            .set_checked(snap.window.ignore_keyboard);

        if lang != self.last_lang {
            self.last_lang = lang;
            self.show_item.set_text(tr(lang, "ov_show_avatar"));
            self.transparent_item.set_text(tr(lang, "ov_transparent"));
            self.click_through_item
                .set_text(tr(lang, "ov_click_through"));
            self.always_on_top_item
                .set_text(tr(lang, "ov_always_on_top"));
            self.global_cursor_item
                .set_text(tr(lang, "ov_global_cursor"));
            self.mouse_follow_item.set_text(tr(lang, "tb_follow"));
            self.ignore_keyboard_item
                .set_text(tr(lang, "ov_ignore_keyboard"));
            self.open_panel_item.set_text(tr(lang, "tray_open_panel"));
            self.character_submenu.set_text(tr(lang, "tray_characters"));
            self.reset_view_item.set_text(tr(lang, "tb_view"));
            self.reset_all_item.set_text(tr(lang, "reset_all"));
            self.quit_item.set_text(tr(lang, "tray_quit"));
            self.rest_status_item
                .set_text(format_rest_status(self.last_api_url.as_deref(), lang));
            self.grpc_status_item
                .set_text(format_grpc_status(self.last_grpc_addr.as_deref(), lang));

            for (entry, item, _) in &self.character_items {
                item.set_text(character_display_name(
                    &entry.slug,
                    entry.name.as_ref(),
                    lang,
                ));
            }

            let char_name = character_display_name(
                &self.active_char_slug,
                self.active_char_name.as_ref(),
                lang,
            );
            let title = format!("Ravatar — {char_name}");
            self.header_item.set_text(&title);
            let _ = self.tray_icon.set_tooltip(Some(title));
        }
    }

    /// Maps a `muda::MenuEvent` to a `TrayAction` using the current snapshot for toggle items.
    #[must_use]
    pub fn handle_menu_event(&self, ev: &MenuEvent, snap: &RigSnapshot) -> Option<TrayAction> {
        let id = &ev.id;
        if *id == self.show_id {
            return Some(TrayAction::Command(RigCommand::PatchWindow(WindowPatch {
                visible: Some(!snap.window.visible),
                ..Default::default()
            })));
        }
        if *id == self.transparent_id {
            return Some(TrayAction::Command(RigCommand::PatchWindow(WindowPatch {
                transparent_overlay: Some(!snap.window.transparent_overlay),
                ..Default::default()
            })));
        }
        if *id == self.click_through_id {
            return Some(TrayAction::Command(RigCommand::PatchWindow(WindowPatch {
                click_through: Some(!snap.window.click_through),
                ..Default::default()
            })));
        }
        if *id == self.always_on_top_id {
            return Some(TrayAction::Command(RigCommand::PatchWindow(WindowPatch {
                always_on_top: Some(!snap.window.always_on_top),
                ..Default::default()
            })));
        }
        if *id == self.global_cursor_id {
            return Some(TrayAction::Command(RigCommand::PatchWindow(WindowPatch {
                global_cursor: Some(!snap.window.global_cursor),
                ..Default::default()
            })));
        }
        if *id == self.mouse_follow_id {
            let follow_on = snap.mouse_follow_enabled();
            return Some(TrayAction::Command(RigCommand::PatchToggles {
                mode: Some(if follow_on {
                    RigMode::Idle
                } else {
                    RigMode::Follow
                }),
                blink: None,
                breath: None,
                physics: None,
                idle: None,
                wire: None,
                layers: None,
                bg: None,
                global_cursor: None,
            }));
        }
        if *id == self.ignore_keyboard_id {
            return Some(TrayAction::Command(RigCommand::PatchWindow(WindowPatch {
                ignore_keyboard: Some(!snap.window.ignore_keyboard),
                ..Default::default()
            })));
        }
        if *id == self.open_panel_id {
            return Some(TrayAction::OpenPanel);
        }
        if *id == self.reset_view_id {
            return Some(TrayAction::Command(RigCommand::Reset {
                view: true,
                params: false,
            }));
        }
        if *id == self.reset_all_id {
            return Some(TrayAction::Command(RigCommand::Reset {
                view: true,
                params: true,
            }));
        }
        if *id == self.quit_id {
            return Some(TrayAction::Command(RigCommand::Quit));
        }

        for (entry, _, item_id) in &self.character_items {
            if id == item_id {
                return Some(TrayAction::Command(RigCommand::SwitchCharacter {
                    character: entry.dir.to_string_lossy().into_owned(),
                }));
            }
        }

        None
    }
}

fn format_rest_status(api_url: Option<&str>, lang: Lang) -> String {
    api_url.map_or_else(
        || tr(lang, "api_disabled").to_owned(),
        |u| format!("REST API: {u}"),
    )
}

fn format_grpc_status(grpc_addr: Option<&str>, lang: Lang) -> String {
    grpc_addr.map_or_else(
        || tr(lang, "grpc_disabled").to_owned(),
        |a| format!("gRPC API: {a}"),
    )
}

fn populate_character_submenu(
    submenu: &Submenu,
    characters: &[CharacterEntry],
    active_slug: &str,
    lang: Lang,
) -> Result<Vec<(CharacterEntry, CheckMenuItem, MenuId)>> {
    let mut items = Vec::with_capacity(characters.len());
    for entry in characters {
        let label = character_display_name(&entry.slug, entry.name.as_ref(), lang);
        let item = CheckMenuItem::new(label, true, entry.slug == active_slug, None);
        let id = item.id().clone();
        submenu
            .append(&item)
            .context("append character tray item")?;
        items.push((entry.clone(), item, id));
    }
    Ok(items)
}
