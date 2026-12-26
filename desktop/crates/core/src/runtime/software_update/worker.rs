//! The updater: a copy of this program that runs while the manager is closed, from the `engine`
//! folder of a slot and so outside of what it replaces.

use std::{
    collections::BTreeMap,
    env, fs,
    thread::sleep,
    time::{Duration, Instant},
};

use windows::Win32::{
    Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

use super::{
    payload::{EXE, FileEntry, LEGACY_EXE, check_space, digest, fail, failure_of, file, read_json},
    transaction::{ENGINE, HOME, Job, apply, begin, read_state, record_failure, restore, slot_path, write_record},
};
use crate::{
    helpers,
    prelude::*,
    runtime::random_executable,
    system::{launch::Program, windows::processes_from},
    task::CancelToken,
};

/// Tells the new version which update it has to confirm.
pub const SWITCH: &str = "--qaqr-update=";
const HELPER: &str = "update";
/// How long the new version may take to show its window. A process that still runs then is not
/// interrupted: it may be slow, and undoing needs its files.
const STARTUP: Duration = Duration::from_secs(90);

/// The updater of the Electron manager, still found in slots it made: Electron running a script.
const LEGACY_SCRIPT: &str = "engine/worker.cjs";
const LEGACY_FILES: [&str; 7] = [
    "engine/ffmpeg.dll",
    "engine/icudtl.dat",
    "engine/v8_context_snapshot.bin",
    "engine/snapshot_blob.bin",
    LEGACY_SCRIPT,
    "engine/transaction.cjs",
    "engine/payload.cjs",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Install,
    /// The user goes back to the previous version.
    Restore,
    /// Undoes an update that was cut short, from `Recover.cmd`.
    Recover,
}

impl Mode {
    const ALL: [(&str, Self); 3] = [("install", Self::Install), ("restore", Self::Restore), ("recover", Self::Recover)];
    fn name(self) -> &'static str {
        Self::ALL.iter().find(|item| item.1 == self).map_or("", |item| item.0)
    }
}

/// Whether a process still runs. One that may not be opened does.
pub fn is_alive(process: u32) -> bool {
    if process == 0 {
        return false;
    }
    // SAFETY: the handle is closed once and not used after.
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, process) {
            Ok(handle) => {
                let running = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
                let _ = CloseHandle(handle);
                running
            }
            Err(error) => error.code() != ERROR_INVALID_PARAMETER.to_hresult(),
        }
    }
}

/// Whether the manager of this installation runs, under its own or a random name.
fn is_manager_running(root: &Path) -> Result<bool> {
    let is_manager = |name: &str| {
        name.eq_ignore_ascii_case(EXE) || name.eq_ignore_ascii_case(LEGACY_EXE) || random_executable::is_random_name(&name.to_lowercase())
    };
    Ok(processes_from(root)?.iter().any(|process| is_manager(&process.name)))
}

/// Copies this program into the slot. `current` are the files the installation is meant to hold.
pub fn prepare(root: &Path, job: &Job, backup_bytes: u64, current: &BTreeMap<String, FileEntry>) -> Result<()> {
    let slot = slot_path(root, job)?;
    let source = if current.contains_key(EXE) { EXE } else { LEGACY_EXE };
    let Some(program) = file(root, source)? else { return fail("badManifest", source) };
    check_space(root, program.size + backup_bytes)?;
    fs::create_dir(slot.join("engine"))?;
    let name = format!("engine/{EXE}");
    fs::copy(root.join(source), slot.join(&name))?;
    let never = CancelToken::new();
    let copied = digest(&slot, &name, &never)?.unwrap_or_default();
    if current.get(source).is_none_or(|entry| entry.sha256 != copied) {
        return fail("modifiedFile", source);
    }
    // For an update that was cut short so that the manager itself does not start.
    let recover = [
        "@echo off",
        "setlocal",
        &format!("\"%~dp0engine\\{EXE}\" {} {HELPER} {}", helpers::ARGUMENT, Mode::Recover.name()),
        "if errorlevel 1 pause",
        "",
    ]
    .join("\r\n");
    fs::write(slot.join("Recover.cmd"), recover)?;
    let owned = BTreeMap::from([(name, copied), ("Recover.cmd".into(), digest(&slot, "Recover.cmd", &never)?.unwrap_or_default())]);
    write_record(&slot.join(ENGINE), &owned)
}

/// Select the recorded engine, never an extra executable placed next to it.
fn engine_name(owned: &BTreeMap<String, String>) -> &'static str {
    if owned.contains_key(&format!("engine/{EXE}")) { EXE } else { LEGACY_EXE }
}

/// Fails unless the updater in the slot is as it was put there.
pub fn verify(root: &Path, job: &Job) -> Result<()> {
    let slot = slot_path(root, job)?;
    let owned: BTreeMap<String, String> = read_json(&slot, ENGINE)?;
    let program = format!("engine/{}", engine_name(&owned));
    let mut required = vec![program.as_str()];
    if owned.contains_key(LEGACY_SCRIPT) {
        required.extend(LEGACY_FILES);
    }
    if let Some(name) = required.iter().find(|name| !owned.contains_key(**name)) {
        return fail("checksum", name);
    }
    for (name, expected) in owned.iter().filter(|(name, _)| name.starts_with("engine/")) {
        if digest(&slot, name, &CancelToken::new())?.as_ref() != Some(expected) {
            return fail("checksum", name);
        }
    }
    Ok(())
}

/// Starts the updater of the slot. It waits for this process to exit.
pub fn launch(root: &Path, job: &Job, mode: Mode) {
    let start = || -> Result<()> {
        let slot = slot_path(root, job)?;
        let engine = slot.join("engine");
        let owned = read_json(&slot, ENGINE)?;
        let program = Program::new(engine.join(engine_name(&owned)));
        let program = if slot.join(LEGACY_SCRIPT).exists() {
            program.arg(slot.join(LEGACY_SCRIPT)).env("ELECTRON_RUN_AS_NODE", "1").env("NODE_OPTIONS", "")
        } else {
            program.args([helpers::ARGUMENT, HELPER])
        };
        let process = std::process::id().to_string();
        program.args([mode.name(), &process, &job.from, &job.to, &job.pin, job.review.as_deref().unwrap_or_default()]).folder(engine).detach()?;
        Ok(())
    };
    if let Err(error) = start() {
        error!("the updater did not start: {error:#}");
        let _ = record_failure(root, "worker");
    }
}

/// What the updater does outside of the files it moves.
pub trait Manager {
    fn is_running(&self) -> Result<bool>;
    fn start(&self, job: &Job) -> Result<()>;
    /// Waits for the new version to confirm itself. False when it exited without.
    fn has_started(&self, job: &Job) -> Result<bool>;
}

struct Installed<'a>(&'a Path);

impl Manager for Installed<'_> {
    fn is_running(&self) -> Result<bool> {
        is_manager_running(self.0)
    }

    fn start(&self, job: &Job) -> Result<()> {
        Program::new(crate::runtime::manager_path(self.0))
            .arg(format!("{SWITCH}{}", job.slot))
            .folder(self.0)
            .without_env("ELECTRON_RUN_AS_NODE")
            .without_env("NODE_OPTIONS")
            .visible()
            .detach()?;
        Ok(())
    }

    fn has_started(&self, job: &Job) -> Result<bool> {
        let started = Instant::now();
        loop {
            let state = read_state(self.0)?;
            if !state.is_pending(&job.slot) {
                return Ok(state.last.is_some_and(|last| last.slot == job.slot));
            }
            let late = started.elapsed() >= STARTUP;
            if late && !self.is_running()? {
                return Ok(false);
            }
            sleep(if late { Duration::from_secs(5) } else { Duration::from_millis(500) });
        }
    }
}

/// Installs the update of a slot, or undoes it.
pub fn execute(root: &Path, job: &Job, mode: Mode, manager: &impl Manager) -> Result<()> {
    if manager.is_running()? {
        return fail("busy", "");
    }
    let state = read_state(root)?;
    if mode != Mode::Install {
        if state.pending.is_some_and(|pending| is_alive(pending.worker)) {
            return fail("busy", "");
        }
        return if restore(root, &job.slot)? { Ok(()) } else { fail("interrupted", "") };
    }
    if state.pending.is_some() {
        return fail("interrupted", "");
    }
    if state.last.is_some_and(|last| last.slot == job.slot) {
        return Ok(());
    }
    begin(root, job)?;
    let install = || -> Result<()> {
        if manager.is_running()? {
            return fail("busy", "");
        }
        apply(root, job)?;
        manager.start(job)?;
        if manager.has_started(job)? { Ok(()) } else { fail("startup", "") }
    };
    if let Err(error) = install() {
        warn!("undoing the update: {error:#}");
        // It may have confirmed itself just as the wait ended.
        if !read_state(root)?.is_pending(&job.slot) {
            return Ok(());
        }
        if manager.is_running()? {
            return fail("busy", "");
        }
        restore(root, &job.slot)?;
    }
    Ok(())
}

/// The installation and the slot this program was copied into.
fn locate(program: &Path) -> Option<(&Path, String)> {
    let engine = program.parent()?;
    let slot = engine.parent()?;
    let home = slot.parent()?;
    let right = engine.file_name()? == "engine" && home.file_name()? == HOME;
    Some((home.parent().filter(|_| right)?, slot.file_name()?.to_string_lossy().into_owned()))
}

fn work(arguments: &[String]) -> Result<()> {
    let program = env::current_exe()?;
    let Some((root, slot)) = locate(&program) else { return fail("unsafePath", "") };
    let argument = |index: usize| arguments.get(index).cloned().unwrap_or_default();
    let mode = Mode::ALL.iter().find(|item| item.0 == argument(0)).map(|item| item.1);
    let job =
        Job { slot, from: argument(2), to: argument(3), pin: argument(4), review: Some(argument(5)).filter(|review| !review.is_empty()) };
    while argument(1).parse().is_ok_and(is_alive) {
        sleep(Duration::from_millis(300));
    }
    let result = match mode {
        Some(mode) => execute(root, &job, mode, &Installed(root)),
        None => fail("interrupted", ""),
    };
    result.inspect_err(|error| {
        let _ = record_failure(root, failure_of(error).map_or("worker", |failure| failure.code));
    })
}

/// `--helper update <mode> <pid> <from> <to> <pin> <review>`. Returns the exit code.
pub fn run(arguments: &[String]) -> i32 {
    match work(arguments) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error:#}");
            1
        }
    }
}
