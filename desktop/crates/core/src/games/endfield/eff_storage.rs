//! Moves the files of an EFF that was installed into the game's folder to `data/EFF`.
//!
//! Everything is copied and verified before anything of the old place is removed. Links in the game's
//! folder are never followed, a different Mod is never overwritten, and a folder of the game is only
//! removed when it is empty.

use std::fs;

use crate::{prelude::*, support::hash};

struct StagedFile {
    source: PathBuf,
    target: PathBuf,
    sha256: String,
}

/// Files that are in both places.
pub(super) struct Staged {
    plugin: PathBuf,
    files: Vec<StagedFile>,
    /// The old folders, each before what is in it.
    folders: Vec<PathBuf>,
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|data| data.file_type().is_symlink())
}

fn ensure_no_links(path: &Path) -> Result<()> {
    let path = paths::resolve(path);
    let link = path.ancestors().filter(|folder| folder.parent().is_some()).find(|folder| is_link(folder));
    ensure!(link.is_none(), "Linked EFF data cannot be migrated: {}", path.display());
    Ok(())
}

impl Staged {
    fn visit(&mut self, source: &Path, target: &Path, folders: &mut Vec<PathBuf>) -> Result<()> {
        let Ok(data) = fs::symlink_metadata(source) else { return Ok(()) };
        ensure_no_links(target)?;
        ensure!(!data.file_type().is_symlink(), "Linked EFF data cannot be migrated: {}", source.display());
        if data.is_dir() {
            ensure!(!target.exists() || target.is_dir(), "EFF directory conflicts with a file: {}", target.display());
            self.folders.push(source.to_owned());
            folders.push(target.to_owned());
            for entry in fs::read_dir(source)? {
                let name = entry?.file_name();
                self.visit(&source.join(&name), &target.join(&name), folders)?;
            }
            return Ok(());
        }
        let sha256 = hash::sha256_file(source)?;
        let same = !target.exists() || target.is_file() && hash::sha256_file(target)? == sha256;
        ensure!(same, "EFF data conflicts with the managed directory: {}", target.display());
        self.files.push(StagedFile { source: source.to_owned(), target: target.to_owned(), sha256 });
        Ok(())
    }

    /// Removes the old files. An editor or another program may have changed one while it was copied.
    pub fn remove_sources(self) -> Result<()> {
        for file in &self.files {
            let same = [&file.source, &file.target].into_iter().all(|path| hash::sha256_file(path).is_ok_and(|digest| digest == file.sha256));
            ensure!(same, "EFF data changed during migration: {}", file.source.display());
        }
        for file in &self.files {
            fs::remove_file(&file.source)?;
        }
        for folder in self.folders.iter().rev().chain([&self.plugin]) {
            // Fails for one that holds something else.
            let _ = fs::remove_dir(folder);
        }
        Ok(())
    }
}

/// Copies files and folders of `plugin` by name to their destinations.
pub(super) fn stage_legacy_files(plugin: &Path, destinations: &[(&str, PathBuf)]) -> Result<Staged> {
    ensure_no_links(plugin)?;
    let mut staged = Staged { plugin: plugin.to_owned(), files: Vec::new(), folders: Vec::new() };
    let mut folders = Vec::new();
    for (name, destination) in destinations {
        staged.visit(&plugin.join(name), destination, &mut folders)?;
    }
    for folder in folders {
        fs::create_dir_all(folder)?;
    }
    for file in &staged.files {
        if let Some(folder) = file.target.parent() {
            fs::create_dir_all(folder)?;
        }
        if !file.target.exists() {
            fs::copy(&file.source, &file.target)?;
        }
        let same = hash::sha256_file(&file.target)? == file.sha256;
        ensure!(same, "EFF migration verification failed: {}", file.target.display());
    }
    Ok(staged)
}
