//! Importing one source as one Mod, or as one integrated pack.

use std::fs;

use super::{
    ImportResult, InstalledMod, appearance_target, batch_scan,
    integrated::{self, IntegratedOptions},
    stage::{self, CopyOptions, PublishOptions, Stage},
    strip_prefix,
    target::{self, ImportTarget},
};
use crate::{
    archives::{
        disguised,
        extract::{self, ExtractOptions, extension},
        names::mod_archive_name,
    },
    characters::skins,
    desktop::notifications::{self, ModsChanged},
    games::{arknights, definitions::ARKNIGHTS, environment, pak, settings},
    mods::{
        appearance::{self, AppearanceTarget},
        conflicts, source_links,
    },
    overlay::keypress,
    persist,
    prelude::*,
    system,
};

/// One source to install. Leave what is not known at its default.
#[derive(Clone, Default)]
pub struct LocalImport {
    pub character_name: String,
    pub source: PathBuf,
    /// The Mod's name; the file name when empty.
    pub mod_name: String,
    pub loader: String,
    /// The game in use when empty.
    pub game_id: String,
    pub appearance_section_id: Option<String>,
    pub character_skin_id: Option<String>,
    pub disguised: Option<bool>,
    /// Picks another name when the Mod's own is taken, instead of failing.
    pub rename_duplicate: bool,
    /// The source is expected to hold a whole library. It is installed as one Mod if it does not.
    pub integrated: bool,
    pub cancel: task::CancelToken,
}

/// Installs the source and remembers the page it was downloaded from.
pub fn import(options: &LocalImport) -> Result<ImportResult> {
    let result = install(options)?;
    let folders = match (&result.installed_mod_dirs, &result.target_path) {
        (folders, Some(folder)) if folders.is_empty() => std::slice::from_ref(folder),
        (folders, _) => folders.as_slice(),
    };
    source_links::record_source_url(&options.source, folders);
    Ok(result)
}

fn install(options: &LocalImport) -> Result<ImportResult> {
    let game_id = if options.game_id.is_empty() { settings::active_game_id() } else { options.game_id.clone() };
    let appearance = appearance_target(&options.appearance_section_id, &options.character_skin_id);
    let mut import = Import { game_id, options, appearance, target: None };
    import.run().map_err(|error| {
        error!("{} was not imported: {error:#}", options.source.display());
        system::windows::describe_file_error(error, import.target.as_deref(), "add-mod")
    })
}

/// The name a Mod is installed under, without the mark of a disabled one.
pub(super) fn clean_name(name: &str, game_id: &str) -> Result<String> {
    // Older Arknights libraries used `DISABLE_` as well.
    let prefixes: &[&str] = if game_id == ARKNIGHTS { &["DISABLED_", "DISABLE_"] } else { &["DISABLED_"] };
    skins::assert_safe_path_segment(strip_prefix(name.trim(), prefixes), &t!("backend.validation.modName"))
}

/// Unpacks or copies the source of one Mod into `target`. Returns the name a disguised Mod has.
pub(super) fn unpack(
    source: &Path,
    target: &Path,
    game_id: &str,
    disguised: Option<bool>,
    copy: &mut CopyOptions,
) -> Result<Option<String>> {
    let data = fs::metadata(source).with_context(|| source.display().to_string())?;
    if data.is_dir() {
        stage::copy_tree(source, target, copy)?;
        return Ok(None);
    }
    if disguised.unwrap_or_else(|| disguised::is_disguised(source)) {
        return disguised::extract(source, target, &copy.cancel, &|_| {});
    }
    match extension(source).as_str() {
        _ if is_loose_mod(source, game_id) => {
            fs::create_dir_all(target)?;
            fs::copy(source, target.join(source.file_name().unwrap_or_default()))?;
        }
        "zip" | "rar" | "7z" | "exe" => {
            extract::extract(source, target, &ExtractOptions { cancel: copy.cancel.clone(), ..Default::default() })?;
        }
        "mp4" => bail!(t!("backend.imports.local.videoNotDisguisedArchive")),
        _ => bail!(t!("backend.imports.batch.unsupportedFormat")),
    }
    Ok(None)
}

pub(super) fn is_loose_mod(file: &Path, game_id: &str) -> bool {
    match game_id {
        ARKNIGHTS => arknights::files::is_bundle(&format!(".{}", extension(file))),
        crate::games::definitions::ENDFIELD => extension(file) == "bem",
        _ => false,
    }
}

/// What a Mod of the current loader is called in results.
pub(super) fn mod_mode(game_id: &str) -> String {
    let mode = if game_id == ARKNIGHTS {
        "m4a"
    } else if crate::games::definitions::is_pak_game(game_id) {
        "pak"
    } else {
        "d3d"
    };
    mode.into()
}

/// Lets the current loader find Mods that were just installed. They are in the library either way,
/// and the next start tries again.
pub(super) fn prepare_loader(game_id: &str, folders: &[PathBuf]) {
    if !folders.is_empty()
        && let Err(error) = refresh_loader(game_id, folders)
    {
        warn!("the loader is not ready for the new Mods yet: {error:#}");
    }
}

fn refresh_loader(game_id: &str, folders: &[PathBuf]) -> Result<()> {
    if environment::loader_environment(game_id).is_some() && persist::tracking::is_persist_bridge_enabled(game_id) {
        let options = persist::service::PrepareOptions { dirs: folders.to_vec(), ..Default::default() };
        persist::service::prepare(game_id, options)?;
    }
    if game_id == settings::active_game_id() {
        keypress::ensure_bridge_for_active_game()?;
    }
    Ok(())
}

fn announce(character: &str, game_id: &str, mod_name: &str) {
    notifications::notify_character_list_changed(ModsChanged {
        mod_name: Some(mod_name.into()),
        ..ModsChanged::of(game_id, character)
    });
}

struct Import<'a> {
    game_id: String,
    options: &'a LocalImport,
    appearance: AppearanceTarget,
    /// The folder being written, for the error.
    target: Option<PathBuf>,
}

impl Import<'_> {
    fn run(&mut self) -> Result<ImportResult> {
        let options = self.options;
        let game_id = self.game_id.clone();
        let game_id = game_id.as_str();
        let route = target::resolve(game_id, &options.loader)?;
        let (character, folder) = route.character(&options.character_name)?;
        let Some(folder) = folder else { bail!(t!("backend.imports.local.characterFolderNotFound")) };
        let archive_name = || mod_archive_name(&options.source);
        let wanted = Some(options.mod_name.clone()).filter(|name| !name.trim().is_empty()).unwrap_or_else(archive_name);
        let name = clean_name(&wanted, game_id)?;
        // A pack for a chosen loader does not use this name at all.
        let used = options.loader.is_empty() || !options.integrated;
        ensure!(
            !used || options.rename_duplicate || !stage::exists(&folder, &name),
            t!("backend.imports.local.modWithThisNameAlreadyExists")
        );
        let mut available = available_name(&folder, &name)?;
        info!("Adding {name} to {character} from {}", options.source.display());

        let stage = Stage::create(&route.root)?;
        let payload = stage.payload();
        self.target = Some(payload.clone());
        let mut copy = CopyOptions { cancel: options.cancel.clone(), progress: None };
        let own_name = unpack(&options.source, &payload, game_id, options.disguised, &mut copy)?;
        if let Some(own_name) = own_name.filter(|own_name| *own_name != available.name) {
            let own = available_name(&folder, &own_name)?;
            if options.rename_duplicate || own.duplicate_of.is_none() {
                available = own;
            }
        }
        pak::assert_packages(game_id, &payload)?;
        if options.integrated {
            if let Some(result) = self.install_pack(&payload, &character)? {
                return Ok(result);
            }
            ensure!(options.loader.is_empty(), t!("backend.imports.batch.integratedStructureMissing"));
        }
        system::files::assert_has_files(&payload, "Mod import")?;
        options.cancel.check()?;
        let publish = PublishOptions { game_id, character_name: &character, loader: &options.loader };
        if let Some(adopted) = stage::publish(&payload, &available.path, publish)? {
            announce(&character, game_id, &adopted.mod_name);
            return Ok(ImportResult {
                success: true,
                mod_mode: adopted.framework.clone(),
                framework: Some(adopted.framework),
                mod_name: adopted.mod_name,
                target_path: Some(adopted.target_path),
                character_name: character,
                mod_count: 1,
                ..Default::default()
            });
        }
        self.target = Some(available.path.clone());
        self.finish(&route, character, available)
    }

    fn install_pack(&self, payload: &Path, character: &str) -> Result<Option<ImportResult>> {
        let options = IntegratedOptions {
            game_id: self.game_id.clone(),
            loader: self.options.loader.clone(),
            character_name: character.into(),
            appearance: self.appearance.clone(),
            cancel: self.options.cancel.clone(),
        };
        let result = integrated::install(payload, &options, &|_| {})?;
        if let Some(result) = &result {
            prepare_loader(&self.game_id, &result.primary_mod_dirs);
        }
        Ok(result)
    }

    /// Everything a Mod of the current loader needs once it is in the library.
    fn finish(&self, route: &ImportTarget, character: String, available: AvailableName) -> Result<ImportResult> {
        let game_id = route.game_id.as_str();
        prepare_loader(game_id, std::slice::from_ref(&available.path));
        let explicit = !self.appearance.is_empty();
        let assigned = appearance::assign_installed_mod(&appearance::InstalledMod {
            game_id,
            character_name: &character,
            mod_name: &available.name,
            mod_dir: &available.path,
            requested: Some(&self.appearance),
            source: if explicit { "explicit-install" } else { "name-match" },
            ignore_stored: false,
        })?;
        let mut result = ImportResult {
            success: true,
            mod_mode: mod_mode(game_id),
            mod_name: available.name.clone(),
            appearance_section_id: Some(assigned.section_id),
            duplicate_of: available.duplicate_of,
            mod_count: 1,
            ..Default::default()
        };
        if game_id == ARKNIGHTS {
            let imported = arknights::service::prepare_imported_mod(&available.path, true)?;
            result.versions = arknights::service::describe_versions(&imported.installed);
            result.unavailable_versions = arknights::service::describe_versions(&imported.unavailable);
            result.skipped_versions = imported.skipped;
            result.mod_count = imported.installed.len();
            let Some(first) = result.versions.first() else {
                return Ok(ImportResult {
                    skipped: true,
                    appearance_section_id: None,
                    character_name: character,
                    ..result
                });
            };
            result.character_name.clone_from(&first.character_name);
            result.mod_name.clone_from(&first.mod_name);
            result.multiple_mods = imported.installed.len() > 1;
            result.target_path = imported.installed.first().cloned();
            result.installed_mod_dirs = imported.installed;
        } else {
            result.character_name = character;
            result.target_path = Some(available.path);
        }
        conflicts::clear_conflict_cache(Some(&result.character_name), game_id);
        announce(&result.character_name, game_id, &result.mod_name);
        Ok(result)
    }
}

/// A free name for a new Mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableName {
    pub name: String,
    pub path: PathBuf,
    /// The wanted name, when that one is taken.
    pub duplicate_of: Option<String>,
}

/// The wanted name, or that name with the first free number behind it.
pub fn available_name(character_folder: &Path, preferred: &str) -> Result<AvailableName> {
    available_name_beside(character_folder, preferred, |_| false)
}

/// [`available_name`] that leaves out paths other Mods are about to get.
pub fn available_name_beside(
    character_folder: &Path,
    preferred: &str,
    is_promised: impl Fn(&Path) -> bool,
) -> Result<AvailableName> {
    let preferred = Some(preferred.trim()).filter(|name| !name.is_empty()).unwrap_or("Mod");
    let base = skins::assert_safe_path_segment(preferred, &t!("backend.validation.modName"))?;
    let names = std::iter::once(base.clone()).chain((1..1000).map(|number| format!("{base} ({number})")));
    for name in names {
        let path = character_folder.join(&name);
        if !is_promised(&path) && !stage::exists(character_folder, &name) {
            let duplicate_of = (name != base).then_some(base);
            return Ok(AvailableName { name, path, duplicate_of });
        }
    }
    bail!(t!("backend.imports.local.tooManyDuplicateMods", baseName = base))
}

/// Installs every folder of `source` as a Mod of the character. Returns each folder with the Mod
/// it became.
pub fn install_multiple(
    source: &Path,
    character_folder: &Path,
    route: &ImportTarget,
    character_name: &str,
    copy: &mut CopyOptions,
) -> Result<Vec<(PathBuf, InstalledMod)>> {
    let folders: Vec<_> = batch_scan::multi_mod_folders(source).iter().map(|name| source.join(name)).collect();
    ensure!(!folders.is_empty(), t!("backend.imports.local.multipleModInstallRequiresAtLeastTwoNonEmptyFolders"));
    // All of them are looked at before the first one is installed.
    route.check_members(folders.iter().map(PathBuf::as_path))?;
    for folder in &folders {
        pak::assert_packages(&route.game_id, folder)?;
    }
    let mut installed = Vec::new();
    for folder in folders {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        let available = available_name(character_folder, strip_prefix(&name, &["DISABLED_"]))?;
        let publish = PublishOptions { game_id: &route.game_id, character_name, loader: &route.loader };
        let adopted = stage::copy_package(&folder, &available.path, &route.root, publish, copy)?;
        let (framework, mod_name, target_path) = match adopted {
            Some(adopted) => (Some(adopted.framework), adopted.mod_name, adopted.target_path),
            None => (None, available.name, available.path),
        };
        let character_name = character_name.to_owned();
        let entry = InstalledMod { character_name, mod_name, target_path, framework, appearance_section_id: None };
        installed.push((folder, entry));
    }
    Ok(installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_name_gets_a_number_whether_the_mod_is_on_or_off() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        assert_eq!(available_name(root, " 礼服 ").unwrap().name, "礼服");
        fs::create_dir(root.join("礼服")).unwrap();
        fs::create_dir(root.join("DISABLED_礼服 (1)")).unwrap();
        let available = available_name(root, "礼服").unwrap();
        assert_eq!(available.path, root.join("礼服 (2)"));
        assert_eq!(available.duplicate_of.as_deref(), Some("礼服"));
        assert_eq!(available_name(root, "").unwrap().name, "Mod");
    }
}
