use objc2::MainThreadMarker;
use objc2_app_kit::{NSColor, NSCursor, NSEvent, NSScreen, NSView, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

fn ns_window_for(window: &Window) -> Option<objc2::rc::Retained<NSWindow>> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    let ns_view_ptr = appkit.ns_view.as_ptr().cast::<NSView>();
    if ns_view_ptr.is_null() {
        return None;
    }
    // SAFETY: `winit` AppKit window handle guarantees `ns_view` points to a live `NSView`
    // owned by the main-thread window for the duration of this call.
    let ns_view = unsafe { &*ns_view_ptr };
    ns_view.window()
}

pub fn apply_overlay_style(window: &Window, transparent_overlay: bool, click_through: bool) {
    let Some(ns_win) = ns_window_for(window) else {
        return;
    };
    ns_win.setOpaque(!transparent_overlay);
    ns_win.setHasShadow(!transparent_overlay);
    if transparent_overlay {
        let clear = NSColor::clearColor();
        ns_win.setBackgroundColor(Some(&clear));
    } else {
        let bg = NSColor::windowBackgroundColor();
        ns_win.setBackgroundColor(Some(&bg));
    }
    ns_win.invalidateShadow();
    ns_win.setIgnoresMouseEvents(click_through);
}

/// Locks the closed-hand cursor for the duration of a window or pan drag.
///
/// AppKit cursor rects and `performWindowDragWithEvent` otherwise restore the
/// pointing-hand or arrow cursor as soon as the mouse moves.
pub fn begin_drag_cursor(window: &Window) {
    if let Some(ns_win) = ns_window_for(window) {
        ns_win.disableCursorRects();
    }
    NSCursor::closedHandCursor().push();
}

/// Re-applies the closed-hand cursor while a drag is still active.
pub fn keep_drag_cursor() {
    NSCursor::closedHandCursor().set();
}

/// Restores AppKit cursor-rect handling after a drag ends.
pub fn end_drag_cursor(window: &Window) {
    NSCursor::pop_class();
    if let Some(ns_win) = ns_window_for(window) {
        ns_win.enableCursorRects();
        ns_win.resetCursorRects();
    }
}

pub fn global_cursor_in_window(window: &Window) -> Option<[f64; 2]> {
    let mtm = MainThreadMarker::new()?;
    let screens = NSScreen::screens(mtm);
    let primary = screens.firstObject()?;
    let screen_h = primary.frame().size.height;

    let cocoa_pt = NSEvent::mouseLocation();
    let cursor_top_left_x = cocoa_pt.x;
    let cursor_top_left_y = screen_h - cocoa_pt.y;

    let pos = window.inner_position().ok()?;
    let scale = window.scale_factor();
    let win_x = f64::from(pos.x) / scale;
    let win_y = f64::from(pos.y) / scale;

    Some([cursor_top_left_x - win_x, cursor_top_left_y - win_y])
}

pub fn default_bottom_right_position(width: u32, height: u32) -> Option<(i32, i32)> {
    let mtm = MainThreadMarker::new()?;
    let screens = NSScreen::screens(mtm);
    let primary = screens.firstObject()?;
    let full_h = primary.frame().size.height;
    let vis = primary.visibleFrame();
    let margin = 24.0;

    let right = vis.origin.x + vis.size.width;
    let top_of_vis_bottom = full_h - vis.origin.y;
    let x = (right - f64::from(width) - margin)
        .max(vis.origin.x)
        .round() as i32;
    let y = (top_of_vis_bottom - f64::from(height) - margin)
        .max(full_h - (vis.origin.y + vis.size.height))
        .round() as i32;
    Some((x, y))
}
