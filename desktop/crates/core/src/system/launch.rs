//! Starting programs. None of them shows a console window.
//!
//! | | |
//! | --- | --- |
//! | [`Program::run`] | waits and returns what it printed |
//! | [`Program::run_lines`] | waits and passes each line on as it comes |
//! | [`Program::start`] | a worker to talk to through its pipes |
//! | [`Program::detach`] | goes on without the manager |
//! | [`launch`] | starts a game or a tool, asking for administrator rights when it needs them |

use std::{
    ffi::{OsStr, OsString},
    io::{BufRead, BufReader, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::{CommandExt, ExitStatusExt},
    },
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, HANDLE},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
            },
            Threading::{
                CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS,
                GetProcessId, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW,
            },
        },
        UI::{
            Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL},
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

use super::windows::{Apartment, end_process_tree, is_process_elevated};
use crate::support::{
    error::{canceled, coded},
    task::CancelToken,
};

/// The code of the error of a program that was ended because its time was up.
pub const TIMED_OUT: &str = "programTimedOut";

/// How long to wait for the end of the output of a program that has ended: something it started
/// may hold its pipes.
const DRAIN: Duration = Duration::from_secs(2);

/// A program to start.
#[derive(Clone, Default)]
#[must_use = "a program is started by run, start or detach"]
pub struct Program {
    path: PathBuf,
    arguments: Vec<OsString>,
    folder: Option<PathBuf>,
    environment: Vec<(OsString, Option<OsString>)>,
    input: Option<Vec<u8>>,
    timeout: Option<Duration>,
    cancel: Option<CancelToken>,
    outlives: bool,
    visible: bool,
}

/// How a program ended and what it printed.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn is_success(&self) -> bool {
        self.code == 0
    }
    pub fn text(&self) -> String {
        decode(&self.stdout)
    }
    pub fn error_text(&self) -> String {
        decode(&self.stderr)
    }
    /// Fails with what the program said when its exit code is not 0.
    pub fn checked(self) -> Result<Self> {
        if self.is_success() {
            return Ok(self);
        }
        let said = [self.error_text(), self.text()].into_iter().map(|text| text.trim().to_owned()).find(|text| !text.is_empty());
        bail!(said.unwrap_or_else(|| crate::t!("backend.overlay.helper.helperExitedWithCode", code = self.code)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Out,
    Error,
}

/// Text a console program printed: UTF-8, or the code page of a Chinese system.
pub fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
        Err(_) => encoding_rs::GB18030.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Program {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into(), ..Self::default() }
    }
    /// A program of Windows, such as `netsh.exe`.
    pub fn system(name: &str) -> Self {
        Self::new(system_folder().join(name))
    }
    pub fn arg(mut self, argument: impl Into<OsString>) -> Self {
        self.arguments.push(argument.into());
        self
    }
    pub fn args<A: Into<OsString>>(mut self, arguments: impl IntoIterator<Item = A>) -> Self {
        self.arguments.extend(arguments.into_iter().map(Into::into));
        self
    }
    /// The working folder. Without one it is the manager's.
    pub fn folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.folder = Some(folder.into());
        self
    }
    pub fn env(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.environment.push((name.into(), Some(value.into())));
        self
    }
    pub fn without_env(mut self, name: impl Into<OsString>) -> Self {
        self.environment.push((name.into(), None));
        self
    }
    /// Written to the program's input, which is closed afterwards.
    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = Some(input.into());
        self
    }
    /// Ends the program, and what it started, after this time.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
    /// Ends the program, and what it started, on request.
    pub fn cancel(mut self, token: &CancelToken) -> Self {
        self.cancel = Some(token.clone());
        self
    }
    /// Lets the program, and what it starts, go on when the manager ends in the middle. Without
    /// this a program started by `run` or `start` ends with the manager.
    pub fn outlives_manager(mut self) -> Self {
        self.outlives = true;
        self
    }
    /// Shows the program's window when it is started by [`detach`](Self::detach).
    pub fn visible(mut self) -> Self {
        self.visible = true;
        self
    }

    fn name(&self) -> String {
        self.path.file_name().unwrap_or(self.path.as_os_str()).to_string_lossy().into_owned()
    }

    fn spawn(&self, input: Stdio) -> Result<(Child, Option<Tie>)> {
        let mut command = Command::new(&self.path);
        command.args(&self.arguments).stdin(input).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Some(folder) = &self.folder {
            command.current_dir(folder);
        }
        for (name, value) in &self.environment {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        let mut child = command.spawn().with_context(|| self.path.display().to_string())?;
        if let Some(bytes) = self.input.clone()
            && let Some(mut pipe) = child.stdin.take()
        {
            // A program that does not read must not block the caller.
            std::thread::spawn(move || {
                let _ = pipe.write_all(&bytes);
            });
        }
        let tie = if self.outlives { None } else { Tie::new(&child) };
        Ok((child, tie))
    }

    /// Starts the program with pipes for its input and output.
    pub fn start(&self) -> Result<Worker> {
        let (mut child, tie) = self.spawn(Stdio::piped())?;
        let (sender, lines) = mpsc::channel();
        if let Some(pipe) = child.stdout.take() {
            read_lines(pipe, Stream::Out, sender.clone());
        }
        if let Some(pipe) = child.stderr.take() {
            read_lines(pipe, Stream::Error, sender);
        }
        Ok(Worker {
            pid: child.id(),
            input: Mutex::new(child.stdin.take()),
            child: Mutex::new(child),
            lines: Mutex::new(lines),
            program: self.clone(),
            started: Instant::now(),
            tie: Mutex::new(tie),
        })
    }

    /// Runs the program to its end. Any exit code is an answer; see [`Output::checked`].
    pub fn run(&self) -> Result<Output> {
        let (mut child, tie) = self.spawn(if self.input.is_some() { Stdio::piped() } else { Stdio::null() })?;
        let (sender, ends) = mpsc::channel();
        let stdout = collect(child.stdout.take(), sender.clone());
        let stderr = collect(child.stderr.take(), sender);
        let code = self.wait(&mut child, Instant::now())?;
        let deadline = Instant::now() + DRAIN;
        for _ in 0..2 {
            let _ = ends.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
        release(tie);
        let output = Output { code, stdout: std::mem::take(&mut lock(&stdout)), stderr: std::mem::take(&mut lock(&stderr)) };
        Ok(output)
    }

    /// The output of a program that has to succeed.
    pub fn run_text(&self) -> Result<String> {
        Ok(self.run()?.checked()?.text())
    }

    /// Runs the program to its end and passes its lines on. Returns the exit code.
    pub fn run_lines(&self, mut line: impl FnMut(Stream, &str)) -> Result<i32> {
        let worker = self.start()?;
        worker.close_input();
        while let Some((stream, text)) = worker.next()? {
            line(stream, &text);
        }
        worker.wait()
    }

    fn wait(&self, child: &mut Child, started: Instant) -> Result<i32> {
        let mut pause = Duration::from_millis(1);
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status.code().unwrap_or(-1));
            }
            if let Err(error) = self.may_continue(started) {
                end_process_tree(child.id());
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(25));
        }
    }

    fn timed_out(&self) -> anyhow::Error {
        coded(TIMED_OUT, crate::t!("desktop.programTimedOut", name = self.name()))
    }

    fn may_continue(&self, started: Instant) -> Result<()> {
        if self.cancel.as_ref().is_some_and(CancelToken::is_canceled) {
            return Err(canceled());
        }
        if self.timeout.is_some_and(|timeout| started.elapsed() >= timeout) { Err(self.timed_out()) } else { Ok(()) }
    }

    /// Starts the program on its own and returns its process id. It has no pipes and goes on
    /// when the manager ends.
    pub fn detach(&self) -> Result<u32> {
        let mut line: Vec<u16> = command_line(&self.path, &self.arguments).encode_wide().chain([0]).collect();
        let path = HSTRING::from(self.path.as_os_str());
        let folder = self.folder.as_ref().map(|folder| HSTRING::from(folder.as_os_str()));
        let environment = (!self.environment.is_empty()).then(|| environment_block(&self.environment));
        // Windows PowerShell ends without running its script when it has no console at all.
        let is_shell = matches!(self.name().to_lowercase().trim_end_matches(".exe"), "powershell" | "pwsh");
        let flags = if is_shell { CREATE_NO_WINDOW } else { DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP };
        let mut startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        if !self.visible {
            startup.dwFlags = STARTF_USESHOWWINDOW;
            startup.wShowWindow = SW_HIDE.0 as u16;
        }
        let mut process = PROCESS_INFORMATION::default();
        // SAFETY: every pointer refers to a buffer that lives until after the call, and the
        // command line is writable and ends with a zero.
        unsafe {
            CreateProcessW(
                if self.path.is_absolute() { PCWSTR(path.as_ptr()) } else { PCWSTR::null() },
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                flags | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ref().map(|block| block.as_ptr().cast()),
                folder.as_ref().map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
                &startup,
                &mut process,
            )
            .with_context(|| self.path.display().to_string())?;
            let _ = CloseHandle(process.hThread);
            let _ = CloseHandle(process.hProcess);
        }
        Ok(process.dwProcessId)
    }
}

/// A program that is running, with its input and output. Dropping it leaves the program running.
pub struct Worker {
    pid: u32,
    child: Mutex<Child>,
    input: Mutex<Option<ChildStdin>>,
    lines: Mutex<mpsc::Receiver<(Stream, String)>>,
    program: Program,
    started: Instant,
    tie: Mutex<Option<Tie>>,
}

impl Worker {
    pub fn pid(&self) -> u32 {
        self.pid
    }
    /// Writes a line to the program's input.
    pub fn send(&self, line: &str) -> Result<()> {
        let mut input = lock(&self.input);
        let pipe = input.as_mut().ok_or_else(|| anyhow!("the input of {} is closed", self.program.name()))?;
        pipe.write_all(format!("{line}\n").as_bytes())?;
        Ok(pipe.flush()?)
    }
    pub fn close_input(&self) {
        lock(&self.input).take();
    }
    /// The next line, or nothing when the output has ended. Ends the program and fails when its
    /// time is up or it was canceled.
    pub fn next(&self) -> Result<Option<(Stream, String)>> {
        self.next_within(None)
    }
    /// Like [`next`](Self::next), but fails with [`TIMED_OUT`] after a silence of `limit`. The
    /// program goes on then.
    pub fn next_within(&self, limit: Option<Duration>) -> Result<Option<(Stream, String)>> {
        let lines = lock(&self.lines);
        let asked = Instant::now();
        let mut ended: Option<Instant> = None;
        loop {
            match lines.recv_timeout(Duration::from_millis(25)) {
                Ok(line) => return Ok(Some(line)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if let Err(error) = self.program.may_continue(self.started) {
                self.stop();
                return Err(error);
            }
            if limit.is_some_and(|limit| asked.elapsed() >= limit) {
                return Err(self.program.timed_out());
            }
            if !self.is_running() && ended.get_or_insert_with(Instant::now).elapsed() >= DRAIN {
                return Ok(None);
            }
        }
    }
    pub fn is_running(&self) -> bool {
        matches!(lock(&self.child).try_wait(), Ok(None))
    }
    /// Waits for the end and returns the exit code.
    pub fn wait(&self) -> Result<i32> {
        loop {
            // The lock is not held while waiting, so that another thread can stop the program.
            if let Some(status) = lock(&self.child).try_wait()? {
                release(lock(&self.tie).take());
                return Ok(status.code().unwrap_or(-1));
            }
            if let Err(error) = self.program.may_continue(self.started) {
                self.stop();
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    /// Ends the program and everything it started.
    pub fn stop(&self) {
        end_process_tree(self.pid);
        let _ = lock(&self.child).kill();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        release(lock(&self.tie).take());
    }
}

fn read_lines(pipe: impl Read + Send + 'static, stream: Stream, sender: mpsc::Sender<(Stream, String)>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut line = Vec::new();
        while matches!(reader.read_until(b'\n', &mut line), Ok(length) if length > 0) {
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            if sender.send((stream, decode(&line))).is_err() {
                break;
            }
            line.clear();
        }
    });
}

fn collect(pipe: Option<impl Read + Send + 'static>, ended: mpsc::Sender<()>) -> Arc<Mutex<Vec<u8>>> {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let output = buffer.clone();
    std::thread::spawn(move || {
        let Some(mut pipe) = pipe else { return };
        let mut chunk = vec![0; 1 << 16];
        while let Ok(length) = pipe.read(&mut chunk) {
            if length == 0 {
                break;
            }
            lock(&output).extend_from_slice(&chunk[..length]);
        }
        let _ = ended.send(());
    });
    buffer
}

/// A job object that ends the program when the manager ends, however that happens.
struct Tie(OwnedHandle);

impl Tie {
    fn new(child: &Child) -> Option<Self> {
        // SAFETY: the job handle is owned by the returned value; the child outlives the call.
        unsafe {
            let job = CreateJobObjectW(None, None).ok()?;
            let tie = Self(OwnedHandle::from_raw_handle(job.0));
            tie.limit(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE).ok()?;
            AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())).ok()?;
            Some(tie)
        }
    }
    fn limit(&self, flags: JOB_OBJECT_LIMIT) -> windows::core::Result<()> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = flags;
        // SAFETY: the structure matches the information class and its size.
        unsafe {
            SetInformationJobObject(
                HANDLE(self.0.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        }
    }
}

/// Closing the job would end what the program left running, so its limit is lifted first.
fn release(tie: Option<Tie>) {
    if let Some(tie) = tie {
        let _ = tie.limit(JOB_OBJECT_LIMIT(0));
    }
}

pub(super) fn system_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32")
}

fn environment_block(changes: &[(OsString, Option<OsString>)]) -> Vec<u16> {
    let mut variables: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    for (name, value) in changes {
        variables.retain(|variable| !variable.0.eq_ignore_ascii_case(name));
        if let Some(value) = value {
            variables.push((name.clone(), value.clone()));
        }
    }
    variables.sort_by_key(|variable| variable.0.to_ascii_uppercase());
    let mut block = Vec::new();
    for (name, value) in variables {
        block.extend(name.encode_wide().chain([u16::from(b'=')]).chain(value.encode_wide()).chain([0]));
    }
    block.push(0);
    block
}

fn quote(argument: &OsStr) -> OsString {
    let (mark, backslash) = (u16::from(b'"'), u16::from(b'\\'));
    let mut quoted = vec![mark];
    let mut slashes = 0;
    for unit in argument.encode_wide() {
        if unit == mark {
            // Backslashes count as such only in front of a quote.
            quoted.extend(std::iter::repeat_n(backslash, slashes + 1));
        }
        slashes = if unit == backslash { slashes + 1 } else { 0 };
        quoted.push(unit);
    }
    quoted.extend(std::iter::repeat_n(backslash, slashes));
    quoted.push(mark);
    OsString::from_wide(&quoted)
}

/// One argument in the form a program reads back as it was, for a call that takes them as one text.
pub fn quote_argument(value: &str) -> String {
    quote(OsStr::new(value)).to_string_lossy().into_owned()
}

fn join_arguments(arguments: &[OsString]) -> OsString {
    let mut line = OsString::new();
    for (index, argument) in arguments.iter().enumerate() {
        if index > 0 {
            line.push(" ");
        }
        let plain = !argument.is_empty() && !argument.encode_wide().any(|unit| matches!(unit, 9 | 32 | 34));
        line.push(if plain { argument.clone() } else { quote(argument) });
    }
    line
}

fn command_line(path: &Path, arguments: &[OsString]) -> OsString {
    let mut line = OsString::from("\"");
    line.push(path);
    line.push("\"");
    if !arguments.is_empty() {
        line.push(" ");
        line.push(join_arguments(arguments));
    }
    line
}

fn shell_execute(verb: Option<&str>, path: &Path, folder: Option<&Path>, arguments: &OsStr) -> Result<Option<u32>> {
    let _apartment = Apartment::enter();
    let (verb, file, parameters) = (verb.map(HSTRING::from), HSTRING::from(path), HSTRING::from(arguments));
    let folder = folder.map(HSTRING::from);
    let pointer = |text: &Option<HSTRING>| text.as_ref().map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: pointer(&verb),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: pointer(&folder),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the strings live until after the call; the process handle, if any, is closed here.
    unsafe {
        if let Err(error) = ShellExecuteExW(&mut info) {
            if error.code() == ERROR_CANCELLED.to_hresult() {
                return Err(canceled());
            }
            return Err(error).with_context(|| path.display().to_string());
        }
        if info.hProcess.is_invalid() {
            return Ok(None);
        }
        let pid = GetProcessId(info.hProcess);
        let _ = CloseHandle(info.hProcess);
        Ok(Some(pid).filter(|pid| *pid != 0))
    }
}

/// Opens a program the way Explorer does: Windows asks for permission when it needs an
/// administrator. `arguments` are passed on as they are; see [`quote_argument`]. The user
/// refusing is a cancellation.
pub fn open_with_shell(program: &Path, folder: &Path, arguments: &str) -> Result<()> {
    shell_execute(None, program, Some(folder), OsStr::new(arguments)).map(|_| ())
}

/// Opens a file, a folder or an address with the program Windows has for it.
pub(super) fn open_document(target: &OsStr) -> Result<()> {
    shell_execute(None, Path::new(target), None, OsStr::new("")).map(|_| ())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchOptions {
    /// Ask Windows for administrator rights when the manager does not have them.
    pub require_elevation: bool,
    /// Start without showing a window. A game is started visible.
    pub hidden: bool,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self { require_elevation: true, hidden: true }
    }
}

/// Starts a program that goes on without the manager, and returns its process id when Windows
/// tells. The user refusing administrator rights is a cancellation.
pub fn launch<A: Into<OsString>>(
    program: &Path,
    folder: &Path,
    arguments: impl IntoIterator<Item = A>,
    options: LaunchOptions,
) -> Result<Option<u32>> {
    let arguments: Vec<OsString> = arguments.into_iter().map(Into::into).collect();
    if options.require_elevation && !is_process_elevated() {
        return shell_execute(Some("runas"), program, Some(folder), &join_arguments(&arguments));
    }
    let program = Program { visible: !options.hidden, ..Program::new(program) };
    program.folder(folder).args(arguments).detach().map(Some)
}

/// Starts a program that goes on by itself, with its window and the rights of this process. One
/// that insists on an administrator is started with Windows asking for permission.
pub fn start(program: &Path, folder: &Path, args: &[impl AsRef<str>]) -> Result<()> {
    let arguments: Vec<OsString> = args.iter().map(|argument| argument.as_ref().into()).collect();
    let started = Program::new(program).folder(folder).args(arguments.clone()).visible().detach();
    match started {
        Err(error) if error.downcast_ref::<windows::core::Error>().is_some_and(|error| error.code() == ERROR_ELEVATION_REQUIRED.to_hresult()) => {
            shell_execute(None, program, Some(folder), &join_arguments(&arguments)).map(|_| ())
        }
        started => started.map(|_| ()),
    }
}

/// [`start`] with administrator rights, for which Windows asks unless this process has them.
pub fn start_elevated(program: &Path, folder: &Path, args: &[impl AsRef<str>]) -> Result<()> {
    let arguments: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
    launch(program, folder, arguments, LaunchOptions { require_elevation: true, hidden: false }).map(|_| ())
}

/// Runs a console program without its window and waits for it. It is ended after `timeout`.
pub fn run_hidden(program: impl AsRef<OsStr>, args: &[&str], timeout: Duration) -> Result<std::process::Output> {
    let Output { code, stdout, stderr } = Program::new(program.as_ref()).args(args.iter().copied()).timeout(timeout).run()?;
    Ok(std::process::Output { status: ExitStatus::from_raw(code as u32), stdout, stderr })
}

/// Runs a command line the user wrote, through `cmd.exe`, and waits for its end.
pub fn run_command_line(command: &str) -> Result<Output> {
    let mut shell = Command::new(system_folder().join("cmd.exe"));
    shell.raw_arg("/d /s /c \"").raw_arg(command).raw_arg("\"").creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::null());
    let output = shell.output()?;
    Ok(Output { code: output.status.code().unwrap_or(-1), stdout: output.stdout, stderr: output.stderr })
}

/// A PowerShell script, for the few things Windows offers nowhere else.
pub fn powershell(script: &str) -> Program {
    use base64::Engine;
    let units: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    Program::system("WindowsPowerShell\\v1.0\\powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-EncodedCommand"])
        .arg(base64::engine::general_purpose::STANDARD.encode(units))
        // A module path inherited from PowerShell 7 keeps Windows PowerShell from loading its own modules.
        .without_env("PSModulePath")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{error_code, is_canceled};

    #[test]
    fn arguments_are_quoted_so_that_programs_read_them_back() {
        assert_eq!(quote_argument("a b"), r#""a b""#);
        assert_eq!(quote_argument(r#"C:\x\"#), r#""C:\x\\""#);
        assert_eq!(quote_argument(r#"a\"b\c"#), r#""a\\\"b\c""#);
        let arguments = ["--xxmi", "EFMI", "with spaces\\", ""].map(OsString::from);
        assert_eq!(join_arguments(&arguments), "--xxmi EFMI \"with spaces\\\\\" \"\"");
    }

    #[test]
    fn a_program_is_read_to_its_end_and_ended_on_request() {
        let echo = Program::system("cmd.exe").args(["/d", "/c", "echo %QAQR_TEST%&echo two 1>&2&exit 3"]).env("QAQR_TEST", "one");
        let output = echo.run().unwrap();
        assert_eq!((output.code, output.text().trim(), output.error_text().trim()), (3, "one", "two"));
        assert_eq!(output.checked().unwrap_err().to_string(), "two");
        let mut lines = Vec::new();
        assert_eq!(echo.run_lines(|_, line| lines.push(line.trim().to_owned())).unwrap(), 3);
        lines.sort();
        assert_eq!(lines, ["one", "two"]);

        let started = Instant::now();
        let slow = Program::system("ping.exe").args(["-n", "30", "127.0.0.1"]);
        assert_eq!(error_code(&slow.clone().timeout(Duration::from_millis(200)).run().unwrap_err()), Some(TIMED_OUT));
        let token = CancelToken::new();
        token.cancel();
        assert!(is_canceled(&slow.cancel(&token).run_lines(|_, _| {}).unwrap_err()));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(run_hidden("no-such-program.exe", &[], Duration::from_secs(1)).is_err());
    }

    #[test]
    fn a_worker_answers_what_it_is_sent() {
        let worker = Program::system("findstr.exe").arg("^").start().unwrap();
        worker.send("你好").unwrap();
        worker.close_input();
        assert_eq!(worker.next().unwrap(), Some((Stream::Out, "你好".into())));
        assert_eq!(worker.next().unwrap(), None);
        assert_eq!(worker.wait().unwrap(), 0);
    }

    #[test]
    fn a_detached_program_gets_its_folder_environment_and_arguments() {
        let folder = tempfile::tempdir().unwrap();
        let script = "echo %QAQR_TEST%>out.txt";
        Program::system("cmd.exe").args(["/d", "/c", script]).folder(folder.path()).env("QAQR_TEST", "值").detach().unwrap();
        let file = folder.path().join("out.txt");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !std::fs::read(&file).is_ok_and(|text| !text.is_empty()) {
            assert!(Instant::now() < deadline, "the program wrote nothing");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(["值", "?"].contains(&decode(&std::fs::read(&file).unwrap()).trim()));
        assert!(start(Path::new("no-such-program.exe"), folder.path(), &["x"]).is_err());
    }

    #[test]
    fn a_command_line_goes_through_the_shell() {
        let output = run_command_line("echo \"a b\" & exit /b 2").unwrap();
        assert_eq!((output.code, output.text().trim()), (2, "\"a b\""));
    }
}
