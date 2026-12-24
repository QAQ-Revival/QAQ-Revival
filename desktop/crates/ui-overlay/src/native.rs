//! What the two windows need from Windows beyond what GPUI gives them.
//!
//! Every function here makes Windows send messages that GPUI answers at once, so none may be
//! called while the [`App`](gpui_kit::App) is in use: call them from a task, between updates.

use gpui_kit::Window;
use qaqr_core::overlay::window::Bounds;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            SendMessageW, SetWindowLongPtrW, SetWindowPos, USER_DEFAULT_SCREEN_DPI, WM_DPICHANGED, WM_NCDESTROY,
            WM_PAINT, WS_CAPTION, WS_POPUP,
        },
    },
};

/// A window handle as a number, as core keeps it.
pub type Handle = isize;

const ZOOM: usize = 1;
/// The zoom travels as an integer in thousandths.
const ZOOM_UNIT: f64 = 1000.;

pub fn handle_of(window: &Window) -> Option<Handle> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

fn hwnd(handle: Handle) -> HWND {
    HWND(handle as *mut _)
}

/// Takes the caption off that Windows gives a window without a style, and lets it round the
/// corners. The blur behind the window follows these corners, which the program cannot cut itself.
pub fn dress(window: Handle) {
    let window = hwnd(window);
    let corners = DWMWCP_ROUND;
    // SAFETY: plain calls on our own window; the attribute lives until the call returns.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        SetWindowLongPtrW(window, GWL_STYLE, (style & !WS_CAPTION.0 | WS_POPUP.0) as isize);
        let _ = SetWindowPos(
            window,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        // Windows 10 has no such attribute and keeps the corners square.
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corners).cast(),
            size_of_val(&corners) as u32,
        );
    }
}

/// Puts the window at `bounds` and draws its content `zoom` times as large as the screen's own
/// scale says. GPUI takes the density of a window from the message that announces a change of it,
/// so the window is told about a denser screen, now and whenever it reaches another one.
pub fn place(window: Handle, zoom: f64, bounds: Bounds) {
    let area = RECT {
        left: bounds.x,
        top: bounds.y,
        right: bounds.x + bounds.width,
        bottom: bounds.y + bounds.height,
    };
    // SAFETY: the window belongs to this thread, and `area` outlives the message.
    unsafe {
        if !SetWindowSubclass(hwnd(window), Some(zoomed), ZOOM, (zoom * ZOOM_UNIT).round() as usize).as_bool() {
            log::warn!("the in-game window keeps the screen's scale");
        }
        let dpi = match GetDpiForWindow(hwnd(window)) {
            0 => USER_DEFAULT_SCREEN_DPI,
            dpi => dpi,
        };
        SendMessageW(hwnd(window), WM_DPICHANGED, Some(both_words(dpi)), Some(LPARAM(&raw const area as isize)));
    }
}

fn both_words(dpi: u32) -> WPARAM {
    WPARAM((dpi & 0xffff | dpi << 16) as usize)
}

unsafe extern "system" fn zoomed(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    zoom: usize,
) -> LRESULT {
    // SAFETY: hands the message on as it came, with another density at most.
    unsafe {
        match message {
            WM_DPICHANGED => {
                let dpi = (wparam.0 & 0xffff) as f64 * zoom as f64 / ZOOM_UNIT;
                return DefSubclassProc(window, message, both_words(dpi.round() as u32), lparam);
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(window, Some(zoomed), ZOOM);
            }
            _ => {}
        }
        DefSubclassProc(window, message, wparam, lparam)
    }
}

/// Draws a window that is still hidden. Windows asks only visible ones to paint, and one that is
/// shown before it has painted shows what it had when it was last seen.
pub fn paint(window: Handle) {
    // SAFETY: GPUI paints the window for this message whether or not it was invalid.
    unsafe {
        SendMessageW(hwnd(window), WM_PAINT, None, None);
    }
}
