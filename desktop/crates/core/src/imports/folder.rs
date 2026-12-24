//! A folder tree that is read as far as it is looked at.

use std::{cell::OnceCell, fs};

use crate::prelude::*;

/// A folder, listed when it is first looked into and only once. Links are neither files nor
/// folders here, so nothing outside the tree is ever read.
pub(super) struct Folder {
    pub path: PathBuf,
    listing: OnceCell<Listing>,
}

#[derive(Default)]
struct Listing {
    folders: Vec<Folder>,
    files: Vec<String>,
}

impl Folder {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into(), listing: OnceCell::new() }
    }

    /// Folders that cannot be read are empty.
    fn listing(&self) -> &Listing {
        self.listing.get_or_init(|| {
            let mut listing = Listing::default();
            for entry in fs::read_dir(&self.path).into_iter().flatten().flatten() {
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => listing.folders.push(Self::new(entry.path())),
                    Ok(kind) if kind.is_file() => listing.files.push(entry.file_name().to_string_lossy().into_owned()),
                    _ => {}
                }
            }
            listing
        })
    }

    /// The name; empty for a drive.
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    pub fn folders(&self) -> &[Self] {
        &self.listing().folders
    }

    /// The folders without those that start with a dot.
    pub fn visible_folders(&self) -> impl Iterator<Item = &Self> {
        self.folders().iter().filter(|folder| !folder.name().starts_with('.'))
    }

    pub fn files(&self) -> &[String] {
        &self.listing().files
    }

    /// Whether there is a file anywhere below.
    pub fn has_files(&self) -> bool {
        !self.files().is_empty() || self.folders().iter().any(Self::has_files)
    }
}
