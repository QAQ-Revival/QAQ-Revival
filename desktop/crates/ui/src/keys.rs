//! Recording key combinations.
//!
//! The control hands out the physical key, so `5` and `Num 5` stay apart. How a combination is
//! stored is up to the caller; [`Chord::accelerator`] gives the form of the global shortcuts.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    App, Context, ElementId, FocusHandle, IntoElement, KeystrokeEvent, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, base::TestSupportExt,
    component::spinner::Spinner, div, prelude::FluentBuilder, px,
};
use qaqr_core::{overlay::global_hotkeys::Accelerator, t};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW, VK_PROCESSKEY},
        WindowsAndMessaging::{CallNextHookEx, HHOOK, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD},
    },
};

use crate::{
    button::IconButton,
    field::{Frame, Handler, frame, remark},
    focus::{Focusable, focus_handle, focus_ring, part},
    icon::Lucide,
    label::Key,
    theme::{ThemeExt, height, radius, text},
};

/// A key with the modifiers that were held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Chord {
    /// The physical key, named as `KeyboardEvent.code` in browsers: `KeyK`, `Digit5`, `Numpad5`,
    /// `NumpadEnter`, `PageUp`, `F13`.
    pub code: &'static str,
    /// The Windows virtual key code.
    pub vk: u16,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

/// Virtual key, code, and the word on the key.
const KEYS: &[(u16, &str, &str)] = &[
    (0x08, "Backspace", "Backspace"),
    (0x09, "Tab", "Tab"),
    (0x0D, "Enter", "Enter"),
    (0x13, "Pause", "Pause"),
    (0x14, "CapsLock", "Caps Lock"),
    (0x1B, "Escape", "Esc"),
    (0x20, "Space", "空格"),
    (0x21, "PageUp", "Page Up"),
    (0x22, "PageDown", "Page Down"),
    (0x23, "End", "End"),
    (0x24, "Home", "Home"),
    (0x25, "ArrowLeft", "←"),
    (0x26, "ArrowUp", "↑"),
    (0x27, "ArrowRight", "→"),
    (0x28, "ArrowDown", "↓"),
    (0x2C, "PrintScreen", "Print Screen"),
    (0x2D, "Insert", "Insert"),
    (0x2E, "Delete", "Delete"),
    (0x5D, "ContextMenu", "Menu"),
    (0x60, "Numpad0", "Num 0"),
    (0x61, "Numpad1", "Num 1"),
    (0x62, "Numpad2", "Num 2"),
    (0x63, "Numpad3", "Num 3"),
    (0x64, "Numpad4", "Num 4"),
    (0x65, "Numpad5", "Num 5"),
    (0x66, "Numpad6", "Num 6"),
    (0x67, "Numpad7", "Num 7"),
    (0x68, "Numpad8", "Num 8"),
    (0x69, "Numpad9", "Num 9"),
    (0x6A, "NumpadMultiply", "Num *"),
    (0x6B, "NumpadAdd", "Num +"),
    (0x6D, "NumpadSubtract", "Num -"),
    (0x6E, "NumpadDecimal", "Num ."),
    (0x6F, "NumpadDivide", "Num /"),
    (0x91, "ScrollLock", "Scroll Lock"),
    (0xBA, "Semicolon", ";"),
    (0xBB, "Equal", "="),
    (0xBC, "Comma", ","),
    (0xBD, "Minus", "-"),
    (0xBE, "Period", "."),
    (0xBF, "Slash", "/"),
    (0xC0, "Backquote", "`"),
    (0xDB, "BracketLeft", "["),
    (0xDC, "Backslash", "\\"),
    (0xDD, "BracketRight", "]"),
    (0xDE, "Quote", "'"),
];

const LETTERS: [(&str, &str); 26] = [
    ("KeyA", "A"), ("KeyB", "B"), ("KeyC", "C"), ("KeyD", "D"), ("KeyE", "E"), ("KeyF", "F"), ("KeyG", "G"),
    ("KeyH", "H"), ("KeyI", "I"), ("KeyJ", "J"), ("KeyK", "K"), ("KeyL", "L"), ("KeyM", "M"), ("KeyN", "N"),
    ("KeyO", "O"), ("KeyP", "P"), ("KeyQ", "Q"), ("KeyR", "R"), ("KeyS", "S"), ("KeyT", "T"), ("KeyU", "U"),
    ("KeyV", "V"), ("KeyW", "W"), ("KeyX", "X"), ("KeyY", "Y"), ("KeyZ", "Z"),
];

const DIGITS: [(&str, &str); 10] = [
    ("Digit0", "0"), ("Digit1", "1"), ("Digit2", "2"), ("Digit3", "3"), ("Digit4", "4"), ("Digit5", "5"),
    ("Digit6", "6"), ("Digit7", "7"), ("Digit8", "8"), ("Digit9", "9"),
];

const FUNCTION: [&str; 24] = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15", "F16", "F17",
    "F18", "F19", "F20", "F21", "F22", "F23", "F24",
];

/// The code of a virtual key and the word on it.
fn key(vk: u16, extended: bool) -> Option<(&'static str, &'static str)> {
    match vk {
        0x0D if extended => Some(("NumpadEnter", "Num Enter")),
        0x30..=0x39 => Some(DIGITS[usize::from(vk - 0x30)]),
        0x41..=0x5A => Some(LETTERS[usize::from(vk - 0x41)]),
        0x70..=0x87 => Some(FUNCTION[usize::from(vk - 0x70)]).map(|name| (name, name)),
        _ => KEYS.iter().find(|key| key.0 == vk).map(|key| (key.1, key.2)),
    }
}

/// The virtual key of a key as GPUI names it, for input that does not come from the keyboard.
fn named(name: &str) -> Option<u16> {
    let vk = match name {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0D,
        "escape" => 0x1B,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "menu" => 0x5D,
        _ => match name.as_bytes() {
            [letter @ b'a'..=b'z'] => u16::from(letter.to_ascii_uppercase()),
            [digit @ b'0'..=b'9'] => u16::from(*digit),
            [b'f', number @ ..] if !number.is_empty() => {
                0x6F + name[1..].parse::<u16>().ok().filter(|number| (1..=24).contains(number))?
            }
            _ => KEYS.iter().find(|key| key.2 == name)?.0,
        },
    };
    Some(vk)
}

thread_local! {
    /// The key message being handled: virtual key and whether it is an extended key, which is what
    /// sets the Enter of the number block apart.
    static PRESSED: Cell<Option<(u16, bool)>> = const { Cell::new(None) };
}

/// Sees the key messages of this thread before the window does, while a key is being recorded.
struct KeyWatch(HHOOK);

impl KeyWatch {
    fn start() -> Option<Self> {
        unsafe extern "system" fn seen(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            if code >= 0 {
                let mut vk = wparam.0 as u16;
                let extended = lparam.0 & (1 << 24) != 0;
                if vk == VK_PROCESSKEY.0 {
                    // An input method took the key; its place on the keyboard is still there.
                    let scan = ((lparam.0 >> 16) & 0xFF) as u32 | if extended { 0xE000 } else { 0 };
                    vk = unsafe { MapVirtualKeyW(scan, MAPVK_VSC_TO_VK_EX) } as u16;
                }
                PRESSED.set(Some((vk, extended)));
            }
            unsafe { CallNextHookEx(None, code, wparam, lparam) }
        }
        PRESSED.set(None);
        let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD, Some(seen), None, GetCurrentThreadId()) };
        hook.inspect_err(|error| log::warn!("key recording: {error}")).ok().map(Self)
    }
}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

impl Chord {
    fn of(event: &KeystrokeEvent) -> Option<Self> {
        let held = event.keystroke.modifiers;
        let (vk, extended) = PRESSED.take().or_else(|| Some((named(&event.keystroke.key)?, false)))?;
        let (code, _) = key(vk, extended)?;
        Some(Self { code, vk, ctrl: held.control, alt: held.alt, shift: held.shift, win: held.platform })
    }

    /// The words on the keys, in the order they are pressed.
    pub fn names(&self) -> Vec<SharedString> {
        let name = key(self.vk, self.code == "NumpadEnter").map_or(self.code, |key| key.1);
        [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")]
            .into_iter()
            .filter(|(held, _)| *held)
            .map(|(_, name)| name.into())
            .chain([name.into()])
            .collect()
    }

    pub fn has_modifier(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }

    /// For shortcuts that work while another program is in front.
    pub fn accelerator(&self) -> Accelerator {
        Accelerator { ctrl: self.ctrl, alt: self.alt, shift: self.shift, win: self.win, key: self.vk }
    }
}

/// Splits `Ctrl + Num +` or `Ctrl+Shift+M` into the words on the keys.
fn split(text: &str) -> Vec<SharedString> {
    let (rest, plus) = match text.strip_suffix('+') {
        Some(rest) if rest.is_empty() || rest.ends_with('+') => (rest, Some("+")),
        _ => (text, None),
    };
    let words: Vec<&str> = if text.contains(" + ") || text.ends_with(" +") {
        text.split(" + ").collect()
    } else {
        rest.split('+').chain(plus).collect()
    };
    words
        .into_iter()
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .map(|word| word.to_owned().into())
        .collect()
}

type Accept = Rc<dyn Fn(&Chord) -> Result<(), SharedString>>;
type Action = Rc<dyn Fn(&mut Window, &mut App)>;

/// Shows a key combination and records another one.
///
/// While it records, every key goes to it: Escape ends the recording, Tab leaves the field.
#[derive(IntoElement)]
pub struct KeyCapture {
    id: ElementId,
    names: Vec<SharedString>,
    placeholder: Option<SharedString>,
    width: Option<Pixels>,
    disabled: bool,
    busy: bool,
    conflict: Option<SharedString>,
    accept: Option<Accept>,
    on_change: Option<Handler<Chord>>,
    on_clear: Option<Action>,
    on_restore: Option<Action>,
}

impl KeyCapture {
    /// `text` is the present combination as it is written for people: `Alt + F`. Empty for none.
    pub fn new(id: impl Into<ElementId>, text: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            names: split(text.as_ref()),
            placeholder: None,
            width: None,
            disabled: false,
            busy: false,
            conflict: None,
            accept: None,
            on_change: None,
            on_clear: None,
            on_restore: None,
        }
    }
    /// The words on the keys, where a text would be ambiguous. [`Chord::names`] gives them.
    pub fn names(mut self, names: Vec<SharedString>) -> Self {
        self.names = names;
        self
    }
    /// What stands there without a combination.
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = Some(text.into());
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Shows that a new combination is being stored.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    /// Says that the present combination is also used by something else.
    pub fn conflict(mut self, text: Option<SharedString>) -> Self {
        self.conflict = text;
        self
    }
    /// Refuses a combination with a reason; the field then waits for another one.
    pub fn accept(mut self, accept: impl Fn(&Chord) -> Result<(), SharedString> + 'static) -> Self {
        self.accept = Some(Rc::new(accept));
        self
    }
    pub fn on_change(mut self, handler: impl Fn(&Chord, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
    /// Shows a button that takes the combination away.
    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(Rc::new(handler));
        self
    }
    /// Shows a button that puts the default back. Leave it out while the default is set.
    pub fn on_restore(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_restore = Some(Rc::new(handler));
        self
    }
}

#[derive(Default)]
struct Recorder {
    recording: Option<Recording>,
    refused: Option<SharedString>,
    accept: Option<Accept>,
    on_change: Option<Handler<Chord>>,
}

struct Recording {
    focus: FocusHandle,
    _watch: Option<KeyWatch>,
    _keys: Subscription,
    _left: Subscription,
}

impl Recorder {
    fn start(&mut self, focus: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(focus, cx);
        let this = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let _ = this.update(cx, |this, cx| this.pressed(event, window, cx));
        });
        let left = cx.on_blur(focus, window, |this, _, cx| this.stop(cx));
        self.refused = None;
        self.recording = Some(Recording { focus: focus.clone(), _watch: KeyWatch::start(), _keys: keys, _left: left });
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        // The subscriptions may be the ones running now.
        if let Some(recording) = self.recording.take() {
            cx.defer(move |_| drop(recording));
        }
        self.refused = None;
        cx.notify();
    }

    fn pressed(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recording) = &self.recording else { return };
        if !recording.focus.is_focused(window) {
            return;
        }
        let modified = event.keystroke.modifiers.modified();
        match event.keystroke.key.as_str() {
            "tab" if !modified || event.keystroke.modifiers.shift => return self.stop(cx),
            "escape" if !modified => {
                cx.stop_propagation();
                return self.stop(cx);
            }
            _ => cx.stop_propagation(),
        }
        let Some(chord) = Chord::of(event) else {
            self.refused = Some(t!("desktop.keys.unsupported").into());
            return cx.notify();
        };
        if let Some(Err(reason)) = self.accept.as_ref().map(|accept| accept(&chord)) {
            self.refused = Some(reason);
            return cx.notify();
        }
        self.stop(cx);
        if let Some(handler) = self.on_change.clone() {
            window.defer(cx, move |window, cx| handler(&chord, window, cx));
        }
    }
}

impl RenderOnce for KeyCapture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let recorder = window.use_keyed_state(part(&self.id, "recorder"), cx, |_, _| Recorder::default());
        recorder.update(cx, |recorder, _| {
            recorder.accept = self.accept;
            recorder.on_change = self.on_change;
        });
        let recording = recorder.read(cx).recording.is_some();
        let refused = recorder.read(cx).refused.clone();
        let look = Frame { focused: recording, invalid: refused.is_some(), disabled: self.disabled };
        let held = window.modifiers();
        let holding: Vec<SharedString> = [(held.control, "Ctrl"), (held.alt, "Alt"), (held.shift, "Shift")]
            .into_iter()
            .filter(|(held, _)| *held && recording)
            .map(|(_, name)| name.into())
            .collect();
        let known = !self.names.is_empty();
        let quiet = |words: SharedString| div().text_size(text::SMALL).text_color(tokens.fg3).child(words);
        let content = if recording {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .children(holding.into_iter().map(Key::new))
                .child(quiet(t!("desktop.keys.press").into()))
        } else if known {
            div().flex().items_center().gap(px(5.)).children(self.names.into_iter().map(Key::new))
        } else {
            div().child(quiet(self.placeholder.unwrap_or_else(|| t!("desktop.keys.unset").into())))
        };
        let begin = {
            let (recorder, focus) = (recorder.clone(), focus.clone());
            move |window: &mut Window, cx: &mut App| {
                recorder.update(cx, |recorder, cx| {
                    if recorder.recording.is_none() {
                        recorder.start(&focus, window, cx);
                    }
                });
            }
        };
        let enabled = !self.disabled && !self.busy;
        let ending = recorder.clone();
        let field = frame(self.id, look, radius::CONTROL, &tokens)
            .test_support()
            .role(Role::Button)
            .h(height::CONTROL)
            .min_w(px(132.))
            .when_some(self.width, |field, width| field.w(width))
            .pl(px(6.))
            .pr(px(4.))
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(content.px(px(2.)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .when(recording, |buttons| {
                        buttons.child(
                            IconButton::new("stop", Lucide::X, t!("desktop.keys.back")).size(px(24.)).on_click(
                                move |_, window, cx| {
                                    ending.update(cx, |recorder, cx| recorder.stop(cx));
                                    window.blur(cx);
                                },
                            ),
                        )
                    })
                    .when(self.busy, |buttons| {
                        buttons.child(div().px(px(5.)).child(Spinner::new().color(tokens.fg3)))
                    })
                    .when_some(self.on_restore.filter(|_| enabled && !recording), |buttons, handler| {
                        buttons.child(
                            IconButton::new("restore", Lucide::RotateCcw, t!("common.actions.restoreDefault"))
                                .size(px(24.))
                                .on_click(move |_, window, cx| handler(window, cx)),
                        )
                    })
                    .when_some(self.on_clear.filter(|_| enabled && known && !recording), |buttons, handler| {
                        buttons.child(
                            IconButton::new("clear", Lucide::X, t!("common.actions.clear"))
                                .size(px(24.))
                                .on_click(move |_, window, cx| handler(window, cx)),
                        )
                    }),
            )
            .when(enabled, |field| {
                field
                    .control(&focus)
                    .cursor_pointer()
                    .when(!recording, |field| field.child(focus_ring(&focus, radius::CONTROL, &tokens)))
                    .on_click(move |_, window, cx| begin(window, cx))
            });
        let conflict = self.conflict.filter(|_| refused.is_none() && !recording);
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(field)
            .children(remark(refused, None, &tokens))
            .children(conflict.and_then(|text| remark(None, Some(text), &tokens)).map(|line| line.text_color(tokens.warning)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_are_written_and_split_alike() {
        let chord = Chord { code: "NumpadAdd", vk: 0x6B, ctrl: true, alt: true, ..Default::default() };
        assert_eq!(chord.names(), ["Ctrl", "Alt", "Num +"]);
        assert_eq!(split("Ctrl + Alt + Num +"), chord.names());
        assert_eq!(split("Ctrl+Shift+M"), ["Ctrl", "Shift", "M"]);
        assert_eq!(split("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(split("F6"), ["F6"]);
        assert_eq!(split("Num +"), ["Num +"]);
        assert!(split("").is_empty());
    }

    #[test]
    fn like_keys_stay_apart() {
        assert_eq!(key(0x0D, false).unwrap().0, "Enter");
        assert_eq!(key(0x0D, true).unwrap().0, "NumpadEnter");
        assert_eq!(key(0x35, false).unwrap().0, "Digit5");
        assert_eq!(key(0x65, false).unwrap().0, "Numpad5");
        assert_eq!(named("f13").and_then(|vk| key(vk, false)).unwrap().0, "F13");
        assert_eq!(named(";").and_then(|vk| key(vk, false)).unwrap().0, "Semicolon");
    }
}
