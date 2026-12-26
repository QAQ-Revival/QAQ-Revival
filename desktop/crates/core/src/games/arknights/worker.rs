//! Runs the tools: one request, one answer, with a limit on time and size.

use std::{
    io::{Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt as _,
    },
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::HANDLE,
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAndIoAccountingInformation,
            JobObjectExtendedLimitInformation, QueryInformationJobObject,
        },
        Threading::{CREATE_NO_WINDOW, GetProcessIoCounters, IO_COUNTERS},
    },
};

use crate::{
    error,
    prelude::*,
    support::{
        logger::{self, Area, Level},
        task::CancelToken,
    },
};

/// How much of what a tool writes beside its answer is kept.
const KEPT_ERRORS: usize = 16384;

/// The tools that run now, to end them with the manager.
static RUNNING: Mutex<Vec<Arc<Mutex<Child>>>> = Mutex::new(Vec::new());

pub struct Run<'a> {
    pub program: &'a Path,
    /// When set, record the tool's process I/O under this operation.
    pub measure: Option<&'static str>,
    pub arguments: &'a [&'a str],
    /// Written to the tool's input, which is then closed.
    pub input: String,
    pub timeout: Duration,
    /// The time limit counts from the last line the tool wrote, not from its start.
    pub reporting: bool,
    pub max_output: usize,
    pub cancel: Option<&'a CancelToken>,
    /// Gets every line the tool writes beside its answer.
    pub on_line: Option<&'a mut dyn FnMut(&str)>,
}

pub struct Answer {
    /// Nothing for a tool that was ended from outside.
    pub code: Option<i32>,
    pub output: Vec<u8>,
    pub errors: String,
}

/// A library build starts worker processes after it receives its input. Assign the
/// parent before writing the request. The job has no limits and never owns the game.
fn account_children(child: &Child) -> Option<OwnedHandle> {
    // SAFETY: the returned handle owns the new job. Both handles are live during assignment.
    unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let owned = OwnedHandle::from_raw_handle(job.0);
        AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())).ok()?;
        Some(owned)
    }
}

/// Windows I/O counters include cached and pipe traffic. They are not disk wear counters.
fn io_counts(child: &Child, job: Option<&OwnedHandle>) -> Value {
    let mut info = JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION::default();
    // SAFETY: the handles are borrowed for each query and the output types match the APIs.
    let (scope, io) = unsafe {
        if let Some(job) = job
            && QueryInformationJobObject(
                Some(HANDLE(job.as_raw_handle())),
                JobObjectBasicAndIoAccountingInformation,
                (&raw mut info).cast(),
                size_of_val(&info) as u32,
                None,
            )
            .is_ok()
        {
            ("processTree", info.IoInfo)
        } else {
            let mut io = IO_COUNTERS::default();
            if GetProcessIoCounters(HANDLE(child.as_raw_handle()), &mut io).is_err() {
                return Value::Null;
            }
            ("process", io)
        }
    };
    let mut counts = json!({ "scope": scope, "readBytes": io.ReadTransferCount, "writeBytes": io.WriteTransferCount });
    if let Some(job) = job {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // SAFETY: the job handle is live and the query writes one extended limit structure.
        let read = unsafe {
            QueryInformationJobObject(
                Some(HANDLE(job.as_raw_handle())),
                JobObjectExtendedLimitInformation,
                (&raw mut limits).cast(),
                size_of_val(&limits) as u32,
                None,
            )
        };
        if read.is_ok() {
            counts["peakJobMemoryBytes"] = limits.PeakJobMemoryUsed.into();
        }
    }
    counts
}

enum Event {
    Output(Vec<u8>),
    Error(Vec<u8>),
    /// One of the two streams was closed.
    Closed,
    Canceled,
}

fn kill(child: &Mutex<Child>) {
    let _ = child.lock().unwrap_or_else(PoisonError::into_inner).kill();
}

/// Ends every tool that still runs.
pub fn stop_all() {
    for child in std::mem::take(&mut *RUNNING.lock().unwrap_or_else(PoisonError::into_inner)) {
        kill(&child);
    }
}

fn forward(mut stream: impl Read + Send + 'static, sender: Sender<Event>, wrap: fn(Vec<u8>) -> Event) {
    thread::spawn(move || {
        let mut buffer = vec![0; 1 << 16];
        while let Ok(length @ 1..) = stream.read(&mut buffer) {
            if sender.send(wrap(buffer[..length].to_vec())).is_err() {
                return;
            }
        }
        let _ = sender.send(Event::Closed);
    });
}

pub fn run(options: Run<'_>) -> Result<Answer> {
    let Run { program, measure, arguments, input, timeout, reporting, max_output, cancel, mut on_line } = options;
    let mut child = Command::new(program)
        .args(arguments)
        .current_dir(program.parent().unwrap_or(program))
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| program.display().to_string())?;
    let job = if reporting { account_children(&child) } else { None };
    let (sender, events) = channel();
    if let Some(stream) = child.stdout.take() {
        forward(stream, sender.clone(), Event::Output);
    }
    if let Some(stream) = child.stderr.take() {
        forward(stream, sender.clone(), Event::Error);
    }
    if let Some(mut stream) = child.stdin.take() {
        // A tool that ends early leaves the rest of its input unread. Its answer says why.
        thread::spawn(move || stream.write_all(input.as_bytes()));
    }
    if let Some(cancel) = cancel {
        let sender = sender.clone();
        cancel.on_cancel(move || drop(sender.send(Event::Canceled)));
    }
    let child = Arc::new(Mutex::new(child));
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner).push(child.clone());
    let mut lines = Lines::default();
    let mut answer = Answer { code: None, output: Vec::new(), errors: String::new() };
    let result = (|| {
        let mut deadline = Instant::now() + timeout;
        let mut open = 2;
        while open > 0 {
            match events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Event::Output(bytes)) => {
                    ensure!(answer.output.len() + bytes.len() <= max_output, t!("arknights.errors.tooLarge"));
                    answer.output.extend(bytes);
                }
                Ok(Event::Error(bytes)) => {
                    if reporting {
                        deadline = Instant::now() + timeout;
                    }
                    let text = lines.add(&bytes, on_line.as_deref_mut());
                    answer.errors.push_str(&text);
                    if answer.errors.len() > 2 * KEPT_ERRORS {
                        let start = answer.errors.ceil_char_boundary(answer.errors.len() - KEPT_ERRORS);
                        answer.errors.drain(..start);
                    }
                }
                Ok(Event::Closed) => open -= 1,
                Ok(Event::Canceled) => return Err(error::canceled()),
                Err(RecvTimeoutError::Timeout) => bail!(t!("arknights.errors.timeout")),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        // Both streams are closed: the tool is about to end.
        loop {
            if let Some(status) = child.lock().unwrap_or_else(PoisonError::into_inner).try_wait()? {
                answer.code = status.code();
                return Ok(());
            }
            ensure!(Instant::now() < deadline, t!("arknights.errors.timeout"));
            thread::sleep(Duration::from_millis(2));
        }
    })();
    if result.is_err() {
        kill(&child);
    }
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner).retain(|other| !Arc::ptr_eq(other, &child));
    if let Some(phase) = measure {
        let io = io_counts(&child.lock().unwrap_or_else(PoisonError::into_inner), job.as_ref());
        logger::event(
            Area::Mod,
            Level::Info,
            t!("desktop.arknights.ioStats"),
            json!({ "game": super::GAME, "phase": phase, "processIo": io, "exitCode": answer.code }),
        );
    }
    result.map(|()| answer)
}

/// Cuts a stream into lines. A character can be split between two pieces.
#[derive(Default)]
struct Lines {
    bytes: Vec<u8>,
    pending: String,
}

impl Lines {
    /// Returns the text of the piece.
    fn add(&mut self, bytes: &[u8], mut on_line: Option<&mut (dyn FnMut(&str) + '_)>) -> String {
        self.bytes.extend(bytes);
        let whole = match std::str::from_utf8(&self.bytes) {
            Ok(_) => self.bytes.len(),
            // At most three bytes of a character can be missing.
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            Err(_) => self.bytes.len(),
        };
        let rest = self.bytes.split_off(whole);
        let text = String::from_utf8_lossy(&std::mem::replace(&mut self.bytes, rest)).into_owned();
        self.pending.push_str(&text);
        while let Some(end) = self.pending.find('\n') {
            let line: String = self.pending.drain(..=end).collect();
            if let Some(on_line) = on_line.as_deref_mut() {
                on_line(line.trim_end_matches(['\r', '\n']));
            }
        }
        text
    }
}

/// Stands in for the tools and the game's names in tests of the service.
#[cfg(test)]
pub(super) mod fake {
    use super::*;
    use crate::games::arknights::names::Names;

    pub trait Tools: Send + Sync {
        fn capabilities(&self) -> Vec<&'static str>;
        fn native(&self, arguments: &[&str]) -> Result<Value>;
        fn worker(&self, request: &Value) -> Result<Value>;
    }

    type Fake = (Arc<dyn Tools>, Arc<Names>);
    static FAKE: Mutex<Option<Fake>> = Mutex::new(None);

    fn fake() -> Option<Fake> {
        FAKE.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn set(fake: Option<Fake>) {
        *FAKE.lock().unwrap_or_else(PoisonError::into_inner) = fake;
    }

    pub fn tools() -> Option<Arc<dyn Tools>> {
        fake().map(|(tools, _)| tools)
    }

    pub fn names() -> Option<Arc<Names>> {
        fake().map(|(_, names)| names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell<'a>(program: &'a Path, arguments: &'a [&'a str]) -> Run<'a> {
        Run {
            program,
            measure: None,
            arguments,
            input: String::new(),
            timeout: Duration::from_secs(20),
            reporting: false,
            max_output: 1 << 20,
            cancel: None,
            on_line: None,
        }
    }

    #[test]
    fn counts_io_from_a_finished_build_and_its_children() {
        let mut child = Command::new(std::env::var_os("ComSpec").unwrap())
            .args(["/d", "/c", "set /p gate=& echo test-input | findstr input"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let job = account_children(&child).unwrap();
        child.stdin.take().unwrap().write_all(b"start\r\n").unwrap();
        assert!(child.wait().unwrap().success());
        let io = io_counts(&child, Some(&job));
        assert_eq!(io["scope"], "processTree");
        assert!(io["peakJobMemoryBytes"].is_u64());
        assert!(io["readBytes"].as_u64().unwrap() >= 7);
        assert!(io["writeBytes"].as_u64().unwrap() >= 7);
    }

    #[test]
    fn a_tool_answers_reports_and_is_stopped() {
        let cmd = PathBuf::from(std::env::var_os("ComSpec").unwrap());
        let mut lines = Vec::new();
        let mut add = |line: &str| lines.push(line.to_owned());
        let answer = run(Run {
            input: "from the input\r\n".into(),
            on_line: Some(&mut add),
            ..shell(&cmd, &["/d", "/c", "findstr input& echo first>&2& echo second>&2& exit 3"])
        })
        .unwrap();
        assert_eq!((String::from_utf8_lossy(&answer.output).trim(), answer.code), ("from the input", Some(3)));
        assert_eq!(lines, ["first", "second"]);
        assert!(answer.errors.contains("second"));

        let token = CancelToken::new();
        let stop = token.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            stop.cancel();
        });
        let wait = ["/d", "/c", "ping -n 30 127.0.0.1"];
        let error = run(Run { cancel: Some(&token), ..shell(&cmd, &wait) }).err().unwrap();
        assert!(crate::error::is_canceled(&error));
        assert!(run(Run { timeout: Duration::from_millis(100), ..shell(&cmd, &wait) }).is_err());
    }

    #[test]
    fn lines_are_whole_whatever_the_pieces() {
        let mut lines = Lines::default();
        let mut found = Vec::new();
        for byte in "进度 1\r\n第二行\n".as_bytes() {
            lines.add(&[*byte], Some(&mut |line: &str| found.push(line.to_owned())));
        }
        assert_eq!(found, ["进度 1", "第二行"]);
    }
}
