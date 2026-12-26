//! The long-running `ArknightsTools --serve` that answers previews, so that a click does not pay
//! for starting it. Separate from the tools that build and deploy, which run once per request.

use std::{
    collections::VecDeque,
    io::{BufRead as _, BufReader, Write as _},
    os::windows::process::CommandExt as _,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Condvar, Mutex, MutexGuard, PoisonError, mpsc},
    time::Duration,
};

use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use super::service;
use crate::prelude::*;

/// Requests run one at a time: what the user asked for first, then what a page prepares ahead,
/// then card pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    #[default]
    User,
    Prefetch,
    Background,
}

/// Tools nobody asks anything are stopped after this long.
const IDLE: Duration = Duration::from_secs(90);
const TIMEOUT: Duration = Duration::from_secs(180);

struct Request {
    payload: Value,
    priority: Priority,
    answer: mpsc::Sender<Result<Value>>,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Request>,
    /// A thread takes requests from the queue.
    serving: bool,
    child: Option<Child>,
}

struct Worker {
    state: Mutex<State>,
    wake: Condvar,
}

/// The pipes of running tools. Lines are read on a thread of their own so that waiting for one
/// can end.
struct Pipes {
    input: ChildStdin,
    lines: mpsc::Receiver<String>,
}

impl Worker {
    const fn new() -> Self {
        let state = State { queue: VecDeque::new(), serving: false, child: None };
        Self { state: Mutex::new(state), wake: Condvar::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn request(&'static self, payload: Value, priority: Priority) -> Result<Value> {
        let (answer, answered) = mpsc::channel();
        let mut state = self.state();
        // Warming is a hint. The first request will start the same worker if a card
        // or a selection is already waiting, and the tools retain their catalogue.
        if payload["action"] == "preview-warm"
            && (!state.queue.is_empty() || state.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None))))
        {
            return Ok(json!({"success": true}));
        }
        let place = state.queue.iter().position(|other| other.priority > priority).unwrap_or(state.queue.len());
        state.queue.insert(place, Request { payload, priority, answer });
        if !state.serving {
            state.serving = true;
            task::detach("arknights-previews", || self.serve());
        }
        drop(state);
        self.wake.notify_one();
        answered.recv().unwrap_or_else(|_| Err(crate::error::canceled()))
    }

    fn serve(&self) {
        let mut pipes = None;
        let mut sequence = 0u64;
        loop {
            let state = self.state();
            let (mut state, _) = self
                .wake
                .wait_timeout_while(state, IDLE, |state| state.queue.is_empty())
                .unwrap_or_else(PoisonError::into_inner);
            let Some(request) = state.queue.pop_front() else {
                state.serving = false;
                end(&mut state.child);
                return;
            };
            drop(state);
            sequence += 1;
            let answer = self.answer(&mut pipes, sequence, request.payload);
            // Whoever asked may be gone.
            let _ = request.answer.send(answer);
        }
    }

    /// Sends one request. Tools that fail or hang are stopped, and the next request starts others.
    fn answer(&self, pipes: &mut Option<Pipes>, id: u64, payload: Value) -> Result<Value> {
        let running = self.state().child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)));
        let open = match pipes.take().filter(|_| running) {
            Some(open) => open,
            None => self.start()?,
        };
        let open = pipes.insert(open);
        let line = format!("{}\n", json!({ "id": id, "request": payload }));
        if open.input.write_all(line.as_bytes()).and_then(|()| open.input.flush()).is_err() {
            *pipes = None;
            return Err(self.ended());
        }
        let deadline = std::time::Instant::now() + TIMEOUT;
        loop {
            match open.lines.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
                Ok(line) if line.trim().is_empty() => {}
                Ok(line) => {
                    let mut message: Value = serde_json::from_str(&line)?;
                    if message["id"] == id {
                        return read_answer(message["result"].take());
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    *pipes = None;
                    end(&mut self.state().child);
                    bail!(t!("arknights.errors.timeout"));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    *pipes = None;
                    return Err(self.ended());
                }
            }
        }
    }

    fn start(&self) -> Result<Pipes> {
        let program = service::worker_path()?;
        let mut child = Command::new(&program)
            .arg("--serve")
            .current_dir(program.parent().unwrap_or(Path::new("")))
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| program.display().to_string())?;
        let (input, output) = child.stdin.take().zip(child.stdout.take()).context(t!("arknights.errors.workerFailed"))?;
        let (sender, lines) = mpsc::channel();
        task::detach("arknights-preview-answers", move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { return };
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        let mut state = self.state();
        end(&mut state.child);
        state.child = Some(child);
        Ok(Pipes { input, lines })
    }

    /// The error of a request whose tools are gone.
    fn ended(&self) -> Error {
        let code = self.state().child.take().and_then(|mut child| {
            let _ = child.kill();
            child.wait().ok()?.code()
        });
        let code = code.map_or_else(|| "?".to_owned(), |code| code.to_string());
        crate::error::anyhow!(t!("arknights.errors.workerExited", code = code))
    }

    fn stop(&self) {
        let mut state = self.state();
        state.queue.clear();
        end(&mut state.child);
    }
}

fn end(child: &mut Option<Child>) {
    if let Some(mut child) = child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn read_answer(result: Value) -> Result<Value> {
    if result["success"] == true {
        return Ok(result);
    }
    match result["error"].as_str().filter(|error| !error.is_empty()) {
        Some(error) => bail!("{error}"),
        None => bail!(t!("arknights.errors.workerFailed")),
    }
}

static MODS: Worker = Worker::new();
/// An operator's original bundles can take seconds to list. Their tools keep the listing for
/// unpacking and do not hold up the Mods beside them.
static ORIGINALS: Worker = Worker::new();

/// Sends a request and waits for its answer.
pub fn request(payload: Value, priority: Priority) -> Result<Value> {
    let worker = if payload["gameCharacters"].is_null() { &MODS } else { &ORIGINALS };
    worker.request(payload, priority)
}

/// Stops the tools when the manager closes.
pub fn stop() {
    MODS.stop();
    ORIGINALS.stop();
}
