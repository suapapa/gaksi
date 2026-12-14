use gpui_kit::{App, KeyBinding};

pub const PANEL_KEY_CONTEXT: &str = "RavatarPanel";

gpui_kit::actions!(
    ravatar_panel,
    [
        ClosePanel,
        FocusControls,
        FocusSettings,
        ToggleWire,
        ToggleLayers,
        PlayHop,
        ToggleClickThrough,
        ResetView,
        ResetAll,
    ]
);

/// Registers keyboard shortcuts scoped to the Ravatar GPUI Control & Settings panel.
pub fn register_keybindings(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let keys = ("cmd-w", "cmd-,", "cmd-1", "cmd-2", "cmd-shift-t");
    #[cfg(not(target_os = "macos"))]
    let keys = ("ctrl-w", "ctrl-,", "ctrl-1", "ctrl-2", "ctrl-shift-t");

    cx.bind_keys([
        KeyBinding::new(keys.0, ClosePanel, Some(PANEL_KEY_CONTEXT)),
        KeyBinding::new(keys.1, FocusSettings, Some(PANEL_KEY_CONTEXT)),
        KeyBinding::new(keys.2, FocusControls, Some(PANEL_KEY_CONTEXT)),
        KeyBinding::new(keys.3, FocusSettings, Some(PANEL_KEY_CONTEXT)),
        KeyBinding::new(keys.4, ToggleClickThrough, Some(PANEL_KEY_CONTEXT)),
        KeyBinding::new("w", ToggleWire, Some(PANEL_KEY_CONTEXT)),
        KeyBinding::new("e", ToggleLayers, Some(PANEL_KEY_CONTEXT)),
        KeyBinding::new("space", PlayHop, Some(PANEL_KEY_CONTEXT)),
    ]);
}
