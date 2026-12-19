#[cfg(target_os = "macos")]
mod macos;

use winit::window::{Window, WindowLevel};

/// Applies borderless transparency, shadow removal, click-through, and z-level to the avatar window.
pub fn apply_overlay_style(
    window: &Window,
    transparent_overlay: bool,
    click_through: bool,
    always_on_top: bool,
) {
    let level = if always_on_top {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    };
    window.set_window_level(level);
    let _ = window.set_cursor_hittest(!click_through);

    #[cfg(target_os = "macos")]
    macos::apply_overlay_style(window, transparent_overlay, click_through);
    #[cfg(not(target_os = "macos"))]
    let _ = transparent_overlay;
}

/// Locks the grabbing cursor for an in-progress window or pan drag.
pub fn begin_drag_cursor(window: &Window) {
    #[cfg(target_os = "macos")]
    macos::begin_drag_cursor(window);
    #[cfg(not(target_os = "macos"))]
    {
        window.set_cursor(winit::window::CursorIcon::Grabbing);
    }
}

/// Re-applies the grabbing cursor while a drag remains active.
pub fn keep_drag_cursor(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        macos::keep_drag_cursor();
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.set_cursor(winit::window::CursorIcon::Grabbing);
    }
}

/// Releases the drag cursor lock and restores normal hover cursor handling.
pub fn end_drag_cursor(window: &Window) {
    #[cfg(target_os = "macos")]
    macos::end_drag_cursor(window);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
    }
}

/// Returns global cursor coordinates converted into window-local logical pixels.
#[must_use]
pub fn global_cursor_in_window(window: &Window) -> Option<[f64; 2]> {
    #[cfg(target_os = "macos")]
    {
        macos::global_cursor_in_window(window)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        None
    }
}

/// Computes an initial bottom-right logical screen position on the primary monitor.
#[must_use]
pub fn default_bottom_right_position(width: u32, height: u32) -> Option<(i32, i32)> {
    #[cfg(target_os = "macos")]
    {
        macos::default_bottom_right_position(width, height)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (width, height);
        None
    }
}
