//! Importing Mods, disguised archives and repair programs.

use crate::{archives, fixes, imports, install, prelude::*};

pub use crate::{
    imports::{
        ALL_CHARACTERS, ImportItem, ImportKind, ImportMode, ImportPlan, ImportRequest, ImportResult, IntegratedCounts,
        IntegratedOption, OTHER_CHARACTER, PreparedImport, PreparedStatus, SplitOption,
        batch::{
            INSTALL_PROGRESS, InstallProgress, PREPARE_PROGRESS, PasswordQuestion, Preparation, PrepareProgress,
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
    imports::local::import(&imports::local::LocalImport {
        character_name: character_name.into(),
        source: file.into(),
        mod_name: options.name,
        loader: options.loader,
        appearance_section_id: options.appearance_section_id,
        ..Default::default()
    })
}

/// Asks for a folder and lists what it holds. Nothing when the user closed the picker.
pub fn batch_scan_folder() -> Result<Option<FolderScan>> {
    todo!()
}

/// Asks for files and lists what they hold. Nothing when the user closed the picker.
pub fn batch_select_files(_options: SelectFilesOptions) -> Result<Option<Vec<ImportItem>>> {
    todo!()
}

pub fn batch_scan_paths(paths: &[PathBuf]) -> Vec<ImportItem> {
    imports::batch_scan::scan_paths(paths)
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

pub fn batch_add_mods(requests: Vec<ImportRequest>) -> Vec<ImportResult> {
    imports::batch::install(requests)
}

pub fn managed_package_install(request: &ManagedInstallRequest) -> Result<ManagedInstallResult> {
    install::managed::install(request)
}

/// The real name of a Mod disguised as a video.
pub fn peek_disguised_mod_name(file: &Path) -> Option<String> {
    if archives::disguised::is_disguised(file) { archives::disguised::peek_mod_name(file) } else { None }
}

/// The repair program of a game; the game in use when `game_id` is empty.
pub fn fix_get_exe_path(game_id: &str) -> Result<Option<PathBuf>> {
    fixes::service::program(game_id)
}

/// Opens the repair program of a game, asking for it first when none is known. The programs read
/// their own settings, so it does not matter whether one Mod or the whole library is meant.
/// Nothing when the user closed the picker.
pub fn fix_run_all(game_id: &str) -> Result<Option<PathBuf>> {
    fixes::service::open(game_id)
}

pub fn fix_run_character(_character_name: &str, game_id: &str) -> Result<Option<PathBuf>> {
    fixes::service::open(game_id)
}

pub fn fix_run_mod(_character_name: &str, _mod_name: &str, game_id: &str) -> Result<Option<PathBuf>> {
    fixes::service::open(game_id)
}

/// Lets the user pick another repair program.
pub fn fix_select_custom_exe(game_id: &str) -> Result<Option<PathBuf>> {
    fixes::service::select(game_id)
}
