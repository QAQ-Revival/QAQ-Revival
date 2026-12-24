//! The steps of an update as the user takes them: download, preview, schedule, go back.

use std::{
    collections::BTreeMap,
    fs, io,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use super::{
    InstallAction, InstallPhase, InstallProblem, InstallerState, UpdateSummary,
    download::{self, Download, Extract, Latest, Step, Transport, portable_assets},
    payload::{FileEntry, UNRAR, fail, failure_of, folder, installed_files},
    transaction::{HOME, Job, Phase, State, check_restore, confirm, dry_run, new_slot, read_state, retire},
    worker::{self, Mode, SWITCH},
};
use crate::{prelude::*, task::CancelToken};

/// How often the received bytes are reported.
const PROGRESS: Duration = Duration::from_millis(150);

/// What the installer reaches outside of the installation.
pub struct Environment {
    pub send: Box<Transport>,
    pub extract: Box<Extract>,
    pub launch: Box<dyn Fn(&Path, &Job, Mode) + Send + Sync>,
    /// Called without a lock after every change of the state.
    pub changed: Box<dyn Fn() + Send + Sync>,
    /// The arguments this program was started with.
    pub arguments: Vec<String>,
}

/// The update on offer when an action is asked for.
pub struct Offer<'a> {
    /// The version, when there is a newer one.
    pub version: Option<&'a str>,
    /// Looks the release up again. What was saved is for display only.
    pub lookup: &'a dyn Fn(&CancelToken) -> Result<Latest>,
}

#[derive(Default)]
struct Inner {
    saved: Option<State>,
    problem: Option<InstallProblem>,
    /// Set while an action runs.
    running: Option<CancelToken>,
    /// The downloaded update.
    staged: Option<Job>,
    queued: Option<(Mode, Job)>,
    summary: Option<UpdateSummary>,
    backup_bytes: u64,
    current: BTreeMap<String, FileEntry>,
    phase: InstallPhase,
    received: u64,
    total: u64,
}

pub struct Installer {
    root: PathBuf,
    version: String,
    environment: Environment,
    inner: Mutex<Inner>,
}

fn problem(error: &Error) -> InstallProblem {
    if let Some(failure) = failure_of(error) {
        return InstallProblem { code: failure.code.to_owned(), file: failure.file.clone() };
    }
    let kind = error.chain().find_map(|cause| cause.downcast_ref::<io::Error>()).map(io::Error::kind);
    let code = match kind {
        Some(io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem) => "permissions",
        Some(io::ErrorKind::StorageFull) => "space",
        _ => "updateFailed",
    };
    warn!("software update: {error:#}");
    InstallProblem { code: code.to_owned(), file: String::new() }
}

fn retire_later(root: &Path, job: Job) {
    let root = root.to_path_buf();
    task::detach("retire-update", move || {
        if let Err(error) = retire(&root, &job) {
            warn!("an old update was not removed: {error:#}");
        }
    });
}

impl Installer {
    pub fn new(root: PathBuf, version: String, environment: Environment) -> Self {
        let mut inner = Inner::default();
        match read_state(&root) {
            Ok(state) => {
                if let Some(job) = state.retired.clone() {
                    retire_later(&root, job);
                }
                inner.saved = Some(state);
            }
            Err(error) => inner.problem = Some(problem(&error)),
        }
        Self { root, version, environment, inner: Mutex::new(inner) }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_phase(&self, phase: InstallPhase) {
        self.lock().phase = phase;
        (self.environment.changed)();
    }

    pub fn state(&self) -> InstallerState {
        let inner = self.lock();
        let pending = inner.saved.as_ref().and_then(|saved| saved.pending.as_ref());
        let previous = pending.map(|pending| &pending.job).or(inner.saved.as_ref().and_then(|saved| saved.last.as_ref()));
        InstallerState {
            phase: inner.phase,
            received: inner.received,
            total: inner.total,
            summary: inner.summary.clone(),
            review: inner.staged.as_ref().and_then(|job| job.review.clone()),
            error: inner.problem.clone(),
            result: inner.saved.as_ref().and_then(|saved| saved.result.clone()),
            target: match &inner.queued {
                Some((Mode::Restore, job)) => Some(job.from.clone()),
                _ => inner.staged.as_ref().map(|job| job.to.clone()),
            },
            restore_version: previous.map(|job| job.from.clone()),
            interrupted: pending.is_some(),
            waiting: pending.is_some_and(|pending| worker::is_alive(pending.worker)),
        }
    }

    /// Confirms the update that started this program. Any other start confirms nothing.
    pub fn acknowledge(&self) {
        let job = self.lock().saved.as_ref().and_then(|saved| saved.pending.clone()).filter(|pending| {
            pending.phase == Phase::Starting
                && pending.job.to == self.version
                && self.environment.arguments.contains(&format!("{SWITCH}{}", pending.job.slot))
        });
        let Some(job) = job.map(|pending| pending.job) else { return };
        match confirm(&self.root, &job).and_then(|retired| Ok((retired, read_state(&self.root)?))) {
            Ok((retired, state)) => {
                self.lock().saved = Some(state);
                if let Some(retired) = retired {
                    retire_later(&self.root, retired);
                }
            }
            Err(error) => self.lock().problem = Some(problem(&error)),
        }
        (self.environment.changed)();
    }

    /// Forgets the download and removes its slot, which only this session has used.
    fn discard(&self) {
        let staged = {
            let mut inner = self.lock();
            (inner.queued, inner.summary, inner.received, inner.total) = (None, None, 0, 0);
            inner.current.clear();
            inner.staged.take()
        };
        if let Some(job) = staged
            && folder(&self.root, &format!("{HOME}/{}", job.slot)).unwrap_or_default()
            && let Err(error) = fs::remove_dir_all(self.root.join(HOME).join(&job.slot))
        {
            warn!("a download was not removed: {error}");
        }
    }

    fn download(&self, version: &str, offer: &Offer, cancel: &CancelToken) -> Result<()> {
        let installed = installed_files(&self.root, &self.version)?;
        cancel.check()?;
        let Latest { status: 200, release: Some(release), .. } = (offer.lookup)(cancel)? else { return fail("downloadFailed", "") };
        let Some(assets) = portable_assets(&release).filter(|_| release.tag_name == format!("v{version}")) else {
            return fail("untrusted", "");
        };
        cancel.check()?;
        let job = new_slot(&self.root, &self.version, version)?;
        self.lock().staged = Some(job.clone());
        let download = Download {
            root: &self.root,
            assets: &assets,
            directory: &self.root.join(HOME).join(&job.slot),
            unrar_sha256: installed.files.get(UNRAR).map_or("", |entry| &entry.sha256),
            send: &*self.environment.send,
            extract: &*self.environment.extract,
        };
        let mut reported = Instant::now();
        let progress = |step| match step {
            Step::Verifying => self.set_phase(InstallPhase::Verifying),
            Step::Received(received, total) => {
                let mut inner = self.lock();
                (inner.received, inner.total) = (received, total);
                drop(inner);
                if reported.elapsed() >= PROGRESS {
                    reported = Instant::now();
                    (self.environment.changed)();
                }
            }
        };
        let pin = download::prepare(&download, progress, cancel)?;
        if let Some(staged) = &mut self.lock().staged {
            staged.pin = pin;
        }
        Ok(())
    }

    fn perform(&self, action: &InstallAction, offer: &Offer, cancel: &CancelToken) -> Result<InstallPhase> {
        let version = match action {
            InstallAction::Cancel => {
                self.discard();
                return Ok(InstallPhase::Idle);
            }
            InstallAction::Download { version }
            | InstallAction::DryRun { version }
            | InstallAction::Install { version }
            | InstallAction::ConfirmLocal { version, .. }
            | InstallAction::Restore { version } => version,
        };
        let state = read_state(&self.root)?;
        let staged = {
            let mut inner = self.lock();
            inner.saved = Some(state.clone());
            inner.staged.clone()
        };
        if let InstallAction::Restore { .. } = action {
            let job = match (&state.pending, &state.last) {
                (Some(pending), _) if !worker::is_alive(pending.worker) => Some(&pending.job),
                (None, Some(last)) if last.to == self.version => Some(last),
                _ => None,
            };
            let Some(job) = job.filter(|job| staged.is_none() && job.from == *version) else { return fail("busy", "") };
            self.set_phase(InstallPhase::Verifying);
            check_restore(&self.root, job, cancel)?;
            worker::verify(&self.root, job)?;
            cancel.check()?;
            self.lock().queued = Some((Mode::Restore, job.clone()));
            return Ok(InstallPhase::Queued);
        }
        if offer.version != Some(version) || state.pending.is_some() {
            return fail("wrongVersion", "");
        }
        if let InstallAction::Download { .. } = action {
            if staged.is_some() {
                return fail("busy", "");
            }
            self.set_phase(InstallPhase::Downloading);
            self.download(version, offer, cancel)?;
        }
        let Some(mut job) = self.lock().staged.clone().filter(|job| job.to == *version) else { return fail("wrongVersion", "") };
        self.set_phase(InstallPhase::Verifying);
        if let InstallAction::Download { .. } | InstallAction::DryRun { .. } = action {
            let plan = dry_run(&self.root, &job, cancel)?;
            cancel.check()?;
            job.review = plan.review;
            let mut inner = self.lock();
            (inner.summary, inner.backup_bytes, inner.current, inner.staged) = (Some(plan.summary), plan.backup_bytes, plan.current, Some(job));
            return Ok(InstallPhase::Ready);
        }
        let (summary, backup_bytes, current) = {
            let inner = self.lock();
            (inner.summary.clone(), inner.backup_bytes, inner.current.clone())
        };
        let Some(summary) = summary else { return fail("badManifest", "") };
        let agreed = match action {
            InstallAction::ConfirmLocal { review, .. } => summary.local.is_some() && job.review.as_ref() == Some(review),
            _ => summary.local.is_none(),
        };
        if !agreed {
            self.lock().problem = Some(InstallProblem { code: "previewChanged".into(), file: String::new() });
            return Ok(InstallPhase::Ready);
        }
        worker::prepare(&self.root, &job, backup_bytes, &current)?;
        cancel.check()?;
        self.lock().queued = Some((Mode::Install, job));
        Ok(InstallPhase::Queued)
    }

    /// Runs one action to its end. What goes wrong with the update itself is in the state.
    pub fn action(&self, action: &InstallAction, offer: &Offer) -> Result<()> {
        let cancel = CancelToken::new();
        {
            let mut inner = self.lock();
            if let Some(running) = inner.running.clone().filter(|_| *action == InstallAction::Cancel) {
                drop(inner);
                running.cancel();
                return Ok(());
            }
            if inner.running.is_some() || inner.queued.is_some() && *action != InstallAction::Cancel {
                bail!(t!("settings.updates.install.errors.busy"));
            }
            inner.running = Some(cancel.clone());
            inner.problem = None;
        }
        let result = self.perform(action, offer, &cancel);
        if result.is_err() {
            self.discard();
        }
        {
            let mut inner = self.lock();
            match result {
                Ok(phase) => inner.phase = phase,
                Err(error) => {
                    inner.phase = InstallPhase::Idle;
                    inner.problem = (!cancel.is_canceled()).then(|| problem(&error));
                }
            }
            inner.running = None;
        }
        (self.environment.changed)();
        Ok(())
    }

    /// Hands a scheduled installation to the updater, and stops and removes an unfinished one.
    pub fn on_quit(&self) {
        let (queued, running) = {
            let inner = self.lock();
            (inner.queued.clone(), inner.running.clone())
        };
        if let Some((mode, job)) = queued {
            return (self.environment.launch)(&self.root, &job, mode);
        }
        let Some(running) = running else { return self.discard() };
        running.cancel();
        // It removes its slot on the way out.
        let asked = Instant::now();
        while self.lock().running.is_some() && asked.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
