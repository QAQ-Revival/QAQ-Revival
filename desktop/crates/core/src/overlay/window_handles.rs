//! What Windows does with the window: where the screen ends, who is in front.

use std::{thread, time::{Duration, Instant}};

use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput},
        WindowsAndMessaging::{
            GW_HWNDNEXT, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
            HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindow, IsWindowVisible, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
        },
    },
};

use super::window::Bounds;

/// A window handle as a number, so it can be kept in shared state.
pub(super) type Handle = isize;

fn hwnd(handle: Handle) -> HWND {
    HWND(handle as *mut _)
}

/// The free area of the screen the pointer is on, and its pixels for one logical pixel.
pub(super) fn screen_at_pointer() -> (Bounds, f64) {
    let mut point = POINT::default();
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut other) = (96, 96);
    // SAFETY: all results go to locals of the right type. A failure leaves the defaults.
    unsafe {
        let _ = GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut other);
    }
    let area = info.rcWork;
    let bounds = Bounds { x: area.left, y: area.top, width: area.right - area.left, height: area.bottom - area.top };
    (bounds, f64::from(dpi) / 96.)
}

pub(super) fn scale_factor(window: Handle) -> f64 {
    // SAFETY: a window that is gone gives 0.
    match unsafe { GetDpiForWindow(hwnd(window)) } {
        0 => 1.,
        dpi => f64::from(dpi) / 96.,
    }
}

pub(super) fn bounds(window: Handle) -> Option<Bounds> {
    let mut area = Default::default();
    // SAFETY: a window that is gone fails.
    unsafe { GetWindowRect(hwnd(window), &mut area) }.ok()?;
    Some(Bounds { x: area.left, y: area.top, width: area.right - area.left, height: area.bottom - area.top })
}

pub(super) fn front() -> Handle {
    // SAFETY: no arguments.
    unsafe { GetForegroundWindow() }.0 as Handle
}

pub(super) fn is_visible(window: Handle) -> bool {
    // SAFETY: any value may be asked about.
    unsafe { IsWindowVisible(hwnd(window)) }.as_bool()
}

/// Puts a window above every other and shows it.
pub(super) fn show(window: Handle, bounds: Bounds, activate: bool) {
    let window = hwnd(window);
    // SAFETY: calls on a window that is gone fail.
    unsafe {
        let place = SetWindowPos(window, Some(HWND_TOPMOST), bounds.x, bounds.y, bounds.width, bounds.height, SWP_NOACTIVATE);
        // Moving to a screen of another density may resize the window by itself; the second call
        // settles the size.
        let settle = SetWindowPos(window, Some(HWND_TOPMOST), bounds.x, bounds.y, bounds.width, bounds.height, SWP_NOACTIVATE);
        if let Err(error) = place.and(settle) {
            log::warn!("the overlay was not placed: {error}");
        }
        let _ = ShowWindow(window, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
    }
    if activate {
        bring_to_front(window.0 as Handle);
    }
}

pub(super) fn place(window: Handle, bounds: Bounds) {
    // SAFETY: a call on a window that is gone fails.
    let _ = unsafe {
        SetWindowPos(hwnd(window), None, bounds.x, bounds.y, bounds.width, bounds.height, SWP_NOACTIVATE | SWP_NOZORDER)
    };
}

/// Hides a window. Hidden windows are not topmost: one left there costs games their exclusive
/// screen.
pub(super) fn hide(window: Handle) {
    // SAFETY: calls on a window that is gone fail.
    unsafe {
        let _ = ShowWindow(hwnd(window), SW_HIDE);
        let _ = SetWindowPos(hwnd(window), Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Windows lets a program take the foreground only after the last input was its own. A mouse
/// movement by nothing counts as input and does nothing else.
pub(super) fn bring_to_front(window: Handle) -> bool {
    // SAFETY: plain calls; the input lives until the call returns.
    unsafe {
        if SetForegroundWindow(hwnd(window)).as_bool() && front() == window {
            return true;
        }
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        SetForegroundWindow(hwnd(window)).as_bool()
    }
}

fn can_take_focus(window: HWND) -> bool {
    // SAFETY: any value may be asked about.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        IsWindow(Some(window)).as_bool()
            && IsWindowVisible(window).as_bool()
            && !IsIconic(window).as_bool()
            && style & (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) == 0
    }
}

/// Gives the foreground to the window that had it, or to the next one below ours.
pub(super) fn give_focus(previous: Option<Handle>, ours: &[Handle]) {
    let previous = previous.filter(|window| can_take_focus(hwnd(*window)));
    let next = previous.or_else(|| {
        let mut window = hwnd(front());
        // SAFETY: walks the windows from front to back; the walk ends with an error.
        while let Ok(below) = unsafe { GetWindow(window, GW_HWNDNEXT) } {
            if can_take_focus(below) && !ours.contains(&(below.0 as Handle)) {
                return Some(below.0 as Handle);
            }
            window = below;
        }
        None
    });
    if let Some(window) = next {
        bring_to_front(window);
    }
}

/// Waits until none of our windows is in front.
pub(super) fn wait_for_other_front(ours: &[Handle], limit: Duration) {
    let deadline = Instant::now() + limit;
    while ours.contains(&front()) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
}
