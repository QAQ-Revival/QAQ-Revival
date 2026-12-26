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
    /// Includes the gap between dequeuing a request and starting its process.
    active: bool,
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
        let state = State { queue: VecDeque::new(), serving: false, active: false, child: None };
        Self { state: Mutex::new(state), wake: Condvar::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn enqueue(&'static self, payload: Value, priority: Priority) -> Option<mpsc::Receiver<Result<Value>>> {
        let mut state = self.state();
        // Warming is a hint. The first request will start the same worker if a card
        // or a selection is already waiting, and the tools retain their catalogue.
        if payload["action"] == "preview-warm"
            && (state.active || !state.queue.is_empty() || state.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None))))
        {
            return None;
        }
        let (answer, answered) = mpsc::channel();
        let place = state.queue.iter().position(|other| other.priority > priority).unwrap_or(state.queue.len());
        state.queue.insert(place, Request { payload, priority, answer });
        if !state.serving {
            state.serving = true;
            task::detach("arknights-previews", || self.serve());
        }
        drop(state);
        self.wake.notify_one();
        Some(answered)
    }

    fn serve(&self) {
        let mut pipes = None;
        let mut sequence = 0u64;
        loop {
            let state = self.state();
            let (mut state, _) = self
                .wake
                .wait_timeout_while(state, IDLE, |state| state.queue.is_empty() && state.child.is_some())
                .unwrap_or_else(PoisonError::into_inner);
            let Some(request) = state.queue.pop_front() else {
                state.serving = false;
                end(&mut state.child);
                return;
            };
            state.active = true;
            drop(state);
            sequence += 1;
            let answer = self.answer(&mut pipes, sequence, request.payload);
            self.state().active = false;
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
        let mut state = self.state();
        // stop() may have arrived during process creation. Never leave that process running.
        if !state.active {
            end(&mut Some(child));
            return Err(crate::error::canceled());
        }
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
        state.active = false;
        end(&mut state.child);
        self.wake.notify_one();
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

fn originals(payload: &Value) -> bool {
    payload["action"] == "operator-parts" || !payload["gameCharacters"].is_null()
}

fn warm_originals(payload: &Value) -> Option<Value> {
    if payload["action"] != "preview-warm" {
        return None;
    }
    let game = Path::new(payload["gamePath"].as_str()?);
    if !game.file_name()?.eq_ignore_ascii_case("Arknights.exe") || !game.is_file() {
        return None;
    }
    let mut warm = payload.clone();
    warm["originals"] = true.into();
    Some(warm)
}

/// Sends a request and waits for its answer.
pub fn request(payload: Value, priority: Priority) -> Result<Value> {
    // Start both processes before waiting for either. A queue with real work skips its own hint.
    let warming = warm_originals(&payload).and_then(|warm| ORIGINALS.enqueue(warm, priority));
    let worker = if originals(&payload) { &ORIGINALS } else { &MODS };
    let pending = worker.enqueue(payload, priority);
    if let Some(answer) = warming {
        let _ = answer.recv();
    }
    match pending {
        Some(answer) => answer.recv().unwrap_or_else(|_| Err(crate::error::canceled())),
        None => Ok(json!({ "success": true })),
    }
}

/// Stops the tools when the manager closes.
pub fn stop() {
    MODS.stop();
    ORIGINALS.stop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_configured_game_warms_the_worker_shared_by_the_catalogue_and_originals() {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("Arknights.exe");
        let warm = json!({ "action": "preview-warm", "gamePath": game, "gameVersion": "a" });
        assert!(warm_originals(&warm).is_none());
        std::fs::write(&game, "").unwrap();
        let other = warm_originals(&warm).unwrap();
        assert!(warm["originals"].is_null());
        assert_eq!(other["originals"], true);
        assert_eq!(other["gameVersion"], "a");
        assert!(originals(&json!({ "action": "operator-parts" })));
        assert!(originals(&json!({ "action": "preview-index", "gameCharacters": ["char_002_amiya"] })));
        assert!(!originals(&json!({ "action": "preview-index", "source": "Mod" })));
    }

    #[test]
    fn a_busy_queue_does_not_accept_warmups() {
        static TEST: Worker = Worker::new();
        // Hold the queue here rather than running a real worker.
        TEST.state().serving = true;
        let warm = || TEST.enqueue(json!({ "action": "preview-warm" }), Priority::Prefetch);
        assert!(warm().is_some());
        assert!(warm().is_none());
        assert!(TEST.enqueue(json!({ "action": "preview-index" }), Priority::User).is_some());
        let mut state = TEST.state();
        assert_eq!(state.queue.pop_front().unwrap().priority, Priority::User);
        state.queue.clear();
        state.active = true;
        drop(state);
        assert!(warm().is_none());
        TEST.stop();
        assert!(warm().is_some());
    }
}
