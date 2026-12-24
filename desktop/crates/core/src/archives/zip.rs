//! ZIP files read by this program itself, and the bundled `7za.exe`.

use std::{fs::File, io::BufReader};

use crate::prelude::*;

pub type Archive = ::zip::ZipArchive<BufReader<File>>;

/// `7za.exe` of the installation.
pub fn seven_zip() -> PathBuf {
    todo!()
}

pub fn open(_file: &Path) -> Result<Archive> {
    todo!()
}

/// Entry names as text with forward slashes, in archive order. Names without the UTF-8 flag are
/// GBK, which old Chinese archives use, unless they do not decode as such.
pub fn entry_names(_archive: &mut Archive) -> Result<Vec<String>> {
    todo!()
}

/// The contents of one entry, found by the name [`entry_names`] gives it.
pub fn read(_archive: &mut Archive, _name: &str) -> Result<Vec<u8>> {
    todo!()
}

/// Unpacks everything `keep` accepts below `target` and returns how many files that were.
/// `keep` gets the name [`entry_names`] gives. Entries never leave `target`.
pub fn extract(_archive: &mut Archive, _target: &Path, _keep: impl FnMut(&str) -> bool) -> Result<usize> {
    todo!()
}
