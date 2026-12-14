use std::cell::Cell;

use crossbeam_channel::Sender;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Context, EventEmitter, Window};
use ravatar_core::{ApiConfig, RigCommand};
use ravatar_rig::{MotionId, ParamKey};

use crate::i18n::{Lang, character_display_name, motion_label, tr};
use crate::ui::ipc::{PanelFullState, PanelLiveTick, PanelTab, PanelToHost};

/// Appearance preference for the GPUI Control & Settings window.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Dark => "theme_dark",
            Self::Light => "theme_light",
            Self::System => "theme_system",
        }
    }
}

/// Applies the selected [`ThemePreference`] globally across the GPUI window.
pub fn apply_theme_preference(pref: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    match pref {
        ThemePreference::Dark => Theme::change(ThemeMode::Dark, window, cx),
        ThemePreference::Light => Theme::change(ThemeMode::Light, window, cx),
        ThemePreference::System => Theme::sync_system_appearance(window, cx),
    }
}

/// Granular events emitted by [`PanelStore`] so views only re-render what changed.
#[derive(Clone, Debug)]
pub enum StoreEvent {
    StateChanged,
    LiveTick,
    FocusRequested(Option<PanelTab>),
}

/// Central GPUI state store synchronized with the main `ravatar` process over IPC.
pub struct PanelStore {
    pub state: PanelFullState,
    pub theme_pref: ThemePreference,
    out_tx: Sender<PanelToHost>,
    closed_sent: Cell<bool>,
}

impl EventEmitter<StoreEvent> for PanelStore {}

impl PanelStore {
    #[must_use]
    pub fn new(initial: PanelFullState, out_tx: Sender<PanelToHost>) -> Self {
        Self {
            state: initial,
            theme_pref: ThemePreference::Dark,
            out_tx,
            closed_sent: Cell::new(false),
        }
    }

    pub fn apply_full_state(&mut self, next: PanelFullState, cx: &mut Context<Self>) {
        self.state = next;
        cx.emit(StoreEvent::StateChanged);
        cx.notify();
    }

    pub fn apply_live_tick(&mut self, tick: PanelLiveTick, cx: &mut Context<Self>) {
        let snap = &mut self.state.snapshot;
        snap.fps = tick.fps;
        snap.expr = tick.expr;
        snap.react_expr = tick.react_expr;
        snap.active_motion = tick.active_motion;
        snap.talking = tick.talking;
        snap.params = tick.params;
        self.state.blink_f = tick.blink_f;
        snap.pins = tick.pins;
        snap.settings = tick.settings;
        snap.auto = tick.auto;
        snap.mode = tick.mode;
        snap.wire = tick.wire;
        snap.layers = tick.layers;
        snap.explode = tick.explode;
        snap.bg = tick.bg;
        snap.window = tick.window;
        cx.emit(StoreEvent::LiveTick);
    }

    pub fn request_focus(&mut self, tab: Option<PanelTab>, cx: &mut Context<Self>) {
        cx.emit(StoreEvent::FocusRequested(tab));
    }

    pub fn set_theme_pref(
        &mut self,
        pref: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.theme_pref = pref;
        apply_theme_preference(pref, Some(window), cx);
        cx.emit(StoreEvent::StateChanged);
        cx.notify();
    }

    pub fn send_command(&self, cmd: RigCommand) {
        let _ = self.out_tx.send(PanelToHost::Command(cmd));
    }

    pub fn copy_text(&self, text: impl Into<String>) {
        let _ = self.out_tx.send(PanelToHost::CopyText(text.into()));
    }

    pub fn refresh_characters(&self) {
        let _ = self.out_tx.send(PanelToHost::RefreshCharacters);
    }

    pub fn load_character_path(&self, target: impl Into<String>) {
        let _ = self
            .out_tx
            .send(PanelToHost::LoadCharacterPath(target.into()));
    }

    pub fn apply_api_config(&self, cfg: ApiConfig) {
        let _ = self.out_tx.send(PanelToHost::ApplyApiConfig(cfg));
    }

    pub fn open_characters_dir(&self) {
        let _ = self.out_tx.send(PanelToHost::OpenCharactersDir);
    }

    pub fn reveal_config_file(&self) {
        let _ = self.out_tx.send(PanelToHost::RevealConfigFile);
    }

    pub fn notify_closed(&self) {
        if !self.closed_sent.replace(true) {
            let _ = self.out_tx.send(PanelToHost::Closed);
        }
    }

    #[must_use]
    pub fn lang(&self) -> Lang {
        Lang::from_code(&self.state.language)
    }

    #[must_use]
    pub fn char_name(&self) -> &str {
        character_display_name(
            &self.state.model_slug,
            self.state.model_meta.name.as_ref(),
            self.lang(),
        )
    }

    #[must_use]
    pub fn char_intro(&self) -> &str {
        let lang = self.lang();
        if lang == Lang::Ko
            && self
                .state
                .model_meta
                .intro
                .as_ref()
                .and_then(|n| n.ko.as_deref())
                .is_none()
            && self.state.model_slug == "rs-homin-bob"
        {
            return tr(Lang::Ko, "bob_intro");
        }
        self.state
            .model_meta
            .intro
            .as_ref()
            .and_then(|n| n.pick(lang.code()))
            .unwrap_or("")
    }

    #[must_use]
    pub fn active_motion_label(&self) -> &'static str {
        let lang = self.lang();
        if self.state.snapshot.talking {
            motion_label(lang, MotionId::Talk)
        } else if let Some(m) = self.state.snapshot.active_motion {
            motion_label(lang, m)
        } else {
            "—"
        }
    }

    #[must_use]
    pub fn is_pinned(&self, key: ParamKey) -> bool {
        self.state.snapshot.pins.contains_key(key.as_str())
    }

    #[must_use]
    pub fn pin_count(&self) -> usize {
        self.state.snapshot.pins.len()
    }
}
