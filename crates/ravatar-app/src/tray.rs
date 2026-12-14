use std::sync::Arc;

use anyhow::{Context, Result};
use muda::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use ravatar_core::{CharacterEntry, RigCommand, RigSnapshot, WindowPatch};
use ravatar_rig::{BackgroundMode, ExpressionId, MotionId};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::EventLoopProxy;

use crate::AppEvent;
use crate::i18n::{Lang, bg_label, character_display_name, expr_label, motion_label, tr};

/// Actions emitted when the user interacts with a menu bar tray item.
#[derive(Clone, Debug)]
pub enum TrayAction {
    Command(RigCommand),
    OpenControlPanel,
    OpenSettings,
    CopyApiUrl,
    CopyGrpcAddr,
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
    ignore_mouse_follow_item: CheckMenuItem,
    ignore_keyboard_item: CheckMenuItem,
    open_panel_item: MenuItem,
    settings_item: MenuItem,
    character_submenu: Submenu,
    character_items: Vec<(CharacterEntry, CheckMenuItem, MenuId)>,
    expr_submenu: Submenu,
    motion_submenu: Submenu,
    bg_submenu: Submenu,
    expr_items: Vec<(ExpressionId, MenuItem, MenuId)>,
    motion_items: Vec<(MotionId, MenuItem, MenuId)>,
    bg_items: Vec<(BackgroundMode, MenuItem, MenuId)>,
    reset_view_item: MenuItem,
    reset_all_item: MenuItem,
    copy_api_item: MenuItem,
    copy_grpc_item: MenuItem,
    quit_item: MenuItem,
    show_id: MenuId,
    transparent_id: MenuId,
    click_through_id: MenuId,
    always_on_top_id: MenuId,
    global_cursor_id: MenuId,
    ignore_mouse_follow_id: MenuId,
    ignore_keyboard_id: MenuId,
    open_panel_id: MenuId,
    settings_id: MenuId,
    reset_view_id: MenuId,
    reset_all_id: MenuId,
    copy_api_id: MenuId,
    copy_grpc_id: MenuId,
    quit_id: MenuId,
    last_lang: Lang,
    last_api_url: Option<String>,
    last_grpc_addr: Option<String>,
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
        char_name: &str,
        characters: &[CharacterEntry],
        active_slug: &str,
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

        let title_text = format!("Ravatar — {char_name}");
        let header_item = MenuItem::new(title_text, false, None);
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
            None,
        );
        let always_on_top_item = CheckMenuItem::new(
            tr(lang, "ov_always_on_top"),
            true,
            snap.window.always_on_top,
            None,
        );
        let global_cursor_item = CheckMenuItem::new(
            tr(lang, "ov_global_cursor"),
            !snap.window.ignore_mouse_follow,
            snap.window.global_cursor,
            None,
        );
        let ignore_mouse_follow_item = CheckMenuItem::new(
            tr(lang, "ov_ignore_mouse_follow"),
            true,
            snap.window.ignore_mouse_follow,
            None,
        );
        let ignore_keyboard_item = CheckMenuItem::new(
            tr(lang, "ov_ignore_keyboard"),
            true,
            snap.window.ignore_keyboard,
            None,
        );

        let open_panel_item = MenuItem::new(tr(lang, "tray_open_panel"), true, None);
        let settings_item = MenuItem::new(tr(lang, "tray_settings"), true, None);

        let character_submenu = Submenu::new(tr(lang, "tray_characters"), true);
        let character_items =
            populate_character_submenu(&character_submenu, characters, active_slug, lang)?;

        let mut expr_items = Vec::with_capacity(ExpressionId::ALL.len());
        let expr_submenu = Submenu::new(tr(lang, "sec_expr"), true);
        for expr in ExpressionId::ALL {
            let item = MenuItem::new(expr_label(lang, expr), true, None);
            let id = item.id().clone();
            expr_submenu
                .append(&item)
                .context("append expression tray item")?;
            expr_items.push((expr, item, id));
        }

        let mut motion_items = Vec::with_capacity(MotionId::ALL.len());
        let motion_submenu = Submenu::new(tr(lang, "sec_motion"), true);
        for motion in MotionId::ALL {
            let item = MenuItem::new(motion_label(lang, motion), true, None);
            let id = item.id().clone();
            motion_submenu
                .append(&item)
                .context("append motion tray item")?;
            motion_items.push((motion, item, id));
        }

        let mut bg_items = Vec::with_capacity(BackgroundMode::ALL.len());
        let bg_submenu = Submenu::new(tr(lang, "tb_bg"), true);
        for bg in BackgroundMode::ALL {
            let item = MenuItem::new(bg_label(lang, bg), true, None);
            let id = item.id().clone();
            bg_submenu.append(&item).context("append bg tray item")?;
            bg_items.push((bg, item, id));
        }

        let reset_view_item = MenuItem::new(tr(lang, "tb_view"), true, None);
        let reset_all_item = MenuItem::new(tr(lang, "reset_all"), true, None);
        let copy_api_item = MenuItem::new(tr(lang, "tray_copy_api"), api_url.is_some(), None);
        let copy_grpc_item = MenuItem::new(tr(lang, "tray_copy_grpc"), grpc_addr.is_some(), None);
        let quit_item = MenuItem::new(tr(lang, "tray_quit"), true, None);

        let show_id = show_item.id().clone();
        let transparent_id = transparent_item.id().clone();
        let click_through_id = click_through_item.id().clone();
        let always_on_top_id = always_on_top_item.id().clone();
        let global_cursor_id = global_cursor_item.id().clone();
        let ignore_mouse_follow_id = ignore_mouse_follow_item.id().clone();
        let ignore_keyboard_id = ignore_keyboard_item.id().clone();
        let open_panel_id = open_panel_item.id().clone();
        let settings_id = settings_item.id().clone();
        let reset_view_id = reset_view_item.id().clone();
        let reset_all_id = reset_all_item.id().clone();
        let copy_api_id = copy_api_item.id().clone();
        let copy_grpc_id = copy_grpc_item.id().clone();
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
            &ignore_mouse_follow_item,
            &ignore_keyboard_item,
            &PredefinedMenuItem::separator(),
            &open_panel_item,
            &settings_item,
            &character_submenu,
            &expr_submenu,
            &motion_submenu,
            &bg_submenu,
            &reset_view_item,
            &reset_all_item,
            &PredefinedMenuItem::separator(),
            &copy_api_item,
            &copy_grpc_item,
            &quit_item,
        ])
        .context("populate tray menu")?;

        let (icon_w, icon_h, icon_bytes) = icon_rgba;
        let icon = Icon::from_rgba(icon_bytes, icon_w, icon_h).context("create tray icon")?;
        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(format!("Ravatar — {char_name}"))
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
            ignore_mouse_follow_item,
            ignore_keyboard_item,
            open_panel_item,
            settings_item,
            character_submenu,
            character_items,
            expr_submenu,
            motion_submenu,
            bg_submenu,
            expr_items,
            motion_items,
            bg_items,
            reset_view_item,
            reset_all_item,
            copy_api_item,
            copy_grpc_item,
            quit_item,
            show_id,
            transparent_id,
            click_through_id,
            always_on_top_id,
            global_cursor_id,
            ignore_mouse_follow_id,
            ignore_keyboard_id,
            open_panel_id,
            settings_id,
            reset_view_id,
            reset_all_id,
            copy_api_id,
            copy_grpc_id,
            quit_id,
            last_lang: lang,
            last_api_url: api_url.map(str::to_owned),
            last_grpc_addr: grpc_addr.map(str::to_owned),
        })
    }

    /// Updates tray header, tooltip, icon image, and character checkmarks after switching characters.
    pub fn update_character(
        &mut self,
        icon_rgba: (u32, u32, Vec<u8>),
        char_name: &str,
        active_slug: &str,
    ) {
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
            item.set_checked(entry.slug == active_slug);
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

    /// Updates REST/gRPC server status lines and copy actions after a live reload.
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
        self.copy_api_item.set_enabled(api_url.is_some());
        self.copy_grpc_item.set_enabled(grpc_addr.is_some());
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
        self.global_cursor_item
            .set_enabled(!snap.window.ignore_mouse_follow);
        self.ignore_mouse_follow_item
            .set_checked(snap.window.ignore_mouse_follow);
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
            self.ignore_mouse_follow_item
                .set_text(tr(lang, "ov_ignore_mouse_follow"));
            self.ignore_keyboard_item
                .set_text(tr(lang, "ov_ignore_keyboard"));
            self.open_panel_item.set_text(tr(lang, "tray_open_panel"));
            self.settings_item.set_text(tr(lang, "tray_settings"));
            self.character_submenu.set_text(tr(lang, "tray_characters"));
            self.expr_submenu.set_text(tr(lang, "sec_expr"));
            self.motion_submenu.set_text(tr(lang, "sec_motion"));
            self.bg_submenu.set_text(tr(lang, "tb_bg"));
            self.reset_view_item.set_text(tr(lang, "tb_view"));
            self.reset_all_item.set_text(tr(lang, "reset_all"));
            self.copy_api_item.set_text(tr(lang, "tray_copy_api"));
            self.copy_grpc_item.set_text(tr(lang, "tray_copy_grpc"));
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
            if let Some((active_entry, _, _)) = self
                .character_items
                .iter()
                .find(|(entry, _, _)| entry.slug == snap.character)
            {
                let char_name =
                    character_display_name(&active_entry.slug, active_entry.name.as_ref(), lang);
                let title = format!("Ravatar — {char_name}");
                self.header_item.set_text(&title);
                let _ = self.tray_icon.set_tooltip(Some(title));
            }
            for (expr, item, _) in &self.expr_items {
                item.set_text(expr_label(lang, *expr));
            }
            for (motion, item, _) in &self.motion_items {
                item.set_text(motion_label(lang, *motion));
            }
            for (bg, item, _) in &self.bg_items {
                item.set_text(bg_label(lang, *bg));
            }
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
        if *id == self.ignore_mouse_follow_id {
            return Some(TrayAction::Command(RigCommand::PatchWindow(WindowPatch {
                ignore_mouse_follow: Some(!snap.window.ignore_mouse_follow),
                ..Default::default()
            })));
        }
        if *id == self.ignore_keyboard_id {
            return Some(TrayAction::Command(RigCommand::PatchWindow(WindowPatch {
                ignore_keyboard: Some(!snap.window.ignore_keyboard),
                ..Default::default()
            })));
        }
        if *id == self.open_panel_id {
            return Some(TrayAction::OpenControlPanel);
        }
        if *id == self.settings_id {
            return Some(TrayAction::OpenSettings);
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
        if *id == self.copy_api_id {
            return Some(TrayAction::CopyApiUrl);
        }
        if *id == self.copy_grpc_id {
            return Some(TrayAction::CopyGrpcAddr);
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
        for (expr, _, item_id) in &self.expr_items {
            if id == item_id {
                return Some(TrayAction::Command(RigCommand::SetExpression {
                    expr: *expr,
                    duration_ms: None,
                }));
            }
        }
        for (motion, _, item_id) in &self.motion_items {
            if id == item_id {
                return Some(TrayAction::Command(RigCommand::PlayMotion {
                    motion: *motion,
                }));
            }
        }
        for (bg, _, item_id) in &self.bg_items {
            if id == item_id {
                return Some(TrayAction::Command(RigCommand::PatchToggles {
                    mode: None,
                    blink: None,
                    breath: None,
                    physics: None,
                    idle: None,
                    wire: None,
                    layers: None,
                    bg: Some(*bg),
                    global_cursor: None,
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
