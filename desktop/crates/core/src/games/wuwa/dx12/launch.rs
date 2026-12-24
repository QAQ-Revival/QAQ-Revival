//! The part of a DX12 start that has to outlive the manager.
//!
//! The game rewrites `Engine.ini` while it starts. The helper keeps the file read-only through that
//! phase and gives it back its attribute afterwards, also when the manager is closed meanwhile.

use std::{
    env, fs,
    os::windows::process::CommandExt as _,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::Threading::{CREATE_NO_WINDOW, CreateMutexW, ReleaseMutex, WaitForSingleObject},
    },
    core::HSTRING,
};

use super::components::set_read_only;
use crate::{
    games::{
        running_programs::running_programs,
        wuwa::{CLIENT, LAUNCHER},
    },
    helpers, json_store,
    prelude::*,
    system::launch::open_with_shell,
};

/// The helper's name behind `--helper`. Its argument is the request file.
pub const HELPER: &str = "wuwa-dx12-launch";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub game_root: PathBuf,
    /// `Engine.ini`.
    pub engine: PathBuf,
    pub result_file: PathBuf,
    /// As one text, already quoted.
    pub arguments: String,
    /// The file was read-only before, and stays it.
    pub engine_read_only: bool,
}

/// What the helper writes once the game was started or could not be.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// After a failure: the game may run all the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<bool>,
}

/// Starts the helper with a request on disk.
pub fn start_helper(request: &Path) -> Result<()> {
    // Not in the manager's folder: an update could not replace it while the helper runs.
    let folder = env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(env::temp_dir);
    Command::new(env::current_exe()?)
        .args([helpers::ARGUMENT, HELPER])
        .arg(request)
        .current_dir(folder)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

/// Waits ten seconds for what became of the start.
pub fn wait_for_outcome(file: &Path) -> Option<Outcome> {
    (0..50).find_map(|_| {
        let outcome = fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if outcome.is_none() {
            thread::sleep(Duration::from_millis(200));
        }
        outcome
    })
}

/// One start at a time on this computer. The Electron manager's helper takes the same name.
struct Turn(HANDLE);

impl Turn {
    fn take() -> Result<Option<Self>> {
        Self::named("QAQ.WWMI.DX12.Launch")
    }

    fn named(name: &str) -> Result<Option<Self>> {
        // SAFETY: the handle is closed once, here or when the turn ends.
        unsafe {
            let mutex = CreateMutexW(None, false, &HSTRING::from(name))?;
            // A helper that was ended leaves its turn abandoned; it is free then.
            if matches!(WaitForSingleObject(mutex, 0), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                return Ok(Some(Self(mutex)));
            }
            let _ = CloseHandle(mutex);
        }
        Ok(None)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // SAFETY: this thread took the mutex and owns the handle.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// How long the game gets.
struct Times {
    /// Between looks for the client.
    look: Duration,
    /// For the client to appear.
    appear: Duration,
    /// For it to finish with the file after that.
    settle: Duration,
}

const TIMES: Times =
    Times { look: Duration::from_secs(1), appear: Duration::from_secs(600), settle: Duration::from_secs(60) };

/// Starts the game with the file read-only and holds that until the game is past its start.
fn hold(request: &Request, times: &Times, start: impl FnOnce() -> Result<()>, client_runs: impl Fn() -> bool) -> std::result::Result<(), Outcome> {
    let failed = |started: bool| move |error: Error| Outcome { success: false, error: Some(error.to_string()), started: Some(started) };
    set_read_only(&request.engine, true).map_err(Error::from).map_err(failed(false))?;
    let result = (|| {
        start().map_err(failed(false))?;
        json_store::write(&request.result_file, &Outcome { success: true, ..Default::default() }).map_err(failed(true))?;
        let begun = Instant::now();
        while begun.elapsed() < times.appear {
            if client_runs() {
                thread::sleep(times.settle);
                break;
            }
            thread::sleep(times.look);
        }
        Ok(())
    })();
    if request.engine.exists()
        && let Err(error) = set_read_only(&request.engine, request.engine_read_only)
    {
        // What the game was started with matters more to the user than a leftover attribute.
        warn!("[DX12] {}: {error}", request.engine.display());
    }
    result
}

/// Runs the helper to its end. The outcome goes into the request's result file.
pub fn run_helper(request: &Path) -> Result<()> {
    let request: Request = json_store::read(request)?;
    let refuse = |message: String| Err(Outcome { success: false, error: Some(message), started: Some(false) });
    let result = match (Turn::take()?, running_programs(&[CLIENT, LAUNCHER])?.is_empty()) {
        (None, _) => refuse(t!("desktop.wuwaDx12.startInProgress")),
        (_, false) => refuse(t!("desktop.wuwaDx12.alreadyRunning")),
        (Some(_turn), true) => hold(
            &request,
            &TIMES,
            || open_with_shell(&request.game_root.join(LAUNCHER), &request.game_root, &request.arguments),
            || {
                let own = |file: &Option<PathBuf>| file.as_ref().is_some_and(|file| paths::is_inside(file, &request.game_root));
                running_programs(&[CLIENT]).is_ok_and(|programs| programs.iter().any(|program| own(&program.file)))
            },
        ),
    };
    if let Err(outcome) = result {
        json_store::write(&request.result_file, &outcome)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_read_only_until_the_game_is_past_its_start() {
        let folder = tempfile::tempdir().unwrap();
        let engine = folder.path().join("Engine.ini");
        fs::write(&engine, "x").unwrap();
        let read_only = || fs::metadata(&engine).unwrap().permissions().readonly();
        let mut request = Request {
            game_root: folder.path().into(),
            engine: engine.clone(),
            result_file: folder.path().join("result.json"),
            arguments: String::new(),
            engine_read_only: false,
        };
        let times = Times { look: Duration::from_millis(5), appear: Duration::from_secs(5), settle: Duration::from_millis(5) };
        let looks = std::cell::Cell::new(0);
        let start = || {
            assert!(read_only());
            Ok(())
        };
        let client = || {
            assert!(read_only());
            assert_eq!(fs::read_to_string(&request.result_file).unwrap(), r#"{"success":true}"#);
            looks.set(looks.get() + 1);
            looks.get() == 3
        };
        hold(&request, &times, start, client).unwrap();
        assert!(looks.get() == 3 && !read_only());
        request.engine_read_only = true;
        let failure = hold(&request, &times, || bail!("no game"), || true).unwrap_err();
        assert_eq!((failure.error.as_deref(), failure.started), (Some("no game"), Some(false)));
        assert!(read_only());
        set_read_only(&engine, false).unwrap();
    }

    #[test]
    fn a_turn_is_taken_once() {
        let name = "QAQ.WWMI.DX12.Launch.Test";
        let turn = Turn::named(name).unwrap().unwrap();
        assert!(thread::spawn(move || Turn::named(name).unwrap().is_none()).join().unwrap());
        drop(turn);
        assert!(thread::spawn(move || Turn::named(name).unwrap().is_some()).join().unwrap());
    }
}
