//! Running console programs that pack and unpack.

use std::{
    ffi::OsStr,
    io::{Read, Write},
    os::windows::{
        io::{AsHandle, AsRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Command, Stdio},
    sync::LazyLock,
    thread,
    time::Duration,
};

use regex::Regex;
use windows::Win32::{
    Foundation::{HANDLE, WAIT_TIMEOUT},
    System::Threading::{CREATE_NO_WINDOW, INFINITE, TerminateProcess, WaitForSingleObject},
};

use crate::prelude::*;

/// What a console program answered.
#[derive(Clone, Debug, Default)]
pub struct Output {
    /// The exit code, -1 when the program was stopped.
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn success(&self) -> bool {
        self.code == 0
    }

    /// What the program said went wrong.
    pub fn complaint(&self) -> &str {
        if self.stderr.trim().is_empty() { &self.stdout } else { &self.stderr }
    }
}

/// The end of a program's output that the log keeps, in letters.
const MOST_LOGGED: usize = 4000;

/// A program that did not do its work. It reads as the sentence for the user; what the program
/// printed is for the log.
#[derive(Debug)]
pub struct Failure {
    message: String,
    pub output: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

impl Output {
    /// Whether the program asked for a password or refused the one it got. UnRAR ends with 11 then.
    pub fn is_locked(&self) -> bool {
        static LOCKED: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)enter password\s*\(|wrong password|incorrect password|输入密码|密码不正确|密碼不正確|輸入密碼").unwrap()
        });
        !self.success() && (self.code == 11 || LOCKED.is_match(&self.stdout) || LOCKED.is_match(&self.stderr))
    }

    /// Why an archive was not unpacked. It is called damaged only when the program says so: a
    /// folder that cannot be written looks the same by the exit code.
    pub fn failure(&self) -> Error {
        static FULL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)空间不足|not enough space").unwrap());
        static DAMAGED: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?i)crc failed|data error|headers? error|checksum error|unexpected end of|as archive|as \[\w+\] archive|is not rar archive|corrupt|校验和错误|文件末尾|不是 RAR|损坏",
            )
            .unwrap()
        });
        // Not the list of files in front of it: their names can say anything.
        let complaint = self.complaint().trim();
        let message = if FULL.is_match(complaint) {
            t!("desktop.archives.diskFull")
        } else if self.is_locked() {
            t!("characters.import.passwordRequired")
        } else if DAMAGED.is_match(complaint) {
            t!("desktop.archives.damaged")
        } else {
            t!("desktop.archives.failed")
        };
        let start = complaint.char_indices().rev().nth(MOST_LOGGED - 1).map_or(0, |(at, _)| at);
        let output = format!("{} (code {})", &complaint[start..], self.code);
        Failure { message, output }.into()
    }
}

/// A program to run without a window. Its input is closed after the password, so a program that
/// asks for one it did not get ends instead of waiting.
pub struct Program<'a> {
    command: Command,
    input: Option<&'a str>,
    timeout: Option<Duration>,
    limit: usize,
    cancel: Option<&'a task::CancelToken>,
}

impl<'a> Program<'a> {
    pub fn new(program: impl AsRef<OsStr>) -> Self {
        let mut command = Command::new(program);
        command.creation_flags(CREATE_NO_WINDOW.0);
        Self { command, input: None, timeout: None, limit: 16 << 20, cancel: None }
    }

    pub fn argument(mut self, argument: impl AsRef<OsStr>) -> Self {
        self.command.arg(argument);
        self
    }

    pub fn arguments<S: AsRef<OsStr>>(mut self, arguments: impl IntoIterator<Item = S>) -> Self {
        self.command.args(arguments);
        self
    }

    /// An argument that ends in a path, such as `-o<folder>`.
    pub fn option(mut self, prefix: &str, path: &Path) -> Self {
        let mut argument = std::ffi::OsString::from(prefix);
        argument.push(path);
        self.command.arg(argument);
        self
    }

    pub fn folder(mut self, folder: &Path) -> Self {
        self.command.current_dir(folder);
        self
    }

    /// Typed into the program. It never appears on the command line.
    pub fn password(mut self, password: Option<&'a str>) -> Self {
        self.input = password;
        self
    }

    /// Stops the program after this time.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Stops the program once it printed this many bytes.
    pub fn limit(mut self, bytes: usize) -> Self {
        self.limit = bytes;
        self
    }

    pub fn cancel(mut self, cancel: &'a task::CancelToken) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Waits for the program. It fails only when the program cannot start or was canceled.
    pub fn run(self) -> Result<Output> {
        let Self { mut command, input, timeout, limit, cancel } = self;
        if let Some(cancel) = cancel {
            cancel.check()?;
        }
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        if let Some(mut stdin) = child.stdin.take()
            && let Some(input) = input
        {
            // The program may end without reading it.
            let _ = writeln!(stdin, "{input}");
        }
        if let Some(cancel) = cancel {
            let process = child.as_handle().try_clone_to_owned()?;
            cancel.on_cancel(move || stop(&process));
        }
        let streams = (child.stdout.take(), child.stderr.take());
        let process = child.as_handle().try_clone_to_owned()?;
        let (stopped, stdout, stderr) = thread::scope(|scope| {
            let stdout = scope.spawn(|| streams.0.map(|stream| read(stream, limit, &process)).unwrap_or_default());
            let stderr = scope.spawn(|| streams.1.map(|stream| read(stream, limit, &process)).unwrap_or_default());
            let wait = timeout.map_or(INFINITE, |timeout| timeout.as_millis().min(u128::from(INFINITE - 1)) as u32);
            // SAFETY: the handle stays open until the scope ends.
            let expired = unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), wait) } == WAIT_TIMEOUT;
            if expired {
                stop(&process);
            }
            let (stdout, limited) = stdout.join().unwrap_or_default();
            let (stderr, _) = stderr.join().unwrap_or_default();
            (expired || limited, stdout, stderr)
        });
        let status = child.wait()?;
        if let Some(cancel) = cancel {
            cancel.check()?;
        }
        Ok(Output {
            code: if stopped { -1 } else { status.code().unwrap_or(-1) },
            stdout: decode(&stdout),
            stderr: decode(&stderr),
        })
    }
}

fn stop(process: &OwnedHandle) {
    // SAFETY: the handle is open. Ending a process that already ended fails without effect.
    let _ = unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) };
}

fn read(mut stream: impl Read, limit: usize, process: &OwnedHandle) -> (Vec<u8>, bool) {
    let mut output = Vec::new();
    let mut buffer = [0; 16 << 10];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return (output, false),
            Ok(length) => output.extend_from_slice(&buffer[..length]),
        }
        if output.len() > limit {
            stop(process);
            return (output, true);
        }
    }
}

/// UTF-8, or GBK for programs that print in the system's code page.
fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::GBK.decode_without_bom_handling(bytes).0.into_owned(),
    }
}
