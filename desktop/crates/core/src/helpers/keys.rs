//! Presses keys for the game.
//!
//! Windows drops keys that a program sends to the window of a program with more rights, without
//! an error. When the window in front is one of those, a copy of this program with administrator
//! rights presses the keys instead. It is started once, stays until the manager ends and takes
//! its orders from the manager's pipe.
//!
//! ```text
//! --helper keys f10
//! --helper keys hotkey <HotkeyPayload as base64url JSON>
//! --helper keys serve <pipe>     reads the two orders above from the pipe, one a line,
//!                                and answers each with `ok` or the reason it failed
//! ```

use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    os::windows::io::{AsRawHandle, FromRawHandle},
    path::Path,
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{
    Engine as _, alphabet,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, HANDLE},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
                PIPE_NOWAIT, PIPE_REJECT_REMOTE_CLIENTS, PIPE_WAIT, SetNamedPipeHandleState,
            },
            Threading::{
                GetCurrentProcess, GetProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
            },
        },
        UI::{
            Input::KeyboardAndMouse::{KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, keybd_event},
            Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SW_HIDE},
        },
    },
    core::{HSTRING, PWSTR, w},
};

use crate::{
    overlay::hotkey_expression::{Device, HotkeyPayload},
    support::paths,
};

const F10: u8 = 0x79;

/// How long keys are held. The gaps let a game that reads the keyboard once a frame see the
/// modifiers before the key.
struct Timing {
    between: Duration,
    hold: Duration,
}

const RELOAD: Timing = Timing { between: Duration::ZERO, hold: Duration::from_millis(25) };
const CHORD: Timing = Timing { between: Duration::from_millis(4), hold: Duration::from_millis(18) };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Down(u8),
    Up(u8),
    Wait(Duration),
}

/// Presses the keys in order and lets them go in reverse.
fn play(keys: &[u8], timing: &Timing, mut act: impl FnMut(Step)) {
    let pause = |act: &mut dyn FnMut(Step)| {
        if !timing.between.is_zero() {
            act(Step::Wait(timing.between));
        }
    };
    for key in keys {
        act(Step::Down(*key));
        pause(&mut act);
    }
    act(Step::Wait(timing.hold));
    for key in keys.iter().rev() {
        act(Step::Up(*key));
        pause(&mut act);
    }
}

fn send(keys: &[u8], timing: &Timing) {
    play(keys, timing, |step| {
        // SAFETY: no pointers involved.
        let emit = |key, flags| unsafe { keybd_event(key, 0, flags, 0) };
        match step {
            Step::Down(key) => emit(key, KEYBD_EVENT_FLAGS(0)),
            Step::Up(key) => emit(key, KEYEVENTF_KEYUP),
            Step::Wait(time) => thread::sleep(time),
        }
    });
}

/// The virtual key code of a name such as `VK_CONTROL`, `VK_A`, `VK_F6` or `0x7B`.
fn virtual_key(code: &str) -> Result<u8> {
    let name = code.trim().to_ascii_uppercase();
    let unsupported = || anyhow!("unsupported virtual key: {code}");
    if let Some(hex) = name.strip_prefix("0X") {
        return u8::from_str_radix(hex, 16).map_err(|_| unsupported());
    }
    let key = name.strip_prefix("VK_").ok_or_else(unsupported)?;
    if let [letter @ (b'A'..=b'Z' | b'0'..=b'9')] = key.as_bytes() {
        return Ok(*letter);
    }
    if let Some(number @ 1..=24) = key.strip_prefix('F').and_then(|digits| digits.parse::<u8>().ok()) {
        return Ok(0x6F + number);
    }
    if let Some(number @ 0..=9) = key.strip_prefix("NUMPAD").and_then(|digits| digits.parse::<u8>().ok()) {
        return Ok(0x60 + number);
    }
    Ok(match key {
        "BACK" => 0x08,
        "TAB" => 0x09,
        "RETURN" => 0x0D,
        "SHIFT" => 0x10,
        "CONTROL" => 0x11,
        "MENU" => 0x12,
        "ESCAPE" => 0x1B,
        "SPACE" => 0x20,
        "PRIOR" => 0x21,
        "NEXT" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "INSERT" => 0x2D,
        "DELETE" => 0x2E,
        "LWIN" => 0x5B,
        "RWIN" => 0x5C,
        "MULTIPLY" => 0x6A,
        "ADD" => 0x6B,
        "SUBTRACT" => 0x6D,
        "DECIMAL" => 0x6E,
        "DIVIDE" => 0x6F,
        "LSHIFT" => 0xA0,
        "RSHIFT" => 0xA1,
        "LCONTROL" => 0xA2,
        "RCONTROL" => 0xA3,
        "LMENU" => 0xA4,
        "RMENU" => 0xA5,
        "OEM_1" => 0xBA,
        "OEM_PLUS" => 0xBB,
        "OEM_COMMA" => 0xBC,
        "OEM_MINUS" => 0xBD,
        "OEM_PERIOD" => 0xBE,
        "OEM_2" => 0xBF,
        "OEM_3" => 0xC0,
        "OEM_4" => 0xDB,
        "OEM_5" => 0xDC,
        "OEM_6" => 0xDD,
        "OEM_7" => 0xDE,
        _ => return Err(unsupported()),
    })
}

/// Every key of the payload is known before the first one goes down.
fn keys_of(payload: &HotkeyPayload) -> Result<Vec<u8>> {
    ensure!(!payload.pressed.is_empty(), "no keys to press");
    payload
        .pressed
        .iter()
        .map(|key| {
            ensure!(key.device == Device::Keyboard, "only keyboard keys can be pressed");
            virtual_key(&key.code)
        })
        .collect()
}

/// Reads base64url and base64, padded or not.
fn decode(encoded: &str) -> Result<HotkeyPayload> {
    let engine = GeneralPurpose::new(
        &alphabet::URL_SAFE,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let bytes = engine.decode(encoded.trim().replace('+', "-").replace('/', "_"))?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// A payload the way a command line carries it.
pub fn encode(payload: &HotkeyPayload) -> String {
    let json = serde_json::to_vec(payload).unwrap_or_default();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json)
}

fn obey(order: &[&str]) -> Result<()> {
    match order {
        [mode] if mode.eq_ignore_ascii_case("f10") => send(&[F10], &RELOAD),
        [mode, payload] if mode.eq_ignore_ascii_case("hotkey") => send(&keys_of(&decode(payload)?)?, &CHORD),
        _ => bail!("usage: --helper keys <f10 | hotkey base64 | serve pipe>"),
    }
    Ok(())
}

/// `--helper keys …`.
pub fn run(arguments: &[String]) -> i32 {
    let words: Vec<&str> = arguments.iter().map(|word| word.trim()).collect();
    let result = match words[..] {
        ["serve", pipe] => serve(pipe),
        _ => obey(&words),
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error:#}");
            1
        }
    }
}

/// Obeys the manager until it closes the pipe.
fn serve(pipe: &str) -> Result<()> {
    let stream = OpenOptions::new().read(true).write(true).open(pipe)?;
    let mut manager = 0;
    // SAFETY: the handle is open.
    unsafe { GetNamedPipeServerProcessId(HANDLE(stream.as_raw_handle()), &mut manager) }?;
    // This process may press keys in windows the manager cannot reach: only for the manager.
    ensure!(
        process_image(manager).is_some_and(|image| paths::same(image, std::env::current_exe().unwrap_or_default())),
        "the pipe belongs to another program"
    );
    let mut answers = stream.try_clone()?;
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        let answer = match obey(&line.split(' ').collect::<Vec<_>>()) {
            Ok(()) => "ok".to_owned(),
            Err(error) => format!("{error:#}").replace(['\r', '\n'], " "),
        };
        if writeln!(answers, "{answer}").is_err() {
            break;
        }
    }
    Ok(())
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: owned by this value.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// SAFETY: a process handle can be used from any thread.
unsafe impl Send for Handle {}

fn open_process(process: u32) -> Option<Handle> {
    // SAFETY: the returned handle is closed by `Handle`.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok().map(Handle)
}

fn process_image(process: u32) -> Option<std::path::PathBuf> {
    let handle = open_process(process)?;
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer holds `length` characters.
    unsafe { QueryFullProcessImageNameW(handle.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length) }.ok()?;
    Some(String::from_utf16_lossy(&buffer[..length as usize]).into())
}

/// Whether a process runs with administrator rights. One that does not let itself be asked does.
fn is_elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    // SAFETY: the token is closed by `Handle`; the size passed is that of the buffer.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let token = Handle(token);
        let mut elevation = TOKEN_ELEVATION::default();
        let mut length = 0;
        let size = size_of::<TOKEN_ELEVATION>() as u32;
        GetTokenInformation(token.0, TokenElevation, Some((&raw mut elevation).cast()), size, &mut length).is_ok()
            && elevation.TokenIsElevated != 0
    }
}

/// True when keys sent by this process would not reach the window in front.
fn front_window_is_out_of_reach() -> bool {
    // SAFETY: no pointers but the local process id.
    let process = unsafe {
        if is_elevated(GetCurrentProcess()) {
            return false;
        }
        let mut process = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
        process
    };
    // Without a window in front there is nothing to be refused by.
    process != 0 && open_process(process).is_none_or(|handle| is_elevated(handle.0))
}

/// The copy with administrator rights. It ends when the pipe closes, so with this process.
struct Elevated {
    process: Handle,
    orders: File,
    answers: BufReader<File>,
}

impl Elevated {
    fn start() -> Result<Self> {
        let executable = std::env::current_exe()?;
        Self::connect(|pipe| start_elevated(&executable, &format!("{} keys serve {pipe}", super::ARGUMENT)))
    }

    /// `launch` starts the program that serves the pipe it is given.
    fn connect(launch: impl FnOnce(&str) -> Result<Handle>) -> Result<Self> {
        let name = format!(r"\\.\pipe\QAQR.Keys.{}", uuid::Uuid::new_v4());
        // The end the helper connects to exists before the helper does, so nobody can take the
        // name. It does not block until the helper is there.
        // SAFETY: the name outlives the call; the handle is owned by the file made from it.
        let pipe = unsafe {
            let handle = CreateNamedPipeW(
                &HSTRING::from(&name),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                None,
            );
            ensure!(!handle.is_invalid(), windows::core::Error::from_thread());
            File::from_raw_handle(handle.0)
        };
        let process = launch(&name)?;
        let handle = HANDLE(pipe.as_raw_handle());
        let deadline = Instant::now() + Duration::from_secs(20);
        // SAFETY: `handle` is open while `pipe` lives.
        unsafe {
            while let Err(error) = ConnectNamedPipe(handle, None) {
                if error.code() == ERROR_PIPE_CONNECTED.to_hresult() {
                    break;
                }
                let waiting = error.code() == ERROR_PIPE_LISTENING.to_hresult() && Instant::now() < deadline;
                ensure!(waiting && WaitForSingleObject(process.0, 20).0 != 0, "the key helper did not start: {error}");
            }
            let mut client = 0;
            GetNamedPipeClientProcessId(handle, &mut client)?;
            ensure!(client == GetProcessId(process.0), "another program answered for the key helper");
            SetNamedPipeHandleState(handle, Some(&PIPE_WAIT), None, None)?;
        }
        Ok(Self { process, orders: pipe.try_clone()?, answers: BufReader::new(pipe) })
    }

    fn is_running(&self) -> bool {
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(self.process.0, 0).0 != 0 }
    }

    fn press(&mut self, order: &str) -> Result<()> {
        writeln!(self.orders, "{order}")?;
        let mut answer = String::new();
        self.answers.read_line(&mut answer)?;
        match answer.trim_end() {
            "ok" => Ok(()),
            "" => bail!("the key helper ended"),
            problem => bail!("{problem}"),
        }
    }
}

/// Starts a program with administrator rights, which Windows asks the user about.
fn start_elevated(executable: &Path, arguments: &str) -> Result<Handle> {
    let (file, arguments) = (HSTRING::from(executable), HSTRING::from(arguments));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the strings live until the call returns, which NOASYNC makes wait for the start.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteExW(&mut info).map_err(|error| {
            if error.code() == ERROR_CANCELLED.to_hresult() {
                anyhow!(crate::t!("desktop.hotkeys.elevationDeclined"))
            } else {
                error.into()
            }
        })?;
    }
    ensure!(!info.hProcess.is_invalid(), "the key helper did not start");
    Ok(Handle(info.hProcess))
}

fn press_keys(keys: &[u8], timing: &Timing, order: impl FnOnce() -> String) -> Result<()> {
    static HELPER: Mutex<Option<Elevated>> = Mutex::new(None);
    // One chord at a time.
    let mut helper = HELPER.lock().unwrap_or_else(PoisonError::into_inner);
    if !front_window_is_out_of_reach() {
        send(keys, timing);
        return Ok(());
    }
    if helper.as_ref().is_none_or(|running| !running.is_running()) {
        *helper = Some(Elevated::start()?);
    }
    let running = helper.as_mut().context("the key helper did not start")?;
    let result = running.press(&order());
    if result.is_err() {
        *helper = None;
    }
    result
}

/// Presses F10, which reloads the Mods in every 3DMigoto loader.
pub fn press_reload() -> Result<()> {
    press_keys(&[F10], &RELOAD, || "f10".to_owned())
}

/// Holds the keys down together and lets them go in reverse order.
pub fn press(payload: &HotkeyPayload) -> Result<()> {
    press_keys(&keys_of(payload)?, &CHORD, || format!("hotkey {}", encode(payload)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::hotkey_expression::parse;

    fn trace(keys: &[u8], timing: &Timing) -> Vec<Step> {
        let mut steps = Vec::new();
        play(keys, timing, |step| steps.push(step));
        steps
    }

    #[test]
    fn chords_are_released_in_reverse() {
        let ms = |time| Step::Wait(Duration::from_millis(time));
        use Step::{Down, Up};
        assert_eq!(trace(&[F10], &RELOAD), [Down(121), ms(25), Up(121)]);
        let keys = keys_of(&parse("ctrl VK_F10").payload()).unwrap();
        assert_eq!(
            trace(&keys, &CHORD),
            [Down(17), ms(4), Down(121), ms(4), ms(18), Up(121), ms(4), Up(17), ms(4)]
        );
    }

    #[test]
    fn names_map_to_virtual_keys() {
        for (code, key) in [
            (" vk_a ", 65), ("VK_9", 57), ("VK_F1", 112), ("VK_F24", 135), ("VK_NUMPAD0", 96), ("VK_RCONTROL", 163),
            ("VK_OEM_7", 222), ("0xff", 255),
        ] {
            assert_eq!(virtual_key(code).unwrap(), key, "{code}");
        }
        for code in ["", "A", "VK_", "VK_F25", "VK_NUMPAD10", "0x100", "VK_LBUTTON"] {
            assert!(virtual_key(code).is_err(), "{code}");
        }
    }

    #[test]
    fn an_order_with_a_wrong_key_presses_nothing() {
        let payload = parse("ctrl VK_F10").payload();
        assert_eq!(decode(&encode(&payload)).unwrap(), payload);
        // What the old manager wrote, with padding and unknown fields.
        let old = r#"{"pressed":[{"code":"VK_F6","display":"F6","device":"keyboard","isModifier":false,"commandToken":"F6"}],"label":"?>"}"#;
        let padded = base64::engine::general_purpose::STANDARD.encode(old);
        assert_eq!(keys_of(&decode(&padded).unwrap()).unwrap(), [0x75]);
        for text in ["VK_LBUTTON", "ctrl XB_A", "", "什么"] {
            assert!(keys_of(&parse(text).payload()).is_err(), "{text}");
        }
        for order in [vec![], vec!["unknown"], vec!["hotkey"], vec!["hotkey", "!"], vec!["hotkey", "e30"]] {
            assert!(obey(&order).is_err(), "{order:?}");
        }
    }

    #[test]
    fn orders_go_through_the_pipe_and_failures_come_back() {
        let mut helper = Elevated::connect(|pipe| {
            let pipe = pipe.to_owned();
            thread::spawn(move || serve(&pipe));
            Ok(open_process(std::process::id()).unwrap())
        })
        .unwrap();
        for _ in 0..2 {
            assert_eq!(helper.press("hotkey e30").unwrap_err().to_string(), "no keys to press");
        }
        assert!(helper.press("dance").unwrap_err().to_string().starts_with("usage"));
    }
}
