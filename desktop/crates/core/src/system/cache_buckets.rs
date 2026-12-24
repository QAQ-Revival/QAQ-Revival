//! What can be cleared from the disk, grouped by what it was for.
//!
//! Each finder returns only entries that are downloaded or generated again on demand and that
//! nothing refers to now; anything it cannot account for it leaves alone. Mod folders, settings,
//! the database, save states and the components in use are never looked at.

use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    sync::{LazyLock, Mutex, TryLockError},
    time::{Duration, SystemTime},
};

use regex::Regex;
use windows::Win32::{
    Foundation::FILETIME,
    System::Threading::{GetCurrentProcess, GetProcessTimes},
};

use crate::{
    games::{
        definitions::BUILTIN_GAMES,
        endfield::{eff_packages, vulkan_packages},
        wuwa::dx12::{components::Dx12Component, packages},
    },
    install::{
        component_packages::{Component, component_package},
        mi_forks::Bundle,
        xxmi,
    },
    json_store,
    market::{self, sites},
    prelude::*,
    system::windows::processes,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CacheKind {
    Downloads,
    Components,
    Temp,
    Covers,
    /// Web pages and preview pictures.
    Browser,
}

/// Why a bucket cannot be cleaned now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CacheBlocked {
    Downloading,
    Unreadable,
    GameRunning,
    GameUnknown,
    ComponentBusy,
}

impl CacheKind {
    pub const ALL: [Self; 5] = [Self::Downloads, Self::Components, Self::Temp, Self::Covers, Self::Browser];

    fn id(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Components => "components",
            Self::Temp => "temp",
            Self::Covers => "covers",
            Self::Browser => "browser",
        }
    }
    pub fn name(self) -> String {
        t!(format!("settings.maintenance.cacheNames.{}", self.id()))
    }
    pub fn details(self) -> String {
        t!(format!("settings.maintenance.cacheDetails.{}", self.id()))
    }
}

impl CacheBlocked {
    pub fn label(self) -> String {
        t!(match self {
            Self::Downloading => "settings.maintenance.cacheBlocked.downloading",
            Self::Unreadable => "settings.maintenance.cacheBlocked.unreadable",
            Self::GameRunning => "settings.maintenance.cacheBlocked.gameRunning",
            Self::GameUnknown => "settings.maintenance.cacheBlocked.gameUnknown",
            Self::ComponentBusy => "settings.maintenance.cacheBlocked.componentBusy",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheBucket {
    pub kind: CacheKind,
    /// What cleaning would free.
    pub bytes: u64,
    pub count: usize,
    pub blocked: Option<CacheBlocked>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheCleaned {
    pub freed: u64,
    /// Entries in use, which were left alone.
    pub failed: usize,
    pub buckets: Vec<CacheBucket>,
}

/// Something that can go.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    path: PathBuf,
    size: u64,
}

impl Found {
    fn new(path: PathBuf) -> Self {
        Self { size: size_of(&path), path }
    }
}

/// Links are never followed or removed: what they point at may be anything.
fn size_of(path: &Path) -> u64 {
    match fs::symlink_metadata(path) {
        Ok(data) if data.is_dir() => entries(path).iter().map(|entry| size_of(&entry.path)).sum(),
        Ok(data) if data.is_file() => data.len(),
        _ => 0,
    }
}

struct Entry {
    name: String,
    path: PathBuf,
    is_folder: bool,
    is_file: bool,
}

/// What is in a folder, without links.
fn entries(folder: &Path) -> Vec<Entry> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let kind = entry.file_type().ok().filter(|kind| !kind.is_symlink())?;
            Some(Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path: entry.path(),
                is_folder: kind.is_dir(),
                is_file: kind.is_file(),
            })
        })
        .collect()
}

/// When this process began. Anything a task of this run made is newer.
fn process_started() -> SystemTime {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: the handle stands for this process and needs no closing.
    if let Err(error) = unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) } {
        warn!("the start of the manager is not known: {error}");
        return SystemTime::UNIX_EPOCH;
    }
    let ticks = u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime);
    // 100 ns since 1601.
    SystemTime::UNIX_EPOCH + Duration::from_nanos(ticks.saturating_sub(116_444_736_000_000_000) * 100)
}

/// Made and written before this manager started, so no task of this run can still be using it.
fn is_from_earlier_run(path: &Path, started: SystemTime) -> bool {
    let Ok(data) = fs::symlink_metadata(path) else { return false };
    [data.created(), data.modified()].into_iter().all(|time| time.is_ok_and(|time| time < started))
}

macro_rules! is_like {
    ($text:expr, $pattern:literal) => {{
        static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
        PATTERN.is_match($text)
    }};
}

fn is_uuid(name: &str) -> bool {
    is_like!(name, r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
}

/// The download folder holds three kinds of download. A direct one is `<16 hex>-<name>` at the
/// top, kept to resume or retry; MEGA downloads are `MEGA\<task>`, browser downloads
/// `sites\<task>`. Whatever a saved task still names stays, and so does a direct download touched
/// during this run. Anything not named like a download is someone else's file in a folder the
/// user chose.
fn downloads(folder: &Path, referenced: &[PathBuf], started: SystemTime) -> Vec<Found> {
    let kept: Vec<String> = referenced.iter().map(paths::comparable).filter(|path| !path.is_empty()).collect();
    let is_in_use = |path: &Path| {
        let own = paths::comparable(path);
        kept.iter().any(|other| *other == own || other.starts_with(&format!("{own}\\")))
    };
    let mut found = Vec::new();
    for entry in entries(folder) {
        if entry.is_file && is_like!(&entry.name, r"^[0-9a-f]{16}-") {
            if is_from_earlier_run(&entry.path, started) && !is_in_use(&entry.path) {
                found.push(Found::new(entry.path));
            }
        } else if entry.is_folder && ["mega", "sites"].contains(&entry.name.to_lowercase().as_str()) {
            let tasks = entries(&entry.path).into_iter().filter(|task| task.is_folder && is_uuid(&task.name) && !is_in_use(&task.path));
            found.extend(tasks.map(|task| Found::new(task.path)));
        }
    }
    found
}

/// Leftovers of imports and installs that stopped before cleaning up after themselves.
fn temporary(extract_roots: &[PathBuf], system_temp: &Path, started: SystemTime) -> Vec<Found> {
    let mut seen = HashSet::new();
    let extracted = extract_roots.iter().flat_map(|root| entries(root)).filter(|entry| entry.is_folder && is_like!(&entry.name, r"(?i)^\.qaqm-"));
    let loose = entries(system_temp).into_iter().filter(|entry| {
        is_like!(&entry.name, r"(?i)^(?:qaqm-(?:xor-\d+\.zip|fixer-install-|nte-pak-detect-|nte-dx12-|managed-update-)|qaqr-storage-)")
    });
    extracted
        .chain(loose)
        .filter(|entry| is_from_earlier_run(&entry.path, started) && seen.insert(paths::comparable(&entry.path)))
        .map(|entry| Found::new(entry.path))
        .collect()
}

/// The folders archives are unpacked in, `archives::temp`.
fn extract_roots(download_folder: &Path, system_temp: &Path) -> Vec<PathBuf> {
    let mut anchors = vec![
        download_folder.to_path_buf(),
        paths::data_root().to_path_buf(),
        system_temp.to_path_buf(),
        env::current_exe().unwrap_or_default(),
    ];
    config::read(|config| {
        for game in config.games() {
            anchors.extend(["modFolderPath", "gamePath"].map(|field| PathBuf::from(game.text(field))));
        }
    });
    let drives: HashSet<String> = anchors
        .iter()
        .filter(|path| path.is_absolute())
        .filter_map(|path| path.ancestors().last())
        .map(|root| root.to_string_lossy().to_lowercase())
        .collect();
    let mut roots = vec![download_folder.join("QAQR_TempExtract"), system_temp.join("QAQR_TempExtract")];
    roots.extend(drives.iter().map(|drive| Path::new(drive).join("QAQR_TempExtractCache")));
    roots
}

/// The folder names of the components in `data\Components`.
pub(super) const COMPONENTS: [(Component, &str); 7] = [
    (Component::XxmiRuntime, "xxmi-runtime"),
    (Component::EfmiCore, "efmi-core"),
    (Component::Efmr, "efmr"),
    (Component::XxmiRuntimeVulkan, "xxmi-runtime-vulkan"),
    (Component::WwmiDx12, "wwmi-dx12-qaqr"),
    (Component::Eff, "eff"),
    (Component::EndfieldHdr, "endfield-hdr"),
];
/// The official packages, which keep only what they need by themselves.
const OFFICIAL_PACKAGES: &str = "Official";

/// What a component reads: the source commit of a downloaded release, or nothing when the copy
/// shipped with the manager wins.
pub(super) type InUse = Option<String>;

pub(super) fn component_in_use(bundle: &Bundle) -> InUse {
    let is_downloaded = bundle.files.values().next().is_some_and(|file| paths::is_inside(file, component_store()));
    is_downloaded.then(|| bundle.manifest.source_commit.clone())
}

fn component_store() -> PathBuf {
    paths::data_root().join("Components")
}

/// `Components\<package>\<source commit>`: only the release in use is read. A package missing in
/// `in_use` could not be settled and keeps all of its folders. A folder of a package the manager
/// does not know any more is read by nothing.
fn component_releases(store: &Path, known: &[&str], in_use: &BTreeMap<&str, InUse>) -> Vec<Found> {
    let mut found = Vec::new();
    for package in entries(store).into_iter().filter(|entry| entry.is_folder && entry.name != OFFICIAL_PACKAGES) {
        if !known.contains(&package.name.as_str()) {
            found.push(Found::new(package.path));
            continue;
        }
        let Some(current) = in_use.get(package.name.as_str()) else { continue };
        for release in entries(&package.path).into_iter().filter(|entry| entry.is_folder) {
            let is_old = is_like!(&release.name, r"^[a-f0-9]{40}$") && Some(&release.name) != current.as_ref();
            if is_old || release.name.starts_with(".incoming-") {
                found.push(Found::new(release.path));
            }
        }
    }
    found
}

/// `versions.json` of a version store. Nothing when it cannot be read, which keeps everything.
fn version_record(folder: &Path) -> Option<Value> {
    let file = folder.join("versions.json");
    if !file.exists() {
        return Some(Value::Null);
    }
    json_store::read(&file).ok()
}

/// A version store keeps `<version>\` beside `versions.json`. Only the selected version and the
/// one an update is ready to install are read. `pinned` is used while none is selected.
fn old_versions(folder: &Path, pinned: &str) -> Vec<Found> {
    let Some(record) = version_record(folder) else { return Vec::new() };
    let selected = record["selected"]["version"].as_str().unwrap_or(pinned);
    let keep = [Some(selected), record["available"]["version"].as_str()];
    let old = entries(folder).into_iter().filter(|entry| {
        entry.is_folder && is_like!(&entry.name, r"^\d+(?:[.-][0-9A-Za-z]+)*$") && !keep.contains(&Some(entry.name.as_str()))
    });
    old.map(|entry| Found::new(entry.path)).collect()
}

/// Wuthering Waves DX12 keeps each download as a file and checks it in `verify\<kind>\<version>`.
/// `defaults` are kind, version and file of what is used while nothing is selected.
fn old_dx12_packages(folder: &Path, defaults: &[(&str, String, String)]) -> Vec<Found> {
    let Some(record) = version_record(folder) else { return Vec::new() };
    let (mut files, mut found) = (HashSet::new(), Vec::new());
    for (kind, version, file) in defaults {
        let text = |state: &str, field: &str| record[state][*kind][field].as_str().map(str::to_owned);
        let has_selected = record["selected"][*kind].is_object();
        let selected = if has_selected { [text("selected", "version"), text("selected", "file")] } else { [Some(version.clone()), Some(file.clone())] };
        let [selected_version, selected_file] = selected;
        files.extend([selected_file, text("available", "file")].into_iter().flatten().map(|file| file.to_lowercase()));
        let versions = [selected_version, text("available", "version")];
        let old = entries(&folder.join("verify").join(kind))
            .into_iter()
            .filter(|entry| entry.is_folder && !versions.contains(&Some(entry.name.clone())));
        found.extend(old.map(|entry| Found::new(entry.path)));
    }
    let downloads = entries(folder).into_iter().filter(|entry| {
        entry.is_file
            && is_like!(&entry.name, r"(?i)^(?:wwmi-dx12-.+\.zip|ReShade_Setup_.+_Addon\.exe)$")
            && !files.contains(&entry.name.to_lowercase())
    });
    found.extend(downloads.map(|entry| Found::new(entry.path)));
    found
}

/// Old releases of the loaders.
fn components() -> Vec<Found> {
    let active = COMPONENTS.iter().filter_map(|(component, name)| {
        let bundle = component_package(*component).active().ok()?;
        Some((*name, component_in_use(&bundle)))
    });
    let known = COMPONENTS.map(|item| item.1);
    let mut found = component_releases(&component_store(), &known, &active.collect());
    let profile = paths::profile_dir();
    let vulkan = profile.join("efmi-vulkan").join("packages");
    found.extend(old_versions(&vulkan, vulkan_packages::PINNED.0));
    found.extend(old_versions(&paths::data_root().join("EFF").join("packages"), eff_packages::PINNED.0));
    // EFF kept its packages in the profile before it moved to the data folder; nothing reads them now.
    let legacy = profile.join("eff").join("packages");
    if legacy.is_dir() {
        found.push(Found::new(legacy));
    }
    let defaults = Dx12Component::ALL.map(|component| {
        let package = packages::default_package(component);
        let kind = match component {
            Dx12Component::Reshade => "reshade",
            Dx12Component::Addon => "addon",
        };
        (kind, package.version, package.file)
    });
    found.extend(old_dx12_packages(&packages::packages_dir(), &defaults));
    found
}

/// Character art downloaded by address. A missing file is fetched again the next time it is shown.
fn covers(folder: &Path, started: SystemTime) -> Vec<Found> {
    let gone = entries(folder).into_iter().filter(|entry| {
        entry.is_file && (entry.name.ends_with(".img") || entry.name.ends_with(".tmp") && is_from_earlier_run(&entry.path, started))
    });
    gone.map(|entry| Found::new(entry.path)).collect()
}

/// Folders Chromium keeps for the Electron manager and makes again when it needs them.
const CHROMIUM_CACHES: [&str; 11] = [
    "Cache",
    "Code Cache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GPUCache",
    "GPUPersistentCache",
    "GrShaderCache",
    "ShaderCache",
    "Shared Dictionary",
    "node-compile-cache",
];

/// Pictures of web pages, and what the Electron manager's browser left.
fn browser(profile: &Path, pictures: &Path) -> Vec<Found> {
    let partitions = entries(&profile.join("Partitions")).into_iter().filter(|entry| entry.is_folder).map(|entry| entry.path);
    let caches = partitions.chain([profile.to_path_buf()]).flat_map(|folder| CHROMIUM_CACHES.map(|name| folder.join(name)));
    let caches = caches.filter(|folder| fs::symlink_metadata(folder).is_ok_and(|data| data.is_dir()));
    caches.chain(entries(pictures).into_iter().map(|entry| entry.path)).map(Found::new).collect()
}

/// Removes what a finder returned. One that fails, because it is open, is counted.
fn remove(found: &[Found]) -> (u64, usize) {
    let (mut freed, mut failed) = (0, 0);
    for item in found {
        let Ok(data) = fs::symlink_metadata(&item.path) else { continue };
        let removed = if data.is_symlink() {
            false
        } else if data.is_dir() {
            fs::remove_dir_all(&item.path).is_ok()
        } else {
            fs::remove_file(&item.path).is_ok()
        };
        if removed { freed += item.size } else { failed += 1 }
    }
    (freed, failed)
}

/// Whether a game, or a loader that runs beside one, is running. Nothing when that cannot be told.
fn is_game_running() -> Option<bool> {
    let mut names: HashSet<String> = [
        "efmrloader.exe",
        "effloader.exe",
        "xxmi launcher.exe",
        "3dmigoto loader.exe",
        "client-win64-shipping.exe",
        "htgame.exe",
        "silverpalaceclient-win64-shipping.exe",
        "azurpromiliajp.exe",
        "aurora.exe",
    ]
    .map(str::to_owned)
    .into();
    config::read(|config| {
        for game in config.games() {
            names.extend(Path::new(&game.text("gamePath")).file_name().map(|name| name.to_string_lossy().to_lowercase()));
        }
    });
    let hints = BUILTIN_GAMES.iter().flat_map(|game| game.executable_hint.split('/'));
    names.extend(hints.map(|name| name.trim().to_lowercase()).filter(|name| !name.is_empty()));
    let running = processes().ok()?;
    Some(running.iter().any(|process| names.contains(&process.name.to_lowercase())))
}

/// Looks at one bucket as it is now.
fn look(kind: CacheKind) -> Result<Vec<Found>, CacheBlocked> {
    let started = process_started();
    let folder = market::settings::cache_dir;
    match kind {
        CacheKind::Downloads => {
            let used = market::center::download_use();
            if used.busy {
                return Err(CacheBlocked::Downloading);
            }
            Ok(downloads(&folder(), &used.referenced.ok_or(CacheBlocked::Unreadable)?, started))
        }
        CacheKind::Components => match is_game_running() {
            None => Err(CacheBlocked::GameUnknown),
            Some(true) => Err(CacheBlocked::GameRunning),
            Some(false) if xxmi::is_busy() => Err(CacheBlocked::ComponentBusy),
            Some(false) => Ok(components()),
        },
        CacheKind::Temp => {
            let system = env::temp_dir();
            Ok(temporary(&extract_roots(&folder(), &system), &system, started))
        }
        CacheKind::Covers => Ok(covers(&paths::profile_dir().join("character-image-cache"), started)),
        CacheKind::Browser if market::center::download_use().busy => Err(CacheBlocked::Downloading),
        CacheKind::Browser => Ok(browser(paths::profile_dir(), &sites::images::folder())),
    }
}

pub fn list() -> Vec<CacheBucket> {
    let work = CacheKind::ALL.map(|kind| {
        move || match look(kind) {
            Ok(found) => CacheBucket { kind, bytes: found.iter().map(|item| item.size).sum(), count: found.len(), blocked: None },
            Err(blocked) => CacheBucket { kind, bytes: 0, count: 0, blocked: Some(blocked) },
        }
    });
    task::parallel(work.into(), CacheKind::ALL.len())
}

/// Looks at the disk again and removes what the bucket holds at that moment.
pub fn clean(kind: CacheKind) -> Result<CacheCleaned> {
    static CLEANING: Mutex<()> = Mutex::new(());
    let cleaning = match CLEANING.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => bail!(t!("settings.maintenance.cacheCleaning")),
    };
    let found = look(kind).map_err(|blocked| Error::msg(blocked.label()))?;
    let (freed, failed) = remove(&found);
    drop(cleaning);
    info!("[Cache] Cleared {}: {freed} bytes, {failed} skipped", kind.id());
    Ok(CacheCleaned { freed, failed, buckets: list() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    struct Files(tempfile::TempDir);

    impl Files {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn at(&self, name: &str) -> PathBuf {
            self.0.path().join(name)
        }
        fn put(&self, name: &str, text: &str) -> PathBuf {
            let path = self.at(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
        fn touch(&self, name: &str, time: SystemTime) {
            let options = &mut fs::OpenOptions::new();
            // Backup semantics open a folder too.
            let file = std::os::windows::fs::OpenOptionsExt::custom_flags(options.write(true), 0x0200_0000).open(self.at(name)).unwrap();
            file.set_modified(time).unwrap();
        }
        fn names(&self, found: &[Found]) -> Vec<String> {
            let mut names: Vec<_> =
                found.iter().map(|item| item.path.strip_prefix(self.0.path()).unwrap().to_string_lossy().replace('\\', "/")).collect();
            names.sort();
            names
        }
    }

    #[test]
    fn only_downloads_nobody_names_go() {
        let files = Files::new();
        // What is made here counts as older than the manager; a later time marks this run's.
        let started = SystemTime::now() + MINUTE;
        files.put("0123456789abcdef-old.zip", "old");
        files.put("0123456789abcdef-recent.zip", "new");
        files.touch("0123456789abcdef-recent.zip", started + MINUTE);
        let resumable = files.put("fedcba9876543210-paused.zip", "part");
        files.put("my-own-file.zip", "user");
        files.put("MEGA/7add36da-42f3-4956-b525-815d32171104/a.zip", "abcd");
        files.put("MEGA/11111111-2222-4333-8444-555555555555/b.zip", "b");
        let site = files.put("sites/22222222-2222-4333-8444-555555555555/c.zip", "c");
        files.put("QAQR_TempExtract/.qaqm-batch-1/x", "x");
        let mega = files.at("MEGA/11111111-2222-4333-8444-555555555555").to_string_lossy().to_uppercase().into();
        let found = downloads(files.0.path(), &[resumable, mega, site], started);
        assert_eq!(files.names(&found), ["0123456789abcdef-old.zip", "MEGA/7add36da-42f3-4956-b525-815d32171104"]);
        assert_eq!(found.iter().map(|item| item.size).sum::<u64>(), 7);
    }

    #[test]
    fn leftovers_go_only_when_an_earlier_run_made_them() {
        let files = Files::new();
        let started = SystemTime::now() + MINUTE;
        files.put("Extract/.qaqm-batch-1-0/a", "aa");
        files.put("Extract/.qaqm-peek-2/b", "b");
        files.touch("Extract/.qaqm-peek-2", started + MINUTE);
        files.put("Extract/unrelated/c", "c");
        files.put("Temp/qaqm-xor-123.zip", "zip");
        files.put("Temp/other-app.tmp", "tmp");
        let roots = [files.at("Extract"), files.at("EXTRACT")];
        let found = temporary(&roots, &files.at("Temp"), started);
        assert_eq!(files.names(&found), ["Extract/.qaqm-batch-1-0", "Temp/qaqm-xor-123.zip"]);
        assert!(temporary(&roots, &files.at("Temp"), SystemTime::now() - MINUTE).is_empty());
    }

    #[test]
    fn stores_keep_what_is_read_and_everything_that_is_not_settled() {
        let files = Files::new();
        let commit = |letter: &str| letter.repeat(40);
        for name in ["eff/a", "eff/b", "efmr/c", "xxmi-runtime/d", "ef-vulkan-libs/e"] {
            let (package, letter) = name.split_once('/').unwrap();
            files.put(&format!("Components/{package}/{}/component.json", commit(letter)), "x");
        }
        files.put("Components/eff/.incoming-x/part", "x");
        files.put("Components/eff/catalog.json", "x");
        files.put("Components/Official/XXMI/1.4.4.zip", "x");
        let in_use = BTreeMap::from([("eff", Some(commit("a"))), ("efmr", None)]);
        let found = component_releases(&files.at("Components"), &["eff", "efmr", "xxmi-runtime"], &in_use);
        let expected = ["ef-vulkan-libs".to_owned(), "eff/.incoming-x".into(), format!("eff/{}", commit("b")), format!("efmr/{}", commit("c"))];
        assert_eq!(files.names(&found), expected.map(|name| format!("Components/{name}")));

        for version in ["1.2.2-nhd.27", "3.3.0", "4.0.1", "4.1.0"] {
            files.put(&format!("{version}/d3d11.dll"), "x");
        }
        let old = |record: &str| {
            files.put("versions.json", record);
            files.names(&old_versions(files.0.path(), "1.2.2-nhd.27"))
        };
        assert_eq!(old(r#"{"selected":{"version":"4.0.1"},"available":{"version":"4.1.0"}}"#), ["1.2.2-nhd.27", "3.3.0"]);
        assert_eq!(old(r#"{"selected":null}"#), ["3.3.0", "4.0.1", "4.1.0"]);
        assert!(old("{ broken").is_empty());
    }

    #[test]
    fn dx12_packages_in_use_stay_with_their_checked_copy() {
        let files = Files::new();
        for name in [
            "wwmi-dx12-2026.10.4.zip",
            "wwmi-dx12-2026.11.2.zip",
            "wwmi-dx12-2026.12.0.zip",
            "ReShade_Setup_6.8.0_Addon.exe",
            "ReShade_Setup_6.9.0_Addon.exe",
            "notes.txt",
            "verify/addon/2026.10.4/x",
            "verify/addon/2026.11.2/x",
            "verify/reshade/6.8.0/x",
            "verify/reshade/6.9.0/x",
        ] {
            files.put(name, "x");
        }
        files.put(
            "versions.json",
            r#"{"selected":{"addon":{"version":"2026.11.2","file":"wwmi-dx12-2026.11.2.zip"}},
                "available":{"addon":{"version":"2026.12.0","file":"wwmi-dx12-2026.12.0.zip"},
                             "reshade":{"version":"6.9.0","file":"ReShade_Setup_6.9.0_Addon.exe"}}}"#,
        );
        let defaults = [
            ("reshade", "6.8.0".to_owned(), "ReShade_Setup_6.8.0_Addon.exe".to_owned()),
            ("addon", "2026.10.3".into(), "wwmi-dx12-2026.10.3.zip".into()),
        ];
        assert_eq!(files.names(&old_dx12_packages(files.0.path(), &defaults)), ["verify/addon/2026.10.4", "wwmi-dx12-2026.10.4.zip"]);
    }

    #[test]
    fn links_stay_and_what_is_already_gone_does_not_count() {
        let files = Files::new();
        let started = SystemTime::now() + MINUTE;
        files.put("covers/a.img", "aaaa");
        files.put("covers/b.1.tmp", "b");
        files.touch("covers/b.1.tmp", started + MINUTE);
        files.put("covers/c.2.tmp", "c");
        files.put("covers/index.json", "{}");
        let mut found = covers(&files.at("covers"), started);
        assert_eq!(files.names(&found), ["covers/a.img", "covers/c.2.tmp"]);
        found.push(Found { path: files.at("covers/gone.img"), size: 5 });
        let held = files.put("covers/held.img", "held");
        let _open = std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 0).open(&held).unwrap();
        found.push(Found::new(held));
        assert_eq!(remove(&found), (5, 1));
        assert!(files.at("covers/index.json").exists());
    }

    #[test]
    fn the_browser_bucket_leaves_sign_ins_and_preferences() {
        let files = Files::new();
        for name in ["Cache/x", "Network/Cookies", "Local Storage/x", "Partitions/mod-site-a/Cache/x", "Partitions/mod-site-a/Network/Cookies", "site-images/p"] {
            files.put(name, "x");
        }
        let found = browser(files.0.path(), &files.at("site-images"));
        assert_eq!(files.names(&found), ["Cache", "Partitions/mod-site-a/Cache", "site-images/p"]);
    }
}
