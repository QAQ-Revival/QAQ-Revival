//! One manager per profile. A second start wakes the first one and ends.
//!
//! ```ignore
//! let _lock = match single_instance::claim()? {
//!     Claim::First(lock) => lock,
//!     Claim::Running => return Ok(()),
//! };
//! let _wake = SECOND_START.listen(|start| activate_main_window());
//! ```

use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::mpsc,
};

use anyhow::{Context, Result, anyhow};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateMutexW, GetCurrentThreadId},
        },
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DispatchMessageW,
            FindWindowExW, GetMessageW, GetWindowThreadProcessId, HWND_MESSAGE, MSG, MSGFLT_ALLOW, PostThreadMessageW,
            RegisterClassW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WM_QUIT, WNDCLASSW,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::support::{events::Topic, hash, paths};

/// Another start of the manager ended because this one runs. Bring the window to the front.
pub static SECOND_START: Topic<SecondStart> = Topic::new();

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecondStart {
    /// Without the program itself.
    pub arguments: Vec<OsString>,
    pub folder: PathBuf,
}

pub enum Claim {
    /// Keep the lock until the manager ends.
    First(Lock),
    /// A manager runs with this profile and was told to show itself.
    Running,
}

const CLASS: PCWSTR = w!("QAQR.SingleInstance");
/// What the copied data is, so that nothing else is taken for a start.
const START: usize = 0x5141_5152;

/// Held by the manager that runs. Dropping it lets another one start.
pub struct Lock {
    _mutex: Mutex,
    thread: u32,
}

struct Mutex(HANDLE);

// SAFETY: a handle may be closed on any thread; ownership of the mutex itself is not used.
unsafe impl Send for Mutex {}

impl Drop for Mutex {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: at worst the thread is gone already.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

/// Takes the profile for this process, or wakes the manager that has it. The Electron manager
/// counts too: both would write the same files.
pub fn claim() -> Result<Claim> {
    let start = SecondStart { arguments: std::env::args_os().skip(1).collect(), folder: std::env::current_dir().unwrap_or_default() };
    claim_profile(paths::profile_dir(), &start)
}

fn claim_profile(profile: &Path, start: &SecondStart) -> Result<Claim> {
    let name = hash::sha256(paths::comparable(profile))[..32].to_owned();
    // SAFETY: the name lives until after the call. A mutex that exists is returned open.
    let (mutex, exists) = unsafe {
        let mutex = CreateMutexW(None, false, &HSTRING::from(format!("Local\\QAQR-{name}")));
        (mutex, GetLastError() == ERROR_ALREADY_EXISTS)
    };
    // Access is denied when the manager that runs is elevated and this process is not.
    let mutex = match mutex {
        Ok(mutex) => Some(Mutex(mutex)).filter(|_| !exists),
        Err(error) if error.code() == windows::Win32::Foundation::E_ACCESSDENIED => None,
        Err(error) => return Err(error).context("CreateMutex"),
    };
    let Some(mutex) = mutex else {
        wake(&name, start);
        return Ok(Claim::Running);
    };
    if wake_electron(profile, start) {
        return Ok(Claim::Running);
    }
    let (sender, ready) = mpsc::channel();
    std::thread::Builder::new().name("single-instance".into()).spawn(move || listen(&name, &sender))?;
    let thread = ready.recv().map_err(|_| anyhow!("single-instance"))??;
    Ok(Claim::First(Lock { _mutex: mutex, thread }))
}

fn find(class: PCWSTR, title: &HSTRING) -> Option<HWND> {
    // SAFETY: both strings are terminated and live until after the call.
    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, class, title) }.ok().filter(|window| !window.is_invalid())
}

fn send(window: HWND, kind: usize, data: &[u8]) -> bool {
    let copy = COPYDATASTRUCT { dwData: kind, cbData: data.len() as u32, lpData: data.as_ptr().cast_mut().cast() };
    let mut pid = 0;
    let mut answer = 0;
    // SAFETY: the data lives until the receiver has answered or the call gave up.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        // This process was started by the user, so it may hand over the right to come to the front.
        let _ = AllowSetForegroundWindow(pid);
        let data = LPARAM((&raw const copy) as isize);
        SendMessageTimeoutW(window, WM_COPYDATA, WPARAM(0), data, SMTO_ABORTIFHUNG, 5000, Some(&mut answer)).0 != 0
    }
}

fn wake(name: &str, start: &SecondStart) {
    // The first manager may have taken the profile a moment ago and not listen yet.
    for _ in 0..20 {
        if let Some(window) = find(CLASS, &HSTRING::from(name)) {
            if !send(window, START, &encode(start)) {
                log::warn!("the running manager did not answer");
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    log::warn!("the running manager has no window to wake");
}

/// Chromium's own lock: a message window named after the profile, which takes
/// `START\0<folder>\0<command line>` in UTF-16.
fn wake_electron(profile: &Path, start: &SecondStart) -> bool {
    let Some(window) = find(w!("Chrome_MessageWindow"), &HSTRING::from(profile)) else { return false };
    let mut text: Vec<u16> = "START\0".encode_utf16().chain(start.folder.as_os_str().encode_wide()).chain([0]).collect();
    let program = std::env::current_exe().unwrap_or_default();
    text.extend(crate::system::launch::quote_argument(&program.to_string_lossy()).encode_utf16().chain([0]));
    let bytes: Vec<u8> = text.into_iter().flat_map(u16::to_le_bytes).collect();
    send(window, 0, &bytes)
}

/// The folder and the arguments, each ending with a zero.
fn encode(start: &SecondStart) -> Vec<u8> {
    let texts = std::iter::once(start.folder.as_os_str()).chain(start.arguments.iter().map(OsString::as_os_str));
    texts.flat_map(|text| text.encode_wide().chain([0]).collect::<Vec<_>>()).flat_map(u16::to_le_bytes).collect()
}

fn decode(bytes: &[u8]) -> SecondStart {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    let mut texts: Vec<OsString> = units.split(|unit| *unit == 0).map(OsString::from_wide).collect();
    texts.pop();
    let mut texts = texts.into_iter();
    SecondStart { folder: texts.next().unwrap_or_default().into(), arguments: texts.collect() }
}

unsafe extern "system" fn receive(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
    if message == WM_COPYDATA {
        // SAFETY: Windows copied the structure and its data into this process for the call.
        let copy = unsafe { &*(second.0 as *const COPYDATASTRUCT) };
        if copy.dwData == START && !copy.lpData.is_null() {
            let start = decode(unsafe { std::slice::from_raw_parts(copy.lpData.cast(), copy.cbData as usize) });
            // The other process waits for the answer, not for the window.
            crate::task::detach("second-start", move || SECOND_START.emit(start));
            return LRESULT(1);
        }
    }
    unsafe { DefWindowProcW(window, message, first, second) }
}

fn listen(name: &str, ready: &mpsc::Sender<Result<u32>>) {
    // SAFETY: the window belongs to this thread, which handles its messages until it ends.
    unsafe {
        let create = || -> Result<()> {
            let module = GetModuleHandleW(None)?;
            // Registering again for another profile of the same process fails, which is fine.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(receive), hInstance: module.into(), lpszClassName: CLASS, ..Default::default() });
            let title = HSTRING::from(name);
            let window = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, &title, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None)?;
            // A start without administrator rights has to reach a manager that has them.
            ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, None)?;
            Ok(())
        };
        let created = create();
        let works = created.is_ok();
        let _ = ready.send(created.map(|()| GetCurrentThreadId()));
        let mut message = MSG::default();
        while works && GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_second_start_wakes_the_first_and_a_free_profile_can_be_taken_again() {
        let folder = tempfile::tempdir().unwrap();
        let profile = folder.path().join("档案");
        let start = SecondStart { arguments: vec!["--open".into(), "a \"b\" 女主".into(), "".into()], folder: "C:\\用户".into() };
        let (sender, starts) = mpsc::channel();
        let _subscription = SECOND_START.listen(move |start| sender.send(start.clone()).unwrap());
        let Claim::First(lock) = claim_profile(&profile, &start).unwrap() else { panic!("the profile is free") };
        assert!(matches!(claim_profile(&profile, &start).unwrap(), Claim::Running));
        assert_eq!(starts.recv_timeout(Duration::from_secs(10)).unwrap(), start);
        assert!(matches!(claim_profile(&folder.path().join("other"), &start).unwrap(), Claim::First(_)));
        drop(lock);
        assert!(matches!(claim_profile(&profile, &start).unwrap(), Claim::First(_)));
    }
}
