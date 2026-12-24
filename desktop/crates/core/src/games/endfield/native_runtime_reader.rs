//! Reads `efmr.log` as it grows, and only what is new.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::windows::{fs::MetadataExt, io::AsRawHandle},
    sync::{Mutex, PoisonError},
};

use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
};

use super::native_runtime::{Cursor, LocalRuntime, RuntimeSnapshot, scan, snapshot};
use crate::{install::mi_forks::Manifest, prelude::*, support::hash};

const LOG: &str = "efmr.log";
const CHUNK: u64 = 64 * 1024;
/// How much a reader that has not been asked for everything takes at a time.
const BUDGET: u64 = 8 * 1024 * 1024;
/// The bytes a checkpoint remembers, at the start of the log and before the cursor.
const HEAD: u64 = 96;
const TAIL: u64 = 256;

/// Tells files apart that had the same name.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    volume: u32,
    index: u64,
    created: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    written: u64,
}

fn stamp(file: &File) -> io::Result<Stamp> {
    let data = file.metadata()?;
    Ok(Stamp { size: data.file_size(), written: data.last_write_time() })
}

fn identity(file: &File) -> io::Result<Identity> {
    let mut data = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file is open and `data` outlives the call.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut data) }?;
    let join = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
    Ok(Identity {
        volume: data.dwVolumeSerialNumber,
        index: join(data.nFileIndexHigh, data.nFileIndexLow),
        created: join(data.ftCreationTime.dwHighDateTime, data.ftCreationTime.dwLowDateTime),
    })
}

fn block(file: &mut File, position: u64, length: u64) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; length as usize];
    file.seek(SeekFrom::Start(position))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// The runtime truncates the same file when it starts, so a file that has grown was not necessarily
/// added to. The digest of a few bytes tells, and keeps no text.
fn checkpoint(file: &mut File, offset: u64) -> io::Result<String> {
    let mut bytes = block(file, 0, HEAD.min(offset))?;
    if offset > HEAD {
        let length = TAIL.min(offset - HEAD);
        bytes.extend(block(file, offset - length, length)?);
    }
    Ok(hash::sha256(bytes))
}

struct Reading {
    identity: Identity,
    stamp: Stamp,
    /// There is more than the budget allowed.
    partial: bool,
    cursor: Cursor,
    checkpoint: String,
}

/// Remembers how far the log was read. One reader serves one runtime folder.
#[derive(Default)]
pub struct RuntimeReader {
    last: Mutex<Option<Reading>>,
}

impl RuntimeReader {
    pub const fn new() -> Self {
        Self { last: Mutex::new(None) }
    }

    /// The runtime of `local` beside what its last start logged. `complete` reads the log to its end,
    /// however long it is; otherwise a long one takes several calls and is `partial` until then.
    pub fn inspect(&self, root: &Path, local: &LocalRuntime, manifest: Option<&Manifest>, complete: bool) -> RuntimeSnapshot {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let previous = last.take();
        *last = read(&root.join(LOG), previous, complete).unwrap_or_else(|error| {
            debug!("{LOG}: {error}");
            None
        });
        let reading = last.as_ref();
        snapshot(local, manifest, reading.map(|reading| &reading.cursor), reading.is_some_and(|reading| reading.partial))
    }
}

fn read(path: &Path, previous: Option<Reading>, complete: bool) -> io::Result<Option<Reading>> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Ok(None);
    }
    let mut file = File::open(path)?;
    let (identity, stamp_before) = (identity(&file)?, stamp(&file)?);
    let size = stamp_before.size;
    if size == 0 {
        return Ok(None);
    }
    let previous = previous.filter(|previous| previous.identity == identity);
    if previous.as_ref().is_some_and(|previous| previous.stamp == stamp_before && !previous.partial) {
        return Ok(previous);
    }
    let mut cursor = Cursor::default();
    if let Some(previous) = previous
        && (previous.stamp == stamp_before || size > previous.stamp.size)
        && previous.checkpoint == checkpoint(&mut file, previous.cursor.offset)?
    {
        cursor = previous.cursor;
    }
    let mut remaining = if complete { size } else { BUDGET - 2 * (HEAD + TAIL) };
    let mut partial = true;
    // What is added meanwhile waits for the next call.
    while remaining > 0 {
        let start = cursor.offset;
        let length = CHUNK.min(remaining).min(size.saturating_sub(start));
        if length > 0 {
            cursor = scan(&block(&mut file, start, length)?, Some(&cursor));
        }
        if start + length >= size {
            partial = false;
            break;
        }
        if cursor.offset == start {
            break;
        }
        // A line that was cut is read again and costs nothing extra when all of the log was asked for.
        remaining = if complete { size - cursor.offset } else { remaining - length };
    }
    let checkpoint = checkpoint(&mut file, cursor.offset)?;
    let after = stamp(&file)?;
    let replaced = after.size < size || after.size == size && after != stamp_before;
    Ok((!replaced).then_some(Reading { identity, stamp: stamp_before, partial, cursor, checkpoint }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const HEADER: &str = "EFMR ready 0.1.0.101 aaaaaaaaaaaa\r\n";
    const REQUEST: &str = "UID controls requested=7 hidden=7\r\n";
    const START: &str = "scripts=35 nativeEntries=17 fallbackPacks=2\r\n";
    const SAMPLE: &str = "UID controls active confirmed=1 seen=7 hiddenReadback=7 restored=0\r\n";

    #[test]
    fn a_growing_log_is_read_on_and_a_replaced_one_from_its_start() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join(LOG);
        let reader = RuntimeReader::new();
        let inspect = || reader.inspect(folder.path(), &LocalRuntime::default(), None, false);
        assert_eq!(inspect(), RuntimeSnapshot::default());
        let long = format!("{HEADER}{REQUEST}{START}{}\n", "x".repeat(70_000));
        fs::write(&log, format!("{long}{}", &SAMPLE[..SAMPLE.len() - 4])).unwrap();
        assert_eq!(inspect().uid.unwrap().confirmed, None);
        fs::write(&log, format!("{long}{SAMPLE}")).unwrap();
        assert_eq!(inspect().uid.unwrap().seen, Some(7));
        assert_eq!(inspect().uid.unwrap().seen, Some(7));
        fs::write(&log, format!("{}{START}{}\n", HEADER.replace("101", "108"), "y".repeat(75_000))).unwrap();
        let fresh = inspect();
        assert_eq!((fresh.loaded.unwrap().version.as_str(), fresh.uid), ("0.1.0.108", None));
    }

    #[test]
    fn a_long_log_shows_no_results_before_its_end() {
        let folder = tempfile::tempdir().unwrap();
        let reload = "F10 reloaded 29 scripts nativeEntries=12 fallbackPacks=0\n";
        let text = format!("{HEADER}{REQUEST}{START}{SAMPLE}{}\n{reload}", "x".repeat(BUDGET as usize));
        fs::write(folder.path().join(LOG), text).unwrap();
        let reader = RuntimeReader::new();
        let first = reader.inspect(folder.path(), &LocalRuntime::default(), None, false);
        assert!(first.partial && first.scripts.is_none() && first.uid.is_none());
        let second = reader.inspect(folder.path(), &LocalRuntime::default(), None, false);
        assert_eq!((second.partial, second.scripts.unwrap().fallback_packs, second.uid), (false, 0, None));
        let whole = RuntimeReader::new().inspect(folder.path(), &LocalRuntime::default(), None, true);
        assert_eq!(whole, second);
    }
}
