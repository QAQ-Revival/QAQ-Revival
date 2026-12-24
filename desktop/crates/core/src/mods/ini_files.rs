//! The scripts of a Mod, as its loader reads them.

use crate::prelude::*;

/// A script with the parts that are appended to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub file: PathBuf,
    pub parts: Vec<PathBuf>,
    /// The `.ini` this script stands for; `file` itself unless a native package replaces it.
    pub logical: PathBuf,
}

/// Every `.ini` below a folder.
pub fn ini_files(_dir: &Path) -> Result<Vec<PathBuf>> {
    todo!()
}

/// The scripts below a folder, native entries first where a package has them.
pub fn mod_scripts(_dir: &Path) -> Result<Vec<Script>> {
    todo!()
}

/// True for the files [`select_scripts`] looks at: `.ini`, `.efvk`, `.efpart` and `ef-vulkan.mod`.
pub fn is_script_file(_file: &Path) -> bool {
    todo!()
}

/// Of these files, the scripts a loader reads: the entries of a valid native manifest, and the
/// INI files nothing replaces.
pub fn select_scripts(_files: &[PathBuf]) -> Vec<Script> {
    todo!()
}

/// The text of a script with its parts.
pub fn read_script(script: &Script) -> std::io::Result<String> {
    read_script_with(script, |file| std::fs::read(file).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

/// Like [`read_script`], taking each file's text from `read`.
pub fn read_script_with<E>(
    _script: &Script,
    _read: impl FnMut(&Path) -> std::result::Result<String, E>,
) -> std::result::Result<String, E> {
    todo!()
}
