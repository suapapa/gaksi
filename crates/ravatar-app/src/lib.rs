//! Ravatar desktop overlay binary crate modules.

pub mod app;
pub mod hit;
pub mod i18n;
pub mod platform;
pub mod renderer;
pub mod tray;
pub mod ui;

/// Custom events waking the main `winit` event loop from `axum`, the GPUI panel, or the system tray.
#[derive(Debug)]
pub enum AppEvent {
    Wake,
    Menu(muda::MenuEvent),
    Tray(tray_icon::TrayIconEvent),
    PanelMessage(crate::ui::PanelToHost),
    PanelDisconnected,
}
