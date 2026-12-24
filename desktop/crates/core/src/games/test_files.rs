//! Files for tests.

use std::{fs, path::{Path, PathBuf}};

/// Writes a file below `root`, whose name has slashes.
pub fn write(root: &Path, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
    let file = root.join(name.replace('/', "\\"));
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, contents).unwrap();
    file
}

/// Every file and folder below `root` in order, with slashes. Empty when it is gone.
pub fn list(root: &Path) -> Vec<String> {
    let mut names: Vec<_> = walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .flatten()
        .map(|entry| entry.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"))
        .collect();
    names.sort();
    names
}
