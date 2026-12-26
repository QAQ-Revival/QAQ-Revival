//! A private folder an import is completed in before it appears in the library.
//!
//! It lies beside the `Mods` folder, on the same drive, so publishing is one rename. Whatever goes
//! wrong before that leaves nothing in the library.

use std::{
    fs,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use super::{arknights_labels, target};
use crate::{
    games::{arknights, definitions::{ARKNIGHTS, ENDFIELD}, endfield::better},
    mods::{arknights_import_labels, loaders, store},
    persist::migration,
    prelude::*,
};

/// Threads that copy a folder. More do not help a drive.
const COPIERS: usize = 8;

pub struct Stage {
    root: PathBuf,
}

impl Stage {
    pub fn create(mods: &Path) -> Result<Self> {
        let Some(parent) = mods.parent() else { bail!(t!("backend.imports.batch.modsDirectoryUnresolved")) };
        let root = parent.join(format!(".qaqr-import-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&root).with_context(|| root.display().to_string())?;
        Ok(Self { root })
    }

    /// The folder to fill. It does not exist yet.
    pub fn payload(&self) -> PathBuf {
        self.root.join("package")
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// What a package is published as.
#[derive(Clone, Copy, Debug, Default)]
pub struct PublishOptions<'a> {
    pub game_id: &'a str,
    pub character_name: &'a str,
    pub loader: &'a str,
}

/// Another loader than the one in use holds the Mod now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adopted {
    pub framework: String,
    pub mod_name: String,
    pub target_path: PathBuf,
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Whether a Mod of this name is in the folder, switched on or off.
pub(super) fn exists(folder: &Path, name: &str) -> bool {
    folder.join(name).exists() || folder.join(format!("DISABLED_{name}")).exists()
}

/// Fails when a Mod of this name exists, switched on or off.
pub fn check_destination(target: &Path) -> Result<()> {
    let name = name_of(target);
    let name = super::strip_prefix(&name, &["DISABLED_"]);
    let folder = target.parent().unwrap_or(Path::new(""));
    ensure!(!exists(folder, name), t!("backend.ipc.mods.targetNameExists", newName = name));
    Ok(())
}

/// Backups and choices older managers kept inside a package. Files that merely end in `.bak`
/// belong to the author.
fn is_sidecar(name: &str) -> bool {
    !name.to_lowercase().ends_with(".bak") && migration::is_sidecar(name)
}

/// Lists the sidecars of a package and refuses it when anything in it is a link.
fn sidecars(folder: &Path) -> Result<(Vec<PathBuf>, bool)> {
    let mut files = Vec::new();
    let mut bem = false;
    for entry in walkdir::WalkDir::new(folder) {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy();
        ensure!(!entry.path_is_symlink(), "Linked Mod resource: {name}");
        bem |= entry.file_type().is_file() && entry.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bem"));
        if entry.file_type().is_file() && is_sidecar(&name) {
            files.push(entry.into_path());
        }
    }
    Ok((files, bem))
}

/// Keeps the sidecars in the manager's store and removes them from the private copy.
fn archive_sidecars(payload: &Path, files: &[PathBuf], destination: &Path) -> Result<()> {
    let owner = store::owner(destination);
    store::transaction(|| {
        for file in files {
            let name = file.strip_prefix(payload).unwrap_or(file).to_string_lossy().replace('\\', "/");
            let bytes = fs::read(file)?;
            let original = file.with_extension("");
            // The backup is all that is left of this script. Such a package is incomplete.
            let orphaned = name.to_lowercase().ends_with(".qaqm-persistbak") && !original.exists();
            ensure!(!orphaned, t!("backend.persistManager.missingSource", file = name));
            let hash = store::archive(&owner, &name, &bytes)?;
            ensure!(store::load_bytes(&hash)? == bytes, "Backup verification failed");
            if name == ".qaqr-preview.json" && store::get(&owner, "selection")?.is_none() {
                let state: Value = serde_json::from_slice(&bytes)?;
                if state["version"] == 1
                    && let Some(image) = state["image"].as_str()
                {
                    store::set(&owner, "selection", image)?;
                }
            }
        }
        Ok(())
    })?;
    for file in files {
        fs::remove_file(file)?;
    }
    Ok(())
}

/// Moves a completed package into the library. Backups and choices older managers kept inside it
/// go to the manager's store first. A package with links is refused.
pub fn publish(payload: &Path, destination: &Path, options: PublishOptions) -> Result<Option<Adopted>> {
    let PublishOptions { game_id, character_name, loader } = options;
    let route = if loader.is_empty() { None } else { Some(target::resolve(game_id, loader)?) };
    if let Some(route) = &route {
        let known = !route.root.as_os_str().is_empty() && paths::is_inside(destination, &route.root);
        ensure!(known, t!("backend.imports.batch.modsDirectoryUnresolved"));
    }
    check_destination(destination)?;
    let data = fs::symlink_metadata(payload)?;
    ensure!(!data.is_symlink(), "Linked Mod package");
    let companion = route.as_ref().is_some_and(|route| route.companion);
    let wanted = Some(loader).filter(|loader| !loader.is_empty());
    let mut files = Vec::new();
    if data.is_dir() {
        let (sidecar_files, bem) = sidecars(payload)?;
        files = sidecar_files;
        if game_id == ENDFIELD && bem && let Some(route) = &route {
            ensure!(route.id == better::ID, t!("desktop.better.wrongLoader"));
        }
        // A chosen primary loader already has its real folder; the service of a parked one would
        // take off `DISABLED_` and pick another name.
        if !game_id.is_empty()
            && !character_name.is_empty()
            && (route.is_none() || companion)
            && let Some(adopted) =
                loaders::adopt_imported(game_id, character_name, payload, &name_of(destination), wanted)?
        {
            return Ok(Some(Adopted {
                framework: adopted.loader_id,
                mod_name: adopted.name,
                target_path: adopted.path,
            }));
        }
    }
    if let Some(route) = route.as_ref().filter(|_| companion) {
        return Err(route.rejected(payload));
    }
    if !files.is_empty() {
        archive_sidecars(payload, &files, destination)?;
    }
    if let Some(folder) = destination.parent() {
        fs::create_dir_all(folder)?;
    }
    if game_id == ARKNIGHTS && data.is_dir() {
        let owner = store::owner(destination);
        let rule = arknights_labels::import_rule(payload, destination);
        store::transaction(|| {
            if let Some(rule) = rule
                && store::get(&owner, arknights_import_labels::FIELD)?.is_none()
            {
                store::set_json(&owner, arknights_import_labels::FIELD, &rule)?;
            }
            arknights::files::rename_directory(payload, destination)
        })?;
    } else {
        fs::rename(payload, destination)?;
    }
    Ok(route.filter(|route| route.other).map(|route| Adopted {
        framework: route.loader,
        mod_name: super::strip_prefix(&name_of(destination), &["DISABLED_"]).to_owned(),
        target_path: destination.into(),
    }))
}

/// Copies a folder or file into the library through a stage. The source stays as it is.
pub fn copy_package(
    source: &Path,
    target: &Path,
    mods: &Path,
    options: PublishOptions,
    copy: &mut CopyOptions,
) -> Result<Option<Adopted>> {
    let stage = Stage::create(mods)?;
    copy_tree(source, &stage.payload(), copy)?;
    publish(&stage.payload(), target, options)
}

/// How far a copy is, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopyProgress {
    pub copied: u64,
    pub total: u64,
}

/// Lets the caller of a copy watch and stop it.
#[derive(Default)]
pub struct CopyOptions<'a> {
    pub cancel: task::CancelToken,
    /// Called on the caller's thread a few times a second.
    pub progress: Option<&'a mut dyn FnMut(CopyProgress)>,
}

/// Copies a file, or a folder with several threads. A folder with links in it is refused: what
/// they lead to is not part of the package.
pub fn copy_tree(source: &Path, target: &Path, options: &mut CopyOptions) -> Result<()> {
    let mut files = Vec::new();
    let mut total = 0;
    for entry in walkdir::WalkDir::new(source) {
        options.cancel.check()?;
        let entry = entry?;
        ensure!(!entry.path_is_symlink(), "Linked Mod resource: {}", entry.file_name().to_string_lossy());
        let relative = entry.path().strip_prefix(source)?;
        let path = if relative.as_os_str().is_empty() { target.to_path_buf() } else { target.join(relative) };
        if entry.file_type().is_dir() {
            fs::create_dir_all(&path)?;
        } else {
            let size = entry.metadata()?.len();
            total += size;
            files.push((size, entry.into_path(), path));
        }
    }
    let (next, copied) = (AtomicUsize::new(0), AtomicU64::new(0));
    let stop = task::CancelToken::new();
    let work = || -> Result<()> {
        while let Some((size, from, to)) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            if stop.is_canceled() || options.cancel.is_canceled() {
                break;
            }
            fs::copy(from, to).map_err(|error| {
                stop.cancel();
                Error::new(error).context(from.display().to_string())
            })?;
            copied.fetch_add(*size, Ordering::Relaxed);
        }
        Ok(())
    };
    let (sender, results) = mpsc::channel();
    let mut progress = options.progress.take();
    let outcome = thread::scope(|scope| {
        let threads = files.len().clamp(1, COPIERS);
        for _ in 0..threads {
            let sender = sender.clone();
            let work = &work;
            scope.spawn(move || sender.send(work()));
        }
        let mut outcome = Ok(());
        let mut running = threads;
        while running > 0 {
            match results.recv_timeout(Duration::from_millis(200)) {
                Ok(result) => {
                    running -= 1;
                    outcome = outcome.and(result);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if let Some(progress) = &mut progress {
                progress(CopyProgress { copied: copied.load(Ordering::Relaxed), total });
            }
        }
        outcome
    });
    options.progress = progress;
    options.cancel.check()?;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, files: &[(&str, &str)]) {
        for (name, contents) in files {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, contents).unwrap();
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn backups_in_a_package_go_to_the_store_and_a_taken_name_is_never_replaced() {
        let root = tempfile::tempdir().unwrap();
        let (source, mods) = (root.path().join("source"), root.path().join("library/Mods"));
        let destination = mods.join("洛茜/New");
        write(&source, &[
            ("main.ini", "global persist $part = 1"),
            ("main.efvk", "shape = 1"),
            ("main.ini.qaqm-persistbak", "stale template"),
            ("main.ini.bak", "the author's own"),
            (".qaqr-preview.json", r#"{"version":1,"image":"a.png"}"#),
        ]);
        let copy = |target: &Path| copy_package(&source, target, &mods, PublishOptions::default(), &mut CopyOptions::default());
        assert_eq!(copy(&destination).unwrap(), None);
        assert_eq!(names(&destination), ["main.efvk", "main.ini", "main.ini.bak"]);
        assert_eq!(store::text(&store::owner(&destination), "selection").unwrap().as_deref(), Some("a.png"));
        assert_eq!(names(&source).len(), 5);
        assert!(copy(&destination).is_err() && copy(&mods.join("洛茜/DISABLED_New")).is_err());
        // The script of this backup is missing, so the package is not complete.
        fs::remove_file(source.join("main.ini")).unwrap();
        assert!(copy(&mods.join("洛茜/Other")).is_err());
        assert_eq!(names(&mods.join("洛茜")), ["New"]);
        assert_eq!(names(&root.path().join("library")), ["Mods"]);
    }

    #[test]
    fn a_folder_is_copied_whole_or_not_at_all() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        for index in 0..60 {
            write(&source, &[(&format!("{}/{index}.dds", index % 7), &"x".repeat(1000))]);
        }
        fs::create_dir(source.join("empty")).unwrap();
        let mut last = CopyProgress::default();
        let mut watch = |progress| last = progress;
        let target = root.path().join("a/target");
        copy_tree(&source, &target, &mut CopyOptions { progress: Some(&mut watch), ..Default::default() }).unwrap();
        assert_eq!(last, CopyProgress { copied: 60_000, total: 60_000 });
        assert_eq!(names(&target).len(), 8);
        assert_eq!(fs::read_dir(target.join("3")).unwrap().count(), 9);

        let mut stopped = CopyOptions::default();
        stopped.cancel.cancel();
        let error = copy_tree(&source, &root.path().join("b"), &mut stopped).unwrap_err();
        assert!(is_canceled(&error) && !root.path().join("b").exists());
    }
}
