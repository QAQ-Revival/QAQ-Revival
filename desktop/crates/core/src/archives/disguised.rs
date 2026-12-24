//! Mods that travel as a playable MP4.
//!
//! Layout: the video, [`MAGIC`], then a ZIP combined byte for byte with [`XOR_KEY`]. The ZIP holds
//! one 7z with the password [`PASSWORD`], and that holds a ZIP with the Mod, or the Mod itself
//! when it is large. Older files have the outer ZIP appended to the video as it is.

use std::io::Write;

use crate::prelude::*;

pub const PASSWORD: &str = "qsl";
pub const MAGIC: &[u8; 8] = b"QAQM0002";
pub const XOR_KEY: [u8; 16] = [165, 163, 127, 209, 142, 66, 185, 106, 240, 29, 83, 200, 116, 43, 230, 145];
/// From this size on an export skips the inner ZIP.
pub const DIRECT_7Z_THRESHOLD: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisguiseProgress {
    pub message: String,
    pub current_bytes: u64,
    /// 0 while the amount of work is not known.
    pub total_bytes: u64,
}

/// Whether the file holds a Mod. Reads the whole file backwards when nothing at its start tells.
pub fn is_disguised(_file: &Path) -> bool {
    todo!()
}

/// The Mod's own name, without unpacking the Mod.
pub fn peek_mod_name(_file: &Path) -> Option<String> {
    todo!()
}

/// Unpacks the Mod into `target` and returns its own name if the file has one.
pub fn extract(
    _file: &Path,
    _target: &Path,
    _cancel: &task::CancelToken,
    _progress: &dyn Fn(DisguiseProgress),
) -> Result<Option<String>> {
    todo!()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderSize {
    pub bytes: u64,
    pub files: usize,
}

pub fn folder_size(_folder: &Path) -> FolderSize {
    todo!()
}

/// A random video of the user's `Videos\QAQ-Revival` folder, from `长视频` for a large Mod.
pub fn pick_cover_video(_mod_bytes: u64) -> Option<PathBuf> {
    todo!()
}

/// How 7-Zip is told to pack a Mod: the folder to run in and the pattern to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveSource {
    pub folder: PathBuf,
    pub include: String,
    /// A folder called `Mods` is packed with its name, so that it is recognised as a whole library.
    pub preserves_root: bool,
}

pub fn archive_source(_mod_folder: &Path) -> ArchiveSource {
    todo!()
}

/// Runs 7-Zip to create an archive and fails with what it printed.
pub fn pack(_arguments: &[&std::ffi::OsStr], _folder: Option<&Path>) -> Result<()> {
    todo!()
}

/// Writes the file combined with [`XOR_KEY`] and returns its length.
pub fn write_encoded(_source: &Path, _output: &mut impl Write) -> Result<u64> {
    todo!()
}

/// Like [`write_encoded`] for a ZIP that stores `source` under `entry_name`, without creating
/// that ZIP on disk first.
pub fn write_encoded_zip(_source: &Path, _entry_name: &str, _output: &mut impl Write) -> Result<u64> {
    todo!()
}
