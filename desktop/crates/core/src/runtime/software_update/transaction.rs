//! Moving files between the installation and a slot, so that every step can be undone.
//!
//! A slot holds `payload` (the new files), `backup` (the replaced ones), `engine` (the updater)
//! and `changes.json`, the journal. Backup and journal are complete before the first live file
//! changes. A rename that is cut short leaves a file in its old or its new state, never between,
//! so undoing can always run again.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
};

use uuid::Uuid;

use super::{
    InstallResult, InstallStatus,
    payload::{
        Change, INSTALLED, Plan, RELEASE, check_name, digest, digests, document, fail, file, folder, is_digest, plan_update, read_json,
        validate_app, version_parts,
    },
    receipt::RECEIPT,
};
use crate::{prelude::*, support::js, task::CancelToken};

pub const HOME: &str = ".qaqr-update";
const FORMAT: &str = "QAQ-Revival/RollbackSlot/1";
const STATE: &str = ".qaqr-update/state.json";
const JOURNAL: &str = "changes.json";
/// Digests of the files the updater put into its slot.
pub const ENGINE: &str = "engine.json";

/// One update and where its files are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub slot: String,
    pub from: String,
    pub to: String,
    /// Digest of the release manifest.
    #[serde(default)]
    pub pin: String,
    /// The preview the user agreed to, when a local build is replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Files are being moved in.
    Applying,
    /// The new version has to show that it starts.
    Starting,
    /// The user goes back.
    Restoring,
    /// A failed update is undone.
    Reverting,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    #[serde(flatten)]
    pub job: Job,
    pub phase: Phase,
    /// The process that works on it.
    pub worker: u32,
}

/// `state.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    /// The update that can be undone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<Job>,
    /// The one before, for after `last` is undone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior: Option<Job>,
    /// An undone update whose slot can go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<Job>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<InstallResult>,
}

impl Default for State {
    fn default() -> Self {
        Self { format: FORMAT.into(), pending: None, last: None, prior: None, retired: None, result: None }
    }
}

impl State {
    pub fn is_pending(&self, slot: &str) -> bool {
        self.pending.as_ref().is_some_and(|pending| pending.job.slot == slot)
    }
    /// The slots something still refers to.
    fn active(&self) -> impl Iterator<Item = &Job> {
        [self.pending.as_ref().map(|pending| &pending.job), self.last.as_ref(), self.prior.as_ref()].into_iter().flatten()
    }
}

#[derive(Serialize, Deserialize)]
struct Journal {
    #[serde(flatten)]
    job: Job,
    changes: Vec<Change>,
}

/// Writes a file in one step and waits until it is on the disk.
pub fn write_record(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}", Uuid::new_v4()));
    let mut output = fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
    output.write_all(js::stringify(value).as_bytes())?;
    output.sync_all()?;
    drop(output);
    Ok(fs::rename(&temporary, path)?)
}

fn is_slot_name(name: &str) -> bool {
    let id = name.strip_prefix("RollbackSlot-A-").or_else(|| name.strip_prefix("RollbackSlot-B-"));
    id.is_some_and(|id| id.len() == 36 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-')))
}

pub fn slot_path(root: &Path, job: &Job) -> Result<PathBuf> {
    let valid = is_slot_name(&job.slot)
        && version_parts(&job.from).is_some()
        && version_parts(&job.to).is_some()
        && is_digest(&job.pin)
        && job.review.as_deref().is_none_or(is_digest);
    if valid { Ok(root.join(HOME).join(&job.slot)) } else { fail("badManifest", "") }
}

fn has_slot(root: &Path, job: &Job) -> Result<bool> {
    folder(root, &format!("{HOME}/{}", job.slot))
}

pub fn read_state(root: &Path) -> Result<State> {
    if !folder(root, HOME)? {
        return Ok(State::default());
    }
    let data = document(root, STATE)?.data;
    if data["format"] != FORMAT {
        return fail("collision", HOME);
    }
    let Ok(state) = State::deserialize(&data) else { return fail("badManifest", STATE) };
    for job in state.active() {
        slot_path(root, job)?;
        if !has_slot(root, job)? {
            return fail("badManifest", "");
        }
    }
    Ok(state)
}

fn save(root: &Path, state: &State) -> Result<()> {
    write_record(&root.join(HOME).join("state.json"), state)
}

/// Creates an empty slot. `pin` is set once the release is there.
pub fn new_slot(root: &Path, from: &str, to: &str) -> Result<Job> {
    let state = read_state(root)?;
    if state.pending.is_some() {
        return fail("interrupted", "");
    }
    if !folder(root, HOME)? {
        fs::create_dir(root.join(HOME))?;
        save(root, &state)?;
    }
    let letter = if state.last.is_some_and(|last| last.slot.starts_with("RollbackSlot-A-")) { 'B' } else { 'A' };
    let slot = format!("RollbackSlot-{letter}-{}", Uuid::new_v4());
    fs::create_dir(root.join(HOME).join(&slot))?;
    Ok(Job { slot, from: from.into(), to: to.into(), pin: String::new(), review: None })
}

fn journal(root: &Path, job: &Job) -> Result<Vec<Change>> {
    let slot = slot_path(root, job)?;
    let journal: Journal = read_json(&slot, JOURNAL)?;
    if journal.job != *job || !folder(&slot, "backup")? {
        return fail("badManifest", "");
    }
    let mut seen = HashSet::new();
    for Change { name, before, after } in &journal.changes {
        if name == RECEIPT {
            if job.review.is_none() || before.is_none() || after.is_some() {
                return fail("badManifest", "");
            }
        } else if name != INSTALLED {
            check_name(name)?;
        }
        let digests = [before, after];
        let valid = digests.iter().any(|digest| digest.is_some()) && digests.iter().all(|digest| digest.as_deref().is_none_or(is_digest));
        if !valid || !seen.insert(name.to_lowercase()) {
            return fail("badManifest", "");
        }
    }
    Ok(journal.changes)
}

/// What installing `job` would change.
pub fn dry_run(root: &Path, job: &Job, cancel: &CancelToken) -> Result<Plan> {
    let slot = slot_path(root, job)?;
    if !folder(root, &format!("{HOME}/{}/payload", job.slot))? {
        return fail("badManifest", "");
    }
    plan_update(root, &slot.join("payload"), &job.from, &job.to, &job.pin, cancel)
}

fn copy_new(source: &Path, target: &Path) -> Result<()> {
    let mut input = fs::File::open(source)?;
    let mut output = fs::OpenOptions::new().write(true).create_new(true).open(target)?;
    std::io::copy(&mut input, &mut output)?;
    Ok(())
}

/// Backs up what will be replaced and writes the journal.
pub fn begin(root: &Path, job: &Job) -> Result<()> {
    let state = read_state(root)?;
    if state.pending.is_some() || state.active().any(|other| other.slot == job.slot) {
        return fail("interrupted", "");
    }
    let never = CancelToken::new();
    let plan = dry_run(root, job, &never)?;
    if job.review != plan.review {
        return fail("previewChanged", "");
    }
    let slot = slot_path(root, job)?;
    let (backup, payload) = (slot.join("backup"), slot.join("payload"));
    fs::create_dir(&backup)?;
    let kept: Vec<_> = plan.changes.iter().filter(|change| change.before.is_some()).collect();
    for change in &kept {
        let target = backup.join(&change.name);
        file(root, &change.name)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        copy_new(&root.join(&change.name), &target)?;
    }
    let copies = digests(&backup, kept.iter().map(|change| change.name.as_str()), &never)?;
    if let Some(change) = kept.iter().find(|change| copies.get(change.name.as_str()) != change.before.as_ref()) {
        return fail("collision", &change.name);
    }
    copy_new(&payload.join(RELEASE), &payload.join(INSTALLED))?;
    // The preview verified these. They are not moved and are not part of the backup.
    for name in &plan.unchanged {
        fs::remove_file(payload.join(name))?;
    }
    write_record(&slot.join(JOURNAL), &Journal { job: job.clone(), changes: plan.changes })?;
    save(root, &State { pending: Some(Pending { job: job.clone(), phase: Phase::Applying, worker: std::process::id() }), ..state })
}

/// Moves one file in, or back out when undoing. A file in any other state is left alone.
fn replace(root: &Path, source: &Path, change: &Change, undo: bool) -> Result<()> {
    let Change { name, before, after } = change;
    let (expected, wanted) = if undo { (after, before) } else { (before, after) };
    let never = CancelToken::new();
    let current = digest(root, name, &never)?;
    if undo && current == *wanted {
        return Ok(());
    }
    if current != *expected {
        return fail("collision", name);
    }
    if current == *wanted {
        return Ok(());
    }
    let target = root.join(name);
    if wanted.is_none() {
        return Ok(fs::remove_file(target)?);
    }
    if digest(source, name, &never)? != *wanted {
        return fail("checksum", name);
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    if expected.is_none() && file(root, name)?.is_some() {
        return fail("collision", name);
    }
    Ok(fs::rename(source.join(name), target)?)
}

pub fn apply(root: &Path, job: &Job) -> Result<()> {
    let mut state = read_state(root)?;
    if !state.is_pending(&job.slot) || state.pending.as_ref().is_none_or(|pending| pending.phase != Phase::Applying) {
        return fail("interrupted", "");
    }
    let payload = slot_path(root, job)?.join("payload");
    for change in journal(root, job)? {
        replace(root, &payload, &change, false)?;
    }
    validate_app(root, &job.to)?;
    remove_empty_folders(&payload);
    if let Some(pending) = &mut state.pending {
        pending.phase = Phase::Starting;
    }
    save(root, &state)
}

/// Records that the new version runs. Returns the oldest slot, which is not needed any more.
pub fn confirm(root: &Path, job: &Job) -> Result<Option<Job>> {
    let state = read_state(root)?;
    let Some(pending) = &state.pending else {
        return if state.last.as_ref().is_some_and(|last| last.slot == job.slot) { Ok(None) } else { fail("interrupted", "") };
    };
    if pending.job.slot != job.slot || pending.phase != Phase::Starting {
        return fail("interrupted", "");
    }
    validate_app(root, &job.to)?;
    let result = InstallResult { status: InstallStatus::Installed, version: Some(job.to.clone()), code: None };
    save(root, &State { last: Some(job.clone()), prior: state.last, result: Some(result), ..State::default() })?;
    Ok(state.prior)
}

/// Reads everything needed to undo `job` and returns its changes.
pub fn check_restore(root: &Path, job: &Job, cancel: &CancelToken) -> Result<Vec<Change>> {
    let backup = slot_path(root, job)?.join("backup");
    let changes = journal(root, job)?;
    let current = digests(root, changes.iter().map(|change| change.name.as_str()), cancel)?;
    let mut needed = Vec::new();
    for Change { name, before, after } in &changes {
        let now = current.get(name.as_str());
        if now == before.as_ref() {
            continue;
        }
        if now != after.as_ref() {
            return fail("collision", name);
        }
        needed.extend(before.as_ref().map(|before| (name.as_str(), before)));
    }
    let copies = digests(&backup, needed.iter().map(|item| item.0), cancel)?;
    match needed.iter().find(|(name, before)| copies.get(name) != Some(before)) {
        Some((name, _)) => fail("checksum", name),
        None => Ok(changes),
    }
}

/// Undoes the update in `slot`. False when that is not the one that can be undone.
/// An update that did not finish ends as rolled back; the user going back, as restored.
pub fn restore(root: &Path, slot: &str) -> Result<bool> {
    let mut state = read_state(root)?;
    let manual = state.pending.as_ref().is_none_or(|pending| pending.phase == Phase::Restoring);
    let job = match state.pending.as_ref().map(|pending| &pending.job).or(state.last.as_ref()) {
        Some(job) if job.slot == slot => job.clone(),
        _ => return Ok(false),
    };
    if state.pending.is_none() {
        validate_app(root, &job.to)?;
    }
    let changes = check_restore(root, &job, &CancelToken::new())?;
    let phase = if manual { Phase::Restoring } else { Phase::Reverting };
    state.pending = Some(Pending { job: job.clone(), phase, worker: std::process::id() });
    save(root, &state)?;
    let backup = slot_path(root, &job)?.join("backup");
    for change in changes.iter().rev() {
        replace(root, &backup, change, true)?;
    }
    validate_app(root, &job.from)?;
    let (last, prior) = if manual { (state.prior, None) } else { (state.last, state.prior) };
    let status = if manual { InstallStatus::Restored } else { InstallStatus::RolledBack };
    let result = InstallResult { status, version: Some(job.from.clone()), code: None };
    save(root, &State { last, prior, retired: Some(job), result: Some(result), ..State::default() })?;
    Ok(true)
}

/// Records why the updater stopped.
pub fn record_failure(root: &Path, code: &str) -> Result<()> {
    let state = read_state(root)?;
    let result = InstallResult { status: InstallStatus::Failed, version: None, code: Some(code.into()) };
    save(root, &State { result: Some(result), ..state })
}

fn remove_empty_folders(path: &Path) {
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty_folders(&entry.path());
        }
    }
    // One that is not empty or in use stays.
    let _ = fs::remove_dir(path);
}

/// Whether the updater of either manager puts a file of this name into its slot.
fn is_engine_file(name: &str) -> bool {
    let is_program = name.strip_prefix("engine/").and_then(|name| name.rsplit_once('.')).is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && stem.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
            && ["exe", "cjs", "dll", "bin", "dat"].contains(&extension)
    });
    name == "Recover.cmd" || is_program
}

/// Removes the files of a slot nobody can go back to. Files we do not know stay.
pub fn retire(root: &Path, job: &Job) -> Result<()> {
    if read_state(root)?.active().any(|other| other.slot == job.slot) {
        return Ok(());
    }
    let slot = slot_path(root, job)?;
    if !has_slot(root, job)? {
        return Ok(());
    }
    let mut owned: BTreeMap<String, String> = read_json(&slot, ENGINE)?;
    if owned.iter().any(|(name, digest)| !is_engine_file(name) || !is_digest(digest)) {
        return fail("badManifest", "");
    }
    if file(&slot, JOURNAL)?.is_some() {
        for Change { name, before, after } in journal(root, job)? {
            owned.extend(before.map(|digest| (format!("backup/{name}"), digest)));
            owned.extend(after.map(|digest| (format!("payload/{name}"), digest)));
        }
    }
    let found = digests(&slot, owned.keys().map(String::as_str), &CancelToken::new())?;
    for (name, digest) in &owned {
        if found.get(name.as_str()) == Some(digest) {
            fs::remove_file(slot.join(name))?;
        }
    }
    for name in [ENGINE, JOURNAL] {
        if file(&slot, name)?.is_some() {
            fs::remove_file(slot.join(name))?;
        }
    }
    for name in ["backup", "payload", "engine"] {
        if folder(&slot, name)? {
            remove_empty_folders(&slot.join(name));
        }
    }
    let _ = fs::remove_dir(&slot);
    Ok(())
}
