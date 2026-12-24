//! Rewrites textures in place, one backed-up run at a time.
//!
//! An original is copied and verified before it is touched; each file is swapped in by renaming a
//! finished copy beside it; a failure or a cancel puts every file of the run back and verifies it.
//! A run is a folder with `manifest.json` and the originals in `files`.

use std::{
    fs,
    sync::{Mutex, MutexGuard, PoisonError},
    time::SystemTime,
};

use chrono::Utc;

use super::{
    formats::{Header, read_header},
    scan::Plan,
};
use crate::{json_store, prelude::*, support::hash::sha256_file, task::CancelToken};

const MANIFEST: &str = "manifest.json";

/// Whether textures can be converted here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConverterStatus {
    Ready { label: String },
    /// `texconv.exe` is not in the installation.
    Missing,
    /// It is not the file the manager was built with.
    WrongChecksum,
}

impl ConverterStatus {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }
    /// Fails with the reason when nothing can be converted.
    pub fn require(&self) -> Result<()> {
        match self {
            Self::Ready { .. } => Ok(()),
            Self::Missing => bail!(t!("settings.textures.errors.missing")),
            Self::WrongChecksum => bail!(t!("settings.textures.errors.checksum")),
        }
    }
}

/// One conversion. `input` is only read and `output` is a new file; nothing else may be written.
pub struct ConvertJob<'a> {
    pub input: &'a Path,
    pub output: &'a Path,
    /// What the output has to be, exactly, or the run is undone.
    pub plan: &'a Plan,
}

/// A program that converts textures.
pub trait Converter: Send + Sync {
    fn id(&self) -> &str;
    fn status(&self) -> ConverterStatus;
    fn convert(&self, job: &ConvertJob, cancel: &CancelToken) -> Result<()>;
}

/// One kept run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunSummary {
    /// Empty when nothing was converted, so there is nothing to put back.
    pub run_id: String,
    /// As `2026-01-31T08:00:00.000Z`.
    pub created_at: String,
    pub status: RunStatus,
    pub replaced: usize,
    pub skipped: usize,
    pub size_before: u64,
    pub size_after: u64,
}

/// `settings.textures.runStatus.<name>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunStatus {
    #[default]
    Running,
    Completed,
    /// Undone, except for files that could not be put back.
    RollbackFailed,
    RolledBack,
    PartlyRestored,
    Restored,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub restored: usize,
    pub failed: usize,
    /// Files changed since the run, which were left alone.
    pub conflicts: Vec<PathBuf>,
}

/// A texture to convert, as the scan found it.
#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    pub plan: Plan,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum EntryState {
    #[default]
    Pending,
    Skipped,
    BackedUp,
    /// The original may already be gone.
    Swapping,
    Replaced,
    Restored,
    RestoreFailed,
    /// Changed after the run.
    Conflict,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    path: PathBuf,
    /// Relative to the run's folder.
    backup: String,
    plan: Plan,
    state: EntryState,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash_before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash_after: Option<String>,
    size_before: u64,
    size_after: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Manifest {
    version: u32,
    id: String,
    label: String,
    created_at: String,
    backend: String,
    status: RunStatus,
    entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl Manifest {
    fn count(&self, state: EntryState) -> usize {
        self.entries.iter().filter(|entry| entry.state == state).count()
    }

    fn summary(&self) -> RunSummary {
        let replaced = || self.entries.iter().filter(|entry| entry.state == EntryState::Replaced);
        RunSummary {
            run_id: self.id.clone(),
            created_at: self.created_at.clone(),
            status: self.status,
            replaced: replaced().count(),
            skipped: self.count(EntryState::Skipped),
            size_before: replaced().map(|entry| entry.size_before).sum(),
            size_after: replaced().map(|entry| entry.size_after).sum(),
        }
    }
}

/// Puts `source` at `target` through a file beside it, so `target` is never half written.
fn swap_in(source: &Path, target: &Path, tag: &str) -> Result<()> {
    let mut temporary = target.as_os_str().to_owned();
    temporary.push(format!(".{tag}.qaqr-new"));
    let result = fs::copy(source, &temporary).and_then(|_| fs::rename(&temporary, target));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(result?)
}

fn is_exactly(file: &Path, plan: &Plan) -> Result<bool> {
    let Ok(Header::Dds(made)) = read_header(file, fs::metadata(file)?.len())? else { return Ok(false) };
    Ok(!made.truncated
        && made.format.is_some_and(|format| format.name == plan.format)
        && (made.width, made.height, made.mips) == (plan.width, plan.height, plan.mips))
}

struct Active {
    run_id: String,
    /// Set for a conversion, which can be stopped.
    cancel: Option<CancelToken>,
}

pub struct Optimizer {
    backups: PathBuf,
    converter: Box<dyn Converter>,
    active: Mutex<Option<Active>>,
}

/// Frees the optimizer for the next operation.
struct Turn<'a>(&'a Optimizer);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *self.0.lock() = None;
    }
}

impl Optimizer {
    /// `backups` holds one folder per run.
    pub fn new(backups: PathBuf, converter: Box<dyn Converter>) -> Self {
        Self { backups, converter, active: Mutex::default() }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Active>> {
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, run_id: &str, cancel: Option<CancelToken>) -> Result<Turn<'_>> {
        let mut active = self.lock();
        ensure!(active.is_none(), t!("settings.textures.errors.busy"));
        *active = Some(Active { run_id: run_id.to_owned(), cancel });
        Ok(Turn(self))
    }

    pub fn is_busy(&self) -> bool {
        self.lock().is_some()
    }

    /// Stops the conversion under way. False when there is none.
    pub fn cancel(&self) -> bool {
        let cancel = self.lock().as_ref().and_then(|active| active.cancel.clone());
        cancel.inspect(CancelToken::cancel).is_some()
    }

    pub fn status(&self) -> ConverterStatus {
        self.converter.status()
    }

    fn folder(&self, run_id: &str) -> Result<PathBuf> {
        let valid = !run_id.is_empty() && run_id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
        ensure!(valid, "invalid run: {run_id}");
        Ok(self.backups.join(run_id))
    }

    fn save(&self, manifest: &Manifest) -> Result<()> {
        json_store::write_pretty(&self.folder(&manifest.id)?.join(MANIFEST), manifest)
    }

    fn load(&self, run_id: &str) -> Result<Manifest> {
        json_store::read(&self.folder(run_id)?.join(MANIFEST))
    }

    /// Puts entries back from their backups and checks the bytes. Returns how many failed.
    fn put_back(&self, manifest: &mut Manifest, states: &[EntryState], tag: &str) -> Result<usize> {
        let folder = self.folder(&manifest.id)?;
        let mut failed = 0;
        for entry in manifest.entries.iter_mut().rev().filter(|entry| states.contains(&entry.state)) {
            let result = swap_in(&folder.join(&entry.backup), &entry.path, tag).and_then(|()| {
                ensure!(Some(sha256_file(&entry.path)?) == entry.hash_before, t!("settings.textures.errors.backupVerify"));
                Ok(())
            });
            entry.state = if result.is_ok() { EntryState::Restored } else { EntryState::RestoreFailed };
            entry.error = result.err().map(|error| format!("{error:#}"));
            failed += usize::from(entry.error.is_some());
        }
        Ok(failed)
    }

    /// Converts textures below `roots`. A file that changed since the scan is skipped. `progress`
    /// gets the run, how many are done and the file it is at, nothing at the end.
    pub fn run(&self, items: &[Item], roots: &[PathBuf], mut progress: impl FnMut(&str, usize, Option<&Path>)) -> Result<RunSummary> {
        self.status().require()?;
        let now = Utc::now();
        let run_id = format!("{}-{:06x}", now.format("%Y%m%d-%H%M%S"), rand::random::<u32>() & 0xff_ffff);
        let cancel = CancelToken::new();
        let _turn = self.begin(&run_id, Some(cancel.clone()))?;
        let mut manifest = Manifest {
            version: 1,
            id: run_id.clone(),
            created_at: now.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
            backend: self.converter.id().to_owned(),
            ..Default::default()
        };
        let folder = self.folder(&run_id)?;
        let result = self.convert_all(&mut manifest, items, roots, &mut progress, &cancel);
        let _ = fs::remove_dir_all(folder.join("work"));
        let Err(error) = result else {
            progress(&run_id, items.len(), None);
            if manifest.count(EntryState::Replaced) == 0 {
                let _ = fs::remove_dir_all(&folder);
                return Ok(RunSummary { run_id: String::new(), ..manifest.summary() });
            }
            manifest.status = RunStatus::Completed;
            self.save(&manifest)?;
            return Ok(manifest.summary());
        };
        let failed = self.put_back(&mut manifest, &[EntryState::Replaced, EntryState::Swapping], &run_id)?;
        let reason = format!("{error:#}");
        manifest.error = Some(reason.clone());
        if failed == 0 {
            let _ = fs::remove_dir_all(&folder);
            if is_canceled(&error) {
                return Err(coded("canceled", t!("settings.textures.errors.canceled")));
            }
            bail!(t!("settings.textures.errors.rolledBack", reason = reason))
        }
        manifest.status = RunStatus::RollbackFailed;
        if let Err(error) = self.save(&manifest) {
            warn!("texture run {run_id}: {error:#}");
        }
        bail!(t!("settings.textures.errors.rollbackFailed", reason = reason))
    }

    fn convert_all(
        &self,
        manifest: &mut Manifest,
        items: &[Item],
        roots: &[PathBuf],
        progress: &mut impl FnMut(&str, usize, Option<&Path>),
        cancel: &CancelToken,
    ) -> Result<()> {
        let folder = self.folder(&manifest.id)?;
        fs::create_dir_all(folder.join("files"))?;
        fs::create_dir_all(folder.join("work"))?;
        self.save(manifest)?;
        for (index, item) in items.iter().enumerate() {
            progress(&manifest.id, index, Some(&item.path));
            cancel.check()?;
            let extension = item.path.extension().unwrap_or_default().to_string_lossy().into_owned();
            let entry = Entry {
                path: item.path.clone(),
                backup: format!("files\\{index}.{extension}"),
                plan: item.plan.clone(),
                ..Default::default()
            };
            manifest.entries.push(entry);
            let inside = roots.iter().any(|root| paths::is_inside(&item.path, root) && !paths::same(&item.path, root));
            let unchanged = || {
                fs::metadata(&item.path)
                    .is_ok_and(|data| data.len() == item.size && data.modified().is_ok_and(|modified| modified == item.modified))
            };
            let reason = if !inside || !extension.eq_ignore_ascii_case("dds") {
                Some("outside")
            } else if !unchanged() {
                Some("changed")
            } else {
                None
            };
            if let Some(reason) = reason {
                let entry = &mut manifest.entries[index];
                (entry.state, entry.reason) = (EntryState::Skipped, Some(reason.into()));
                continue;
            }
            let backup = folder.join(&manifest.entries[index].backup);
            fs::copy(&item.path, &backup)?;
            let before = sha256_file(&item.path)?;
            ensure!(sha256_file(&backup)? == before, t!("settings.textures.errors.backupVerify"));
            let entry = &mut manifest.entries[index];
            (entry.hash_before, entry.size_before, entry.state) = (Some(before), item.size, EntryState::BackedUp);
            self.save(manifest)?;
            let output = folder.join("work").join(format!("{index}.dds"));
            self.converter.convert(&ConvertJob { input: &backup, output: &output, plan: &item.plan }, cancel)?;
            ensure!(is_exactly(&output, &item.plan)?, t!("settings.textures.errors.outputMismatch"));
            // From here the original may already be gone, so a failure puts the backup back.
            manifest.entries[index].state = EntryState::Swapping;
            swap_in(&output, &item.path, &manifest.id)?;
            let entry = &mut manifest.entries[index];
            entry.hash_after = Some(sha256_file(&item.path)?);
            entry.size_after = fs::metadata(&item.path)?.len();
            entry.state = EntryState::Replaced;
            let _ = fs::remove_file(&output);
            self.save(manifest)?;
        }
        Ok(())
    }

    /// The kept runs, newest first.
    pub fn runs(&self) -> Vec<RunSummary> {
        let active = self.lock().as_ref().map(|active| active.run_id.clone());
        let mut runs: Vec<_> = fs::read_dir(&self.backups)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                (Some(&name) != active.as_ref()).then(|| self.load(&name).ok()).flatten().map(|manifest| manifest.summary())
            })
            .collect();
        runs.sort_by(|left, right| right.created_at.cmp(&left.created_at));
        runs
    }

    /// Puts a run's originals back. A file changed since the run is left alone and reported.
    pub fn restore(&self, run_id: &str) -> Result<Restored> {
        let _turn = self.begin(run_id, None)?;
        let mut manifest = self.load(run_id)?;
        let mut conflicts = Vec::new();
        for entry in &mut manifest.entries {
            if !matches!(entry.state, EntryState::Replaced | EntryState::RestoreFailed | EntryState::Conflict) {
                continue;
            }
            let current = sha256_file(&entry.path).ok();
            entry.state = if current.is_some() && current == entry.hash_before {
                EntryState::Restored
            } else if current.is_none() || current == entry.hash_after {
                EntryState::Swapping
            } else {
                conflicts.push(entry.path.clone());
                EntryState::Conflict
            };
        }
        let failed = self.put_back(&mut manifest, &[EntryState::Swapping], &format!("restore-{run_id}"))?;
        if failed == 0 && conflicts.is_empty() {
            fs::remove_dir_all(self.folder(run_id)?)?;
        } else {
            manifest.status = RunStatus::PartlyRestored;
            self.save(&manifest)?;
        }
        Ok(Restored { restored: manifest.count(EntryState::Restored), failed, conflicts })
    }

    /// Drops a run's originals. Its converted files stay as they are.
    pub fn discard(&self, run_id: &str) -> Result<()> {
        let _turn = self.begin(run_id, None)?;
        self.load(run_id)?;
        Ok(fs::remove_dir_all(self.folder(run_id)?)?)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;
    use crate::textures::formats::tests::Dds;

    /// Writes a texture of the requested shape, or misbehaves.
    #[derive(Clone, Default)]
    struct Fake {
        calls: Arc<AtomicUsize>,
        fail_at: usize,
        wrong_shape: bool,
        missing: bool,
    }

    impl Converter for Fake {
        fn id(&self) -> &str {
            "fake"
        }
        fn status(&self) -> ConverterStatus {
            if self.missing { ConverterStatus::Missing } else { ConverterStatus::Ready { label: "Fake".into() } }
        }
        fn convert(&self, job: &ConvertJob, _: &CancelToken) -> Result<()> {
            ensure!(self.calls.fetch_add(1, Ordering::SeqCst) + 1 != self.fail_at, "encoder crashed");
            let width = job.plan.width * if self.wrong_shape { 2 } else { 1 };
            let format = super::super::formats::Format::from_name(&job.plan.format).unwrap().name;
            Ok(fs::write(job.output, Dds::new(format, width, job.plan.height, job.plan.mips).file())?)
        }
    }

    struct Library {
        folder: tempfile::TempDir,
        items: Vec<Item>,
    }

    fn item(path: PathBuf) -> Item {
        let data = fs::metadata(&path).unwrap();
        let plan = Plan { format: "BC7_UNORM".into(), width: 256, height: 256, mips: 9 };
        Item { path, size: data.len(), modified: data.modified().unwrap(), plan }
    }

    impl Library {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let textures = folder.path().join("Mods/Alice/Dress");
            fs::create_dir_all(&textures).unwrap();
            let items = ["a", "b", "c"]
                .map(|name| {
                    let path = textures.join(format!("{name}.dds"));
                    fs::write(&path, Self::original()).unwrap();
                    item(path)
                })
                .into();
            Self { folder, items }
        }
        fn original() -> Vec<u8> {
            Dds::new("R8G8B8A8_UNORM", 256, 256, 1).file()
        }
        fn optimizer(&self, converter: Fake) -> Optimizer {
            Optimizer::new(self.folder.path().join("backups"), Box::new(converter))
        }
        fn roots(&self) -> Vec<PathBuf> {
            vec![self.folder.path().join("Mods")]
        }
        fn is_untouched(&self) -> bool {
            let folder = self.items[0].path.parent().unwrap();
            self.items.iter().all(|item| fs::read(&item.path).unwrap() == Self::original()) && fs::read_dir(folder).unwrap().count() == 3
        }
    }

    #[test]
    fn a_run_can_be_put_back_byte_for_byte() {
        let library = Library::new();
        let optimizer = library.optimizer(Fake::default());
        let mut done = Vec::new();
        let run = optimizer.run(&library.items, &library.roots(), |_, count, _| done.push(count)).unwrap();
        assert_eq!((run.replaced, run.status, done), (3, RunStatus::Completed, vec![0, 1, 2, 3]));
        assert!(!library.is_untouched() && run.size_after < run.size_before);
        assert_eq!(optimizer.runs(), [run.clone()]);
        let restored = optimizer.restore(&run.run_id).unwrap();
        assert_eq!((restored.restored, restored.failed, restored.conflicts), (3, 0, vec![]));
        assert!(library.is_untouched() && optimizer.runs().is_empty());
    }

    #[test]
    fn a_failure_a_wrong_result_and_a_cancel_put_everything_back() {
        for converter in [Fake { fail_at: 3, ..Default::default() }, Fake { wrong_shape: true, ..Default::default() }] {
            let library = Library::new();
            let optimizer = library.optimizer(converter);
            assert!(optimizer.run(&library.items, &library.roots(), |_, _, _| {}).is_err());
            assert!(library.is_untouched() && optimizer.runs().is_empty() && !optimizer.is_busy());
        }
        let library = Library::new();
        let converter = Fake::default();
        let optimizer = library.optimizer(converter.clone());
        let result = optimizer.run(&library.items, &library.roots(), |_, done, _| {
            if done == 2 {
                optimizer.cancel();
            }
        });
        assert!(is_canceled(&result.unwrap_err()));
        assert_eq!(converter.calls.load(Ordering::SeqCst), 2);
        assert!(library.is_untouched() && !optimizer.cancel());
    }

    #[test]
    fn files_elsewhere_and_files_changed_since_the_scan_are_skipped() {
        let library = Library::new();
        let outside = library.folder.path().join("elsewhere.dds");
        fs::write(&outside, Library::original()).unwrap();
        fs::write(&library.items[1].path, "changed").unwrap();
        let optimizer = library.optimizer(Fake::default());
        let run = optimizer.run(&[item(outside.clone()), library.items[1].clone()], &library.roots(), |_, _, _| {}).unwrap();
        assert_eq!((run.run_id.as_str(), run.replaced, run.skipped), ("", 0, 2));
        assert_eq!(fs::read(outside).unwrap(), Library::original());
        assert!(optimizer.runs().is_empty());
    }

    #[test]
    fn a_file_edited_after_the_run_is_left_alone() {
        let library = Library::new();
        let missing = library.optimizer(Fake { missing: true, ..Default::default() });
        assert!(missing.run(&library.items, &library.roots(), |_, _, _| {}).is_err());
        let optimizer = library.optimizer(Fake::default());
        let run = optimizer.run(&library.items, &library.roots(), |_, _, _| {}).unwrap().run_id;
        fs::write(&library.items[0].path, "edited by the user").unwrap();
        let restored = optimizer.restore(&run).unwrap();
        assert_eq!((restored.restored, restored.conflicts), (2, vec![library.items[0].path.clone()]));
        assert_eq!(fs::read(&library.items[0].path).unwrap(), b"edited by the user");
        assert_eq!(fs::read(&library.items[1].path).unwrap(), Library::original());
        assert_eq!(optimizer.runs()[0].status, RunStatus::PartlyRestored);
        optimizer.discard(&run).unwrap();
        assert!(optimizer.runs().is_empty() && optimizer.restore("../escape").is_err());
    }

    #[test]
    fn runs_of_the_electron_manager_can_be_put_back() {
        let library = Library::new();
        let optimizer = library.optimizer(Fake::default());
        let run = library.folder.path().join("backups/20261201-101010-abcdef");
        fs::create_dir_all(run.join("files")).unwrap();
        fs::write(run.join("files/0.dds"), "original").unwrap();
        let path = &library.items[0].path;
        let manifest = json!({ "version": 1, "id": "20261201-101010-abcdef", "label": "", "createdAt": "2026-12-01T10:10:10.000Z",
            "backend": "texconv", "status": "completed", "entries": [{ "path": path, "backup": "files\\0.dds",
            "plan": { "format": "BC7_UNORM", "width": 256, "height": 256, "mips": 9 }, "state": "replaced",
            "hashBefore": crate::support::hash::sha256("original"), "sizeBefore": 8,
            "hashAfter": sha256_file(path).unwrap(), "sizeAfter": 5 }] });
        fs::write(run.join(MANIFEST), manifest.to_string()).unwrap();
        assert_eq!(optimizer.runs()[0].size_before, 8);
        assert_eq!(optimizer.restore("20261201-101010-abcdef").unwrap().restored, 1);
        assert_eq!(fs::read(path).unwrap(), b"original");
    }
}
