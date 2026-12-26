//! Better Endfield Next is an opt-in companion. Its program and settings stay with the upstream
//! installer. Mira owns the library of BEM files it imports and publishes their paths before launch.

mod bem;
mod catalog;
mod releases;
#[cfg(test)]
mod tests;

use std::{env, fs};

use crate::{
    characters::shelves,
    games::{
        definitions::{DISABLED_PREFIX, ENDFIELD},
        settings,
    },
    mods::loaders::{self, AdoptedMod, FolderLoader, LoaderMod, LoaderService},
    prelude::*,
    system::{
        launch,
        registry::{Hive, Key},
        windows,
    },
};

pub use releases::{check, install};
pub const ID: &str = "be";
const EXE: &str = "BetterEndfieldNext.exe";
const HOST: &str = "runtime/BetterEndfieldNext.Host.dll";
const HELPER: &str = "loaders/BetterEndfieldNext.Injector.exe";
const ROOT: &str = "betterEndfieldRoot";
const ENABLED: &str = "betterEndfieldEnabled";
const UNINSTALL: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{5E32B9A0-79D7-4870-B1C0-93021A7CA978}_is1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BetterStatus {
    pub program: Option<PathBuf>,
    pub version: Option<String>,
    pub mods: PathBuf,
    pub enabled: bool,
    pub custom: bool,
    pub xinput: bool,
    pub latest: Option<String>,
    pub current: bool,
}

fn mods() -> PathBuf {
    loaders::loader_mods_root(ENDFIELD, ID)
}

fn local_data() -> Result<PathBuf> {
    if cfg!(test)
        || paths::repository().is_some()
        || env::var_os("QAQR_USER_DATA").is_some()
        || env::var_os("QAQM_USER_DATA").is_some()
    {
        return Ok(paths::profile_dir().join("Local"));
    }
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .context("LOCALAPPDATA")
}

fn complete(root: &Path) -> bool {
    root.is_absolute()
        && root.join(EXE).is_file()
        && root.join(HOST).is_file()
        && root.join(HELPER).is_file()
        && root.join("modules").is_dir()
}

fn custom() -> Option<PathBuf> {
    let path = settings::game(ENDFIELD)?.text(ROOT);
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn root() -> Option<PathBuf> {
    if let Some(chosen) = custom() {
        return complete(&chosen).then_some(chosen);
    }
    let managed = paths::data_root().join("BetterEndfield/Program");
    if complete(&managed) {
        return Some(managed);
    }
    let local = local_data().ok()?;
    if !local.starts_with(paths::profile_dir()) {
        for hive in [Hive::CurrentUser, Hive::LocalMachine] {
            if let Some(path) = Key::open(hive, UNINSTALL)
                .and_then(|key| key.path("InstallLocation"))
                .filter(|p| complete(p))
            {
                return Some(path);
            }
        }
    }
    let default = local.join("Programs/Better Endfield Next");
    complete(&default).then_some(default)
}

fn require_root() -> Result<PathBuf> {
    root().ok_or_else(|| Error::msg(t!("desktop.better.missing")))
}

fn enabled() -> bool {
    settings::game(ENDFIELD).is_some_and(|game| game.flag(ENABLED, false))
}

fn xinput(game: &Path) -> bool {
    game.parent().is_some_and(|dir| dir.join("xinput1_4.dll").exists())
}

pub fn status() -> BetterStatus {
    let program = root().map(|dir| dir.join(EXE));
    let version = program.as_deref().and_then(windows::file_version).map(|v| {
        let [major, minor, patch, revision] = v.numbers;
        if revision == 0 { format!("{major}.{minor}.{patch}") } else { v.text() }
    });
    let latest = releases::latest();
    let current = version.as_ref().zip(latest.as_ref()).is_some_and(|(local, available)| {
        !crate::install::component_updates::compare_versions(local, available).is_lt()
    });
    let game = settings::game_paths(ENDFIELD).game;
    BetterStatus {
        program,
        version,
        mods: mods(),
        enabled: enabled(),
        custom: custom().is_some(),
        xinput: game.as_deref().is_some_and(xinput),
        latest,
        current,
    }
}

pub fn select(file: Option<&Path>) -> Result<()> {
    let dir = match file {
        Some(path) => {
            let parent = path.parent().filter(|p| complete(p) && paths::same(path, p.join(EXE)));
            Some(parent.ok_or_else(|| Error::msg(t!("desktop.better.invalidInstall")))?)
        }
        None => None,
    };
    settings::update_game(ENDFIELD, |game| {
        game.set(ROOT, dir);
        game.set(ENABLED, false);
    })?;
    Ok(())
}

pub fn open() -> Result<()> {
    let dir = require_root()?;
    launch::start(&dir.join(EXE), &dir, &[] as &[&str])
}

pub struct Better(FolderLoader);

impl Better {
    pub fn new() -> Result<Self> {
        Ok(Self(FolderLoader::new(ENDFIELD, ID)?))
    }
}

pub fn is_package(path: &Path) -> Result<bool> {
    Ok(!bem::packages(path)?.is_empty())
}

fn active(library: &Path) -> Result<Vec<bem::Package>> {
    let mut packages = Vec::new();
    for item in shelves::items(library)? {
        for entry in fs::read_dir(&item.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name.starts_with(DISABLED_PREFIX) || !entry.file_type()?.is_dir() {
                continue;
            }
            for package in bem::packages(&entry.path())? {
                bem::verify(&packages, &package)?;
                packages.push(package);
            }
        }
    }
    Ok(packages)
}

impl LoaderService for Better {
    fn installed(&self) -> bool {
        enabled() || root().is_some()
    }

    fn is_enabled(&self) -> bool {
        enabled()
    }

    fn set_enabled(&self, on: bool) -> Result<()> {
        if on {
            require_root()?;
            ensure!(
                !settings::game_paths(ENDFIELD).game.as_deref().is_some_and(xinput),
                t!("desktop.better.proxy")
            );
        }
        settings::update_game(ENDFIELD, |game| game.set(ENABLED, on))?;
        Ok(())
    }

    fn character_mods(&self, name: &str) -> Result<Vec<LoaderMod>> {
        if !self.installed() {
            return Ok(Vec::new());
        }
        self.0.character_mods(name)
    }

    fn resolve_character_mod(&self, character: &str, name: &str, suffix: &str) -> Result<Option<LoaderMod>> {
        if !self.installed() {
            return Ok(None);
        }
        self.0.resolve_character_mod(character, name, suffix)
    }

    fn set_character_mod_enabled(&self, item: &LoaderMod, on: bool) -> Result<()> {
        if on && !item.enabled {
            let packages = bem::packages(&item.path)?;
            ensure!(!packages.is_empty(), t!("desktop.better.invalid"));
            let existing = active(&mods())?;
            for package in &packages {
                bem::verify(&existing, package)?;
            }
        }
        self.0.set_character_mod_enabled(item, on)
    }

    fn remove_character_mod(&self, item: &LoaderMod) -> Result<()> {
        self.0.remove_character_mod(item)
    }

    fn adopt_imported(&self, character: &str, folder: &Path, name: &str) -> Result<Option<AdoptedMod>> {
        let packages = bem::packages(folder)?;
        if packages.is_empty() {
            return Ok(None);
        }
        require_root()?;
        let existing = active(&mods())?;
        let conflict = packages
            .iter()
            .any(|package| existing.iter().any(|other| package.overlaps(other)));
        self.0
            .install_as(character, folder, name, conflict || name.starts_with(DISABLED_PREFIX))
            .map(Some)
    }
}

/// With EFMR or EFMI, use the existing companion slot. With neither, use BE's own game launcher.
pub struct Plan(PathBuf);

pub fn prepare(game: &Path) -> Result<Option<Plan>> {
    if !enabled() {
        return Ok(None);
    }
    let root = require_root()?;
    ensure!(!xinput(game), t!("desktop.better.proxy"));
    super::vulkan::assert_endfield_stopped()?;
    let library = mods();
    let file = local_data()?.join("BetterEndfieldNext/catalog/custom-model/runtime.ini");
    catalog::sync(&file, &library, &active(&library)?)?;
    Ok(Some(Plan(root)))
}

impl Plan {
    pub fn host(&self) -> PathBuf {
        self.0.join(HOST)
    }

    pub fn start(&self, game: &Path, parent: Option<PathBuf>, args: Vec<String>) -> Result<()> {
        let helper = self.0.join(HELPER);
        let mut words = vec!["--hide-console".to_owned()];
        if let Some(parent) = parent {
            words.extend(["--parent".into(), parent.to_string_lossy().into_owned()]);
        }
        words.extend(["--game".into(), game.to_string_lossy().into_owned(), "--".into()]);
        words.extend(args);
        launch::start_elevated(&helper, &self.0.join("loaders"), &words)
    }
}
