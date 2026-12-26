//! The icon in the taskbar, with a menu.
//!
//! ```ignore
//! let tray = Tray::start(TrayOptions {
//!     tooltip: qaqr_core::APP_NAME.into(),
//!     icon: ICON_FILE.to_vec(),
//!     entries: vec![
//!         TrayEntry::item(t!("backend.desktop.windows.showWindow"), Glyph::Window, activate),
//!         TrayEntry::Separator,
//!         TrayEntry::item(t!("backend.desktop.windows.quitApplication"), Glyph::Power, quit),
//!     ],
//!     dark: true,
//!     on_open: Arc::new(activate),
//! })?;
//! ```
//!
//! Windows remembers for each program file whether the user wants its icon visible. A manager
//! under a random name is another file at every start, so then the icon belongs to a helper with
//! the program's own name, `--helper tray`.

mod glyph;
mod window;

use std::{
    io::{BufRead, Write},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak, mpsc},
    time::Duration,
};

use anyhow::{Result, bail};
use base64::{Engine, prelude::BASE64_STANDARD};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

pub use self::glyph::Glyph;
use self::window::{Description, Entry, Event, Icon};
use crate::{
    helpers,
    runtime::random_executable::is_random_name,
    system::launch::{Program, Stream, Worker},
};

const PROGRAM: &str = "QAQ-Revival.exe";
const START: Duration = Duration::from_secs(5);

/// Called on a thread of the tray, so it must hand its work over to the window.
pub type Action = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub enum TrayEntry {
    Item { label: String, glyph: Option<Glyph>, action: Action },
    Separator,
}

impl TrayEntry {
    pub fn item(label: impl Into<String>, glyph: impl Into<Option<Glyph>>, action: impl Fn() + Send + Sync + 'static) -> Self {
        Self::Item { label: label.into(), glyph: glyph.into(), action: Arc::new(action) }
    }
}

pub struct TrayOptions {
    pub tooltip: String,
    /// The contents of an `.ico` file.
    pub icon: Vec<u8>,
    pub entries: Vec<TrayEntry>,
    pub dark: bool,
    /// The icon was opened with a double click or the keyboard.
    pub on_open: Action,
}

/// The icon. Dropping it takes the icon away.
pub struct Tray(Arc<Shared>);

struct Shared {
    state: Mutex<State>,
    on_open: Action,
}

struct State {
    description: Description,
    actions: Vec<Option<Action>>,
    host: Host,
}

enum Host {
    Thread(Icon),
    Helper(Arc<Worker>),
    /// Before the start and after the end.
    None,
}

impl Host {
    fn update(&self, description: &Description) {
        match self {
            Self::Thread(icon) => icon.update(description.clone()),
            Self::Helper(worker) => {
                if let Err(error) = send(worker, description) {
                    log::warn!("tray helper: {error:#}");
                }
            }
            Self::None => {}
        }
    }
}

fn send(worker: &Worker, description: &Description) -> Result<()> {
    worker.send(&serde_json::to_string(description)?)
}

fn split(entries: Vec<TrayEntry>) -> (Vec<Entry>, Vec<Option<Action>>) {
    let split = |entry| match entry {
        TrayEntry::Item { label, glyph, action } => (Entry::Item { label, glyph }, Some(action)),
        TrayEntry::Separator => (Entry::Separator, None),
    };
    entries.into_iter().map(split).unzip()
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn handle(&self, event: Event) {
        let action = match event {
            Event::Ready => None,
            Event::Open => Some(self.on_open.clone()),
            Event::Item { index } => self.lock().actions.get(index).cloned().flatten(),
        };
        // The action may change or drop the tray, so nothing is locked while it runs.
        if let Some(action) = action {
            action();
        }
    }
}

/// The program under its own name, when this process runs under a random one.
fn own_name() -> Option<PathBuf> {
    let current = std::env::current_exe().ok()?;
    let is_random = is_random_name(&current.file_name()?.to_string_lossy());
    Some(current.with_file_name(PROGRAM)).filter(|program| is_random && program.is_file())
}

impl Tray {
    pub fn start(options: TrayOptions) -> Result<Self> {
        let TrayOptions { tooltip, icon, entries, dark, on_open } = options;
        let (entries, actions) = split(entries);
        let description = Description { tooltip, icon: BASE64_STANDARD.encode(icon), entries, dark };
        let tray = Self(Arc::new(Shared { state: Mutex::new(State { description, actions, host: Host::None }), on_open }));
        if let Some(program) = own_name() {
            match tray.start_helper(program) {
                Ok(()) => return Ok(tray),
                Err(error) => log::warn!("tray helper: {error:#}"),
            }
        }
        start_thread(&tray.0)?;
        Ok(tray)
    }

    fn start_helper(&self, program: PathBuf) -> Result<()> {
        let worker = Arc::new(Program::new(program).args([helpers::ARGUMENT, "tray"]).start()?);
        send(&worker, &self.0.lock().description)?;
        let ready = worker.next_within(Some(START));
        if !matches!(&ready, Ok(Some((Stream::Out, line))) if serde_json::from_str(line).ok() == Some(Event::Ready)) {
            worker.stop();
            bail!("no icon: {ready:?}");
        }
        self.0.lock().host = Host::Helper(worker.clone());
        let shared = Arc::downgrade(&self.0);
        std::thread::Builder::new().name("tray-helper".into()).spawn(move || follow(&worker, &shared))?;
        Ok(())
    }

    /// Replaces the menu, for instance in another language.
    pub fn set_entries(&self, entries: Vec<TrayEntry>) {
        let mut state = self.0.lock();
        (state.description.entries, state.actions) = split(entries);
        state.host.update(&state.description);
    }

    pub fn set_dark(&self, dark: bool) {
        let mut state = self.0.lock();
        if state.description.dark != dark {
            state.description.dark = dark;
            state.host.update(&state.description);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // The helper ends when its input does.
        if let Host::Helper(worker) = std::mem::replace(&mut self.0.lock().host, Host::None) {
            worker.close_input();
        }
    }
}

fn start_thread(shared: &Arc<Shared>) -> Result<()> {
    let events = Arc::downgrade(shared);
    let description = shared.lock().description.clone();
    let icon = Icon::show(description, move |event| {
        if let Some(shared) = events.upgrade() {
            shared.handle(event);
        }
    })?;
    shared.lock().host = Host::Thread(icon);
    Ok(())
}

/// Passes on what the helper reports. When it ends although nobody asked it to, the icon moves
/// into this process.
fn follow(worker: &Worker, shared: &Weak<Shared>) {
    while let Ok(Some((stream, line))) = worker.next() {
        let Some(shared) = shared.upgrade() else { return };
        match serde_json::from_str(&line) {
            Ok(event) if stream == Stream::Out => shared.handle(event),
            _ => log::warn!("tray helper: {line}"),
        }
    }
    let Some(shared) = shared.upgrade() else { return };
    if matches!(shared.lock().host, Host::Helper(_)) {
        log::warn!("the tray helper ended");
        if let Err(error) = start_thread(&shared) {
            log::warn!("tray icon: {error:#}");
        }
    }
}

/// The helper: descriptions come in as lines of JSON, events go out the same way. It ends with
/// its input, also when the manager crashed.
pub fn run_helper() -> i32 {
    let (sender, events) = mpsc::channel::<Event>();
    let mut icon: Option<Icon> = None;
    std::thread::spawn(move || {
        for event in events {
            let Ok(line) = serde_json::to_string(&event) else { continue };
            // The user chose something here; the manager may bring its window to the front.
            let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            let mut output = std::io::stdout().lock();
            if writeln!(output, "{line}").and_then(|()| output.flush()).is_err() {
                return;
            }
        }
    });
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(description) = serde_json::from_str::<Description>(&line) else { return 1 };
        if let Some(icon) = &icon {
            icon.update(description);
            continue;
        }
        let events = sender.clone();
        match Icon::show(description, move |event| drop(events.send(event))) {
            Ok(shown) => icon = Some(shown),
            Err(error) => {
                eprintln!("{error:#}");
                return 1;
            }
        }
        let _ = sender.send(Event::Ready);
    }
    drop(icon);
    // The thread of the icon takes it off the taskbar.
    std::thread::sleep(Duration::from_millis(100));
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_choice_runs_the_action_of_its_entry() {
        let calls = Arc::new(AtomicUsize::new(0));
        let add = |amount: usize| {
            let calls = calls.clone();
            move || {
                calls.fetch_add(amount, Ordering::SeqCst);
            }
        };
        let entries = vec![TrayEntry::item("a", Glyph::Window, add(1)), TrayEntry::Separator, TrayEntry::item("b", None, add(10))];
        let (entries, actions) = split(entries);
        let description = Description { entries, ..Description::default() };
        let line = serde_json::to_string(&description).unwrap();
        assert_eq!(serde_json::from_str::<Description>(&line).unwrap(), description);
        let shared = Shared { state: Mutex::new(State { description, actions, host: Host::None }), on_open: Arc::new(add(100)) };
        for event in [Event::Ready, Event::Item { index: 1 }, Event::Item { index: 9 }] {
            shared.handle(event);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        for event in [Event::Item { index: 0 }, Event::Item { index: 2 }, Event::Open] {
            shared.handle(event);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 111);
    }
}
