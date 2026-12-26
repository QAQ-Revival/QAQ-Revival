//! Mods that travel as a playable MP4.
//!
//! Layout: the video, [`MAGIC`], then a ZIP combined byte for byte with [`XOR_KEY`]. The ZIP holds
//! one 7z with the password [`PASSWORD`], and that holds a ZIP with the Mod, or the Mod itself
//! when it is large. Older files have the outer ZIP appended to the video as it is.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    time::Duration,
};

use chrono::{Datelike, Timelike};
use rand::seq::IndexedRandom;

use super::{
    extract::{extension, flatten_single_subfolder, unpack},
    program::{Output, Program},
    temp, zip,
};
use crate::{prelude::*, system};

pub const PASSWORD: &str = "qsl";
pub const MAGIC: &[u8; 8] = b"QAQM0002";
pub const XOR_KEY: [u8; 16] = [165, 163, 127, 209, 142, 66, 185, 106, 240, 29, 83, 200, 116, 43, 230, 145];
/// From this size on an export skips the inner ZIP.
pub const DIRECT_7Z_THRESHOLD: u64 = 1024 * 1024 * 1024;
/// From this size on the cover is one of the long videos.
const LONG_VIDEO_THRESHOLD: u64 = 512 * 1024 * 1024;

const CHUNK: usize = 4 << 20;
const PROGRESS_STEP: u64 = 32 << 20;
const LISTING_TIME: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisguiseProgress {
    pub message: String,
    pub current_bytes: u64,
    /// 0 while the amount of work is not known.
    pub total_bytes: u64,
}

/// Combines bytes with the key; twice gives the original. `offset` is the position of the first.
fn combine(buffer: &mut [u8], offset: u64) {
    let mut key = XOR_KEY;
    key.rotate_left((offset % XOR_KEY.len() as u64) as usize);
    for block in buffer.chunks_mut(key.len()) {
        for (byte, key) in block.iter_mut().zip(key) {
            *byte ^= key;
        }
    }
}

/// The end of a file, decoded while it is read.
struct Payload {
    file: File,
    start: u64,
    length: u64,
    position: u64,
}

impl Payload {
    /// Nothing when the file carries no marker or nothing follows it.
    fn open(path: &Path) -> io::Result<Option<Self>> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let Some(marker) = find_marker(&mut file, size)? else { return Ok(None) };
        let start = marker + MAGIC.len() as u64;
        Ok((start < size).then_some(Self { file, start, length: size - start, position: 0 }))
    }

    fn bytes(&mut self, position: u64, length: usize) -> io::Result<Vec<u8>> {
        self.position = position;
        let mut bytes = vec![0; length];
        self.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

impl Read for Payload {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let wanted = buffer.len().min(self.length.saturating_sub(self.position) as usize);
        self.file.seek(SeekFrom::Start(self.start + self.position))?;
        let length = self.file.read(&mut buffer[..wanted])?;
        combine(&mut buffer[..length], self.position);
        self.position += length as u64;
        Ok(length)
    }
}

impl Seek for Payload {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::End(offset) => self.length.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        };
        self.position = position.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

/// The last marker of the file, read backwards: the video in front can be any size, and whatever
/// it holds must not be taken for the marker.
fn find_marker(file: &mut File, size: u64) -> io::Result<Option<u64>> {
    if size < MAGIC.len() as u64 {
        return Ok(None);
    }
    let mut head = [0; MAGIC.len()];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head)?;
    if head == *MAGIC {
        return Ok(Some(0));
    }
    // An ordinary ZIP is not a video with something behind it.
    if [b"PK\x03\x04", b"PK\x05\x06", b"PK\x07\x08"].iter().any(|signature| head.starts_with(*signature)) {
        return Ok(None);
    }
    let overlap = MAGIC.len() - 1;
    let mut buffer = vec![0; CHUNK + overlap];
    let mut end = size;
    let mut carried = 0;
    while end > 0 {
        let length = end.min(CHUNK as u64) as usize;
        // What the previous part began with goes behind this one, for a marker across the border.
        buffer.copy_within(..carried, length);
        end -= length as u64;
        file.seek(SeekFrom::Start(end))?;
        file.read_exact(&mut buffer[..length])?;
        if let Some(found) = memchr::memmem::rfind(&buffer[..length + carried], MAGIC) {
            return Ok(Some(end + found as u64));
        }
        carried = overlap.min(length + carried);
    }
    Ok(None)
}

fn is_seven_zip(name: &str) -> bool {
    name.to_lowercase().ends_with(".7z")
}

/// The paths in `7za l -slt`. The header above the line of dashes names the archive itself.
fn listed_paths(listing: &str) -> Vec<&str> {
    let items = listing.lines().skip_while(|line| !line.starts_with("----------"));
    items.filter_map(|line| line.strip_prefix("Path = ")).map(str::trim).filter(|path| !path.is_empty()).collect()
}

/// Whether the file ends like a ZIP. Files that do not are not searched for a directory.
fn ends_as_zip(file: &Path) -> io::Result<bool> {
    let mut file = File::open(file)?;
    let size = file.metadata()?.len();
    let length = size.min(22 + u64::from(u16::MAX));
    file.seek(SeekFrom::Start(size - length))?;
    let mut tail = Vec::with_capacity(length as usize);
    file.take(length).read_to_end(&mut tail)?;
    Ok(memchr::memmem::rfind(&tail, b"PK\x05\x06").is_some())
}

/// The names in an archive that is not combined with the key.
fn plain_names(file: &Path) -> Vec<String> {
    if ends_as_zip(file).unwrap_or(false)
        && let Ok(names) = zip::open(file).and_then(|mut archive| zip::entry_names(&mut archive))
    {
        return names;
    }
    let listing = Program::new(zip::seven_zip())
        .arguments(["l", "-slt", "-sccUTF-8"])
        .argument(file)
        .timeout(LISTING_TIME)
        .run();
    match listing {
        Ok(output) if output.success() => listed_paths(&output.stdout).into_iter().map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// Whether the file holds a Mod. Reads the whole file backwards when nothing at its start tells.
pub fn is_disguised(file: &Path) -> bool {
    let marked = File::open(file).and_then(|mut source| {
        let size = source.metadata()?.len();
        find_marker(&mut source, size)
    });
    match marked {
        Ok(Some(_)) => true,
        Ok(None) => plain_names(file).iter().any(|name| is_seven_zip(name)),
        Err(_) => false,
    }
}

/// A 7z stored as the first entry of the outer ZIP.
struct StoredEntry {
    name: String,
    start: u64,
    length: u64,
}

/// Reads the entry from its local header alone, which works with anything behind the ZIP too.
fn stored_entry(payload: &mut Payload) -> io::Result<Option<StoredEntry>> {
    let header = payload.bytes(0, 30)?;
    let half = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    let compressed = u32::from_le_bytes([header[18], header[19], header[20], header[21]]);
    let (flags, method, name_length, extra_length) = (half(6), half(8), half(26), half(28));
    // Bit 3: the sizes follow the data.
    if !header.starts_with(b"PK\x03\x04") || method != 0 || flags & 8 != 0 || !(1..=4096).contains(&name_length) || extra_length > 4096 {
        return Ok(None);
    }
    let name = String::from_utf8_lossy(&payload.bytes(30, name_length.into())?).replace('\\', "/");
    let extra = payload.bytes(30 + u64::from(name_length), extra_length.into())?;
    let length = if compressed == u32::MAX { zip64_size(&extra).unwrap_or_default() } else { compressed.into() };
    let start = 30 + u64::from(name_length) + u64::from(extra_length);
    let usable = is_seven_zip(&name) && length > 0 && start + length <= payload.length;
    Ok(usable.then_some(StoredEntry { name, start, length }))
}

/// The packed size in the ZIP64 field of a local header, where the unpacked size comes first.
fn zip64_size(mut extra: &[u8]) -> Option<u64> {
    while let [id_low, id_high, size_low, size_high, rest @ ..] = extra {
        let size = usize::from(u16::from_le_bytes([*size_low, *size_high]));
        let field = rest.get(..size)?;
        if [*id_low, *id_high] == [1, 0] {
            let value = field.get(8..16).or(field.get(..8))?;
            return Some(u64::from_le_bytes(value.try_into().ok()?));
        }
        extra = &rest[size..];
    }
    None
}

/// Copies with progress and a chance to stop.
struct Copy<'a> {
    cancel: &'a task::CancelToken,
    progress: &'a dyn Fn(DisguiseProgress),
    text: &'static str,
}

impl Copy<'_> {
    fn run(&self, source: &mut impl Read, target: &Path, total: u64) -> Result<()> {
        let mut output = File::create(target)?;
        let mut buffer = vec![0; CHUNK];
        let (mut copied, mut reported) = (0, 0);
        loop {
            self.cancel.check()?;
            let length = source.read(&mut buffer)?;
            if length == 0 {
                break;
            }
            output.write_all(&buffer[..length])?;
            copied += length as u64;
            if copied - reported >= PROGRESS_STEP || copied == total {
                reported = copied;
                let share = format!("{:.1}%", (copied as f64 / total.max(1) as f64 * 100.).min(100.));
                (self.progress)(DisguiseProgress {
                    message: t!(self.text, progress = share),
                    current_bytes: copied,
                    total_bytes: total,
                });
            }
        }
        ensure!(copied == total, t!("backend.archives.disguised.unexpectedEOFWhileExtractingOuterZIPEntry"));
        Ok(())
    }
}

fn file_name(entry: &str) -> &str {
    entry.rsplit('/').next().unwrap_or(entry)
}

/// Copies the first 7z of a ZIP into the folder.
fn copy_seven_zip<R: Read + Seek>(
    archive: &mut ::zip::ZipArchive<R>,
    folder: &Path,
    copy: &Copy<'_>,
) -> Result<PathBuf> {
    let names = zip::entry_names(archive)?;
    let Some(index) = names.iter().position(|name| is_seven_zip(name)) else {
        bail!(t!("backend.archives.disguised.innerArchiveMissing", path = names.join(", ")));
    };
    let target = folder.join(zip::relative_path(file_name(&names[index])).unwrap_or("payload.7z".into()));
    let mut entry = archive.by_index(index)?;
    let size = entry.size();
    copy.run(&mut entry, &target, size)?;
    Ok(target)
}

/// Brings the encrypted 7z into `folder`. Whatever the outer layer is, 7-Zip gets the last word.
fn unwrap_outer(file: &Path, folder: &Path, copy: &Copy<'_>) -> Result<PathBuf> {
    if let Some(mut payload) = Payload::open(file)? {
        if let Some(entry) = stored_entry(&mut payload)? {
            let name = zip::relative_path(file_name(&entry.name)).unwrap_or("payload.7z".into());
            let target = folder.join(name);
            payload.seek(SeekFrom::Start(entry.start))?;
            copy.run(&mut payload.take(entry.length), &target, entry.length)?;
            return Ok(target);
        }
        if let Ok(mut archive) = ::zip::ZipArchive::new(&mut payload) {
            return copy_seven_zip(&mut archive, folder, copy);
        }
        // Without an outer ZIP the payload is the 7z itself.
        info!("the disguised archive has no outer ZIP");
        let target = folder.join("payload.7z");
        payload.seek(SeekFrom::Start(0))?;
        let length = payload.length;
        Copy { text: "backend.archives.disguised.decodingVideo", ..*copy }.run(&mut payload, &target, length)?;
        return Ok(target);
    }
    if ends_as_zip(file)?
        && let Ok(mut archive) = zip::open(file)
    {
        return copy_seven_zip(&mut archive, folder, copy);
    }
    let output = unpack(file, folder).cancel(copy.cancel).run()?;
    if !output.success() {
        return Err(refused(&output, file));
    }
    let names: Vec<_> =
        fs::read_dir(folder)?.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    match names.iter().find(|name| is_seven_zip(name)) {
        Some(name) => Ok(folder.join(name)),
        None => bail!(t!("backend.archives.disguised.innerArchiveMissing", path = names.join(", "))),
    }
}

/// Logs what 7-Zip said about a file and returns what to tell the user.
fn refused(output: &Output, file: &Path) -> Error {
    info!("7-Zip ended with {} for {}: {}", output.code, file.display(), output.complaint().trim());
    output.failure()
}

/// The ZIP inside the encrypted 7z. Nothing when the Mod's files are in it directly.
fn inner_zip(archive: &Path, cancel: &task::CancelToken) -> Result<Option<String>> {
    let output = Program::new(zip::seven_zip())
        .arguments(["l", "-slt", "-sccUTF-8"])
        .argument(archive)
        .argument(format!("-p{PASSWORD}"))
        .cancel(cancel)
        .run()?;
    ensure!(output.success(), refused(&output, archive));
    Ok(listed_paths(&output.stdout).into_iter().find(|path| path.to_lowercase().ends_with(".zip")).map(str::to_owned))
}

fn without_extension(name: &str) -> String {
    Path::new(name).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// A folder that is gone when the work is done.
struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Workspace {
    fn near(anchor: &Path, purpose: &str) -> Result<Self> {
        temp::root_near(anchor, &format!(".qaqm-{purpose}-{}", uuid::Uuid::new_v4())).map(Self)
    }
}

/// The Mod's own name, without unpacking the Mod.
pub fn peek_mod_name(file: &Path) -> Option<String> {
    let peek = || -> Result<Option<String>> {
        if let Some(mut payload) = Payload::open(file)?
            && let Some(entry) = stored_entry(&mut payload)?
        {
            return Ok(Some(without_extension(file_name(&entry.name))));
        }
        let cancel = task::CancelToken::new();
        let workspace = Workspace::near(file, "peek")?;
        let copy = Copy { cancel: &cancel, progress: &|_| {}, text: "backend.archives.disguised.extractingEncryptedData" };
        let archive = unwrap_outer(file, &workspace.0, &copy)?;
        Ok(inner_zip(&archive, &cancel)?.map(|name| without_extension(&name)))
    };
    peek().unwrap_or_else(|error| {
        warn!("the name in {} could not be read: {error:#}", file.display());
        None
    })
}

/// Unpacks the Mod into `target` and returns its own name if the file has one.
pub fn extract(
    file: &Path,
    target: &Path,
    cancel: &task::CancelToken,
    progress: &dyn Fn(DisguiseProgress),
) -> Result<Option<String>> {
    let report = |text: String| progress(DisguiseProgress { message: text, ..Default::default() });
    info!("Unpacking the disguised Mod {}", file.display());
    report(t!("backend.archives.disguised.preparingDecodeCache"));
    fs::create_dir_all(target)?;
    let workspace = Workspace::near(target, "disguise")?;

    report(t!("backend.archives.disguised.readingOuterArchive"));
    let copy = Copy { cancel, progress, text: "backend.archives.disguised.extractingEncryptedData" };
    let archive = unwrap_outer(file, &workspace.0, &copy)?;

    report(t!("backend.archives.disguised.inspectingEncryptedArchive"));
    let zip_name = inner_zip(&archive, cancel)?;
    let inner = workspace.0.join("_inner");
    let destination = if zip_name.is_some() { inner.as_path() } else { target };

    report(t!("backend.archives.disguised.decryptingArchive"));
    let output = unpack(&archive, destination).argument(format!("-p{PASSWORD}")).cancel(cancel).run()?;
    ensure!(output.success(), refused(&output, file));
    // The 7z is no longer needed and can be as large as the Mod.
    let _ = fs::remove_file(&archive);

    if let Some(name) = &zip_name {
        let zip_file = inner.join(name);
        let shown = file_name(&name.replace('\\', "/")).to_owned();
        report(t!("backend.archives.disguised.extractingInnerArchive", innerZipName = shown));
        if !unpack(&zip_file, target).cancel(cancel).run()?.success() {
            zip::open(&zip_file).and_then(|mut archive| zip::extract(&mut archive, target, |_| true)).map_err(
                |error| {
                    let reason = format!("{error:#}");
                    Error::msg(t!("backend.archives.disguised.innerArchiveExtractionFailed", reason = reason))
                },
            )?;
        }
    }
    flatten_single_subfolder(target);
    report(t!("backend.archives.disguised.detectingIntegratedPackage"));
    system::files::assert_has_files(target, "Disguised mod")?;
    report(t!("backend.archives.disguised.decryptionComplete"));
    Ok(zip_name.map(|name| without_extension(&name)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderSize {
    pub bytes: u64,
    pub files: usize,
}

/// What a folder holds, without following links. Folders that cannot be read count as empty.
pub fn folder_size(folder: &Path) -> FolderSize {
    let mut size = FolderSize::default();
    let entries = walkdir::WalkDir::new(folder).into_iter().flatten();
    for entry in entries.filter(|entry| entry.file_type().is_file()) {
        if let Ok(data) = entry.metadata() {
            size.bytes += data.len();
            size.files += 1;
        }
    }
    size
}

fn videos_folder() -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    // SAFETY: the returned text is read before it is freed, and freed once.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0 as *const _));
        path
    }
}

/// Prefer Mira's cover folder and keep existing collections in the old folder usable.
pub fn pick_cover_video(mod_bytes: u64) -> Option<PathBuf> {
    cover_in(&videos_folder()?, mod_bytes)
}

fn cover_in(root: &Path, mod_bytes: u64) -> Option<PathBuf> {
    let videos = |folder: &Path| -> Vec<PathBuf> {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        entries.filter(|file| extension(file) == "mp4").collect()
    };
    [crate::APP_NAME, "QAQ-Revival"].iter().find_map(|name| {
        let folder = root.join(name);
        let pick = |dir: &Path| videos(dir).choose(&mut rand::rng()).cloned();
        if mod_bytes >= LONG_VIDEO_THRESHOLD {
            pick(&folder.join("长视频")).or_else(|| pick(&folder))
        } else {
            pick(&folder)
        }
    })
}

/// How 7-Zip is told to pack a Mod: the folder to run in and the pattern to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveSource {
    pub folder: PathBuf,
    pub include: String,
    /// A folder called `Mods` is packed with its name, so that it is recognised as a whole library.
    pub preserves_root: bool,
}

pub fn archive_source(mod_folder: &Path) -> ArchiveSource {
    let name = mod_folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match mod_folder.parent() {
        Some(parent) if name.eq_ignore_ascii_case("mods") => {
            ArchiveSource { folder: parent.into(), include: name, preserves_root: true }
        }
        _ => ArchiveSource { folder: mod_folder.into(), include: "*".into(), preserves_root: false },
    }
}

/// Runs 7-Zip to create an archive and fails with what it printed.
pub fn pack<S: AsRef<OsStr>>(arguments: impl IntoIterator<Item = S>, folder: Option<&Path>) -> Result<()> {
    let mut program = Program::new(zip::seven_zip()).arguments(arguments).timeout(Duration::from_secs(30 * 60));
    if let Some(folder) = folder {
        program = program.folder(folder);
    }
    let output = program.run()?;
    let complaint = output.complaint().trim();
    ensure!(output.success(), t!("backend.archives.disguised.archiveCreationFailed", stderr = complaint));
    Ok(())
}

/// Combines what is written with the key and counts it.
struct Encoder<'a, W> {
    output: &'a mut W,
    written: u64,
}

impl<W: Write> Encoder<'_, W> {
    /// Encodes the buffer in place.
    fn write(&mut self, buffer: &mut [u8]) -> io::Result<()> {
        combine(buffer, self.written);
        self.output.write_all(buffer)?;
        self.written += buffer.len() as u64;
        Ok(())
    }

    fn copy(&mut self, source: &Path) -> io::Result<()> {
        for_each_chunk(source, |chunk| self.write(chunk))
    }
}

fn for_each_chunk(source: &Path, mut action: impl FnMut(&mut [u8]) -> io::Result<()>) -> io::Result<()> {
    let mut file = File::open(source)?;
    let mut buffer = vec![0; CHUNK];
    loop {
        let length = file.read(&mut buffer)?;
        if length == 0 {
            return Ok(());
        }
        action(&mut buffer[..length])?;
    }
}

/// Writes the file combined with [`XOR_KEY`] and returns its length.
pub fn write_encoded(source: &Path, output: &mut impl Write) -> Result<u64> {
    let mut encoder = Encoder { output, written: 0 };
    encoder.copy(source)?;
    Ok(encoder.written)
}

/// Little-endian fields, one after another.
#[derive(Default)]
struct Record(Vec<u8>);

impl Record {
    fn new(signature: &[u8; 4]) -> Self {
        Self(signature.to_vec())
    }
    fn half(mut self, value: u16) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    fn word(mut self, value: u32) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    fn long(mut self, value: u64) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    fn bytes(mut self, value: &[u8]) -> Self {
        self.0.extend(value);
        self
    }
}

/// Like [`write_encoded`] for a ZIP that stores `source` under `entry_name`, without creating
/// that ZIP on disk first. Always ZIP64, and with the sizes in the local header, which is what
/// [`extract`] and the Electron manager read without looking at the directory.
pub fn write_encoded_zip(source: &Path, entry_name: &str, output: &mut impl Write) -> Result<u64> {
    const VERSION: u16 = 45;
    const UTF8: u16 = 1 << 11;
    let data = fs::metadata(source)?;
    let size = data.len();
    let mut hash = crc32fast::Hasher::new();
    for_each_chunk(source, |chunk| {
        hash.update(chunk);
        Ok(())
    })?;
    let modified: chrono::DateTime<chrono::Local> = data.modified()?.into();
    let year = modified.year().max(1980) as u32 - 1980;
    let date = (year << 9 | modified.month() << 5 | modified.day()) as u16;
    let time = (modified.hour() << 11 | modified.minute() << 5 | modified.second() / 2) as u16;
    let name = entry_name.as_bytes();
    // From "version needed" to the length of the extra field, as both headers have it.
    let entry = Record::default()
        .half(VERSION)
        .half(UTF8)
        .half(0)
        .half(time)
        .half(date)
        .word(hash.finalize())
        .word(u32::MAX)
        .word(u32::MAX)
        .half(name.len() as u16)
        .half(20)
        .0;
    let sizes = Record::default().half(1).half(16).long(size).long(size).0;

    let mut encoder = Encoder { output, written: 0 };
    encoder.write(&mut Record::new(b"PK\x03\x04").bytes(&entry).bytes(name).bytes(&sizes).0)?;
    encoder.copy(source)?;
    let directory = encoder.written;
    let header = Record::new(b"PK\x01\x02").half(VERSION).bytes(&entry).half(0).half(0).half(0).word(32).word(0);
    encoder.write(&mut header.bytes(name).bytes(&sizes).0)?;
    let end = encoder.written;
    let directory_size = end - directory;
    let mut tail = Record::new(b"PK\x06\x06")
        .long(44)
        .half(VERSION)
        .half(VERSION)
        .word(0)
        .word(0)
        .long(1)
        .long(1)
        .long(directory_size)
        .long(directory)
        .bytes(b"PK\x06\x07")
        .word(0)
        .long(end)
        .word(1)
        .bytes(b"PK\x05\x06")
        .half(0)
        .half(0)
        .half(1)
        .half(1)
        .word(directory_size as u32)
        .word(u32::try_from(directory).unwrap_or(u32::MAX))
        .half(0);
    encoder.write(&mut tail.0)?;
    Ok(encoder.written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_videos_prefer_mira_and_fall_back_to_the_old_folder() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let legacy = root.join("QAQ-Revival/old.mp4");
        let current = root.join("Mira/new.mp4");
        let long = root.join("Mira/长视频/long.mp4");
        fs::create_dir(root.join("QAQ-Revival")).unwrap();
        fs::create_dir_all(root.join("Mira/长视频")).unwrap();
        fs::write(&legacy, []).unwrap();
        assert_eq!(cover_in(root, 0), Some(legacy));
        fs::write(&current, []).unwrap();
        fs::write(&long, []).unwrap();
        assert_eq!(cover_in(root, 0), Some(current));
        assert_eq!(cover_in(root, LONG_VIDEO_THRESHOLD), Some(long));
    }

    #[test]
    fn the_last_marker_is_found_across_a_border_between_parts() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("video.mp4");
        let mut contents = vec![7u8; CHUNK * 2 + 100];
        let position = contents.len() - CHUNK - 3;
        contents[20..28].copy_from_slice(MAGIC);
        contents[position..position + 8].copy_from_slice(MAGIC);
        fs::write(&file, &contents).unwrap();
        let mut source = File::open(&file).unwrap();
        assert_eq!(find_marker(&mut source, contents.len() as u64).unwrap(), Some(position as u64));
        contents[position..position + 8].fill(7);
        fs::write(&file, &contents).unwrap();
        assert_eq!(find_marker(&mut File::open(&file).unwrap(), contents.len() as u64).unwrap(), Some(20));
        contents[..4].copy_from_slice(b"PK\x03\x04");
        fs::write(&file, &contents).unwrap();
        assert_eq!(find_marker(&mut File::open(&file).unwrap(), contents.len() as u64).unwrap(), None);
    }

    #[test]
    fn a_streamed_zip_is_read_from_its_header_and_as_a_zip() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("礼服.7z");
        fs::write(&archive, vec![42u8; 70_000]).unwrap();
        let video = folder.path().join("礼服.mp4");
        let mut output = b"some video".to_vec();
        output.extend(MAGIC);
        let length = write_encoded_zip(&archive, "礼服.7z", &mut output).unwrap();
        assert_eq!(output.len() as u64, length + 18);
        fs::write(&video, &output).unwrap();

        let mut payload = Payload::open(&video).unwrap().unwrap();
        let entry = stored_entry(&mut payload).unwrap().unwrap();
        assert_eq!((entry.name.as_str(), entry.length), ("礼服.7z", 70_000));
        assert_eq!(peek_mod_name(&video).as_deref(), Some("礼服"));
        assert!(is_disguised(&video));
        let mut decoded = ::zip::ZipArchive::new(payload).unwrap();
        assert_eq!(zip::read(&mut decoded, "礼服.7z").unwrap(), vec![42u8; 70_000]);
    }

    #[test]
    fn a_mod_survives_both_disguises() {
        if !zip::seven_zip().is_file() {
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let source = root.join("source/礼服 v2");
        fs::create_dir_all(source.join("Textures")).unwrap();
        fs::write(source.join("mod.ini"), "[TextureOverride]").unwrap();
        fs::write(source.join("Textures/a.dds"), "dds").unwrap();
        let run = |arguments: &[&str], folder: &Path| pack(arguments, Some(folder)).unwrap();
        let password = format!("-p{PASSWORD}");
        run(&["a", "-tzip", "../../礼服 v2.zip", "*", "-r", "-mx=0"], &source);
        run(&["a", "礼服 v2.7z", "礼服 v2.zip", &password, "-mhe=on", "-mx=0"], root);
        run(&["a", "-tzip", "outer.zip", "礼服 v2.7z", "-mx=0"], root);
        run(&["a", "../../direct.7z", "*", "-r", &password, "-mhe=on", "-mx=0"], &source);

        let mut marked = b"video".to_vec();
        marked.extend(MAGIC);
        write_encoded(&root.join("outer.zip"), &mut marked).unwrap();
        let mut older = b"video".to_vec();
        older.extend(fs::read(root.join("outer.zip")).unwrap());
        let mut large = MAGIC.to_vec();
        write_encoded(&root.join("direct.7z"), &mut large).unwrap();
        for (name, contents, own_name) in
            [("marked.mp4", marked, Some("礼服 v2")), ("older.mp4", older, Some("礼服 v2")), ("large", large, None)]
        {
            let video = root.join(name);
            fs::write(&video, contents).unwrap();
            assert!(is_disguised(&video), "{name}");
            assert_eq!(peek_mod_name(&video).as_deref(), own_name, "{name}");
            let target = root.join(format!("out-{name}"));
            let found = extract(&video, &target, &task::CancelToken::new(), &|_| {}).unwrap();
            assert_eq!(found.as_deref(), own_name, "{name}");
            assert_eq!(fs::read_to_string(target.join("Textures/a.dds")).unwrap(), "dds", "{name}");
        }
        fs::write(root.join("plain.mp4"), "just a video").unwrap();
        assert!(!is_disguised(&root.join("plain.mp4")));
    }

    #[test]
    fn a_listing_starts_below_the_dashes() {
        let listing = "Path = C:\\a.7z\r\nType = 7z\r\n\r\n----------\r\nPath = 礼服 v2.zip\r\nSize = 1\r\n\r\nPath = b\r\n";
        assert_eq!(listed_paths(listing), ["礼服 v2.zip", "b"]);
    }
}
