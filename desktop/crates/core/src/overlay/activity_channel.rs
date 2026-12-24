//! The shared memory in which the loader reports the values of Mod flags every frame.

use std::{
    collections::HashMap,
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr,
    sync::{Mutex, PoisonError},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::Memory::{FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile},
    },
    core::HSTRING,
};

/// How the mapping is named, and what a loader that writes it contains.
const NAME: &str = "Local\\QAQR.Activity.v1.";
pub const MAX_SENSORS: usize = 4096;
pub const MAX_TOKEN: u32 = 0xff_ffff;
const LARGEST_LOADER: u64 = 32 * 1024 * 1024;

const MAGIC: u32 = 0x3152_4151;
const VERSION: u32 = 1;
/// Magic, version, sequence, token, tick, count; then one float for each flag. The sequence is
/// odd while the loader writes.
const HEADER: usize = 6;

/// What changes when a file is written or replaced, as the folder listing has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fingerprint {
    size: u64,
    written: u64,
    created: u64,
}

impl From<&fs::Metadata> for Fingerprint {
    fn from(metadata: &fs::Metadata) -> Self {
        Self { size: metadata.file_size(), written: metadata.last_write_time(), created: metadata.creation_time() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub token: u32,
    /// The game's clock in seconds.
    pub tick: f32,
    pub flags: Vec<f32>,
}

/// True when the `d3d11.dll` in a loader's folder reports flags.
pub fn supports_activity_channel(root: &Path) -> bool {
    static KNOWN: Mutex<Option<HashMap<PathBuf, (Fingerprint, bool)>>> = Mutex::new(None);
    let file = root.join("d3d11.dll");
    let Ok(metadata) = fs::metadata(&file) else { return false };
    let fingerprint = Fingerprint::from(&metadata);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_default();
    if let Some((_, supported)) = known.get(&file).filter(|entry| entry.0 == fingerprint) {
        return *supported;
    }
    if metadata.len() > LARGEST_LOADER {
        return false;
    }
    let Ok(bytes) = fs::read(&file) else { return false };
    let marker: Vec<u8> = format!("{NAME}%u").encode_utf16().flat_map(u16::to_le_bytes).collect();
    let supported = bytes.windows(marker.len()).any(|part| part == marker);
    known.insert(file, (fingerprint, supported));
    supported
}

/// A reader of one mapping, opened on the first read.
#[derive(Default)]
pub struct ActivityChannel {
    open: Option<Mapping>,
}

impl ActivityChannel {
    /// The flags now, or nothing while no game reports for this token.
    pub fn read(&mut self, token: u32, count: usize) -> Option<Sample> {
        if !(1..=MAX_TOKEN).contains(&token) || !(1..=MAX_SENSORS).contains(&count) {
            return None;
        }
        if self.open.as_ref().is_none_or(|open| open.token != token || open.count != count) {
            self.open = Mapping::open(token, count);
        }
        self.open.as_ref()?.read()
    }

    /// Lets the memory go. A mapping outlives the game while a reader keeps it.
    pub fn close(&mut self) {
        self.open = None;
    }
}

struct Mapping {
    token: u32,
    count: usize,
    handle: HANDLE,
    view: *const u32,
}

// SAFETY: the view is only read, and may be from any thread.
unsafe impl Send for Mapping {}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: both are owned by this value.
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.view.cast_mut().cast() });
            let _ = CloseHandle(self.handle);
        }
    }
}

impl Mapping {
    fn open(token: u32, count: usize) -> Option<Self> {
        // SAFETY: a mapping smaller than asked for fails to map.
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ.0, false, &HSTRING::from(format!("{NAME}{token}"))).ok()?;
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, (HEADER + count) * size_of::<u32>());
            if view.Value.is_null() {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(Self { token, count, handle, view: view.Value.cast() })
        }
    }

    fn word(&self, index: usize) -> u32 {
        // SAFETY: within the `HEADER + count` words that were mapped.
        unsafe { ptr::read_volatile(self.view.add(index)) }
    }

    fn read(&self) -> Option<Sample> {
        for _ in 0..3 {
            let before = self.word(2);
            if before % 2 == 1 {
                continue;
            }
            std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
            let words: Vec<u32> = (0..HEADER + self.count).map(|index| self.word(index)).collect();
            std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
            if words[2] != before || self.word(2) != before {
                continue;
            }
            let tick = f32::from_bits(words[4]);
            let valid = words[0] == MAGIC
                && words[1] == VERSION
                && words[3] == self.token
                && words[5] as usize == self.count
                && tick.is_finite()
                && tick >= 0.;
            return valid.then(|| Sample {
                token: self.token,
                tick,
                flags: words[HEADER..].iter().copied().map(f32::from_bits).collect(),
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, PAGE_READWRITE},
    };

    struct Game {
        view: *mut u32,
        token: u32,
        count: u32,
        sequence: u32,
    }

    impl Game {
        fn new(token: u32, count: u32) -> Self {
            // SAFETY: test memory, kept until the process ends.
            unsafe {
                let size = (6 + count) * 4;
                let name = HSTRING::from(format!("{NAME}{token}"));
                let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, size, &name).unwrap();
                let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, size as usize).Value.cast();
                Self { view, token, count, sequence: 0 }
            }
        }
        fn write(&mut self, tick: f32, flags: &[f32], writing: bool, token: u32) {
            self.sequence += 2;
            let head = [MAGIC, VERSION, self.sequence + writing as u32, token, tick.to_bits(), self.count];
            for (index, word) in head.into_iter().chain(flags.iter().map(|flag| flag.to_bits())).enumerate() {
                // SAFETY: as many words as were mapped.
                unsafe { self.view.add(index).write_volatile(word) };
            }
        }
    }

    #[test]
    fn a_sample_is_whole_and_for_the_asked_token() {
        let token = 1 + std::process::id() % (MAX_TOKEN - 1);
        let mut channel = ActivityChannel::default();
        assert_eq!(channel.read(token, 2), None);
        let mut game = Game::new(token, 2);
        game.write(1., &[1., 0.], false, token);
        assert_eq!(channel.read(token, 2), Some(Sample { token, tick: 1., flags: vec![1., 0.] }));
        game.write(2., &[0., 1.], true, token);
        assert_eq!(channel.read(token, 2), None);
        game.write(2., &[0., 1.], false, token + 1);
        assert_eq!(channel.read(token, 2), None);
        game.write(3., &[0., 1.], false, token);
        assert_eq!(channel.read(token, 2), Some(Sample { token, tick: 3., flags: vec![0., 1.] }));
        assert_eq!(channel.read(token, MAX_SENSORS + 1), None);
        assert_eq!(game.token, token);
    }

    #[test]
    fn a_replaced_loader_is_looked_at_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("d3d11.dll");
        assert!(!supports_activity_channel(folder.path()));
        let marker: Vec<u8> = format!("..{NAME}%u").encode_utf16().flat_map(u16::to_le_bytes).collect();
        fs::write(&file, [&b"MZ"[..], &marker].concat()).unwrap();
        assert!(supports_activity_channel(folder.path()));
        fs::write(&file, "stock runtime").unwrap();
        assert!(!supports_activity_channel(folder.path()));
    }
}
