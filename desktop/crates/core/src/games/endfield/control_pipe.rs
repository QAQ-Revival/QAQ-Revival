//! The control pipes that EFMR and EFF serve inside the game, seen from the client.
//!
//! Both share framing, reply fields, error names and security; `native/efmr/docs/control.md` and
//! `native/eff/docs/control-pipe.md` describe them. A pipe serves one client at a time. Each batch of
//! requests opens its own short connection, one request is under way at a time, and every reply is
//! checked against the request it answers.

use std::{
    collections::HashMap,
    fmt,
    fs::File,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::{
        Arc, Condvar, LazyLock, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde::de::DeserializeOwned;
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_PIPE_BUSY, HANDLE,
            STILL_ACTIVE, WAIT_OBJECT_0,
        },
        Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, SECURITY_IDENTIFICATION, WriteFile},
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Pipes::GetNamedPipeServerProcessId,
            Threading::{
                CreateEventW, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, WaitForSingleObject,
            },
        },
    },
    core::{Error as WindowsError, Result as WindowsResult},
};

use super::{
    controls::{ControlUse, TargetKind, UseKind},
    eff_control_list::EffModControls,
    efmr_control_list::{AnimationTrack, MenuControls, ScriptKey},
    runtime_version::{Version, older_than},
};
use crate::{i18n, json_store, prelude::*, support::js};

const MAX_REQUEST: usize = 1024;
const MAX_REPLY: usize = 1 << 20;
/// A decimal of the protocol is at most this long.
const MAX_DECIMAL: usize = 32;

/// A runtime that serves a control pipe.
#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
    pub(super) prefix: &'static str,
    /// The process id follows.
    pub(super) pipe_name: &'static str,
    /// The loader's report, in the runtime's folder.
    pub status_file: &'static str,
    pub runtime_file: &'static str,
    pub read_version: fn(&[u8]) -> Option<String>,
    /// The first runtime that serves the pipe.
    pub first_version: Version,
    /// Commands that are answered only when a reload has settled.
    pub(super) long: &'static [&'static str],
    /// The group of its texts.
    pub(super) texts: &'static str,
}

/// Why a runtime did not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NotRunning,
    /// The runtime in the game is from before the pipe.
    TooOld,
    /// It could not create the pipe; its log says why.
    Unavailable,
    /// The game runs as administrator and this program does not.
    NotElevated,
    /// Another process answers under the name.
    Foreign,
    /// Another client holds the pipe, perhaps for a reload of our own.
    Busy,
    Timeout,
    Disconnected,
    Protocol,
    /// The runtime refused, with its own error name. A refused reload has a reason and may say more.
    Remote { error: String, reason: Option<String>, detail: Option<String> },
    /// The request itself is wrong and was not sent.
    Invalid,
}

impl Failure {
    /// The name of its text and of the case in answers to pages.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotRunning => "notRunning",
            Self::TooOld => "tooOld",
            Self::Unavailable => "unavailable",
            Self::NotElevated => "notElevated",
            Self::Foreign => "foreign",
            Self::Busy => "busy",
            Self::Timeout => "timeout",
            Self::Disconnected => "disconnected",
            Self::Protocol => "protocol",
            Self::Remote { .. } => "remote",
            Self::Invalid => "invalid",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ControlError {
    pub failure: Failure,
    message: String,
}

impl fmt::Display for ControlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ControlError {}

impl ControlError {
    /// The runtime could not be reached and nothing was sent, so the caller may press keys instead.
    /// A busy pipe is not among them: that runtime does serve it.
    pub fn is_unreachable(&self) -> bool {
        use Failure::*;
        matches!(self.failure, NotRunning | TooOld | Unavailable | NotElevated | Foreign)
    }

    /// The runtime's own error name, when it answered with one.
    pub fn remote(&self) -> Option<&str> {
        match &self.failure {
            Failure::Remote { error, .. } => Some(error),
            _ => None,
        }
    }
}

type ControlResult<T> = std::result::Result<T, ControlError>;

impl Spec {
    pub fn error(&self, failure: Failure) -> ControlError {
        let key = self.texts;
        let message = match &failure {
            Failure::Remote { error, reason, detail } if error == "reload_failed" => {
                let text = |reason: &str| format!("{key}.reloadFailed.{reason}");
                let reason = reason.as_deref().filter(|reason| i18n::exists(&text(reason))).unwrap_or("other");
                t!(text(reason), detail = detail.as_deref().unwrap_or_default())
            }
            Failure::Remote { error, .. } => {
                let text = format!("{key}.remote.{error}");
                if i18n::exists(&text) { t!(text) } else { t!(format!("{key}.remote.other"), error = error) }
            }
            Failure::Invalid => format!("Invalid {} control request", self.name),
            failure => t!(format!("{key}.{}", failure.code())),
        };
        ControlError { failure, message }
    }

    /// Whether a runtime of this version serves the pipe. Unknown counts as yes.
    pub fn is_too_old(&self, version: Option<&str>) -> bool {
        older_than(version, self.first_version)
    }

    /// The process the loader last put this runtime into, while it runs.
    pub fn game_process(&self, root: &Path) -> Option<u32> {
        #[derive(Deserialize)]
        struct Loaded {
            state: String,
            pid: u32,
        }
        let loaded: Loaded = json_store::read(&root.join(self.status_file)).ok()?;
        (loaded.state == "loaded" && loaded.pid > 0 && is_running(loaded.pid)).then_some(loaded.pid)
    }
}

fn is_running(pid: u32) -> bool {
    // SAFETY: the handle is closed below and `code` outlives the call.
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(process) => {
                let mut code = 0;
                let known = GetExitCodeProcess(process, &mut code).is_ok();
                let _ = CloseHandle(process);
                !known || code == STILL_ACTIVE.0 as u32
            }
            // The game runs as administrator; one that exists but cannot be opened is still running.
            Err(error) => error.code() == ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

/// How long to wait. The runtimes answer `timeout` themselves after 10 seconds for a request and 120
/// for a reload; these only catch a pipe that is stuck.
#[derive(Clone, Copy, Debug)]
pub(super) struct Timeouts {
    pub connect: Duration,
    pub reply: Duration,
    pub reload: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self { connect: Duration::from_secs(3), reply: Duration::from_secs(15), reload: Duration::from_secs(130) }
    }
}

/// Collects one reply from a byte stream: a single JSON object, possibly in pieces.
#[derive(Default)]
struct ReplyReader {
    collected: Vec<u8>,
    depth: usize,
    quoted: bool,
    escaped: bool,
}

struct Malformed;

impl ReplyReader {
    fn push(&mut self, chunk: &[u8], limit: usize) -> std::result::Result<Option<Vec<u8>>, Malformed> {
        let blank = |byte: &u8| matches!(byte, b' ' | b'\n' | b'\r' | b'\t');
        for (index, byte) in chunk.iter().enumerate() {
            if self.depth == 0 {
                match byte {
                    byte if blank(byte) => continue,
                    b'{' => self.depth = 1,
                    _ => return Err(Malformed),
                }
            } else if self.quoted {
                match byte {
                    _ if self.escaped => self.escaped = false,
                    b'\\' => self.escaped = true,
                    b'"' => self.quoted = false,
                    _ => {}
                }
            } else {
                match byte {
                    b'"' => self.quoted = true,
                    b'{' | b'[' => self.depth += 1,
                    b'}' | b']' => self.depth -= 1,
                    _ => {}
                }
            }
            if self.collected.len() == limit {
                return Err(Malformed);
            }
            self.collected.push(*byte);
            if self.depth == 0 {
                // Nothing may follow: requests go one at a time.
                let alone = chunk[index + 1..].iter().all(blank);
                return if alone { Ok(Some(std::mem::take(&mut self.collected))) } else { Err(Malformed) };
            }
        }
        Ok(None)
    }
}

/// A reply that belongs to its request. It may still be a refusal.
#[derive(Clone, Debug)]
pub(super) struct Reply(Map<String, Value>);

impl Reply {
    fn check(bytes: &[u8], id: &str) -> Option<Self> {
        let Ok(Value::Object(fields)) = serde_json::from_slice(bytes) else { return None };
        let ok = fields.get("ok")?.as_bool()?;
        let reply_id = fields.get("id")?.as_str()?;
        let valid = fields.get("protocol").and_then(Value::as_f64) == Some(1.)
            && (ok || fields.get("error").is_some_and(Value::is_string))
            // A request the runtime could not read is answered without an identifier.
            && (reply_id == id || reply_id.is_empty() && !ok);
        valid.then_some(Self(fields))
    }

    /// The reply's fields, or the error of a refusal.
    pub fn accepted(self, spec: &Spec) -> ControlResult<Self> {
        if self.0.get("ok") == Some(&Value::Bool(true)) {
            return Ok(self);
        }
        let text = |name: &str| self.0.get(name).and_then(Value::as_str).map(str::to_owned);
        let error = text("error").unwrap_or_default();
        Err(spec.error(Failure::Remote { error, reason: text("reason"), detail: text("message") }))
    }

    pub fn read<T: DeserializeOwned>(self, spec: &Spec) -> ControlResult<T> {
        T::deserialize(Value::Object(self.accepted(spec)?.0)).map_err(|error| {
            warn!("{} control reply: {error}", spec.name);
            spec.error(Failure::Protocol)
        })
    }
}

struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateEventW and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// An open pipe to one runtime.
pub(super) struct Connection {
    spec: &'static Spec,
    pipe: File,
    event: Event,
    reader: ReplyReader,
    timeouts: Timeouts,
    broken: Option<Failure>,
}

impl Connection {
    /// Fails with `Ok(None)` when there is no pipe of that name.
    fn open(spec: &'static Spec, name: &str, pid: u32, timeouts: Timeouts) -> ControlResult<Option<Self>> {
        let deadline = Instant::now() + timeouts.connect;
        let pipe = loop {
            let opened = File::options()
                .read(true)
                .write(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OVERLAPPED.0)
                // Whoever holds the name may learn who connects, not act for them.
                .security_qos_flags(SECURITY_IDENTIFICATION.0)
                .open(name);
            let code = match opened {
                Ok(pipe) => break pipe,
                Err(error) => error.raw_os_error().unwrap_or_default() as u32,
            };
            if code == ERROR_FILE_NOT_FOUND.0 {
                return Ok(None);
            }
            if code == ERROR_PIPE_BUSY.0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            return Err(spec.error(match code {
                code if code == ERROR_PIPE_BUSY.0 => Failure::Busy,
                code if code == ERROR_ACCESS_DENIED.0 => Failure::NotElevated,
                _ => Failure::Unavailable,
            }));
        };
        let mut server = 0;
        // SAFETY: the pipe is open and `server` outlives the call.
        unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut server) }
            .map_err(|_| spec.error(Failure::Unavailable))?;
        if server != pid {
            return Err(spec.error(Failure::Foreign));
        }
        // SAFETY: an unnamed event that is reset by hand, as overlapped transfers expect.
        let event = unsafe { CreateEventW(None, true, false, None) }.map_err(|_| spec.error(Failure::Unavailable))?;
        Ok(Some(Self { spec, pipe, event: Event(event), reader: ReplyReader::default(), timeouts, broken: None }))
    }

    /// Runs one transfer and waits for it until `deadline`.
    fn transfer(
        &self,
        deadline: Instant,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> WindowsResult<()>,
    ) -> std::result::Result<usize, Failure> {
        let pipe = HANDLE(self.pipe.as_raw_handle());
        let mut overlapped = OVERLAPPED { hEvent: self.event.0, ..Default::default() };
        let gone = |error: WindowsError| {
            debug!("{} control pipe: {error}", self.spec.name);
            Failure::Disconnected
        };
        match start(pipe, &mut overlapped) {
            Err(error) if error.code() != ERROR_IO_PENDING.to_hresult() => return Err(gone(error)),
            _ => {}
        }
        let left = deadline.saturating_duration_since(Instant::now()).as_millis().min(u32::MAX as u128 - 1) as u32;
        let mut length = 0;
        // SAFETY: `overlapped` and the caller's buffer live until the transfer ended, which the last
        // call waits for also after a cancellation.
        unsafe {
            let in_time = WaitForSingleObject(self.event.0, left) == WAIT_OBJECT_0;
            if !in_time {
                let _ = CancelIoEx(pipe, Some(&overlapped));
            }
            let ended = GetOverlappedResult(pipe, &overlapped, &mut length, true);
            if !in_time {
                return Err(Failure::Timeout);
            }
            ended.map_err(gone)?;
        }
        Ok(length as usize)
    }

    fn exchange(&mut self, id: &str, line: &str, deadline: Instant) -> std::result::Result<Reply, Failure> {
        // SAFETY: `line` outlives the transfer.
        let sent = self.transfer(deadline, |pipe, overlapped| unsafe {
            WriteFile(pipe, Some(line.as_bytes()), None, Some(overlapped))
        })?;
        if sent != line.len() {
            return Err(Failure::Disconnected);
        }
        let mut buffer = vec![0; 1 << 16];
        loop {
            // SAFETY: `buffer` outlives the transfer.
            let length = self.transfer(deadline, |pipe, overlapped| unsafe {
                ReadFile(pipe, Some(&mut buffer), None, Some(overlapped))
            })?;
            if length == 0 {
                return Err(Failure::Disconnected);
            }
            if let Some(reply) = self.reader.push(&buffer[..length], MAX_REPLY).map_err(|Malformed| Failure::Protocol)? {
                return Reply::check(&reply, id).ok_or(Failure::Protocol);
            }
        }
    }

    /// Sends a command and waits for its answer. A refusal is an answer; a failure of the pipe itself
    /// also fails every later request of this connection.
    pub fn request(&mut self, command: &str, arguments: &[&str]) -> ControlResult<Reply> {
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        if let Some(failure) = &self.broken {
            return Err(self.spec.error(failure.clone()));
        }
        let id = format!("q{:x}.{:x}", std::process::id(), SEQUENCE.fetch_add(1, Ordering::Relaxed));
        let mut words = vec![self.spec.prefix, &id, command];
        words.extend(arguments);
        let line = words.join(" ");
        let printable = |word: &&str| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_graphic());
        if !words.iter().all(printable) || line.len() > MAX_REQUEST {
            return Err(self.spec.error(Failure::Invalid));
        }
        let time = if self.spec.long.contains(&command) { self.timeouts.reload } else { self.timeouts.reply };
        self.exchange(&id, &line, Instant::now() + time).map_err(|failure| {
            self.broken = Some(failure.clone());
            self.spec.error(failure)
        })
    }
}

/// Sessions of this process take turns per runtime, in the order they came: a reload holds the pipe
/// until it has settled, and what follows waits instead of finding it busy.
#[derive(Default)]
struct Turns {
    /// The next number to give out and the one whose turn it is.
    tickets: Mutex<HashMap<PathBuf, (u64, u64)>>,
    moved: Condvar,
}

static TURNS: LazyLock<Turns> = LazyLock::new(Turns::default);

struct Turn<'a>(&'a Path);

impl<'a> Turn<'a> {
    fn take(root: &'a Path) -> Self {
        let mut tickets = TURNS.tickets.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = tickets.entry(root.to_owned()).or_default();
        let mine = entry.0;
        entry.0 += 1;
        let _held = TURNS
            .moved
            .wait_while(tickets, |tickets| tickets.get(root).is_some_and(|entry| entry.1 != mine))
            .unwrap_or_else(PoisonError::into_inner);
        Self(root)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut tickets = TURNS.tickets.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = tickets.get_mut(self.0) {
            entry.1 += 1;
            if entry.0 == entry.1 {
                tickets.remove(self.0);
            }
        }
        TURNS.moved.notify_all();
    }
}

/// A reload that still waits for its turn. One asked for meanwhile is that same reload.
#[derive(Default)]
struct WaitingReload {
    result: Mutex<Option<ControlResult<ReloadReply>>>,
    done: Condvar,
}

static WAITING_RELOADS: LazyLock<Mutex<HashMap<PathBuf, Arc<WaitingReload>>>> = LazyLock::new(Default::default);

fn stop_sharing(root: &Path, reload: &Arc<WaitingReload>) {
    let mut waiting = WAITING_RELOADS.lock().unwrap_or_else(PoisonError::into_inner);
    if waiting.get(root).is_some_and(|other| Arc::ptr_eq(other, reload)) {
        waiting.remove(root);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlStatus {
    pub version: Option<String>,
    /// Frames are running. Everything else is refused before.
    pub ready: bool,
    pub generation: Option<u32>,
    pub hidden: bool,
    pub menu_only: Option<bool>,
    pub reloading: bool,
    pub failures: u64,
}

/// What a settled reload did. EFMR fills the scripts, EFF the Mods.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReloadReply {
    pub generation: Option<u32>,
    pub scripts: u64,
    pub native_entries: u64,
    pub fallback_packs: u64,
    pub shader_conflicts: u64,
    pub failures: u64,
    pub mods: u64,
    pub refreshed: u64,
    pub failed: u64,
    pub ms: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HiddenReply {
    pub hidden: bool,
    pub changed: bool,
}

/// Every control of the loaded Mods: keys and menus of EFMR, or Mods of EFF.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlListReply {
    pub generation: Option<u32>,
    /// The runtime left out what did not fit into a reply.
    pub truncated: bool,
    pub total_keys: Option<usize>,
    pub keys: Option<Vec<ScriptKey>>,
    pub menus: Vec<MenuControls>,
    pub animations: Vec<AnimationTrack>,
    pub mods: Vec<EffModControls>,
}

#[derive(Clone, Debug)]
pub struct Listed {
    pub status: ControlStatus,
    pub list: ControlListReply,
}

/// What using a control did, and the controls as they are now.
#[derive(Clone, Debug)]
pub struct Used {
    pub outcome: ControlResult<()>,
    pub listed: Listed,
}

/// Stand-ins of tests.
#[derive(Clone, Debug, Default)]
pub(super) struct Overrides {
    pub pipe_name: Option<String>,
    pub process: Option<Option<u32>>,
    pub version: Option<Option<String>>,
    pub timeouts: Timeouts,
}

/// A runtime in its folder.
#[derive(Clone, Debug)]
pub struct Control {
    pub spec: &'static Spec,
    pub root: PathBuf,
    overrides: Overrides,
}

impl Control {
    pub fn new(spec: &'static Spec, root: impl Into<PathBuf>) -> Self {
        Self::with(spec, root, Overrides::default())
    }

    pub(super) fn with(spec: &'static Spec, root: impl Into<PathBuf>, overrides: Overrides) -> Self {
        Self { spec, root: root.into(), overrides }
    }

    /// Whether the game the loader started still runs.
    pub fn is_running(&self) -> bool {
        self.process().is_some()
    }

    fn process(&self) -> Option<u32> {
        self.overrides.process.unwrap_or_else(|| self.spec.game_process(&self.root))
    }

    fn version(&self) -> Option<String> {
        let read = || (self.spec.read_version)(&std::fs::read(self.root.join(self.spec.runtime_file)).ok()?);
        self.overrides.version.clone().unwrap_or_else(read)
    }

    /// Runs `work` with one connection, after the sessions that came before.
    pub(super) fn session<T>(&self, work: impl FnOnce(&mut Connection) -> ControlResult<T>) -> ControlResult<T> {
        let _turn = Turn::take(&self.root);
        let pid = self.process().ok_or_else(|| self.spec.error(Failure::NotRunning))?;
        let name = self.overrides.pipe_name.clone().unwrap_or_else(|| format!("{}{pid}", self.spec.pipe_name));
        let Some(mut connection) = Connection::open(self.spec, &name, pid, self.overrides.timeouts)? else {
            // No pipe of that name: a runtime from before the pipe, or one that could not create it.
            let too_old = self.spec.is_too_old(self.version().as_deref());
            return Err(self.spec.error(if too_old { Failure::TooOld } else { Failure::Unavailable }));
        };
        work(&mut connection)
    }

    fn call<T: DeserializeOwned>(&self, command: &str, arguments: &[&str]) -> ControlResult<T> {
        self.session(|connection| connection.request(command, arguments)?.read(self.spec))
    }

    pub fn status(&self) -> ControlResult<ControlStatus> {
        self.call("status", &[])
    }

    /// Reloads the Mods and returns when the reload has settled. The error tells why the runtime kept
    /// what it had.
    pub fn reload(&self) -> ControlResult<ReloadReply> {
        let (reload, mine) = {
            let mut waiting = WAITING_RELOADS.lock().unwrap_or_else(PoisonError::into_inner);
            match waiting.get(&self.root) {
                Some(reload) => (reload.clone(), false),
                None => {
                    let reload = Arc::new(WaitingReload::default());
                    waiting.insert(self.root.clone(), reload.clone());
                    (reload, true)
                }
            }
        };
        if mine {
            let result = self.session(|connection| {
                stop_sharing(&self.root, &reload);
                connection.request("reload", &[])?.read(self.spec)
            });
            // One that failed before it was sent is still shared.
            stop_sharing(&self.root, &reload);
            *reload.result.lock().unwrap_or_else(PoisonError::into_inner) = Some(result.clone());
            reload.done.notify_all();
            return result;
        }
        let result = reload.result.lock().unwrap_or_else(PoisonError::into_inner);
        let result = reload.done.wait_while(result, |result| result.is_none()).unwrap_or_else(PoisonError::into_inner);
        result.clone().unwrap_or_else(|| Err(self.spec.error(Failure::Disconnected)))
    }

    pub fn set_hidden(&self, hidden: bool) -> ControlResult<HiddenReply> {
        self.call("mods", &[if hidden { "hide" } else { "show" }])
    }

    /// Switches the state the runtime reports.
    pub fn toggle_hidden(&self) -> ControlResult<HiddenReply> {
        self.session(|connection| {
            let status: ControlStatus = connection.request("status", &[])?.read(self.spec)?;
            connection.request("mods", &[if status.hidden { "show" } else { "hide" }])?.read(self.spec)
        })
    }

    pub fn list(&self) -> ControlResult<Listed> {
        self.session(|connection| self.list_with(connection))
    }

    fn list_with(&self, connection: &mut Connection) -> ControlResult<Listed> {
        Ok(Listed {
            status: connection.request("status", &[])?.read(self.spec)?,
            list: connection.request("list", &[])?.read(self.spec)?,
        })
    }

    /// Uses one control and lists again for the new values. A refusal is part of the result, since the
    /// list that comes with it is newer than the one the control was taken from.
    pub fn use_control(&self, action: &ControlUse) -> ControlResult<Used> {
        let words = self.words(action).ok_or_else(|| self.spec.error(Failure::Invalid))?;
        self.session(|connection| {
            let arguments: Vec<&str> = words.iter().skip(1).map(String::as_str).collect();
            let reply = connection.request(&words[0], &arguments)?;
            Ok(Used { outcome: reply.accepted(self.spec).map(|_| ()), listed: self.list_with(connection)? })
        })
    }

    /// The command of a control with its arguments. Nothing when the control cannot be used that way.
    fn words(&self, action: &ControlUse) -> Option<Vec<String>> {
        use TargetKind::*;
        let target = &action.target;
        let number = |value: f64| Some(js::number(value)).filter(|text| value.is_finite() && text.len() <= MAX_DECIMAL);
        let efmr = self.spec.name == "EFMR";
        let (command, last) = match (target.kind, action.how) {
            (Key, UseKind::Press) => ("key", None),
            (Button, UseKind::Press) => ("button", None),
            (Action, UseKind::Press) => ("action", None),
            (Key, UseKind::Back) if efmr => ("key", Some("back".to_owned())),
            (Button, UseKind::Secondary) => ("button", Some("secondary".to_owned())),
            (Slider, UseKind::Set(value)) => ("slider", Some(number(value)?)),
            (Value, UseKind::Set(value)) => ("value", Some(number(value)?)),
            (Animation, UseKind::Play) if efmr => ("play", None),
            (Animation, UseKind::Pause) if efmr => ("pause", None),
            (Animation, UseKind::Set(value)) if efmr && (0.1..=4.).contains(&value) => ("speed", Some(number(value)?)),
            _ => return None,
        };
        let mut words = vec![command.to_owned(), target.generation?.to_string()];
        words.extend(target.indices.iter().map(u32::to_string));
        words.extend(last);
        Some(words)
    }
}

/// Asks through the pipe, and uses `keys` only when the pipe could not be reached. Once a request may
/// have reached the game its outcome counts.
pub fn prefer_channel<T>(
    channel: impl FnOnce() -> ControlResult<T>,
    keys: impl FnOnce(ControlError) -> Result<T>,
) -> Result<T> {
    match channel() {
        Err(error) if error.is_unreachable() => keys(error),
        result => Ok(result?),
    }
}

#[cfg(test)]
pub(super) mod tests;
