//! ReShade and the `wwmi-dx12` add-on in the game's folder, and which of their files belong to the manager.
//!
//! `ownership.json` records every file the manager put there with its digest. A file that is not
//! listed, or no longer the one listed, is the user's and is never replaced or removed.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write as _},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{
    Dx12Paths,
    packages::{ADDON, Fork, Package, RESHADE, Versions, default_package, is_version},
};
use crate::{
    games::genshin::diagnostics::same_path,
    json_store,
    prelude::*,
    support::hash::{sha256, sha256_file},
};

macro_rules! text {
    ($name:literal $(, $key:ident = $value:expr)*) => {
        t!(concat!("backend.wuwaDx12Components.", $name) $(, $key = $value)*)
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dx12Component {
    Reshade,
    Addon,
}

impl Dx12Component {
    pub const ALL: [Self; 2] = [Self::Reshade, Self::Addon];

    pub fn name(self) -> &'static str {
        match self {
            Self::Reshade => "ReShade",
            Self::Addon => "wwmi-dx12",
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Reshade => "reshade",
            Self::Addon => "addon",
        }
    }

    /// The file that turns the component on.
    fn activation(self) -> &'static str {
        match self {
            Self::Reshade => RESHADE,
            Self::Addon => ADDON,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    #[default]
    Missing,
    /// Installed by the manager and unchanged since.
    Managed,
    /// The user's own file, which is never replaced or removed.
    User,
}

/// What is in the game's folder for one component.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dx12Source {
    pub origin: Origin,
    /// The file is there under the name the game loads.
    pub active: bool,
    pub path: Option<PathBuf>,
    pub sha256: Option<String>,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dx12Update {
    pub current_version: String,
    /// The version the next installation takes.
    pub bundled_version: String,
    /// What the last check found.
    pub available_version: Option<String>,
    pub update_available: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dx12Updates {
    pub checked_at: Option<String>,
    /// Why the last check of a component failed.
    pub errors: BTreeMap<Dx12Component, String>,
    /// The record of versions could not be read.
    pub storage_error: Option<String>,
    pub components: BTreeMap<Dx12Component, Dx12Update>,
}

/// A file the manager installed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    file: PathBuf,
    sha256: String,
    role: Dx12Component,
    /// Turning DX12 off renames this file; everything else can stay.
    #[serde(default)]
    activation: bool,
    #[serde(default)]
    version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ownership {
    game_root: PathBuf,
    entries: Vec<Entry>,
}

impl Ownership {
    fn find(&self, file: &Path) -> Option<&Entry> {
        self.entries.iter().find(|entry| same_path(&entry.file, file))
    }
    fn set(&mut self, entry: Entry) {
        self.entries.retain(|known| !same_path(&known.file, &entry.file));
        self.entries.push(entry);
    }
    fn is_valid(&self, game_root: &Path) -> bool {
        same_path(&self.game_root, game_root)
            && self.entries.iter().all(|entry| {
                let name = entry.file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                let digest = entry.sha256.len() == 64 && entry.sha256.bytes().all(|byte| byte.is_ascii_hexdigit());
                entry.file.is_absolute() && digest && (!entry.activation || [RESHADE, ADDON].contains(&name.as_str()))
            })
    }
}

/// Where a file waits while DX12 is off.
fn disabled(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".qaqr-disabled");
    name.into()
}

/// The digest of a file, nothing when there is none.
fn digest(file: &Path) -> Result<Option<String>> {
    if file.is_file() { Ok(Some(sha256_file(file)?)) } else { Ok(None) }
}

fn file_name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Refuses a target reached through a link, which could lead somewhere else than the game.
fn assert_plain(file: &Path) -> Result<()> {
    let file = paths::resolve(file);
    let linked = |part: &Path| fs::symlink_metadata(part).is_ok_and(|data| data.file_type().is_symlink());
    let plain = !file.ancestors().filter(|part| part.parent().is_some()).any(linked);
    ensure!(plain, text!("linkedInstallTarget"));
    Ok(())
}

/// A name for a record that sorts by time.
pub(super) fn stamp() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}-{:08x}", now.as_millis(), rand::random::<u32>())
}

/// What the caller does around a change. A failure of any of them takes the change back.
pub struct Steps<'a> {
    /// Before anything is written.
    pub before: &'a dyn Fn() -> Result<()>,
    /// Once the files are in place.
    pub validate: &'a dyn Fn() -> Result<()>,
    /// Last, to remember the outcome.
    pub commit: &'a dyn Fn() -> Result<()>,
}

enum Action {
    Create(Vec<u8>),
    Enable,
    Disable,
}

struct Operation {
    action: Action,
    file: PathBuf,
    sha256: String,
}

impl Operation {
    /// The names a rename goes from and to.
    fn names(&self) -> (PathBuf, PathBuf) {
        match self.action {
            Action::Disable => (self.file.clone(), disabled(&self.file)),
            _ => (disabled(&self.file), self.file.clone()),
        }
    }

    fn apply(&self) -> Result<()> {
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        if let Action::Create(contents) = &self.action {
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&self.file)?;
            if let Err(error) = file.write_all(contents) {
                // Half a file would pass for the user's own.
                drop(file);
                let _ = fs::remove_file(&self.file);
                return Err(error.into());
            }
            return Ok(());
        }
        let (from, to) = self.names();
        let unchanged = !to.exists() && digest(&from)?.as_ref() == Some(&self.sha256);
        ensure!(unchanged, text!("filesChangedDuringToggle"));
        Ok(fs::rename(from, to)?)
    }

    fn verify(&self) -> Result<()> {
        let file = if matches!(self.action, Action::Create(_)) { self.file.clone() } else { self.names().1 };
        ensure!(digest(&file)?.as_ref() == Some(&self.sha256), text!("writeVerificationFailed"));
        Ok(())
    }

    fn undo(&self) -> Result<()> {
        if matches!(self.action, Action::Create(_)) {
            ensure!(digest(&self.file)?.as_ref() == Some(&self.sha256), text!("modifiedNewFilePreserved"));
            return Ok(fs::remove_file(&self.file)?);
        }
        let (from, to) = self.names();
        ensure!(!from.exists() && digest(&to)?.as_ref() == Some(&self.sha256), text!("componentChanged"));
        Ok(fs::rename(to, from)?)
    }
}

/// A file an update replaces.
struct Replacement {
    file: PathBuf,
    before: Option<Vec<u8>>,
    before_sha256: Option<String>,
    read_only: bool,
    contents: Vec<u8>,
    sha256: String,
}

pub(super) fn set_read_only(file: &Path, read_only: bool) -> io::Result<()> {
    let mut permissions = fs::metadata(file)?.permissions();
    if permissions.readonly() == read_only {
        return Ok(());
    }
    permissions.set_readonly(read_only);
    fs::set_permissions(file, permissions)
}

impl Replacement {
    fn undo(&self, complete: bool) -> Result<()> {
        let ours = !complete || digest(&self.file)?.as_ref() == Some(&self.sha256);
        ensure!(ours, text!("externalFileChange"));
        if self.file.exists() {
            set_read_only(&self.file, false)?;
        }
        match &self.before {
            Some(contents) => {
                fs::write(&self.file, contents)?;
                set_read_only(&self.file, self.read_only)?;
            }
            None => fs::remove_file(&self.file)?,
        }
        Ok(())
    }
}

/// The game's folder and the one ReShade reads add-ons from.
struct Places<'a> {
    game_root: &'a Path,
    win64: &'a Path,
    addon_dir: &'a Path,
}

impl<'a> Places<'a> {
    fn of(paths: &'a Dx12Paths) -> Option<Self> {
        let win64 = paths.win64.as_deref()?;
        Some(Self { game_root: paths.game_root.as_deref()?, win64, addon_dir: paths.addon_dir.as_deref().unwrap_or(win64) })
    }
    fn activation(&self, component: Dx12Component) -> PathBuf {
        self.target(component.activation())
    }
    /// Where a file of a package goes.
    fn target(&self, name: &str) -> PathBuf {
        if name == ADDON { self.addon_dir.join(name) } else { paths::resolve(self.win64.join(name)) }
    }
}

pub struct Components {
    /// `wuwa-dx12/components` in the profile.
    pub state_dir: PathBuf,
}

impl Components {
    fn record_file(&self, game_root: &Path) -> PathBuf {
        self.state_dir.join(sha256(paths::comparable(game_root))).join("ownership.json")
    }

    fn ownership(&self, game_root: &Path) -> Result<Ownership> {
        let file = self.record_file(game_root);
        if !file.exists() {
            return Ok(Ownership { game_root: game_root.to_path_buf(), entries: Vec::new() });
        }
        let record: Value = json_store::read(&file).map_err(|_| Error::msg(text!("corruptSourceRecord")))?;
        let record = serde_json::from_value(record).ok().filter(|record: &Ownership| record.is_valid(game_root));
        record.with_context(|| text!("sourceRecordMismatch"))
    }

    /// `version` is the one shown for a component the manager did not install.
    pub fn describe(&self, paths: &Dx12Paths, component: Dx12Component, version: String) -> Result<Dx12Source> {
        let Some(places) = Places::of(paths) else { return Ok(Dx12Source { version, ..Default::default() }) };
        let target = places.activation(component);
        let record = self.ownership(places.game_root)?;
        let active = target.exists();
        // Nothing has to be read when the manager never installed it.
        let entry = match record.find(&target) {
            Some(entry) => {
                let file = if active { target.clone() } else { disabled(&target) };
                Some(entry).filter(|_| digest(&file).is_ok_and(|digest| digest.as_ref() == Some(&entry.sha256)))
            }
            None => None,
        };
        let origin = match entry {
            Some(_) => Origin::Managed,
            None if active => Origin::User,
            None => Origin::Missing,
        };
        Ok(Dx12Source {
            origin,
            active,
            path: Some(target),
            sha256: entry.map(|entry| entry.sha256.clone()),
            version: entry.map_or(version, |entry| entry.version.clone()),
        })
    }

    /// Installs what is missing, or turns the manager's own files off. Returns what to tell the user.
    pub fn toggle(&self, paths: &Dx12Paths, enabled: bool, versions: &dyn Versions, steps: Steps) -> Result<Vec<String>> {
        let Some(places) = Places::of(paths) else { bail!(text!("gameExecutableRequired")) };
        let previous = self.ownership(places.game_root)?;
        let mut record = previous.clone();
        let mut operations = Vec::new();
        let targets = Dx12Component::ALL.map(|component| places.activation(component));
        if enabled {
            if !targets[0].exists() {
                let package = versions.official(Dx12Component::Reshade)?;
                plan_install(&places, Dx12Component::Reshade, package, &mut record, &mut operations)?;
            }
            let resources = ["IbVbHash.cso", "BufCopy.cso", "dxc/dxcompiler.dll", "dxc/dxil.dll"];
            let complete = resources.iter().all(|name| places.win64.join("wwmi_dx12").join(name).exists());
            if !targets[1].exists() || !complete {
                let package = match versions.fork() {
                    Some(fork) => fork.package()?,
                    None => versions.official(Dx12Component::Addon)?,
                };
                plan_install(&places, Dx12Component::Addon, package, &mut record, &mut operations)?;
            }
        }
        let mut notes = Vec::new();
        for entry in record.entries.iter().filter(|entry| entry.activation) {
            if enabled && targets.iter().any(|target| same_path(target, &entry.file)) || !entry.file.exists() {
                continue;
            }
            if digest(&entry.file)?.as_ref() != Some(&entry.sha256) {
                notes.push(text!("userFilePreserved", fileName = file_name(&entry.file)));
                continue;
            }
            let waiting = disabled(&entry.file);
            ensure!(!waiting.exists(), text!("existingFilePreserved", fileName = file_name(&waiting)));
            operations.push(Operation { action: Action::Disable, file: entry.file.clone(), sha256: entry.sha256.clone() });
        }
        for operation in &operations {
            assert_plain(&operation.file)?;
        }
        (steps.before)()?;
        let record_file = self.record_file(places.game_root);
        json_store::write(&record_file.with_file_name(format!("ownership-before-{}.json", stamp())), &previous)?;
        // Written before anything is installed: after a crash the files are still known as the manager's.
        json_store::write(&record_file, &record)?;
        let mut applied = 0;
        let result = operations
            .iter()
            .try_for_each(|operation| {
                operation.apply()?;
                applied += 1;
                operation.verify()
            })
            .and_then(|()| (steps.validate)())
            .and_then(|()| (steps.commit)());
        let Err(error) = result else { return Ok(notes) };
        let undone = operations[..applied].iter().rev().filter(|operation| operation.undo().is_err());
        let failures: Vec<String> = undone.map(|operation| file_name(&operation.file)).collect();
        if failures.is_empty() {
            json_store::write(&record_file, &previous)?;
            bail!("{error}{}", text!("toggleRestoredSuffix"));
        }
        bail!("{error}{}", text!("restorePendingSuffix", path = failures.join("、")))
    }

    /// Replaces the manager's files of a component with those of another build, whether DX12 is on or
    /// off. False when the component is not the manager's: then only `commit` runs.
    pub fn update(&self, paths: &Dx12Paths, component: Dx12Component, package: &Package, steps: Steps) -> Result<bool> {
        let parts = if component == Dx12Component::Addon { 3..=5 } else { 3..=3 };
        ensure!(is_version(&package.version, parts), text!("invalidUpdateInfo"));
        let source = self.describe(paths, component, default_package(component).version)?;
        let Some(places) = Places::of(paths).filter(|_| source.origin == Origin::Managed) else {
            (steps.commit)()?;
            return Ok(false);
        };
        let previous = self.ownership(places.game_root)?;
        let mut record = previous.clone();
        let mut replacements = Vec::new();
        for (name, contents) in &package.files {
            let activation = name == component.activation();
            let file = places.target(name);
            let target = if activation && !source.active { disabled(&file) } else { file.clone() };
            let before_sha256 = digest(&target)?;
            let entry = record.find(&file);
            let foreign = entry.is_some_and(|entry| entry.role != component)
                || before_sha256.is_some() && entry.map(|entry| &entry.sha256) != before_sha256.as_ref();
            if foreign {
                ensure!(!activation, text!("userComponentPreserved"));
                // Files the user put there or changed stay.
                continue;
            }
            assert_plain(&target)?;
            let sha256 = sha256(contents);
            record.set(Entry { file, sha256: sha256.clone(), role: component, activation, version: package.version.clone() });
            if before_sha256.as_ref() != Some(&sha256) {
                let read_only = fs::metadata(&target).is_ok_and(|data| data.permissions().readonly());
                let before = if before_sha256.is_some() { Some(fs::read(&target)?) } else { None };
                replacements.push(Replacement { file: target, before, before_sha256, read_only, contents: contents.clone(), sha256 });
            }
        }
        (steps.before)()?;
        let record_file = self.record_file(places.game_root);
        let backup = record_file.with_file_name(format!("before-update-{}-{}", component.id(), stamp()));
        fs::create_dir_all(&backup)?;
        json_store::write(&backup.join("ownership.json"), &previous)?;
        let list = replacements.iter().map(|item| json!({ "file": item.file, "beforeHash": item.before_sha256 }));
        json_store::write(&backup.join("files.json"), &list.collect::<Vec<_>>())?;
        for (index, item) in replacements.iter().enumerate() {
            if let Some(contents) = &item.before {
                fs::write(backup.join(format!("{index}.bin")), contents)?;
            }
        }
        json_store::write(&record_file, &record)?;
        // How many files were touched, and how many of them were written in full.
        let (mut touched, mut complete) = (0, 0);
        let result = replacements
            .iter()
            .try_for_each(|item| {
                ensure!(digest(&item.file)? == item.before_sha256, text!("componentChangedDuringUpdate"));
                if let Some(folder) = item.file.parent() {
                    fs::create_dir_all(folder)?;
                }
                if item.read_only {
                    set_read_only(&item.file, false)?;
                }
                let replaces = item.before.is_some();
                let mut file =
                    fs::OpenOptions::new().write(true).truncate(replaces).create_new(!replaces).open(&item.file)?;
                touched += 1;
                file.write_all(&item.contents)?;
                drop(file);
                set_read_only(&item.file, item.read_only)?;
                ensure!(digest(&item.file)?.as_ref() == Some(&item.sha256), text!("updateVerificationFailed"));
                complete += 1;
                Ok(())
            })
            .and_then(|()| (steps.validate)())
            .and_then(|()| (steps.commit)());
        let Err(error) = result else { return Ok(true) };
        let undone = replacements[..touched].iter().enumerate().rev().filter(|(index, item)| item.undo(*index < complete).is_err());
        let failures: Vec<String> = undone.map(|(_, item)| file_name(&item.file)).collect();
        let outcome = if failures.is_empty() {
            json_store::write(&record_file, &previous)?;
            text!("updateRestored")
        } else {
            text!("restorePending", path = failures.join("、"))
        };
        bail!(text!("updateRecoveryDetail", reason = error, label = outcome, backup = backup.display()))
    }
}

/// Plans the files of a package that are not there yet.
fn plan_install(
    places: &Places,
    component: Dx12Component,
    package: Package,
    record: &mut Ownership,
    operations: &mut Vec<Operation>,
) -> Result<()> {
    for (name, contents) in package.files {
        let file = places.target(&name);
        // What is there stays, and so does a license both packages bring.
        if file.exists() || operations.iter().any(|operation| same_path(&operation.file, &file)) {
            continue;
        }
        let waiting = disabled(&file);
        let ours = match record.find(&file) {
            Some(entry) => digest(&waiting)?.filter(|digest| *digest == entry.sha256),
            None => None,
        };
        if let Some(sha256) = ours {
            operations.push(Operation { action: Action::Enable, file, sha256 });
            continue;
        }
        let activation = name == component.activation();
        let known = !activation || !waiting.exists();
        ensure!(known, text!("unknownFileOrigin", fileName = file_name(&waiting)));
        let sha256 = sha256(&contents);
        record.set(Entry { file: file.clone(), sha256: sha256.clone(), role: component, activation, version: package.version.clone() });
        operations.push(Operation { action: Action::Create(contents), file, sha256 });
    }
    Ok(())
}

/// Whether the add-on in the game's folder is the fork's build.
pub(super) fn is_fork(fork: Option<&Fork>, source: &Dx12Source) -> bool {
    fork.is_some_and(|fork| source.sha256.as_ref() == Some(&fork.addon_sha256))
}
