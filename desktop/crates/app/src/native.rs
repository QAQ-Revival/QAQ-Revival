//! What GPUI leaves to the program about its window on Windows: zoom, files dropped on an elevated window, hiding,
//! and the end of the session.

use std::{
    cell::RefCell,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    thread,
    time::Duration,
};

use async_channel::Sender;
use gpui_kit::{Pixels, Point, Size, Window, point, px};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryW},
            Ole::RevokeDragDrop,
            Threading::GetCurrentProcessId,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON},
            Shell::{
                DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, HDROP, RemoveWindowSubclass,
                SetWindowSubclass,
            },
            WindowsAndMessaging::{
                ChangeWindowMessageFilterEx, GA_ROOT, GUITHREADINFO, GetAncestor, GetClassNameW, GetCursorPos,
                GetGUIThreadInfo, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
                MINMAXINFO, MSGFLT_ALLOW, SW_HIDE, SW_MAXIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, SendMessageW,
                SetForegroundWindow, ShowWindow, USER_DEFAULT_SCREEN_DPI, WINDOWPLACEMENT, WM_COPYDATA, WM_DPICHANGED,
                WM_DROPFILES, WM_ENDSESSION, WM_GETMINMAXINFO, WM_NCDESTROY, WindowFromPoint, WPF_RESTORETOMAXIMIZED,
            },
        },
    },
    core::{PCSTR, w},
};

/// The undocumented message that carries dropped files between processes of different rights.
const WM_COPYGLOBALDATA: u32 = 0x0049;
const SUBCLASS: usize = 0x5141_5152;
/// The most files one drop may bring.
const MOST_FILES: u32 = 4096;

#[derive(Clone, Debug)]
pub enum NativeEvent {
    /// Files held over an elevated window, or taken away again. Which ones is not known before they are dropped.
    Hovering(bool),
    /// In logical pixels of the window.
    Dropped { paths: Vec<PathBuf>, position: Point<Pixels> },
}

struct State {
    zoom: f32,
    events: Sender<NativeEvent>,
    on_session_end: fn(),
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// The main window as Windows knows it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Native(isize);

pub fn handle(window: &Window) -> Option<Native> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(handle) => Some(Native(handle.hwnd.get())),
        _ => None,
    }
}

impl Native {
    fn hwnd(self) -> HWND {
        HWND(self.0 as _)
    }

    /// Starts listening to the window. Call it once, from the thread of the window.
    ///
    /// `on_session_end` is called when Windows shuts down or the user signs out. The process may be gone once it
    /// returns, so it has to finish what must be finished.
    pub fn attach(self, events: Sender<NativeEvent>, elevated: bool, on_session_end: fn()) {
        STATE.with(|state| *state.borrow_mut() = Some(State { zoom: 1., events: events.clone(), on_session_end }));
        // SAFETY: the window belongs to this thread, and the procedure lives as long as the program.
        unsafe {
            if !SetWindowSubclass(self.hwnd(), Some(procedure), SUBCLASS, 0).as_bool() {
                log::error!("the main window could not be watched");
            }
        }
        if elevated {
            self.accept_files(events);
        }
    }

    /// Explorer cannot offer files to a window with more rights through OLE, which GPUI uses. The old way still
    /// works, but only for a window that has no OLE target.
    fn accept_files(self, events: Sender<NativeEvent>) {
        // SAFETY: the window belongs to this thread.
        unsafe {
            if let Err(error) = RevokeDragDrop(self.hwnd()) {
                log::warn!("the drop target of the window stays: {error}");
            }
            for message in [WM_DROPFILES, WM_COPYDATA, WM_COPYGLOBALDATA] {
                if let Err(error) = ChangeWindowMessageFilterEx(self.hwnd(), message, MSGFLT_ALLOW, None) {
                    log::warn!("files cannot be dropped on the window: {error}");
                }
            }
            DragAcceptFiles(self.hwnd(), true);
        }
        self.watch_hovering(events);
    }

    /// `WM_DROPFILES` says nothing before the drop. While files are dragged, the program they come from holds the
    /// mouse with a window of one of a few classes, which ordinary selecting and moving does not use.
    fn watch_hovering(self, events: Sender<NativeEvent>) {
        let spawned = thread::Builder::new().name("drag-watch".into()).spawn(move || {
            let mut source = 0;
            let mut hovering = false;
            while !events.is_closed() {
                thread::sleep(Duration::from_millis(if source == 0 { 80 } else { 30 }));
                let now = is_dragging_over(self.hwnd(), &mut source);
                if now != hovering {
                    hovering = now;
                    if events.send_blocking(NativeEvent::Hovering(now)).is_err() {
                        return;
                    }
                }
            }
        });
        if let Err(error) = spawned {
            log::warn!("dragged files are not shown: {error}");
        }
    }

    pub fn is_minimized(self) -> bool {
        // SAFETY: a stale handle only makes the call fail.
        unsafe { IsIconic(self.hwnd()) }.as_bool()
    }

    pub fn hide(self) {
        // SAFETY: as above.
        let _ = unsafe { ShowWindow(self.hwnd(), SW_HIDE) };
    }

    /// Shows the window as it was and brings it to the front.
    pub fn show(self) {
        // SAFETY: as above.
        unsafe {
            let hwnd = self.hwnd();
            if !IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            if IsIconic(hwnd).as_bool() {
                let maximized = placement(hwnd).is_some_and(|placement| placement.flags.contains(WPF_RESTORETOMAXIMIZED));
                let _ = ShowWindow(hwnd, if maximized { SW_MAXIMIZE } else { SW_RESTORE });
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    /// Whether the window is maximized, or will be once it is no longer minimized.
    pub fn is_maximized(self) -> bool {
        placement(self.hwnd()).is_some_and(|placement| {
            placement.showCmd == SW_SHOWMAXIMIZED.0 as u32
                || self.is_minimized() && placement.flags.contains(WPF_RESTORETOMAXIMIZED)
        })
    }

    /// Scales everything in the window. GPUI takes the zoom for a change of the screen's scaling, so text, pictures
    /// and the pointer stay exact.
    /// `least` is the smallest size at 100 %. A window that is smaller at the new zoom grows, within its screen.
    pub fn set_zoom(self, zoom: f32, least: Size<Pixels>) {
        let changed = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let Some(state) = state.as_mut() else { return false };
            std::mem::replace(&mut state.zoom, zoom) != zoom
        });
        if !changed {
            return;
        }
        let mut bounds = RECT::default();
        // SAFETY: the message carries a rectangle that lives until the call returns.
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd()) as usize;
            if GetWindowRect(self.hwnd(), &mut bounds).is_ok() {
                if let Some(info) = monitor_info(self.hwnd()) {
                    let scale = dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32 * zoom;
                    grow(&mut bounds, info.rcWork, |length| (f32::from(length) * scale).round() as i32, least);
                }
                let bounds = LPARAM(&raw const bounds as isize);
                SendMessageW(self.hwnd(), WM_DPICHANGED, Some(WPARAM(dpi | dpi << 16)), Some(bounds));
            }
        }
    }
}

/// Makes a window as large as `least`, but not larger than `area`, and keeps it inside.
fn grow(bounds: &mut RECT, area: RECT, pixels: impl Fn(Pixels) -> i32, least: Size<Pixels>) {
    let fit = |from: &mut i32, to: &mut i32, least: i32, start: i32, end: i32| {
        let length = (*to - *from).max(least);
        if length != *to - *from {
            let length = length.min(end - start);
            *from = (*from).min(end - length).max(start);
            *to = *from + length;
        }
    };
    fit(&mut bounds.left, &mut bounds.right, pixels(least.width), area.left, area.right);
    fit(&mut bounds.top, &mut bounds.bottom, pixels(least.height), area.top, area.bottom);
}

fn placement(hwnd: HWND) -> Option<WINDOWPLACEMENT> {
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: the structure tells its size.
    unsafe { GetWindowPlacement(hwnd, &mut placement) }.ok()?;
    Some(placement)
}

fn monitor_info(hwnd: HWND) -> Option<MONITORINFO> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: the structure tells its size.
    unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) }.as_bool().then_some(info)
}

/// The screen at a point, or the main one: its number, its scaling, and its free area in physical pixels.
pub fn screen_at(point: Option<(i32, i32)>) -> Option<(u64, f32, RECT)> {
    let (x, y) = point.unwrap_or_default();
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut same) = (0, 0);
    // SAFETY: only local values are written.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).as_bool().then_some(())?;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same).ok()?;
        Some((monitor.0 as u64, dpi.max(1) as f32 / USER_DEFAULT_SCREEN_DPI as f32, info.rcWork))
    }
}

fn is_dragging_over(hwnd: HWND, source: &mut u32) -> bool {
    // SAFETY: only local values are written; stale handles make the calls fail.
    unsafe {
        let down = |key: u16| GetAsyncKeyState(key.into()) < 0;
        let held = down(VK_LBUTTON.0) || down(VK_RBUTTON.0);
        if !held || down(VK_ESCAPE.0) || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            *source = 0;
            return false;
        }
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(*source, &mut info).is_err() || info.hwndCapture.is_invalid() {
            *source = 0;
            return false;
        }
        let mut name = [0; 64];
        let length = GetClassNameW(info.hwndCapture, &mut name).max(0) as usize;
        let name = String::from_utf16_lossy(&name[..length]).to_ascii_lowercase();
        if !["clipbrdwndclass", "dragdroptracker", "oledragdroptracker"].contains(&name.as_str()) {
            *source = 0;
            return false;
        }
        let mut process = 0;
        *source = GetWindowThreadProcessId(info.hwndCapture, Some(&mut process));
        let mut pointer = POINT::default();
        if process == GetCurrentProcessId() || GetCursorPos(&mut pointer).is_err() {
            return false;
        }
        GetAncestor(WindowFromPoint(pointer), GA_ROOT) == hwnd
    }
}

/// Reads and ends a drop.
fn dropped(drop: HDROP, hwnd: HWND, zoom: f32) -> Option<NativeEvent> {
    let mut paths = Vec::new();
    let mut at = POINT::default();
    // SAFETY: Windows hands over a valid drop, which is not used after `DragFinish`.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        for index in 0..count.min(MOST_FILES) {
            let mut name = vec![0; DragQueryFileW(drop, index, None) as usize + 1];
            let length = DragQueryFileW(drop, index, Some(&mut name)) as usize;
            let path = PathBuf::from(std::ffi::OsString::from_wide(&name[..length]));
            if path.is_absolute() && !paths.contains(&path) {
                paths.push(path);
            }
        }
        let _ = DragQueryPoint(drop, &mut at);
        DragFinish(drop);
    }
    // SAFETY: a plain query.
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(1) as f32 / USER_DEFAULT_SCREEN_DPI as f32 * zoom;
    let position = point(px(at.x as f32 / scale), px(at.y as f32 / scale));
    (!paths.is_empty()).then_some(NativeEvent::Dropped { paths, position })
}

/// Nothing while the state is being changed, which only a nested message can meet.
fn with_state<R>(read: impl FnOnce(&State) -> R) -> Option<R> {
    STATE.with(|state| state.try_borrow().ok()?.as_ref().map(read))
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    let mut wparam = wparam;
    match message {
        WM_DPICHANGED => {
            let zoom = with_state(|state| state.zoom).unwrap_or(1.);
            let dpi = ((wparam.0 & 0xffff) as f32 * zoom).round() as usize;
            wparam = WPARAM(dpi | dpi << 16);
        }
        WM_DROPFILES => {
            with_state(|state| {
                if let Some(event) = dropped(HDROP(wparam.0 as _), hwnd, state.zoom) {
                    let _ = state.events.try_send(event);
                }
            });
            return LRESULT(0);
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            if let Some(end) = with_state(|state| state.on_session_end) {
                end();
            }
        }
        _ => {}
    }
    // SAFETY: the arguments are those of the message.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    match message {
        // A large zoom must not make the smallest size larger than the screen.
        WM_GETMINMAXINFO => {
            if let Some(info) = monitor_info(hwnd) {
                // SAFETY: the message carries this structure.
                let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                limits.ptMinTrackSize.x = limits.ptMinTrackSize.x.min(info.rcWork.right - info.rcWork.left);
                limits.ptMinTrackSize.y = limits.ptMinTrackSize.y.min(info.rcWork.bottom - info.rcWork.top);
            }
        }
        WM_NCDESTROY => {
            // SAFETY: removes what `attach` added.
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(procedure), SUBCLASS) };
        }
        _ => {}
    }
    result
}

/// Draws the system's own menus and file dialogs of this program dark or light.
pub fn set_dark_menus(dark: bool) {
    /// `uxtheme.dll` exports both functions only by number.
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    // SAFETY: the functions have had these signatures since Windows 10 1903.
    unsafe {
        let Ok(library) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let Some(set) = GetProcAddress(library, PCSTR(SET_PREFERRED_APP_MODE as _)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            set(if dark { FORCE_DARK } else { FORCE_LIGHT });
        }
        if let Some(flush) = GetProcAddress(library, PCSTR(FLUSH_MENU_THEMES as _)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    #[test]
    fn a_window_grows_to_the_smallest_size_within_its_screen() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let grown = |bounds: [i32; 4], scale: f32| {
            let [left, top, right, bottom] = bounds;
            let mut bounds = RECT { left, top, right, bottom };
            grow(&mut bounds, screen, |length| (f32::from(length) * scale) as i32, size(px(1280.), px(760.)));
            [bounds.left, bounds.top, bounds.right, bounds.bottom]
        };
        assert_eq!(grown([100, 50, 1500, 900], 1.), [100, 50, 1500, 900]);
        assert_eq!(grown([900, 500, 1700, 1000], 1.), [640, 280, 1920, 1040]);
        assert_eq!(grown([300, 100, 1600, 900], 1.5), [0, 0, 1920, 1040]);
    }
}
