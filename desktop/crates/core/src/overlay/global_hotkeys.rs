//! Keys that work while another program is in front.
//!
//! ```ignore
//! let hotkey = global_hotkeys::register("Alt+F".parse()?, || window::toggle())?;
//! // Released when `hotkey` is dropped.
//! ```

use std::{
    collections::HashMap,
    fmt,
    str::FromStr,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicI32, Ordering},
        mpsc,
    },
};

use anyhow::{Error, Result, anyhow};
use windows::Win32::{
    Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, LPARAM, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
        },
        WindowsAndMessaging::{GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY},
    },
};

use crate::support::error::coded;

/// A key with modifiers. The text form is Electron's, which the configuration holds: `Alt+F`,
/// `Ctrl + Shift + M`, `Super+F8`, `Alt+num1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Accelerator {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// The virtual key code.
    pub key: u16,
}

/// Keys with a name, the first being the one written.
const NAMED: &[(u16, &[&str])] = &[
    (0x08, &["Backspace"]),
    (0x09, &["Tab"]),
    (0x0D, &["Enter", "Return"]),
    (0x13, &["Pause"]),
    (0x14, &["Capslock"]),
    (0x1B, &["Esc", "Escape"]),
    (0x20, &["Space"]),
    (0x21, &["PageUp"]),
    (0x22, &["PageDown"]),
    (0x23, &["End"]),
    (0x24, &["Home"]),
    (0x25, &["Left", "ArrowLeft"]),
    (0x26, &["Up", "ArrowUp"]),
    (0x27, &["Right", "ArrowRight"]),
    (0x28, &["Down", "ArrowDown"]),
    (0x2C, &["PrintScreen"]),
    (0x2D, &["Insert"]),
    (0x2E, &["Delete"]),
    (0x60, &["num0"]),
    (0x61, &["num1"]),
    (0x62, &["num2"]),
    (0x63, &["num3"]),
    (0x64, &["num4"]),
    (0x65, &["num5"]),
    (0x66, &["num6"]),
    (0x67, &["num7"]),
    (0x68, &["num8"]),
    (0x69, &["num9"]),
    (0x6A, &["nummult"]),
    (0x6B, &["numadd"]),
    (0x6D, &["numsub"]),
    (0x6E, &["numdec"]),
    (0x6F, &["numdiv"]),
    (0x90, &["Numlock"]),
    (0x91, &["Scrolllock"]),
    (0xAD, &["VolumeMute"]),
    (0xAE, &["VolumeDown"]),
    (0xAF, &["VolumeUp"]),
    (0xB0, &["MediaNextTrack"]),
    (0xB1, &["MediaPreviousTrack"]),
    (0xB2, &["MediaStop"]),
    (0xB3, &["MediaPlayPause"]),
];

/// Characters of a US keyboard with the one Shift gives. A shifted character names the same key
/// with Shift held.
const CHARACTERS: &[(u16, char, char)] = &[
    (0x30, '0', ')'),
    (0x31, '1', '!'),
    (0x32, '2', '@'),
    (0x33, '3', '#'),
    (0x34, '4', '$'),
    (0x35, '5', '%'),
    (0x36, '6', '^'),
    (0x37, '7', '&'),
    (0x38, '8', '*'),
    (0x39, '9', '('),
    (0xBA, ';', ':'),
    (0xBB, '=', '+'),
    (0xBC, ',', '<'),
    (0xBD, '-', '_'),
    (0xBE, '.', '>'),
    (0xBF, '/', '?'),
    (0xC0, '`', '~'),
    (0xDB, '[', '{'),
    (0xDC, '\\', '|'),
    (0xDD, ']', '}'),
    (0xDE, '\'', '"'),
];

const F1: u16 = 0x70;

impl Accelerator {
    fn press(&mut self, name: &str) -> Option<()> {
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => {
                self.ctrl = true;
                return Some(());
            }
            "alt" | "option" => {
                self.alt = true;
                return Some(());
            }
            "altgr" => {
                (self.ctrl, self.alt) = (true, true);
                return Some(());
            }
            "shift" => {
                self.shift = true;
                return Some(());
            }
            "super" | "meta" | "win" => {
                self.win = true;
                return Some(());
            }
            _ => {}
        }
        // One key only.
        if self.key != 0 {
            return None;
        }
        let mut letters = lower.chars();
        if let (Some(letter), None) = (letters.next(), letters.next()) {
            if letter.is_ascii_lowercase() {
                self.key = letter.to_ascii_uppercase() as u16;
            } else {
                let (key, _, shifted) = CHARACTERS.iter().find(|row| row.1 == letter || row.2 == letter)?;
                self.key = *key;
                self.shift |= *shifted == letter;
            }
        } else if lower == "plus" {
            (self.key, self.shift) = (0xBB, true);
        } else if let Some(number) = lower.strip_prefix('f').and_then(|digits| digits.parse::<u16>().ok()) {
            self.key = (1..=24).contains(&number).then(|| F1 + number - 1)?;
        } else {
            self.key = NAMED.iter().find(|row| row.1.iter().any(|item| item.eq_ignore_ascii_case(name)))?.0;
        }
        Some(())
    }
}

impl FromStr for Accelerator {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let invalid = || coded(INVALID, crate::t!("desktop.hotkeys.invalid", hotkey = text));
        let mut result = Self::default();
        // The key itself may be `+`.
        let (names, plus) = match text.trim().strip_suffix('+') {
            Some(rest) => (rest.trim_end().trim_end_matches('+'), true),
            None => (text, false),
        };
        for name in names.split('+').map(str::trim) {
            if name.is_empty() && plus {
                continue;
            }
            result.press(name).ok_or_else(invalid)?;
        }
        if plus {
            result.press("plus").ok_or_else(invalid)?;
        }
        if result.key == 0 { Err(invalid()) } else { Ok(result) }
    }
}

impl fmt::Display for Accelerator {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+"), (self.win, "Super+")] {
            if held {
                formatter.write_str(name)?;
            }
        }
        match self.key {
            key @ 0x41..=0x5A => write!(formatter, "{}", key as u8 as char),
            key if (F1..F1 + 24).contains(&key) => write!(formatter, "F{}", key - F1 + 1),
            key => {
                if let Some(row) = CHARACTERS.iter().find(|row| row.0 == key) {
                    write!(formatter, "{}", row.1)
                } else if let Some(row) = NAMED.iter().find(|row| row.0 == key) {
                    formatter.write_str(row.1[0])
                } else {
                    write!(formatter, "0x{key:02X}")
                }
            }
        }
    }
}

/// The code of the error when another program holds the key.
pub const TAKEN: &str = "hotkeyTaken";
/// The code of the error when the text names no key.
pub const INVALID: &str = "hotkeyInvalid";

type Action = Arc<dyn Fn() + Send + Sync>;

enum Request {
    Register { id: i32, accelerator: Accelerator, action: Action, reply: mpsc::Sender<windows::core::Result<()>> },
    Release { id: i32 },
}

/// The thread that owns the hotkeys: Windows delivers them to the message queue of the thread
/// that registered them, and only that thread can release them.
struct Service {
    thread: u32,
    requests: Mutex<mpsc::Sender<Request>>,
}

impl Service {
    fn get() -> Option<&'static Self> {
        static SERVICE: OnceLock<Option<Service>> = OnceLock::new();
        SERVICE.get_or_init(Self::start).as_ref()
    }

    fn start() -> Option<Self> {
        let (requests, receiver) = mpsc::channel();
        let (ready, thread) = mpsc::channel();
        crate::task::detach("global hotkeys", move || {
            let mut message = MSG::default();
            // SAFETY: plain calls on this thread's own queue. The first one creates the queue, so
            // messages posted after `ready` arrive.
            unsafe {
                let _ = PeekMessageW(&mut message, None, WM_APP, WM_APP, PM_NOREMOVE);
                let _ = ready.send(GetCurrentThreadId());
                let mut actions = HashMap::new();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    match message.message {
                        WM_APP => receiver.try_iter().for_each(|request| serve(request, &mut actions)),
                        WM_HOTKEY => {
                            if let Some(action) = actions.get(&(message.wParam.0 as i32)) {
                                action();
                            }
                        }
                        _ => {}
                    }
                }
            }
        });
        Some(Self { thread: thread.recv().ok()?, requests: Mutex::new(requests) })
    }

    fn send(&self, request: Request) {
        let requests = self.requests.lock().unwrap_or_else(PoisonError::into_inner);
        if requests.send(request).is_ok() {
            // SAFETY: the thread and its queue live as long as the process.
            let _ = unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
        }
    }
}

fn serve(request: Request, actions: &mut HashMap<i32, Action>) {
    match request {
        Request::Register { id, accelerator, action, reply } => {
            let modifiers = [
                (accelerator.ctrl, MOD_CONTROL),
                (accelerator.alt, MOD_ALT),
                (accelerator.shift, MOD_SHIFT),
                (accelerator.win, MOD_WIN),
            ]
            .into_iter()
            .filter(|item| item.0)
            .fold(HOT_KEY_MODIFIERS(MOD_NOREPEAT.0), |all, item| all | item.1);
            // SAFETY: a hotkey without a window goes to this thread's queue.
            let result = unsafe { RegisterHotKey(None, id, modifiers, accelerator.key.into()) };
            if result.is_ok() {
                actions.insert(id, action);
            }
            let _ = reply.send(result);
        }
        Request::Release { id } => {
            if actions.remove(&id).is_some() {
                // SAFETY: registered by this thread.
                let _ = unsafe { UnregisterHotKey(None, id) };
            }
        }
    }
}

/// A registered key. Dropping it gives the key back.
#[must_use = "the hotkey is released when the registration is dropped"]
#[derive(Debug)]
pub struct Registration {
    id: i32,
    pub accelerator: Accelerator,
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(service) = Service::get() {
            service.send(Request::Release { id: self.id });
        }
    }
}

/// Takes a key for the whole system. `action` runs on the hotkey thread and must return quickly;
/// while it runs this process may bring its own window to the front.
pub fn register(accelerator: Accelerator, action: impl Fn() + Send + Sync + 'static) -> Result<Registration> {
    static NEXT: AtomicI32 = AtomicI32::new(1);
    let service = Service::get().ok_or_else(|| anyhow!("the hotkey thread did not start"))?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (reply, answer) = mpsc::channel();
    service.send(Request::Register { id, accelerator, action: Arc::new(action), reply });
    match answer.recv()? {
        Ok(()) => Ok(Registration { id, accelerator }),
        Err(error) if error.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() => {
            Err(coded(TAKEN, crate::t!("desktop.hotkeys.taken", hotkey = accelerator)))
        }
        Err(error) => Err(Error::from(error).context(crate::t!("desktop.hotkeys.failed", hotkey = accelerator))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::error::error_code;
    use std::time::Duration;

    #[test]
    fn text_forms_are_electrons() {
        for (text, written) in [
            ("Alt+F", "Alt+F"),
            (" ctrl + shift + m ", "Ctrl+Shift+M"),
            ("Shift+Super+f8", "Shift+Super+F8"),
            ("CommandOrControl+ArrowUp", "Ctrl+Up"),
            ("Alt+num1", "Alt+num1"),
            ("Ctrl+?", "Ctrl+Shift+/"),
            ("Ctrl+Plus", "Ctrl+Shift+="),
            ("Ctrl++", "Ctrl+Shift+="),
            ("Ctrl + +", "Ctrl+Shift+="),
            ("Alt+`", "Alt+`"),
            ("F24", "F24"),
        ] {
            let accelerator: Accelerator = text.parse().unwrap();
            assert_eq!(accelerator.to_string(), written, "{text}");
            assert_eq!(written.parse::<Accelerator>().unwrap(), accelerator);
        }
        for text in ["", "Ctrl", "Ctrl+Shift", "Alt+F25", "Alt+A+B", "Alt+Unidentified", "+A"] {
            assert_eq!(error_code(&text.parse::<Accelerator>().unwrap_err()), Some(INVALID), "{text}");
        }
    }

    #[test]
    fn a_taken_key_is_reported_and_free_again_after_release() {
        let (pressed, presses) = mpsc::channel();
        // Another run of the tests may hold one.
        let first = (13..=24)
            .find_map(|key| {
                let pressed = pressed.clone();
                register(format!("Ctrl+Alt+Shift+F{key}").parse().unwrap(), move || pressed.send(()).unwrap()).ok()
            })
            .unwrap();
        let accelerator = first.accelerator;
        let error = register(accelerator, || {}).unwrap_err();
        assert_eq!(error_code(&error), Some(TAKEN));
        assert!(error.to_string().contains(&accelerator.to_string()), "{error}");
        let thread = Service::get().unwrap().thread;
        // SAFETY: what Windows posts when the key goes down.
        unsafe { PostThreadMessageW(thread, WM_HOTKEY, WPARAM(first.id as usize), LPARAM(0)) }.unwrap();
        presses.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(first);
        drop(register(accelerator, || {}).unwrap());
    }
}
