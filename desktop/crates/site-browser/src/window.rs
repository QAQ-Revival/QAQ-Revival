//! The window around the pages.

use anyhow::Result;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{COLOR_WINDOW, HBRUSH},
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetClientRect, GetSystemMetrics,
                GetWindowLongPtrW, IDC_ARROW, LoadCursorW, LoadIconW, PostMessageW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN,
                SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
                ShowWindow, WINDOW_EX_STYLE, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_DPICHANGED, WM_SIZE, WNDCLASSW,
                WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
            },
        },
    },
    core::{BOOL, HSTRING, PCWSTR, w},
};

/// What the window tells its content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Resized,
    Activated,
    CloseRequested,
    /// Something waits in a channel.
    Woken,
}

type Handler = Box<dyn Fn(Notice)>;

const WAKE: u32 = WM_APP + 1;

/// Asks the window from any thread to look at its channels.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(self) {
        // SAFETY: posting to a window that is gone only fails.
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as _)), WAKE, WPARAM(0), LPARAM(0)) };
    }
}

pub struct Window {
    pub handle: HWND,
}

impl Window {
    pub fn new(title: &str) -> Result<Self> {
        // SAFETY: plain window calls on the thread that owns the window; the texts outlive the calls.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                // The program's own icon is resource 1.
                hIcon: LoadIconW(Some(instance.into()), PCWSTR(1 as _)).unwrap_or_default(),
                hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as _),
                lpszClassName: w!("QaqrSiteBrowser"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let handle = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class.lpszClassName,
                &HSTRING::from(title),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let dpi = GetDpiForSystem().max(96) as i32;
            let (screen_width, screen_height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let width = (1100 * dpi / 96).min(screen_width * 9 / 10);
            let height = (820 * dpi / 96).min(screen_height * 9 / 10);
            let (left, top) = ((screen_width - width) / 2, (screen_height - height) / 2);
            SetWindowPos(handle, None, left, top, width, height, SWP_NOZORDER | SWP_NOACTIVATE)?;
            Ok(Self { handle })
        }
    }

    /// Registers who hears of the window. Call it once, before showing it.
    pub fn listen(&self, handler: impl Fn(Notice) + 'static) {
        let handler: Box<Handler> = Box::new(Box::new(handler));
        // SAFETY: the box is leaked on purpose: the window lives as long as the program.
        unsafe { SetWindowLongPtrW(self.handle, GWLP_USERDATA, Box::into_raw(handler) as isize) };
    }

    pub fn waker(&self) -> Waker {
        Waker(self.handle.0 as isize)
    }

    pub fn show(&self) {
        let dark = BOOL::from(is_dark());
        // SAFETY: the attribute is read during the call.
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.handle,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_of::<BOOL>() as u32,
            );
            let _ = ShowWindow(self.handle, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(self.handle);
        }
    }

    pub fn hide(&self) {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { ShowWindow(self.handle, SW_HIDE) };
    }

    pub fn client_area(&self) -> RECT {
        let mut area = RECT::default();
        // SAFETY: `area` outlives the call.
        let _ = unsafe { GetClientRect(self.handle, &mut area) };
        area
    }
}

/// Windows' setting for the look of programs, which the bar follows too.
fn is_dark() -> bool {
    let (mut value, mut size) = (1_u32, size_of::<u32>() as u32);
    // SAFETY: the value and its size outlive the call.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && value == 0
}

extern "system" fn procedure(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    // SAFETY: the pointer in the window is the one `listen` stored, or null; it is never freed.
    unsafe {
        let notify = |notice| {
            let handler = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Handler;
            if let Some(handler) = handler.as_ref() {
                handler(notice);
            }
        };
        match message {
            WM_SIZE => notify(Notice::Resized),
            WM_ACTIVATE if wide.0 & 0xffff != 0 => notify(Notice::Activated),
            WM_DPICHANGED => {
                if let Some(area) = (long.0 as *const RECT).as_ref() {
                    let (width, height) = (area.right - area.left, area.bottom - area.top);
                    let _ = SetWindowPos(window, None, area.left, area.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                return LRESULT(0);
            }
            WM_CLOSE => {
                notify(Notice::CloseRequested);
                return LRESULT(0);
            }
            WAKE => {
                notify(Notice::Woken);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(window, message, wide, long)
    }
}
