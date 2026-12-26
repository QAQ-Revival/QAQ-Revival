//! The files of an installation and of a release: which belong to it, and whether they are intact.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs, io,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
};

use regex::Regex;
use sha2::{Digest, Sha256};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, GetDiskFreeSpaceExW,
            GetFileInformationByHandle,
        },
    },
    core::PCWSTR,
};

use super::{
    LocalSummary, UpdateSummary,
    receipt::{self, RECEIPT, ReceiptData},
};
use crate::{prelude::*, support::hash, task::CancelToken};

pub const RELEASE: &str = "release-manifest.json";
/// A copy of the manifest of the release an update installed.
pub const INSTALLED: &str = "installed-payload-manifest.json";
pub use crate::runtime::{LEGACY_PROGRAM as LEGACY_EXE, PROGRAM as EXE};
/// Names the product and its version, `{ "productName", "version", "main" }`. The Electron
/// manager's updater reads it on both sides of an update, so releases keep carrying it.
pub const PACKAGE: &str = "resources/app/package.json";
pub const UNRAR: &str = "resources/UnRAR.exe";
pub const MAX_BYTES: u64 = 4 << 30;
pub const MAX_MANIFEST: u64 = 16 << 20;
/// Files a release cannot do without.
const REQUIRED: [&str; 2] = [PACKAGE, UNRAR];
/// Kept free beside what an update needs.
const SPARE: u64 = 16 << 20;

const ROOT_FILES: [&str; 24] = [
    EXE,
    LEGACY_EXE,
    "Start.cmd",
    "Start.ps1",
    "LICENSE",
    "LICENSE.electron.txt",
    "LICENSES.chromium.html",
    "README.txt",
    "version",
    "chrome_100_percent.pak",
    "chrome_200_percent.pak",
    "resources.pak",
    "d3dcompiler_47.dll",
    "dxcompiler.dll",
    "dxil.dll",
    "ffmpeg.dll",
    "icudtl.dat",
    "libEGL.dll",
    "libGLESv2.dll",
    "snapshot_blob.bin",
    "v8_context_snapshot.bin",
    "vk_swiftshader_icd.json",
    "vk_swiftshader.dll",
    "vulkan-1.dll",
];

/// Why a step stopped: a code for the user and the file it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub file: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.code)?;
        if self.file.is_empty() { Ok(()) } else { write!(formatter, " {}", self.file) }
    }
}

impl std::error::Error for Failure {}

pub fn failure(code: &'static str, file: &str) -> Error {
    Failure { code, file: file.to_owned() }.into()
}

pub fn fail<T>(code: &'static str, file: &str) -> Result<T> {
    Err(failure(code, file))
}

pub fn failure_of(error: &Error) -> Option<&Failure> {
    error.chain().find_map(|cause| cause.downcast_ref())
}

pub fn is_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The three numbers of `1.2.3`, each one Windows accepts in a version resource.
pub fn version_parts(version: &str) -> Option<[u16; 3]> {
    let mut parts = version.split('.').map(|part| {
        let canonical = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) && (part == "0" || !part.starts_with('0'));
        canonical.then(|| part.parse().ok()).flatten()
    });
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

pub fn is_later(candidate: &str, than: &str) -> bool {
    matches!((version_parts(candidate), version_parts(than)), (Some(candidate), Some(than)) if candidate > than)
}

/// Refuses a name that is outside of what an update may touch, or that Windows reads as another.
pub fn check_name(name: &str) -> Result<()> {
    static AMBIGUOUS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)[\\:*?"<>|\x00-\x1f]|[. ]$|~[0-9]|^(?:com[0-9¹²³]|lpt[0-9¹²³]|con|prn|aux|nul|conin\$|conout\$)(?:\.|$)"#).unwrap());
    static PERSONAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:appdata|user-data|QAQ[MR]_DownloadCache|downloads?|saves?|cache|config\.json|\.git|\.env)$").unwrap()
    });
    static ALLOWED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?:locales|local-components|resources|locales/[A-Za-z0-9_-]+\.pak|local-components/.+|",
            r"resources/(?:app(?:/(?:out|resources|node_modules)(?:/.+)?|/package(?:-lock)?\.json)?|",
            r"(?:games|fix|dx12|autoinstall)(?:/.+)?|(?:elevate|UnRAR|QaqrKeyHelper|texconv)\.exe|",
            r"press_(?:f10|hotkey)\.(?:py|ps1)|README\.md|LICENSE-DirectXTex\.txt))$"
        ))
        .unwrap()
    });
    let mut data = false;
    for part in name.split('/') {
        if part.is_empty() || AMBIGUOUS.is_match(part) || PERSONAL.is_match(part) {
            return fail("unsafePath", name);
        }
        data |= part.eq_ignore_ascii_case("data");
    }
    let known = ROOT_FILES.contains(&name) || name == RELEASE || ALLOWED.is_match(name);
    if !known || data && !name.starts_with("resources/app/node_modules/") { fail("unsafePath", name) } else { Ok(()) }
}

/// A plain file.
#[derive(Clone, Copy, Debug)]
pub struct Stat {
    pub size: u64,
    pub read_only: bool,
}

/// What lies at a path itself, without following a link. Nothing when there is nothing.
fn information(path: &Path) -> io::Result<Option<BY_HANDLE_FILE_INFORMATION>> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path);
    let file = match file {
        Ok(file) => file,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open for the length of the call.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut information) }.map_err(io::Error::from)?;
    Ok(Some(information))
}

enum Found {
    Nothing,
    Folder,
    File(Stat),
}

/// Looks at `name` below `root`. Links, junctions and hard links on the way are refused, also
/// where the files go to.
fn inspect(root: &Path, name: &str) -> Result<Found> {
    let mut path = root.to_path_buf();
    let mut parts = name.split('/').filter(|part| !part.is_empty()).peekable();
    loop {
        let Some(found) = information(&path)? else { return Ok(Found::Nothing) };
        let is = |attribute: windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES| found.dwFileAttributes & attribute.0 != 0;
        if is(FILE_ATTRIBUTE_REPARSE_POINT) && fs::symlink_metadata(&path)?.is_symlink() {
            return fail("unsafePath", name);
        }
        let folder = is(FILE_ATTRIBUTE_DIRECTORY);
        match parts.next() {
            Some(part) if folder => path.push(part),
            Some(_) => return fail("unsafePath", name),
            None if folder => return Ok(Found::Folder),
            None if found.nNumberOfLinks != 1 => return fail("unsafePath", name),
            None => {
                let size = u64::from(found.nFileSizeHigh) << 32 | u64::from(found.nFileSizeLow);
                return Ok(Found::File(Stat { size, read_only: is(FILE_ATTRIBUTE_READONLY) }));
            }
        }
    }
}

/// A file below `root`. A folder of that name is refused.
pub fn file(root: &Path, name: &str) -> Result<Option<Stat>> {
    match inspect(root, name)? {
        Found::Nothing => Ok(None),
        Found::File(stat) => Ok(Some(stat)),
        Found::Folder => fail("unsafePath", name),
    }
}

/// Whether a folder is there. A file of that name is refused.
pub fn folder(root: &Path, name: &str) -> Result<bool> {
    match inspect(root, name)? {
        Found::Nothing => Ok(false),
        Found::Folder => Ok(true),
        Found::File(_) => fail("unsafePath", name),
    }
}

/// The digest of a file, nothing when it is not there.
pub fn digest(root: &Path, name: &str, cancel: &CancelToken) -> Result<Option<String>> {
    use io::Read;
    if file(root, name)?.is_none() {
        return Ok(None);
    }
    let mut source = fs::File::open(root.join(name))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        cancel.check()?;
        let length = source.read(&mut buffer)?;
        if length == 0 {
            return Ok(Some(hash::hex(hash.finalize())));
        }
        hash.update(&buffer[..length]);
    }
}

/// Digests of many files at once, by name. Files that are not there are left out.
pub fn digests<'a>(root: &Path, names: impl IntoIterator<Item = &'a str>, cancel: &CancelToken) -> Result<HashMap<&'a str, String>> {
    let names: Vec<&str> = names.into_iter().collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |count| count.get().min(8));
    let work: Vec<_> = (0..threads)
        .map(|_| {
            || -> Result<Vec<(&'a str, String)>> {
                let mut found = Vec::new();
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some(digest) = digest(root, name, cancel)? {
                        found.push((*name, digest));
                    }
                }
                Ok(found)
            }
        })
        .collect();
    let mut all = HashMap::with_capacity(names.len());
    for found in task::parallel(work, threads) {
        all.extend(found?);
    }
    Ok(all)
}

/// A JSON file with the digest of the very bytes that were parsed.
#[derive(Clone, Debug)]
pub struct Document {
    pub data: Value,
    pub sha256: String,
    pub size: u64,
}

pub fn document(root: &Path, name: &str) -> Result<Document> {
    let stat = file(root, name)?.filter(|stat| stat.size <= MAX_MANIFEST).ok_or_else(|| failure("badManifest", name))?;
    let bytes = fs::read(root.join(name))?;
    let data = serde_json::from_slice(&bytes).map_err(|_| failure("badManifest", name))?;
    Ok(Document { data, sha256: hash::sha256(&bytes), size: stat.size })
}

pub fn read_json<T: serde::de::DeserializeOwned>(root: &Path, name: &str) -> Result<T> {
    serde_json::from_value(document(root, name)?.data).map_err(|_| failure("badManifest", name))
}

/// Fails unless the drive of `root` has room for `bytes`.
pub fn check_space(root: &Path, bytes: u64) -> Result<()> {
    let path: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: the path is terminated and lives through the call.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut free), None, None) }.map_err(io::Error::from)?;
    if free < bytes + SPARE { fail("space", "") } else { Ok(()) }
}

/// Fails unless `root` holds the manager in that version.
pub fn validate_app(root: &Path, version: &str) -> Result<()> {
    let app: Value = read_json(root, PACKAGE)?;
    let right = app["productName"] == "QAQ-Revival" && app["version"] == version && version_parts(version).is_some();
    if right && (file(root, EXE)?.is_some() || file(root, LEGACY_EXE)?.is_some()) { Ok(()) } else { fail("wrongVersion", "") }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub size: u64,
    pub sha256: String,
}

/// What a manifest lists.
#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub files: BTreeMap<String, FileEntry>,
    pub folders: HashSet<String>,
}

pub fn inventory(manifest: &str, version: &str, data: &Value) -> Result<Inventory> {
    let entries = match data["files"].as_object() {
        Some(entries) if data["product"] == "QAQ-Revival" && data["architecture"] == "x64" && data["version"] == version => entries,
        _ => return fail("badManifest", manifest),
    };
    let mut names = HashSet::new();
    let mut inventory = Inventory::default();
    let mut total = 0;
    for (name, entry) in entries {
        check_name(name)?;
        if !names.insert(name.to_lowercase()) || name == RELEASE {
            return fail("badManifest", name);
        }
        if entry["directory"] == true {
            inventory.folders.insert(name.clone());
            continue;
        }
        match (entry["size"].as_u64(), entry["sha256"].as_str()) {
            (Some(size), Some(sha256)) if size <= MAX_BYTES - total && is_digest(sha256) => {
                total += size;
                inventory.files.insert(name.clone(), FileEntry { size, sha256: sha256.to_owned() });
            }
            _ => return fail("badManifest", name),
        }
    }
    if !inventory.files.contains_key(EXE) && !inventory.files.contains_key(LEGACY_EXE) {
        return fail("badManifest", EXE);
    }
    match REQUIRED.iter().find(|name| !inventory.files.contains_key(**name)) {
        Some(name) => fail("badManifest", name),
        None => Ok(inventory),
    }
}

/// Checks an unpacked release: the manifest is the one that was downloaded, and there is exactly
/// what it lists.
pub fn verify_payload(root: &Path, version: &str, pin: &str, cancel: &CancelToken) -> Result<BTreeMap<String, FileEntry>> {
    validate_app(root, version)?;
    let manifest = document(root, RELEASE)?;
    if manifest.sha256 != pin {
        return fail("checksum", RELEASE);
    }
    let listed = inventory(RELEASE, version, &manifest.data)?;
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root.join(&folder))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = format!("{folder}{}", entry.file_name().to_string_lossy());
            if name == RELEASE {
                continue;
            }
            let expected = if kind.is_dir() { listed.folders.contains(&name) } else { listed.files.contains_key(&name) };
            if !expected || kind.is_symlink() {
                return fail("badManifest", &name);
            }
            if kind.is_dir() {
                folders.push(format!("{name}/"));
            }
        }
    }
    let found = digests(root, listed.files.keys().map(String::as_str), cancel)?;
    for (name, entry) in &listed.files {
        if file(root, name)?.is_none_or(|stat| stat.size != entry.size) || found.get(name.as_str()) != Some(&entry.sha256) {
            return fail("checksum", name);
        }
    }
    Ok(listed.files)
}

/// A local build over a release.
#[derive(Clone, Debug)]
pub struct LocalBuild {
    pub original: String,
    /// The files that are not the release's.
    pub overlay: BTreeSet<String>,
    receipt: Document,
}

/// What the installation is meant to hold.
#[derive(Clone, Debug)]
pub struct InstalledFiles {
    pub files: BTreeMap<String, FileEntry>,
    pub local: Option<LocalBuild>,
    release: Option<Document>,
    installed: Option<Document>,
}

fn local_build(root: &Path, from: &str, base: &Document) -> Result<(BTreeMap<String, FileEntry>, LocalBuild)> {
    let invalid = || failure("receiptInvalid", "");
    let record = document(root, RECEIPT)?;
    let sealed = &record.data["data"];
    let data = ReceiptData::deserialize(sealed).map_err(|_| invalid())?;
    let right = data.format == receipt::FORMAT
        && data.location == receipt::location(root)?
        && data.version == from
        && base.data["version"] == data.original.as_str()
        && is_later(from, &data.original)
        && data.base == base.sha256;
    if !right || !receipt::is_sealed(sealed, record.data["seal"].as_str().unwrap_or_default()) {
        return Err(invalid());
    }
    let mut files = inventory(RELEASE, &data.original, &base.data)?.files;
    let mut names: HashMap<String, String> = files.keys().map(|name| (name.to_lowercase(), name.clone())).collect();
    let mut overlay = BTreeSet::new();
    for item in data.files {
        check_name(&item.name)?;
        let other_case = names.insert(item.name.to_lowercase(), item.name.clone()).is_some_and(|name| name != item.name);
        if item.size > MAX_BYTES || !is_digest(&item.sha256) || other_case || !receipt::is_eligible(&item.name, &files) {
            return Err(invalid());
        }
        if !overlay.insert(item.name.clone()) {
            return Err(invalid());
        }
        files.insert(item.name, FileEntry { size: item.size, sha256: item.sha256 });
    }
    if !overlay.contains(PACKAGE) {
        return Err(invalid());
    }
    Ok((files, LocalBuild { original: data.original, overlay, receipt: record }))
}

/// Extracting Mira over an installation that previously self-updated leaves the old
/// installed manifest behind. Only recognize the transition to the two-entry layout.
/// The plan still verifies every destination and backs up both manifests for rollback.
fn manual_upgrade(root: &Path, from: &str, release: &Document, installed: &Document) -> Result<bool> {
    let Some(previous) = installed.data["version"].as_str() else { return Ok(false) };
    if !is_later(from, previous) || file(root, RECEIPT)?.is_some() {
        return Ok(false);
    }
    let old = inventory(INSTALLED, previous, &installed.data)?;
    if old.files.contains_key(EXE) || !old.files.contains_key(LEGACY_EXE) {
        return Ok(false);
    }
    let next = inventory(RELEASE, from, &release.data)?;
    for name in [EXE, LEGACY_EXE] {
        let Some(entry) = next.files.get(name) else { return Ok(false) };
        if digest(root, name, &CancelToken::new())?.as_ref() != Some(&entry.sha256) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Reads what the installation is meant to hold. The manifest of the release stays the baseline
/// also when a local build has replaced some of it.
pub fn installed_files(root: &Path, from: &str) -> Result<InstalledFiles> {
    validate_app(root, from)?;
    let read = |name: &str| file(root, name)?.map(|_| document(root, name)).transpose();
    let (release, installed) = (read(RELEASE)?, read(INSTALLED)?);
    let Some(base) = release.as_ref().or(installed.as_ref()) else { return fail("noManifest", "") };
    if let (Some(release), Some(installed)) = (&release, &installed)
        && release.sha256 != installed.sha256
        && !manual_upgrade(root, from, release, installed)?
    {
        return fail("collision", RELEASE);
    }
    let (files, local) = if file(root, RECEIPT)?.is_some() {
        let Some(release) = &release else { return fail("receiptInvalid", "") };
        let (files, local) = local_build(root, from, release)?;
        (files, Some(local))
    } else if base.data["version"] != from {
        return fail("localOverride", "");
    } else {
        (inventory(RELEASE, from, &base.data)?.files, None)
    };
    Ok(InstalledFiles { files, local, release, installed })
}

/// One file an update changes: its digest before and after, nothing where there is none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// What an update will do.
#[derive(Clone, Debug)]
pub struct Plan {
    pub changes: Vec<Change>,
    /// Files both versions have in common, which stay where they are.
    pub unchanged: Vec<String>,
    pub summary: UpdateSummary,
    /// Digest of the whole plan, when the user has to agree to it.
    pub review: Option<String>,
    pub backup_bytes: u64,
    pub current: BTreeMap<String, FileEntry>,
}

fn check_writable(name: &str, stat: Option<Stat>) -> Result<()> {
    if stat.is_some_and(|stat| stat.read_only) { fail("permissions", name) } else { Ok(()) }
}

/// Compares the installation with an unpacked release. The preview and the installation after the
/// manager exited use the same checks.
pub fn plan_update(root: &Path, source: &Path, from: &str, to: &str, pin: &str, cancel: &CancelToken) -> Result<Plan> {
    let InstalledFiles { files: old, local, release, installed } = installed_files(root, from)?;
    if !is_later(to, from) {
        return fail("wrongVersion", "");
    }
    let next = verify_payload(source, to, pin, cancel)?;
    let names: BTreeSet<&str> = old.keys().chain(next.keys()).map(String::as_str).collect();
    // An unknown file is refused before anything is read.
    let mut stats = HashMap::with_capacity(names.len());
    for name in &names {
        cancel.check()?;
        if let Some(stat) = file(root, name)? {
            if !old.contains_key(*name) {
                return fail(if local.is_some() { "unknownFile" } else { "collision" }, name);
            }
            stats.insert(*name, stat);
        }
    }
    let current = digests(root, stats.keys().copied(), cancel)?;
    let (mut changes, mut unchanged, mut summary) = (Vec::new(), Vec::new(), UpdateSummary::default());
    let records = [&release, &installed].into_iter().flatten().chain(local.as_ref().map(|local| &local.receipt));
    let mut bytes: u64 = records.map(|record| record.size).sum();
    let mut overlaid = LocalSummary::default();
    let mut components = BTreeSet::new();
    for name in names {
        let stat = stats.get(name).copied();
        let before = current.get(name);
        let after = next.get(name).map(|entry| &entry.sha256);
        if let Some(before) = before
            && old.get(name).is_none_or(|entry| entry.sha256 != *before)
        {
            if after.is_some() {
                return fail(if local.is_some() { "modifiedFile" } else { "collision" }, name);
            }
            summary.preserved += 1;
            continue;
        }
        if local.as_ref().is_some_and(|local| local.overlay.contains(name)) {
            if before.is_none() {
                return fail("modifiedFile", name);
            }
            match name.strip_prefix("local-components/") {
                Some(rest) => {
                    overlaid.component_files += 1;
                    components.insert(rest.split('/').next().unwrap_or_default().to_owned());
                }
                None => overlaid.app_files += 1,
            }
        }
        let change = Change { name: name.to_owned(), before: before.cloned(), after: after.cloned() };
        if before == after {
            if after.is_some() {
                unchanged.push(name.to_owned());
            }
            if local.is_some() && before.is_some() {
                // The backup of a local build is complete, with the files that stay.
                bytes += stat.map_or(0, |stat| stat.size);
                changes.push(change);
            }
            continue;
        }
        check_writable(name, stat)?;
        bytes += stat.map_or(0, |stat| stat.size);
        match (before, after) {
            (None, _) => summary.added += 1,
            (_, None) => summary.removed += 1,
            _ => summary.changed += 1,
        }
        changes.push(change);
    }
    for (name, record) in [(RELEASE, &release), (INSTALLED, &installed)] {
        check_writable(name, file(root, name)?)?;
        changes.push(Change { name: name.into(), before: record.as_ref().map(|record| record.sha256.clone()), after: Some(pin.into()) });
    }
    let mut review = None;
    if let Some(local) = local {
        check_writable(RECEIPT, file(root, RECEIPT)?)?;
        changes.push(Change { name: RECEIPT.into(), before: Some(local.receipt.sha256), after: None });
        summary.local = Some(LocalSummary {
            original: local.original,
            components: components.into_iter().collect(),
            backup_files: changes.iter().filter(|change| change.before.is_some()).count(),
            bytes,
            ..overlaid
        });
        let plan = json!({ "from": from, "to": to, "pin": pin, "changes": changes, "summary": summary });
        review = Some(hash::sha256(plan.to_string()));
    }
    let backup_bytes = bytes + MAX_MANIFEST * 2;
    check_space(root, backup_bytes)?;
    Ok(Plan { changes, unchanged, summary, review, backup_bytes, current: old })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_outside_the_program_or_read_differently_by_windows_are_refused() {
        for name in [
            "../a",
            "resources/app/out/../b",
            "C:/test",
            "data/save",
            "AppData/config.json",
            "QAQM_DownloadCache/mod",
            "local-components/aux.txt",
            "resources/app/out/file:stream",
            "resources/app/out/foo.",
            "resources/app/out/SAVES/test",
            "resources/app/out/file~1",
            "resources/app/out/config.json",
            "resources/app/resources/data/x",
            INSTALLED,
        ] {
            assert_eq!(failure_of(&check_name(name).unwrap_err()).unwrap().code, "unsafePath", "{name}");
        }
        for name in [EXE, PACKAGE, UNRAR, RELEASE, "local-components/efmr/efmr.dll", "resources/app/node_modules/a/data/b.js", "resources/games"] {
            check_name(name).unwrap();
        }
    }

    #[test]
    fn versions_are_three_plain_numbers() {
        assert!(is_later("1.10.0", "1.9.9"));
        assert!(!is_later("1.0.0", "1.0.0"));
        for version in ["1.0", "1.0.0.0", "01.0.0", "1.0.65536", "1.0.0-rc1", "v1.0.0"] {
            assert_eq!(version_parts(version), None, "{version}");
        }
    }
}
