//! The icon and its menu, on a thread of their own.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError, mpsc},
};

use anyhow::{Context, Result, anyhow};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, GetDC, GetDeviceCaps, GetMonitorInfoW,
            HBITMAP, LOGPIXELSX, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PtInRect, ReleaseDC,
        },
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI,
                SetThreadDpiAwarenessContext,
            },
            Shell::{
                ABM_GETTASKBARPOS, APPBARDATA, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, SHAppBarMessage, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, ChangeWindowMessageFilterEx, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
                DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetMessageW, HICON, InsertMenuItemW, LR_DEFAULTCOLOR,
                MENUITEMINFOW, MF_SEPARATOR, MIIM_BITMAP, MIIM_ID, MIIM_STRING, MSG, MSGFLT_ALLOW, PostMessageW, PostQuitMessage,
                RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, TPMPARAMS, TPM_BOTTOMALIGN, TPM_NONOTIFY,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY,
                WM_DISPLAYCHANGE, WM_LBUTTONDBLCLK, WM_NULL, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCSTR, PCWSTR, PWSTR, w},
};

use super::glyph::Glyph;
use crate::system::registry::{self, Hive};

const CLASS: PCWSTR = w!("QAQR.Tray");
const ICON_ID: u32 = 1;
const WM_ICON: u32 = WM_APP + 1;
const WM_UPDATE: u32 = WM_APP + 2;
/// The icon was chosen with the keyboard, `NIN_SELECT | NINF_KEY`.
const NIN_KEYSELECT: u32 = 0x401;

/// What the icon looks like, in a form that can go to another process.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Description {
    pub tooltip: String,
    /// An `.ico` file in Base64.
    pub icon: String,
    pub entries: Vec<Entry>,
    pub dark: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(super) enum Entry {
    Item { label: String, glyph: Option<Glyph> },
    Separator,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(super) enum Event {
    Ready,
    /// The icon itself was opened.
    Open,
    /// An entry of the menu, by its place in the list.
    Item { index: usize },
}

type Shared = Arc<Mutex<Description>>;

/// The running icon. Dropping it takes the icon away.
pub(super) struct Icon {
    window: isize,
    shared: Shared,
}

impl Icon {
    pub fn show(description: Description, events: impl Fn(Event) + Send + 'static) -> Result<Self> {
        let shared: Shared = Arc::new(Mutex::new(description));
        let (sender, ready) = mpsc::channel();
        let state = shared.clone();
        std::thread::Builder::new().name("tray".into()).spawn(move || run(state, Box::new(events), &sender))?;
        let window = ready.recv().map_err(|_| anyhow!("the tray thread ended"))??;
        Ok(Self { window, shared })
    }

    pub fn update(&self, description: Description) {
        *self.shared.lock().unwrap_or_else(PoisonError::into_inner) = description;
        self.post(WM_UPDATE, 0, 0);
    }

    fn post(&self, message: u32, first: usize, second: isize) {
        // SAFETY: a window that is gone only makes the call fail.
        let _ = unsafe { PostMessageW(Some(HWND(self.window as *mut _)), message, WPARAM(first), LPARAM(second)) };
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        self.post(WM_CLOSE, 0, 0);
    }
}

struct State {
    shared: Shared,
    events: Box<dyn Fn(Event)>,
    image: RefCell<Option<Image>>,
    /// Sent to every window when Explorer started again and knows no icons any more.
    taskbar_created: u32,
}

struct Image(HICON);

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: the icon is this value's own.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn run(shared: Shared, events: Box<dyn Fn(Event)>, ready: &mpsc::Sender<Result<isize>>) {
    // SAFETY: the window belongs to this thread, which handles its messages until it is destroyed.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        let create = || -> Result<HWND> {
            let module = GetModuleHandleW(None)?;
            // Fails when an earlier icon of this process registered it, which is fine.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(receive), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
            // Not a message-only window: those do not hear that Explorer started again.
            let title = HSTRING::from(crate::APP_NAME);
            let window = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, &title, WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None)?;
            // Explorer has fewer rights than a manager that runs as administrator.
            for message in [taskbar_created, WM_ICON] {
                let _ = ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, None);
            }
            Ok(window)
        };
        let window = match create() {
            Ok(window) => window,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        let state = Rc::new(State { shared, events, image: RefCell::new(None), taskbar_created });
        STATE.with(|slot| *slot.borrow_mut() = Some(state.clone()));
        state.place(window);
        let _ = ready.send(Ok(window.0 as isize));
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        STATE.with(|slot| slot.borrow_mut().take());
    }
}

unsafe extern "system" fn receive(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
    // The menu handles messages while it is open, so the state is never borrowed for longer.
    let state = STATE.with(|slot| slot.borrow().clone());
    if let Some(state) = state {
        match message {
            WM_ICON => {
                match (second.0 as u32) & 0xffff {
                    WM_LBUTTONDBLCLK | NIN_KEYSELECT => (state.events)(Event::Open),
                    WM_CONTEXTMENU => {
                        let place = POINT { x: i32::from(first.0 as i16), y: i32::from((first.0 >> 16) as i16) };
                        match state.choose(window, place) {
                            Ok(Some(index)) => (state.events)(Event::Item { index }),
                            Ok(None) => {}
                            Err(error) => log::warn!("tray menu: {error:#}"),
                        }
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
            // The size of the icon may be another one now.
            WM_UPDATE | WM_DISPLAYCHANGE => {
                state.place(window);
                return LRESULT(0);
            }
            WM_DESTROY => {
                // SAFETY: the structure outlives the call.
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(window));
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }
            message if message == state.taskbar_created => {
                state.place(window);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    // SAFETY: passes the message on as it came; closing destroys the window.
    unsafe {
        if message == WM_CLOSE {
            let _ = DestroyWindow(window);
            return LRESULT(0);
        }
        DefWindowProcW(window, message, first, second)
    }
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: ICON_ID, ..Default::default() }
}

impl State {
    fn description(&self) -> Description {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Adds the icon or brings it up to date.
    fn place(&self, window: HWND) {
        let description = self.description();
        let mut data = icon_data(window);
        data.uFlags = NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_ICON;
        // The last place stays zero and ends the text.
        for (unit, letter) in data.szTip[..127].iter_mut().zip(description.tooltip.encode_utf16()) {
            *unit = letter;
        }
        match load_icon(&description.icon) {
            Ok(image) => {
                data.uFlags |= NIF_ICON;
                data.hIcon = image.0;
                // Windows keeps a copy; the former one is released only now.
                *self.image.borrow_mut() = Some(image);
            }
            Err(error) => log::warn!("tray icon: {error:#}"),
        }
        // SAFETY: the structure and the icon outlive the calls.
        unsafe {
            if Shell_NotifyIconW(NIM_MODIFY, &data).as_bool() {
                return;
            }
            if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                // Explorer is not ready; it announces itself when it is.
                log::warn!("the tray icon was not added yet");
                return;
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
    }

    /// Shows the menu and waits for a choice.
    fn choose(&self, window: HWND, place: POINT) -> Result<Option<usize>> {
        let description = self.description();
        apply_theme(description.dark);
        let size = (16 * dpi_at(place) / 96).max(16) as usize;
        let color = if description.dark { [176, 174, 187] } else { [91, 89, 102] };
        let menu = Menu::new(&description.entries, size, color)?;
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        let params = taskbar_at(place).map(|rect| TPMPARAMS { cbSize: size_of::<TPMPARAMS>() as u32, rcExclude: rect });
        // SAFETY: the menu and its positioning parameters live until the call returns.
        let chosen = unsafe {
            // Without the foreground the menu would stay open when the user clicks elsewhere.
            let _ = SetForegroundWindow(window);
            let chosen = TrackPopupMenuEx(menu.handle, flags.0, place.x, place.y, window, params.as_ref().map(std::ptr::from_ref));
            let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
            chosen.0
        };
        Ok(usize::try_from(chosen).ok().and_then(|id| id.checked_sub(1)))
    }
}

/// Keep the menu clear of the taskbar even when Explorer brings it back to the front.
fn taskbar_at(place: POINT) -> Option<RECT> {
    let mut bar = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: both structures are sized and live for the duration of the calls.
    unsafe {
        if SHAppBarMessage(ABM_GETTASKBARPOS, &mut bar) != 0 && PtInRect(&bar.rc, place).as_bool() {
            return Some(bar.rc);
        }
        // The shell reports only the system taskbar. A second screen can reserve its own strip.
        GetMonitorInfoW(MonitorFromPoint(place, MONITOR_DEFAULTTONEAREST), &mut screen).as_bool().then_some(())?;
    }
    let top = screen.rcWork.bottom;
    (place.y >= top && top < screen.rcMonitor.bottom).then_some(RECT { top, ..screen.rcMonitor })
}

struct Menu {
    handle: windows::Win32::UI::WindowsAndMessaging::HMENU,
    images: Vec<HBITMAP>,
}

impl Menu {
    fn new(entries: &[Entry], size: usize, color: [u8; 3]) -> Result<Self> {
        // SAFETY: everything made here is released when the value is dropped, and Windows copies the texts.
        unsafe {
            let mut menu = Self { handle: CreatePopupMenu()?, images: Vec::new() };
            for (index, entry) in entries.iter().enumerate() {
                let Entry::Item { label, glyph } = entry else {
                    AppendMenuW(menu.handle, MF_SEPARATOR, 0, PCWSTR::null())?;
                    continue;
                };
                let mut text: Vec<u16> = label.replace('&', "&&").encode_utf16().chain([0]).collect();
                let mut info = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_ID | MIIM_STRING,
                    wID: index as u32 + 1,
                    dwTypeData: PWSTR(text.as_mut_ptr()),
                    ..Default::default()
                };
                if let Some(glyph) = glyph {
                    let image = bitmap(&glyph.pixels(size, color), size)?;
                    menu.images.push(image);
                    info.fMask |= MIIM_BITMAP;
                    info.hbmpItem = image;
                }
                InsertMenuItemW(menu.handle, index as u32, true, &info)?;
            }
            Ok(menu)
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the menu and its images are this value's own.
        unsafe {
            let _ = DestroyMenu(self.handle);
            for image in &self.images {
                let _ = DeleteObject((*image).into());
            }
        }
    }
}

fn bitmap(pixels: &[u32], size: usize) -> Result<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            // Rows from top to bottom.
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut target = std::ptr::null_mut();
    // SAFETY: Windows allocates `size * size` pixels of four bytes, exactly what is copied.
    unsafe {
        let image = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut target, None, 0)?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), target.cast(), pixels.len());
        Ok(image)
    }
}

fn dpi_at(place: POINT) -> u32 {
    let (mut x, mut y) = (0, 0);
    // SAFETY: the two numbers outlive the call; the device context is released.
    unsafe {
        if GetDpiForMonitor(MonitorFromPoint(place, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut x, &mut y).is_ok() && x > 0 {
            return x;
        }
        let screen = GetDC(None);
        let dpi = GetDeviceCaps(Some(screen), LOGPIXELSX);
        ReleaseDC(None, screen);
        dpi.max(96) as u32
    }
}

/// The picture of an `.ico` file that fits the taskbar best.
fn load_icon(encoded: &str) -> Result<Image> {
    // The taskbar with the icons is on the first screen.
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi_at(POINT::default())) }.max(16);
    let file = BASE64_STANDARD.decode(encoded)?;
    let picture = picture(&file, size as u32).context("not an icon file")?;
    // SAFETY: the slice holds one whole picture.
    Ok(Image(unsafe { CreateIconFromResourceEx(picture, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR) }?))
}

/// The smallest picture that is large enough, or the largest one.
fn picture(file: &[u8], wanted: u32) -> Option<&[u8]> {
    let number = |at: usize, length: usize| Some(file.get(at..at + length)?.iter().rev().fold(0, |sum, byte| sum << 8 | *byte as usize));
    if number(0, 4)? != 0x0001_0000 {
        return None;
    }
    let mut pictures = Vec::new();
    for index in 0..number(4, 2)? {
        let entry = 6 + index * 16;
        let width = match number(entry, 1)? as u32 {
            0 => 256,
            width => width,
        };
        let (length, start) = (number(entry + 8, 4)?, number(entry + 12, 4)?);
        pictures.push((width, file.get(start..start.checked_add(length)?)?));
    }
    let fitting = pictures.iter().filter(|picture| picture.0 >= wanted).min_by_key(|picture| picture.0);
    fitting.or_else(|| pictures.iter().max_by_key(|picture| picture.0)).map(|picture| picture.1)
}

/// Dark menus have no public switch. These two functions exist by number only, since 1903.
fn apply_theme(dark: bool) {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    let build = registry::string(Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber");
    if build.and_then(|build| build.parse::<u32>().ok()).is_none_or(|build| build < 18362) {
        return;
    }
    // SAFETY: the signatures are the ones these functions have had since that version.
    unsafe {
        let Ok(library) = LoadLibraryExW(&HSTRING::from("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let function = |number: usize| GetProcAddress(library, PCSTR(number as *const u8));
        let (Some(set_mode), Some(flush)) = (function(SET_PREFERRED_APP_MODE), function(FLUSH_MENU_THEMES)) else { return };
        let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        let (force_dark, force_light) = (2, 3);
        set_mode(if dark { force_dark } else { force_light });
        flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon_file(sizes: &[u8]) -> Vec<u8> {
        let mut file = vec![0, 0, 1, 0, sizes.len() as u8, 0];
        for (index, size) in sizes.iter().enumerate() {
            let start = (6 + sizes.len() * 16 + index) as u32;
            file.extend([*size, *size, 0, 0, 1, 0, 32, 0, 1, 0, 0, 0]);
            file.extend(start.to_le_bytes());
        }
        file.extend(sizes);
        file
    }

    #[test]
    fn the_picture_that_fits_is_taken() {
        let file = icon_file(&[16, 48, 32, 0]);
        for (wanted, expected) in [(16, 16), (20, 32), (32, 32), (40, 48), (64, 0), (300, 0)] {
            assert_eq!(picture(&file, wanted), Some([expected].as_slice()), "{wanted}");
        }
        assert_eq!(picture(&file[..40], 16), None);
        assert_eq!(picture(b"GIF89a", 16), None);
        assert_eq!(picture(&[], 16), None);
    }

    #[test]
    fn a_menu_is_made_of_its_entries() {
        let entries = [
            Entry::Item { label: "显示窗口".into(), glyph: Some(Glyph::Window) },
            Entry::Separator,
            Entry::Item { label: "A & B".into(), glyph: None },
        ];
        let menu = Menu::new(&entries, 24, [0, 0, 0]).unwrap();
        assert_eq!(unsafe { windows::Win32::UI::WindowsAndMessaging::GetMenuItemCount(Some(menu.handle)) }, 3);
        assert_eq!(menu.images.len(), 1);
    }

    /// Shows an icon for a moment, so it runs only on request.
    #[test]
    #[ignore = "adds an icon to the taskbar"]
    fn the_icon_reports_a_double_click_and_goes_away() {
        let icon = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/icon/icon.ico")).unwrap();
        let description = Description { tooltip: crate::APP_NAME.into(), icon: BASE64_STANDARD.encode(icon), entries: Vec::new(), dark: true };
        let (sender, events) = mpsc::channel();
        let icon = Icon::show(description.clone(), move |event| sender.send(event).unwrap()).unwrap();
        icon.post(WM_ICON, 0, WM_LBUTTONDBLCLK as isize);
        let wait = std::time::Duration::from_secs(5);
        assert_eq!(events.recv_timeout(wait).unwrap(), Event::Open);
        icon.update(Description { tooltip: "2".into(), ..description });
        icon.post(WM_ICON, 0, NIN_KEYSELECT as isize);
        assert_eq!(events.recv_timeout(wait).unwrap(), Event::Open);
        drop(icon);
        assert!(events.recv_timeout(wait).is_err());
    }
}
