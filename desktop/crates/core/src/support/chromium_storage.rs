//! Reads the Electron manager's `localStorage` once, to carry its preferences over.

use std::{collections::BTreeMap, fs};

use anyhow::{Result, anyhow};
use rusty_leveldb::{DB, LdbIterator, Options};

use super::paths;

/// Every key of the manager's pages. Empty when Electron never ran with this profile.
pub(super) fn read_local_storage() -> Result<BTreeMap<String, String>> {
    let source = paths::profile_dir().join("Local Storage").join("leveldb");
    let mut values = BTreeMap::new();
    if !source.is_dir() {
        return Ok(values);
    }
    // Work on a copy: the old manager may hold the lock, and opening a database writes to it.
    let copy = std::env::temp_dir().join(format!("qaqr-storage-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&copy)?;
    let result = (|| {
        for entry in fs::read_dir(&source)? {
            let entry = entry?;
            if entry.file_name() != "LOCK" && entry.file_type()?.is_file() {
                fs::copy(entry.path(), copy.join(entry.file_name()))?;
            }
        }
        let options = Options { create_if_missing: false, ..Default::default() };
        let mut database = DB::open(&copy, options).map_err(|error| anyhow!("{error}"))?;
        let mut iterator = database.new_iter().map_err(|error| anyhow!("{error}"))?;
        while let Some((key, value)) = iterator.next() {
            // `_<origin>\0<encoded key>`; the packaged pages have a file origin.
            let Some(rest) = key.strip_prefix(b"_file://") else { continue };
            let Some(end) = rest.iter().position(|byte| *byte == 0) else { continue };
            if let (Some(key), Some(value)) = (decode(&rest[end + 1..]), decode(&value)) {
                values.insert(key, value);
            }
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&copy);
    result.map(|()| values)
}

/// Chromium marks a string as UTF-16 with 0 and as Latin-1 with 1.
fn decode(bytes: &[u8]) -> Option<String> {
    let (kind, text) = bytes.split_first()?;
    match kind {
        0 => {
            let units: Vec<u16> = text.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
            String::from_utf16(&units).ok()
        }
        1 => Some(text.iter().map(|byte| *byte as char).collect()),
        _ => None,
    }
}
