//! The updater: a copy of this program that runs while the manager is closed, from the `engine`
//! folder of a slot and so outside of what it replaces.

use std::{
    collections::BTreeMap,
    env, fs,
    os::windows::process::CommandExt,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_TIMEOUT},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Threading::{
                CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
            },
        },
    },
    core::PWSTR,
};

use super::{
    payload::{EXE, FileEntry, check_space, digest, fail, failure_of, file, read_json},
    transaction::{ENGINE, HOME, Job, apply, begin, read_state, record_failure, restore, slot_path, write_record},
};
use crate::{helpers, prelude::*, runtime::random_executable, task::CancelToken};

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

/// The program of a process, when it may be asked.
fn image_of(process: u32) -> Option<PathBuf> {
    // SAFETY: the buffer outlives the call, which writes at most `length` characters.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut buffer = vec![0; 32768];
        let mut length = buffer.len() as u32;
        let named = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(handle);
        named.ok()?;
        Some(String::from_utf16_lossy(&buffer[..length as usize]).into())
    }
}

/// Whether the manager of this installation runs, under its own or a random name.
fn is_manager_running(root: &Path) -> Result<bool> {
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: the entry has its size set, and the snapshot is closed once.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut found = false;
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more && !found {
            let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            found = (name.eq_ignore_ascii_case(EXE) || random_executable::is_random_name(&name.to_lowercase()))
                && image_of(entry.th32ProcessID).is_some_and(|image| image.parent().is_some_and(|folder| paths::same(folder, root)));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        Ok(found)
    }
}

/// Copies this program into the slot. `current` are the files the installation is meant to hold.
pub fn prepare(root: &Path, job: &Job, backup_bytes: u64, current: &BTreeMap<String, FileEntry>) -> Result<()> {
    let slot = slot_path(root, job)?;
    let Some(program) = file(root, EXE)? else { return fail("badManifest", EXE) };
    check_space(root, program.size + backup_bytes)?;
    fs::create_dir(slot.join("engine"))?;
    let name = format!("engine/{EXE}");
    fs::copy(root.join(EXE), slot.join(&name))?;
    let never = CancelToken::new();
    let copied = digest(&slot, &name, &never)?.unwrap_or_default();
    if current.get(EXE).is_none_or(|entry| entry.sha256 != copied) {
        return fail("modifiedFile", EXE);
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

/// Fails unless the updater in the slot is as it was put there.
pub fn verify(root: &Path, job: &Job) -> Result<()> {
    let slot = slot_path(root, job)?;
    let owned: BTreeMap<String, String> = read_json(&slot, ENGINE)?;
    let program = format!("engine/{EXE}");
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
        let mut command = Command::new(engine.join(EXE));
        if slot.join(LEGACY_SCRIPT).exists() {
            command.arg(slot.join(LEGACY_SCRIPT)).env("ELECTRON_RUN_AS_NODE", "1").env("NODE_OPTIONS", "");
        } else {
            command.args([helpers::ARGUMENT, HELPER]);
        }
        let process = std::process::id().to_string();
        command
            .args([mode.name(), &process, &job.from, &job.to, &job.pin, job.review.as_deref().unwrap_or_default()])
            .current_dir(engine)
            .creation_flags((DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP).0)
            .spawn()?;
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
        Command::new(self.0.join(EXE))
            .arg(format!("{SWITCH}{}", job.slot))
            .current_dir(self.0)
            .env_remove("ELECTRON_RUN_AS_NODE")
            .env_remove("NODE_OPTIONS")
            .creation_flags((DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP).0)
            .spawn()?;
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
