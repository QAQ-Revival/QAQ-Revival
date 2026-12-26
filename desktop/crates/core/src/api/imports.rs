//! Importing Mods, disguised archives and repair programs.

use crate::{
    archives, dialogs, fixes,
    games::{definitions, settings},
    imports, install,
    prelude::*,
    support::operation_log,
};

pub use crate::{
    imports::{
        ALL_CHARACTERS, ImportItem, ImportKind, ImportMode, ImportPlan, ImportRequest, ImportResult, IntegratedCounts,
        IntegratedOption, OTHER_CHARACTER, PreparedImport, PreparedStatus, SplitOption,
        batch::{
            INSTALL_PROGRESS, InstallProgress, Installation, PREPARE_PROGRESS, PasswordQuestion, Preparation, PrepareProgress,
            PrepareStatus,
        },
        plan::{CharacterTerms, ReviewItem, expand, match_character},
    },
    install::{
        managed::{ManagedInstallRequest, ManagedInstallResult, ManagedTarget},
        paths::InstallContentType,
    },
};

/// A folder the user picked and what is in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderScan {
    pub folder: PathBuf,
    pub items: Vec<ImportItem>,
}

/// Texts for the file picker; the usual ones when empty.
#[derive(Clone, Debug, Default)]
pub struct SelectFilesOptions {
    pub title: String,
    pub filter_name: String,
}

/// The name and place of a Mod that is added without a review.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddModOptions {
    pub name: String,
    pub loader: String,
    pub appearance_section_id: Option<String>,
}

pub fn add_mod(character_name: &str, file: &Path, options: AddModOptions) -> Result<ImportResult> {
    let input = json!({ "characterName": character_name, "filePath": file, "name": options.name });
    operation_log::observe("add-mod", &input, || {
        imports::local::import(&imports::local::LocalImport {
            character_name: character_name.into(),
            source: file.into(),
            mod_name: options.name,
            loader: options.loader,
            appearance_section_id: options.appearance_section_id,
            ..Default::default()
        })
    })
}

/// Asks for a folder and lists what it holds. Nothing when the user closed the picker.
pub fn batch_scan_folder() -> Result<Option<FolderScan>> {
    let title = t!("backend.imports.batch.chooseSourceFolder");
    let Some(folder) = dialogs::pick_folder(&dialogs::PickOptions { title, ..Default::default() }) else {
        return Ok(None);
    };
    let input = json!({ "paths": [folder] });
    operation_log::observe("batch:scan-folder", &input, || {
        let items = imports::batch_scan::scan_folder(&folder)?;
        Ok(Some(FolderScan { folder: folder.clone(), items }))
    })
}

/// Asks for files and lists what they hold. Nothing when the user closed the picker.
pub fn batch_select_files(options: SelectFilesOptions) -> Result<Option<Vec<ImportItem>>> {
    let or = |text: String, usual: &str| if text.trim().is_empty() { t!(usual) } else { text };
    let mut extensions = vec!["zip", "rar", "7z", "exe", "mp4"];
    if settings::active_game_id() == definitions::ARKNIGHTS {
        extensions.extend(["ab", "bundle", "unity3d"]);
    } else if settings::active_game_id() == definitions::ENDFIELD {
        extensions.push("bem");
    }
    let files = dialogs::pick_files(&dialogs::PickOptions {
        title: or(options.title, "backend.imports.batch.chooseModFiles"),
        filters: vec![
            dialogs::FileFilter {
                name: or(options.filter_name, "backend.imports.batch.modFileFilter"),
                extensions: extensions.into_iter().map(str::to_owned).collect(),
            },
            dialogs::FileFilter { name: t!("backend.imports.batch.allFiles"), extensions: vec!["*".into()] },
        ],
        ..Default::default()
    });
    if files.is_empty() {
        return Ok(None);
    }
    let input = json!({ "paths": files });
    operation_log::observe("batch:select-files", &input, || Ok(Some(imports::batch_scan::scan_paths(&files))))
}

pub fn batch_scan_paths(paths: &[PathBuf]) -> Vec<ImportItem> {
    let input = json!({ "paths": paths });
    let scan = || Ok(imports::batch_scan::scan_paths(paths));
    operation_log::observe("batch:scan-paths", &input, scan).unwrap_or_default()
}

/// Unpacks and analyses the chosen items; a question comes back for each locked archive. Use
/// [`Preparation::run`] and [`Preparation::answer`] until nothing is asked any more.
pub fn batch_decrypt_all(items: Vec<ImportItem>) -> Preparation {
    Preparation::new(items)
}

/// Drops the unpacked archives of a review the user closed.
pub fn batch_discard(prepared: &[PathBuf]) {
    imports::batch::discard(prepared);
}

/// For each Mod whose name its character has already, the free name it can have instead.
pub fn batch_taken_names(requests: &[ImportRequest]) -> Vec<Option<String>> {
    imports::batch::taken_names(requests)
}

/// Installs everything in one go. Use [`Installation`] to be able to stop it.
pub fn batch_add_mods(requests: Vec<ImportRequest>) -> Vec<ImportResult> {
    Installation::new(requests).run()
}

pub fn managed_package_install(request: &ManagedInstallRequest) -> Result<ManagedInstallResult> {
    operation_log::observe("managed-package:install", request, || install::managed::install(request))
}

/// The real name of a Mod disguised as a video.
pub fn peek_disguised_mod_name(file: &Path) -> Option<String> {
    if archives::disguised::is_disguised(file) { archives::disguised::peek_mod_name(file) } else { None }
}

/// The repair program of a game; the game in use when `game_id` is empty.
pub fn fix_get_exe_path(game_id: &str) -> Result<Option<PathBuf>> {
    operation_log::run("fix:get-exe-path", json!({ "gameId": game_id }), || fixes::service::program(game_id))
}

/// Opens the repair program of a game, asking for it first when none is known. The programs read
/// their own settings, so it does not matter whether one Mod or the whole library is meant.
/// Nothing when the user closed the picker.
pub fn fix_run_all(game_id: &str) -> Result<Option<PathBuf>> {
    let input = json!({ "gameId": game_id });
    operation_log::observe("fix:run-all", &input, || fixes::service::open(game_id))
}

pub fn fix_run_character(character_name: &str, game_id: &str) -> Result<Option<PathBuf>> {
    let input = json!({ "characterName": character_name, "gameId": game_id });
    operation_log::observe("fix:run-character", &input, || fixes::service::open(game_id))
}

pub fn fix_run_mod(character_name: &str, mod_name: &str, game_id: &str) -> Result<Option<PathBuf>> {
    let input = json!({ "characterName": character_name, "modName": mod_name, "gameId": game_id });
    operation_log::observe("fix:run-mod", &input, || fixes::service::open(game_id))
}

/// Lets the user pick another repair program.
pub fn fix_select_custom_exe(game_id: &str) -> Result<Option<PathBuf>> {
    let input = json!({ "gameId": game_id });
    operation_log::observe("fix:select-custom-exe", &input, || fixes::service::select(game_id))
}
