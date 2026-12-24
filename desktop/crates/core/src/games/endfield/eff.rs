//! EFF, a Mod loader that runs beside another one. It lives in `data/EFF`; the game's folder stays as
//! it is. Its Mods are at `data/EFF/Mods/<character>/<Mod>`, where EFF finds them on its own.

use std::{
    fs,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use memchr::memmem;
use regex::Regex;

use super::{
    eff_ini,
    eff_packages::{EffPackages, PLUGIN_FILES, PROXIES, PackageFiles, ReleaseInfo, SETTINGS_FILE, is_proxy},
    eff_storage::{self, Staged},
    efmr::LoaderStatus,
    vulkan::{Check, ForkBuild, RuntimeChannel},
    vulkan_packages::OfficialUpdates,
};
use crate::{
    install::{
        component_updates::{ComponentPackage, PackageUpdates},
        mi_forks::{self, Bundle, Replacement, write_atomic},
    },
    json_store,
    mods::loaders::{AdoptedMod, EffMod, LoaderMod, LoaderService, ModState, RestoredStates, StartGame},
    prelude::*,
    support::{collate, hash},
    system::files,
};

/// Builds that keep their data outside the game's folder have it.
const EXTERNAL_MARK: &[u8] = b"EFF_ExternalData_v1";
const LOADER: &str = "EFFLoader.exe";
const RUNTIME: &str = "eff.dll";
const PACKAGED_RUNTIME: &str = "plugin/eff.dll";
const LOADER_CONFIG: &str = "plugin/applepie_manager_config.txt";
const LEGACY_MODS: &str = "plugin/mods";
const SETTINGS: &str = "eff.ini";
const LAUNCH_REQUEST: &str = ".launch-request";
/// The switch, which EFFLoader obeys too.
const DISABLED: &str = "disabled";
const STATE_FILE: &str = "state.ini";
const MAX_STATE_BYTES: u64 = 64 * 1024;
const MAX_KEYS: usize = 32;
/// Mods can be inside of others down to here.
const MAX_DEPTH: usize = 6;

/// The file that makes a folder a Mod.
const MOD_FILE: &str = "mod.ini";
/// Its names while the Mod is off. The first one is written; EFF Mod Manager and the community use the others.
const DISABLED_FILES: [&str; 3] = ["DISABLED_mod.ini", "mod.ini.effmm-disabled", "mod.ini.disable"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffPaths {
    /// The game's folder. Nothing until its program is set.
    pub game: Option<PathBuf>,
    pub plugin: PathBuf,
    pub mods: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffStatus {
    pub installed: bool,
    pub enabled: bool,
    pub version: Option<String>,
    /// `Official`, `Fork` or `Other`. Nothing while EFF is not installed.
    pub channel: Option<RuntimeChannel>,
    pub ready: bool,
    pub checks: Vec<Check>,
    /// Files of an EFF in the game's folder are moved once the game is closed.
    pub migration_pending: bool,
    /// Mods outside of a character's folder.
    pub unassigned_mods: Vec<String>,
    pub official_version: String,
    /// The repaired build at hand, if any.
    pub fork: Option<ForkBuild>,
    pub updates: OfficialUpdates,
    pub fork_updates: PackageUpdates,
    /// Mods are changed through EFF's own panel only.
    pub menu_only: bool,
    pub paths: EffPaths,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffForkUpdate {
    pub status: EffStatus,
    /// The version downloaded.
    pub updated: String,
    /// The build in use was replaced with it.
    pub applied: bool,
}

/// What EFFLoader is started with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct EffLaunch {
    pub loader: PathBuf,
    pub root: PathBuf,
    pub game_path: PathBuf,
    pub dll: PathBuf,
    pub request: String,
    /// The official launcher's `Games.exe`. The loader starts the game under it then, which the GRYPHLINK build
    /// needs when no other loader starts it.
    pub launch_parent: Option<PathBuf>,
}

/// What the service needs of the rest of the manager.
pub(super) trait EffHost: Send + Sync {
    fn game_path(&self) -> Option<PathBuf>;
    /// EFMR, or EFMI over Vulkan, runs beside EFF.
    fn is_vulkan(&self) -> bool;
    fn assert_stopped(&self) -> Result<()>;
    /// Returns once the loader waits for the game.
    fn start_loader(&self, launch: &EffLaunch) -> Result<()>;
    fn trash(&self, folder: &Path) -> Result<()>;
    /// The folder an item has or gets in EFF's library.
    fn item_folder(&self, library: &Path, name: &str) -> Result<PathBuf>;
    fn changed(&self);
}

/// Where the service keeps its files.
pub(super) struct EffFolders {
    pub root: PathBuf,
    pub state_file: PathBuf,
    pub backups: PathBuf,
    /// The same two from before `data/EFF`.
    pub legacy_state_file: PathBuf,
    pub legacy_backups: PathBuf,
}

pub struct EffService {
    folders: EffFolders,
    packages: EffPackages,
    fork: &'static dyn ComponentPackage,
    host: Box<dyn EffHost>,
    busy: AtomicBool,
}

fn failure(key: &str) -> Error {
    anyhow::anyhow!(t!(format!("backend.eff.{key}")))
}

fn has_external_mark(bytes: &[u8]) -> bool {
    memmem::find(bytes, EXTERNAL_MARK).is_some()
}

fn read(file: &Path) -> Option<Vec<u8>> {
    if file.is_file() { fs::read(file).ok() } else { None }
}

fn read_text(file: &Path) -> Option<String> {
    read(file).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// The product version. EFF numbers releases with three parts and leaves the fourth at zero; the fork
/// counts its changes there.
pub fn runtime_version(bytes: &[u8]) -> Option<String> {
    let parts = mi_forks::version_numbers(bytes, 16)?;
    let shown = if parts[3] == 0 { &parts[..3] } else { &parts[..] };
    Some(shown.iter().map(u16::to_string).collect::<Vec<_>>().join("."))
}

/// Whether EFF is installed in this folder and on.
pub(super) fn is_switched_on(root: &Path) -> bool {
    root.join(RUNTIME).is_file() && !root.join(DISABLED).exists()
}

/// The value of the `eff.dll` line, if this is it.
fn switch_line(line: &str) -> Option<&str> {
    let (name, value) = line.split_once('=')?;
    name.trim().eq_ignore_ascii_case(RUNTIME).then_some(value.trim())
}

/// The lines of the old loader's configuration, and whether each belongs to `[plugins]`.
fn plugin_lines(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut inside = false;
    text.lines().map(move |line| {
        if line.trim().starts_with('[') {
            inside = line.trim().eq_ignore_ascii_case("[plugins]");
            return (line, false);
        }
        (line, inside)
    })
}

/// The old proxies left EFF out when `[plugins]` said `eff.dll=0`.
fn is_switched_off(text: &str) -> bool {
    plugin_lines(text).any(|(line, inside)| inside && switch_line(line.trim()) == Some("0"))
}

/// The configuration without EFF's switch, which belongs to the other plugins then. Empty when it held
/// nothing else.
fn without_switch(text: &str) -> String {
    let kept: Vec<&str> = plugin_lines(text)
        .filter(|(line, inside)| !(*inside && switch_line(line.trim()).is_some()))
        .map(|(line, _)| line)
        .collect();
    let last = kept.iter().rposition(|line| !line.trim().is_empty()).map_or(0, |last| last + 1);
    let kept = &kept[..last];
    if kept.iter().all(|line| line.trim().is_empty() || line.trim().eq_ignore_ascii_case("[plugins]")) {
        return String::new();
    }
    kept.join("\r\n") + "\r\n"
}

/// What `mod.ini` says of a Mod.
pub fn parse_mod_ini(text: &str) -> EffMod {
    let mut found = EffMod { key_switch: true, ..Default::default() };
    let mut section = String::new();
    for line in text.strip_prefix('\u{feff}').unwrap_or(text).lines() {
        let line = line.split([';', '#']).next().unwrap_or_default().trim();
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')).filter(|name| !name.is_empty()) {
            section = name.trim().to_lowercase();
            continue;
        }
        let Some((name, value)) = line.split_once('=') else { continue };
        let (name, value) = (name.trim().to_lowercase(), value.trim());
        if section == "mod" {
            match name.as_str() {
                "id" => found.id = Some(value.to_owned()),
                "format" => found.format = Some(value.to_owned()),
                "key_switch_enabled" => found.key_switch = value != "0",
                _ => {}
            }
        } else if section.starts_with("key") && name == "key" && !value.is_empty() && found.keys.len() < MAX_KEYS {
            let key = value.to_owned();
            if !found.keys.contains(&key) {
                found.keys.push(key);
            }
        }
    }
    found
}

fn disabled_file(folder: &Path) -> Option<PathBuf> {
    DISABLED_FILES.iter().map(|name| folder.join(name)).find(|file| file.is_file())
}

/// The file that describes a Mod and whether the Mod is on. Nothing for another folder.
fn manifest(folder: &Path) -> Option<(PathBuf, bool)> {
    let enabled = folder.join(MOD_FILE);
    if enabled.is_file() { Some((enabled, true)) } else { Some((disabled_file(folder)?, false)) }
}

fn read_manifest(file: &Path) -> EffMod {
    parse_mod_ini(&read_text(file).unwrap_or_default())
}

/// A Mod in a folder of Mods.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundMod {
    /// Its path below the folder, with `/`.
    pub id: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub info: EffMod,
}

/// Every Mod below a folder, the ones inside of others included. EFF skips links and names with a dot in
/// front.
pub fn find_mods(folder: &Path) -> Vec<FoundMod> {
    fn walk(folder: &Path, id: &str, depth: usize, found: &mut Vec<FoundMod>) {
        for (name, path) in subfolders(folder) {
            let id = if id.is_empty() { name } else { format!("{id}/{name}") };
            if let Some((file, enabled)) = manifest(&path) {
                found.push(FoundMod { id: id.clone(), path: path.clone(), enabled, info: read_manifest(&file) });
            }
            if depth < MAX_DEPTH {
                walk(&path, &id, depth + 1, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, "", 0, &mut found);
    found.sort_by(|left, right| collate::compare(&left.id, &right.id));
    found
}

/// The folders EFF looks into, by name.
fn subfolders(folder: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path()))
        .filter(|(name, _)| !name.starts_with('.'))
        .collect()
}

fn has_mod(folder: &Path) -> bool {
    folder.join(MOD_FILE).is_file() || !find_mods(folder).is_empty()
}

/// Whether a folder is an EFF Mod or a collection of them, not one of another loader.
pub fn is_eff_mod(folder: &Path) -> bool {
    match manifest(folder) {
        Some((file, _)) => read_manifest(&file).format.is_some(),
        None => find_mods(folder).iter().any(|found| found.info.format.is_some()),
    }
}

/// Whether a name can be that of one folder.
fn is_folder_name(name: &str) -> bool {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"^[^.<>:"/\\|?*\x00-\x1f][^<>:"/\\|?*\x00-\x1f]*$"#).expect("a valid pattern"));
    NAME.is_match(name) && !name.ends_with(['.', ' '])
}

fn unique_name(folder: &Path, name: &str) -> String {
    let cleaned: String =
        name.chars().map(|letter| if r#"<>:"/\|?*"#.contains(letter) || letter < ' ' { '_' } else { letter }).collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']).trim_start_matches('.');
    let base = if cleaned.is_empty() { "EFF Mod" } else { cleaned };
    let numbered = (2..).map(|number| format!("{base} ({number})"));
    std::iter::once(base.to_owned()).chain(numbered).find(|name| !folder.join(name).exists()).unwrap_or_default()
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The installed runtime.
#[derive(Default)]
struct Local {
    enabled: bool,
    external: bool,
    version: Option<String>,
    channel: Option<RuntimeChannel>,
}

/// The end of a migration out of the game's folder, once everything else has worked.
struct Migration {
    root: PathBuf,
    /// The game's own files over EFF's proxies.
    originals: Vec<Replacement>,
    staged: Staged,
    /// What stays of the old loader's configuration.
    configuration: String,
}

impl Migration {
    fn finish(self) -> Result<()> {
        mi_forks::replace_files(&self.root, &self.originals)?;
        self.staged.remove_sources()?;
        if !self.configuration.is_empty() {
            let kept = Replacement::write(LOADER_CONFIG, self.configuration.into_bytes());
            mi_forks::replace_files(&self.root, &[kept])?;
        }
        Ok(())
    }
}

fn game_key(root: &Path) -> String {
    hash::sha256(paths::comparable(root))[..16].to_owned()
}

fn base_name(relative: &str) -> &str {
    relative.rsplit('/').next().unwrap_or(relative)
}

impl EffService {
    pub(super) fn new(
        folders: EffFolders,
        packages: EffPackages,
        fork: &'static dyn ComponentPackage,
        host: impl EffHost + 'static,
    ) -> Self {
        Self { folders, packages, fork, host: Box::new(host), busy: AtomicBool::new(false) }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.folders.root.join(name)
    }

    fn mods_folder(&self) -> PathBuf {
        self.at("Mods")
    }

    pub fn is_installed(&self) -> bool {
        self.at(RUNTIME).is_file()
    }

    pub fn is_switched_on(&self) -> bool {
        is_switched_on(&self.folders.root)
    }

    fn require_installed(&self) -> Result<()> {
        ensure!(self.is_installed(), failure("notInstalled"));
        Ok(())
    }

    /// The repaired build, if the one at hand can run from outside the game's folder.
    fn fork_bundle(&self) -> Option<Bundle> {
        let bundle = self.fork.active().ok()?;
        let usable = bundle.files.contains_key(LOADER) && bundle.read(PACKAGED_RUNTIME).is_some_and(|bytes| has_external_mark(&bytes));
        usable.then_some(bundle)
    }

    /// The game's folder. Nothing until its program is set.
    fn game_root(&self) -> Result<Option<PathBuf>> {
        let root = self.host.game_path().filter(|program| program.is_file()).and_then(|program| program.parent().map(Path::to_owned));
        if root.as_ref().is_some_and(|root| paths::is_inside(&self.folders.root, root)) {
            return Err(failure("dataInsideGame"));
        }
        Ok(root)
    }

    fn require_game(&self) -> Result<PathBuf> {
        self.game_root()?.ok_or_else(|| failure("gameRequired"))
    }

    /// What is remembered of the game's folders: `{ games: { <key>: { root, backups, installed } } }`.
    fn read_state(&self) -> Map<String, Value> {
        let read = |file: &PathBuf| json_store::read::<Map<String, Value>>(file).ok().filter(|state| state.get("games").is_some_and(Value::is_object));
        [&self.folders.state_file, &self.folders.legacy_state_file].into_iter().find_map(read).unwrap_or_default()
    }

    fn saved(&self, root: &Path) -> Value {
        self.read_state().get("games").and_then(|games| games.get(game_key(root))).cloned().unwrap_or_default()
    }

    fn record(&self, root: &Path, installed: Option<Value>) -> Result<()> {
        let mut state = self.read_state();
        let games = state.entry("games").or_insert_with(|| json!({}));
        if !games.is_object() {
            *games = json!({});
        }
        let game = &mut games[game_key(root)];
        if !game.is_object() {
            *game = json!({});
        }
        game["root"] = json!(root.to_string_lossy());
        match installed {
            Some(installed) => game["installed"] = installed,
            None => drop(game.as_object_mut().and_then(|game| game.shift_remove("installed"))),
        }
        json_store::write(&self.folders.state_file, &state)
    }

    /// Whether an older EFF is still in the game's folder.
    fn has_legacy(&self, root: &Path) -> bool {
        [PACKAGED_RUNTIME, LEGACY_MODS, SETTINGS_FILE].iter().any(|name| root.join(name).exists())
            || PROXIES.iter().any(|name| read(&root.join(name)).is_some_and(|bytes| is_proxy(&bytes)))
    }

    fn local(&self, root: Option<&Path>, fork: Option<&Bundle>) -> Option<Local> {
        let runtime = read(&self.at(RUNTIME))?;
        let digest = hash::sha256(&runtime);
        let recorded = || {
            let saved = root.map(|root| self.saved(root)).unwrap_or_default();
            let installed = &saved["installed"];
            let channel = installed["channel"].as_str().filter(|_| installed["sha256"] == json!(digest))?;
            Some(if channel == "official" { RuntimeChannel::Official } else { RuntimeChannel::Fork })
        };
        let is_fork = fork.is_some_and(|fork| fork.manifest.files.get(PACKAGED_RUNTIME) == Some(&digest));
        let channel = if is_fork { RuntimeChannel::Fork } else { recorded().unwrap_or(RuntimeChannel::Other) };
        Some(Local {
            enabled: !self.at(DISABLED).exists(),
            external: has_external_mark(&runtime),
            version: runtime_version(&runtime),
            channel: Some(channel),
        })
    }

    pub fn status(&self) -> Result<EffStatus> {
        let root = self.game_root()?;
        let fork = self.fork_bundle();
        let local = self.local(root.as_deref(), fork.as_ref());
        let migration_pending = root.as_ref().is_some_and(|root| self.has_legacy(root));
        let mut checks = Vec::new();
        let mut check = |id: &str, title: &str, ok: bool, message: String| {
            checks.push(Check { id: id.into(), title: t!(format!("backend.eff.{title}")), ok, message });
        };
        let game = self.host.game_path().filter(|_| root.is_some());
        let game_message = game.map(|game| game.display().to_string()).unwrap_or_else(|| t!("backend.eff.gameRequired"));
        check("game", "gameTitle", root.is_some(), game_message);
        let storage = if migration_pending { "backend.eff.migrationPending" } else { "backend.eff.storageReady" };
        check("storage", "storageTitle", !migration_pending, t!(storage, path = self.folders.root.display()));
        if let Some(local) = &local {
            let ready = local.external && self.at(LOADER).is_file();
            let message = if ready { "backend.eff.externalLoader" } else { "backend.eff.externalRequired" };
            check("loader", "loaderTitle", ready, t!(message));
            if self.host.is_vulkan() {
                check("backend", "backendTitle", false, t!("backend.eff.backendVulkan"));
            }
            let last = LoaderStatus::read(&self.folders.root).filter(|_| local.enabled);
            if let Some(last) = last.filter(|last| matches!(last.state.as_str(), "error" | "timeout")) {
                let code = last.error().unwrap_or(last.state);
                check("lastLaunch", "loaderTitle", false, t!("backend.eff.loaderFailed", code = code));
            }
        }
        let updates = self.packages.state();
        let fork_version = fork.as_ref().and_then(|fork| fork.manifest.version.clone());
        Ok(EffStatus {
            installed: local.is_some(),
            enabled: local.as_ref().is_some_and(|local| local.enabled),
            ready: checks.iter().all(|check| check.ok),
            checks,
            migration_pending,
            unassigned_mods: self.unassigned_mods(),
            official_version: updates.version.clone(),
            fork_updates: self.fork.state(fork_version.as_deref()),
            fork: fork.map(|fork| ForkBuild { build: fork.manifest.build(), version: fork.manifest.version }),
            updates,
            menu_only: local.is_some() && read_text(&self.at(SETTINGS)).is_some_and(|text| eff_ini::is_menu_only(&text)),
            paths: EffPaths { game: root, plugin: self.folders.root.clone(), mods: self.mods_folder() },
            version: local.as_ref().and_then(|local| local.version.clone()),
            channel: local.and_then(|local| local.channel),
        })
    }

    /// Runs one change of the files. Whoever listens for changes can start the next one.
    fn locked<T>(&self, action: impl FnOnce() -> Result<T>) -> Result<T> {
        if self.busy.swap(true, Ordering::Acquire) {
            return Err(failure("operationInProgress"));
        }
        let busy = Busy(&self.busy);
        let result = action()?;
        drop(busy);
        self.host.changed();
        Ok(result)
    }

    /// The game's own file under a proxy's name, or nothing when there was none. A compiler that belongs
    /// to the game never goes away because its backup is missing.
    fn original_of(&self, root: &Path, name: &str, backups: &Value) -> Result<Option<Vec<u8>>> {
        let invalid = || anyhow::anyhow!(t!("backend.eff.backupInvalid", name = name));
        let Some(digest) = backups[name].as_str() else {
            return if name == PROXIES[0] { Err(invalid()) } else { Ok(None) };
        };
        [&self.folders.backups, &self.folders.legacy_backups]
            .into_iter()
            .filter_map(|folder| read(&folder.join(game_key(root)).join(name)))
            .find(|bytes| hash::sha256(bytes) == digest)
            .map(Some)
            .ok_or_else(invalid)
    }

    /// Copies an older EFF out of the game's folder. Nothing there changes before the migration is
    /// finished.
    fn migrate(&self, root: &Path) -> Result<Option<Migration>> {
        if !self.has_legacy(root) {
            return Ok(None);
        }
        let plugin = root.join("plugin");
        let backups = self.saved(root)["backups"].clone();
        let mut originals = Vec::new();
        for name in PROXIES {
            if read(&root.join(name)).is_some_and(|bytes| is_proxy(&bytes)) {
                originals.push(Replacement { relative: name.into(), contents: self.original_of(root, name, &backups)? });
            }
        }
        let others: Vec<String> = fs::read_dir(&plugin)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.to_lowercase().ends_with(".dll") && !name.eq_ignore_ascii_case(RUNTIME))
            .collect();
        if !others.is_empty() && !originals.is_empty() {
            bail!(t!("backend.eff.legacyOtherPlugins", names = others.join(", ")));
        }
        let archive = self.at("Legacy").join(game_key(root));
        let mut destinations = vec![("mods", self.mods_folder()), (SETTINGS, self.at(SETTINGS)), ("eff_log.txt", self.at("eff_log.txt"))];
        destinations.extend(
            [
                "resource-input-diagnostics",
                "resource-adaptation-probe",
                "resource-reload-cache",
                "resource-export-staging",
                "catalog-survey.json",
            ]
            .map(|name| (name, self.at(name))),
        );
        destinations.extend(PLUGIN_FILES.map(|name| (base_name(name), archive.join(base_name(name)))));
        let configuration = read_text(&root.join(LOADER_CONFIG));
        if configuration.is_some() {
            destinations.push((base_name(LOADER_CONFIG), archive.join(base_name(LOADER_CONFIG))));
        }
        let staged = eff_storage::stage_legacy_files(&plugin, &destinations)?;
        // It belongs to the plugins that remain; only EFF's switch goes.
        let configuration = without_switch(&configuration.unwrap_or_default());
        Ok(Some(Migration { root: root.to_owned(), originals, staged, configuration }))
    }

    fn write_switch(&self, enabled: bool) -> Result<()> {
        fs::create_dir_all(&self.folders.root)?;
        write_atomic(&self.at(DISABLED), (!enabled).then_some(b"EFF is disabled by QAQR.\n".as_slice()))
    }

    fn withdraw_launch(&self) {
        let _ = fs::remove_file(self.at(LAUNCH_REQUEST));
    }

    fn install_build(&self, channel: RuntimeChannel, info: &ReleaseInfo) -> Result<()> {
        let root = self.require_game()?;
        let fork = self.fork_bundle().ok_or_else(|| failure("forkMissing"))?;
        let local = self.local(Some(&root), Some(&fork));
        let fork_file = |name: &str| fork.read(name).ok_or_else(|| failure("forkMissing"));
        let mut files = if channel == RuntimeChannel::Fork {
            fork.files.keys().map(|name| Ok((name.clone(), fork_file(name)?))).collect::<Result<PackageFiles>>()?
        } else {
            self.packages.ensure(info)?
        };
        let runtime = files.get(PACKAGED_RUNTIME).filter(|bytes| has_external_mark(bytes));
        let digest = hash::sha256(runtime.ok_or_else(|| failure("externalRequired"))?);
        self.host.assert_stopped()?;
        self.withdraw_launch();
        let enabled = match &local {
            Some(local) => local.enabled,
            None => !read_text(&root.join(LOADER_CONFIG)).is_some_and(|text| is_switched_off(&text)),
        };
        let migration = self.migrate(&root)?;
        fs::create_dir_all(self.mods_folder())?;
        let mut plans = Vec::new();
        for name in PLUGIN_FILES {
            if let Some(contents) = files.remove(name) {
                plans.push(Replacement::write(base_name(name), contents));
            }
        }
        plans.push(Replacement::write(LOADER, fork_file(LOADER)?));
        if let Some(settings) = files.remove(SETTINGS_FILE).filter(|_| !self.at(SETTINGS).is_file()) {
            plans.push(Replacement::write(SETTINGS, settings));
        }
        mi_forks::replace_files(&self.folders.root, &plans)?;
        self.write_switch(enabled)?;
        let (name, version) = match channel {
            RuntimeChannel::Fork => ("fork", fork.manifest.version.clone()),
            _ => ("official", Some(info.version.clone())),
        };
        self.record(&root, Some(json!({ "sha256": digest, "channel": name, "version": version })))?;
        migration.map_or(Ok(()), Migration::finish)
    }

    fn uninstall(&self) -> Result<()> {
        let root = self.require_game()?;
        self.host.assert_stopped()?;
        self.withdraw_launch();
        self.migrate(&root)?.map_or(Ok(()), Migration::finish)?;
        let files = PLUGIN_FILES.iter().map(|name| base_name(name)).chain([LOADER]);
        let plans: Vec<_> = files.filter(|name| self.at(name).is_file()).map(Replacement::remove).collect();
        mi_forks::replace_files(&self.folders.root, &plans)?;
        self.record(&root, None)
    }

    fn migrate_storage(&self) -> Result<bool> {
        let Some(root) = self.game_root()?.filter(|root| self.has_legacy(root)) else { return Ok(false) };
        // An older EFF cannot run from outside the game, so the build that can comes with it.
        if root.join(PACKAGED_RUNTIME).is_file() || self.is_installed() {
            self.install_build(RuntimeChannel::Fork, &self.packages.selected())?;
        } else {
            self.host.assert_stopped()?;
            self.migrate(&root)?.map_or(Ok(()), Migration::finish)?;
        }
        Ok(true)
    }

    /// Moves an EFF from before `data/EFF` out of the game's folder. True when there was one.
    pub fn sync(&self) -> Result<bool> {
        self.locked(|| self.migrate_storage())
    }

    pub fn set_installed(&self, installed: bool) -> Result<EffStatus> {
        self.locked(|| {
            if installed { self.install_build(RuntimeChannel::Fork, &self.packages.selected()) } else { self.uninstall() }
        })?;
        self.status()
    }

    pub fn switch(&self, enabled: bool) -> Result<EffStatus> {
        self.locked(|| {
            self.migrate_storage()?;
            self.require_installed()?;
            self.withdraw_launch();
            self.write_switch(enabled)
        })?;
        self.status()
    }

    /// EFF reads it when it reloads.
    pub fn set_menu_only(&self, enabled: bool) -> Result<EffStatus> {
        self.locked(|| {
            self.require_installed()?;
            let file = self.at(SETTINGS);
            let text = eff_ini::write_eff_value(&read_text(&file).unwrap_or_default(), "menu_only", &enabled.to_string());
            write_atomic(&file, Some(text.as_bytes()))
        })?;
        self.status()
    }

    /// `Official` or `Fork`.
    pub fn set_channel(&self, channel: RuntimeChannel) -> Result<EffStatus> {
        self.locked(|| {
            ensure!(matches!(channel, RuntimeChannel::Official | RuntimeChannel::Fork), failure("invalidValue"));
            ensure!(self.is_installed() || self.has_legacy(&self.require_game()?), failure("notInstalled"));
            self.install_build(channel, &self.packages.selected())
        })?;
        self.status()
    }

    /// Asks the upstream and the fork for newer builds. A failure is part of the status.
    pub fn check_updates(&self, force: bool) -> Result<EffStatus> {
        std::thread::scope(|scope| {
            scope.spawn(|| self.fork.check(force));
            self.packages.check_updates()
        })?;
        self.status()
    }

    /// Takes the upstream's newest release.
    pub fn update(&self) -> Result<EffStatus> {
        self.locked(|| {
            let info = self.packages.pending().filter(|_| self.packages.state().update_available);
            let info = info.ok_or_else(|| failure("alreadyCurrent"))?;
            self.packages.ensure(&info)?;
            let local = self.local(self.game_root()?.as_deref(), self.fork_bundle().as_ref());
            if local.is_some_and(|local| local.channel == Some(RuntimeChannel::Official)) {
                self.install_build(RuntimeChannel::Official, &info)?;
            }
            self.packages.commit(&info)
        })?;
        self.status()
    }

    /// Takes the build the fork released last. One in use is replaced with it, so the game has to be
    /// closed before anything is downloaded; an official build stays.
    pub fn update_fork(&self) -> Result<EffForkUpdate> {
        let (updated, applied) = self.locked(|| {
            let fork = self.fork_bundle();
            let local = self.local(self.game_root()?.as_deref(), fork.as_ref());
            let in_use = local.is_some_and(|local| local.channel == Some(RuntimeChannel::Fork));
            if in_use {
                self.host.assert_stopped()?;
            }
            let installed = self.fork.update(fork.and_then(|fork| fork.manifest.version).as_deref())?;
            if in_use {
                self.install_build(RuntimeChannel::Fork, &self.packages.selected())?;
            }
            Ok((installed.version, in_use))
        })?;
        Ok(EffForkUpdate { status: self.status()?, updated, applied })
    }

    /// Starts EFFLoader, which waits for the game or starts it itself. True when it started the game.
    fn prepare(&self, start_game: Option<&StartGame>) -> Result<bool> {
        self.locked(|| {
            self.migrate_storage()?;
            let root = self.game_root()?;
            let Some(local) = self.local(root.as_deref(), None).filter(|local| local.enabled) else { return Ok(false) };
            self.require_game()?;
            ensure!(local.external && self.at(LOADER).is_file(), failure("externalRequired"));
            self.host.assert_stopped()?;
            let launch = EffLaunch {
                loader: self.at(LOADER),
                root: self.folders.root.clone(),
                game_path: self.host.game_path().unwrap_or_default(),
                dll: self.at(RUNTIME),
                request: uuid::Uuid::new_v4().to_string(),
                launch_parent: start_game.map(|start| start.launch_parent.clone()),
            };
            fs::write(self.at(LAUNCH_REQUEST), &launch.request)?;
            self.host.start_loader(&launch).inspect_err(|_| self.withdraw_launch())?;
            Ok(launch.launch_parent.is_some())
        })
    }

    fn character_folder(&self, character_name: &str) -> Result<PathBuf> {
        ensure!(is_folder_name(character_name), failure("modMissing"));
        self.host.item_folder(&self.mods_folder(), character_name)
    }

    /// Mods outside of a character's folder.
    fn unassigned_mods(&self) -> Vec<String> {
        if !self.is_installed() {
            return Vec::new();
        }
        find_mods(&self.mods_folder()).into_iter().map(|found| found.id).filter(|id| !id.contains('/')).collect()
    }

    fn require_own(&self, folder: &Path) -> Result<()> {
        let mods = self.mods_folder();
        ensure!(paths::is_inside(folder, &mods) && !paths::same(folder, &mods), failure("modMissing"));
        Ok(())
    }
}

fn loader_mod(folder: &Path) -> Option<LoaderMod> {
    let (file, enabled) = manifest(folder)?;
    let name = folder.file_name()?.to_string_lossy().into_owned();
    Some(LoaderMod { folder: name, path: folder.to_owned(), enabled, eff: Some(read_manifest(&file)) })
}

fn disable(folder: &Path) -> Result<()> {
    let target = folder.join(DISABLED_FILES[0]);
    ensure!(!target.is_file(), failure("modConflict"));
    Ok(fs::rename(folder.join(MOD_FILE), target)?)
}

/// The files EFF keeps a Mod's values in, beside its `mod.ini` and those of the Mods inside, by their
/// path in the Mod.
fn state_files(folder: &Path) -> Vec<(String, PathBuf)> {
    fn walk(folder: &Path, prefix: &str, depth: usize, found: &mut Vec<(String, PathBuf)>) {
        let file = folder.join(STATE_FILE);
        if file.is_file() {
            found.push((format!("{prefix}{STATE_FILE}"), file));
        }
        if depth < MAX_DEPTH {
            for (name, path) in subfolders(folder) {
                walk(&path, &format!("{prefix}{name}/"), depth + 1, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, "", 0, &mut found);
    found
}

/// Writes a state back into the Mod it was read from. False when it has it already, or names something
/// that is not a state of this Mod.
fn restore_state(folder: &Path, relative: &str, text: &str) -> Result<bool> {
    let root = fs::canonicalize(folder)?;
    let file = paths::resolve(folder.join(relative));
    let Some(parent) = file.parent().filter(|parent| parent.is_dir()) else { return Ok(false) };
    let own = file.file_name().is_some_and(|name| name == STATE_FILE) && fs::canonicalize(parent)?.starts_with(&root);
    if !own || read(&file).is_some_and(|bytes| bytes == text.as_bytes()) {
        return Ok(false);
    }
    // EFF itself uses this name and skips it.
    let temporary = parent.join(format!("{STATE_FILE}.tmp-{}", std::process::id()));
    fs::write(&temporary, text)?;
    fs::rename(&temporary, &file).inspect_err(|_| drop(fs::remove_file(&temporary)))?;
    Ok(true)
}

impl LoaderService for &'static EffService {
    fn installed(&self) -> bool {
        self.is_installed()
    }

    fn is_enabled(&self) -> bool {
        self.is_switched_on()
    }

    fn set_enabled(&self, enabled: bool) -> Result<()> {
        self.switch(enabled).map(|_| ())
    }

    fn character_mods(&self, character_name: &str) -> Result<Vec<LoaderMod>> {
        if !self.is_installed() {
            return Ok(Vec::new());
        }
        let folder = self.character_folder(character_name)?;
        Ok(subfolders(&folder).iter().filter_map(|(_, path)| loader_mod(path)).collect())
    }

    fn resolve_character_mod(&self, character_name: &str, name: &str, suffix: &str) -> Result<Option<LoaderMod>> {
        if !self.is_installed() || !is_folder_name(name) {
            return Ok(None);
        }
        let folder = self.character_folder(character_name)?;
        let original = name.strip_suffix(suffix).filter(|_| !suffix.is_empty());
        let names = [Some(name), original].into_iter().flatten().filter(|name| is_folder_name(name));
        Ok(names.into_iter().find_map(|name| loader_mod(&folder.join(name))))
    }

    fn set_character_mod_enabled(&self, item: &LoaderMod, enabled: bool) -> Result<()> {
        self.require_own(&item.path)?;
        let (file, current) = manifest(&item.path).ok_or_else(|| failure("modMissing"))?;
        if current == enabled {
            return Ok(());
        }
        if enabled { fs::rename(file, item.path.join(MOD_FILE))? } else { disable(&item.path)? }
        self.host.changed();
        Ok(())
    }

    fn remove_character_mod(&self, item: &LoaderMod) -> Result<()> {
        self.require_own(&item.path)?;
        ensure!(has_mod(&item.path) || disabled_file(&item.path).is_some(), failure("modMissing"));
        self.host.trash(&item.path)?;
        self.host.changed();
        Ok(())
    }

    fn adopt_imported(&self, character_name: &str, folder: &Path, name: &str) -> Result<Option<AdoptedMod>> {
        if !folder.exists() || !is_eff_mod(folder) {
            return Ok(None);
        }
        ensure!(self.is_installed(), failure("importNeedsEff"));
        let target = self.character_folder(character_name)?;
        fs::create_dir_all(&target)?;
        let own_name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let requested = if name.is_empty() { own_name } else { name.to_owned() };
        let is_disabled = requested.get(..9).is_some_and(|prefix| prefix.eq_ignore_ascii_case("DISABLED_"));
        // A package may switch off a whole folder, also that of a hidden character.
        if is_disabled {
            if folder.join(MOD_FILE).is_file() {
                disable(folder)?;
            }
            for inner in find_mods(folder).iter().filter(|inner| inner.enabled) {
                disable(&inner.path)?;
            }
        }
        let name = unique_name(&target, if is_disabled { &requested[9..] } else { &requested });
        let path = target.join(&name);
        files::move_directory_with_fallback(folder, &path)?;
        self.host.changed();
        Ok(Some(AdoptedMod { name, path }))
    }

    fn read_mod_state(&self, item: &LoaderMod) -> ModState {
        let text = |file: &Path| {
            let small = fs::metadata(file).is_ok_and(|data| data.len() <= MAX_STATE_BYTES);
            // Only what survives as text is recorded.
            fs::read(file).ok().filter(|_| small).and_then(|bytes| String::from_utf8(bytes).ok())
        };
        state_files(&item.path).into_iter().filter_map(|(name, file)| Some((name, text(&file)?))).collect()
    }

    /// EFF holds the values of a running game and writes them back over the files, so nothing is restored
    /// then.
    fn restore_mod_states(&self, states: &[(LoaderMod, ModState)]) -> Result<RestoredStates> {
        if self.host.assert_stopped().is_err() {
            return Ok(RestoredStates { restored: 0, skipped: states.len() });
        }
        let mut restored = 0;
        for (item, state) in states {
            for (relative, text) in state {
                restored += usize::from(restore_state(&item.path, relative, text)?);
            }
        }
        Ok(RestoredStates { restored, skipped: 0 })
    }

    fn prepare_launch(&self, start_game: Option<&StartGame>) -> Result<bool> {
        self.prepare(start_game)
    }

    fn cancel_launch(&self) {
        self.withdraw_launch();
    }
}

/// Starts EFFLoader and waits until it reports that it watches for the game.
pub(super) fn start_loader(launch: &EffLaunch, start: impl FnOnce(&Path, &Path, &[String]) -> Result<()>) -> Result<()> {
    let failed = |code: String| anyhow::anyhow!(t!("backend.eff.loaderFailed", code = code));
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut arguments = vec![
        "--game".into(),
        text(&launch.game_path),
        "--dll".into(),
        text(&launch.dll),
        "--request".into(),
        launch.request.clone(),
    ];
    if let Some(parent) = &launch.launch_parent {
        arguments.extend(["--launch".into(), text(parent)]);
    }
    start(&launch.loader, &launch.root, &arguments)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if let Some(status) = LoaderStatus::read(&launch.root).filter(|status| status.request == launch.request) {
            if matches!(status.state.as_str(), "waiting" | "loaded") {
                return Ok(());
            }
            return Err(failed(status.error().unwrap_or(status.state)));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(failed("timeout".into()))
}

#[cfg(test)]
mod tests;
