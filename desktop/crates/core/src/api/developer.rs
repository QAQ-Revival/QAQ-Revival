//! Tools for people who publish Mods. Everything here but Mod metadata needs the unlocked
//! developer kit and fails with a message otherwise.

pub use crate::developer::{
    LogLevel,
    access::{DevKit, DevKitStatus, DevPublishConfig},
    ai::{ChatMessage, ChatPart, ChatRole, ModSuggestions, NameGroup, NameSuggestion, SuggestRequest, Suggestion},
    cloud::{BATCH_CLOUD, BatchFailure, BatchMode, BatchRequest, BatchUpdate, CloudItem, ImageUpload, MissingImages},
    export::ExportedMod,
    marked::{MARKED_MODS_CHANGED, MarkedMod, MarkedModsChanged, MigratedMod, Migration},
    marked_move::{MoveOutcome, MoveRecord, MovedMod, RestoreOutcome},
    metadata::{CopiedModInfo, CopyModInfo, ImportedModInfo, ModMeta, ModMetaPatch},
    naming::{MissingTags, NamingAnswer, NamingTarget},
    naming_batch::{NamedMod, NamingCandidate},
    publish::{PUBLISH, PublishLinks, PublishMode, PublishRequest, PublishStep, PublishUpdate, UploadMetrics, new_task_id},
    tags::{SuggestedTags, SuggestedTagsOfGame},
    uploads::UploadCheck,
};
use std::collections::{BTreeMap, HashSet};

use crate::{
    api::characters::LocalMod,
    developer::{access, ai, cloud, export, marked, marked_move, metadata, naming, naming_batch, publish, tags, uploads},
    prelude::*,
};

fn unlocked() -> Result<()> {
    access::require_dev_kit_unlocked().map(drop)
}

pub fn dev_get_dev_kit_status() -> DevKitStatus {
    access::dev_kit_status()
}

/// Unlocks the kit until [`dev_lock`] or the end of the program.
pub fn dev_unlock(password: &str) -> Result<()> {
    access::unlock(password)
}

pub fn dev_lock() {
    access::lock();
}

pub fn dev_get_publish_config() -> Result<DevPublishConfig> {
    unlocked()?;
    Ok(access::publish_config())
}

pub fn dev_save_publish_config(settings: DevPublishConfig) -> Result<()> {
    unlocked()?;
    access::save_publish_config(settings)
}

pub fn export_marked_mods(entries: &[MarkedMod]) -> Result<PathBuf> {
    unlocked()?;
    marked_move::export_marked_mods(entries)
}

/// Asks for a folder. Nothing when the dialog was closed.
pub fn mark_select_dest_folder() -> Result<Option<PathBuf>> {
    unlocked()?;
    Ok(marked_move::select_destination_folder())
}

/// Moves Mods out of the library. Those that moved are not marked any more.
pub fn mark_move_mods(entries: Vec<MarkedMod>, destination: &Path) -> Result<Vec<MoveOutcome>> {
    unlocked()?;
    let outcomes = marked_move::move_mods(entries, destination)?;
    let mut moved: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for entry in outcomes.iter().filter(|outcome| outcome.result.is_ok()).map(|outcome| &outcome.entry) {
        moved.entry(&entry.game_id).or_default().push((entry.character_name.clone(), entry.name.clone()));
    }
    for (game_id, names) in moved {
        marked::forget(game_id, Some(&names))?;
    }
    Ok(outcomes)
}

pub fn mark_restore_mods(moves: &[MovedMod]) -> Result<Vec<RestoreOutcome>> {
    unlocked()?;
    Ok(marked_move::restore_mods(moves))
}

pub fn mark_get_move_record() -> Result<Option<MoveRecord>> {
    unlocked()?;
    marked_move::move_record()
}

pub fn dev_mark_mod(game_id: &str, character_name: &str, mod_name: &str, mod_path: &Path) -> Result<()> {
    unlocked()?;
    marked::mark(game_id, character_name, mod_name, mod_path, false)
}

pub fn dev_unmark_mod(game_id: &str, character_name: &str, mod_name: &str) -> Result<()> {
    unlocked()?;
    marked::unmark(game_id, character_name, mod_name, false)
}

pub fn dev_get_marked_mods(game_id: &str) -> Result<Vec<MarkedMod>> {
    unlocked()?;
    marked::adopt_interface_marks(game_id)?;
    Ok(marked::marked_mods(game_id))
}

/// Removes all marks of a game. The Mods stay.
pub fn dev_clear_marked_mods(game_id: &str) -> Result<()> {
    unlocked()?;
    marked::forget(game_id, None)
}

pub fn dev_select_migrate_dest() -> Result<Option<PathBuf>> {
    unlocked()?;
    marked::select_migration_folder()
}

pub fn dev_migrate_mods(game_id: &str, destination: &Path) -> Result<Vec<Migration>> {
    unlocked()?;
    marked::migrate(game_id, destination)
}

pub fn dev_migrate_mods_back(game_id: Option<&str>) -> Result<Vec<Migration>> {
    unlocked()?;
    marked::migrate_back(game_id)
}

pub fn dev_get_migrated_mods(game_id: Option<&str>) -> Result<Vec<MigratedMod>> {
    unlocked()?;
    Ok(marked::migrated_mods(game_id))
}

pub fn dev_get_mod_tags(mod_path: &Path) -> Result<Vec<String>> {
    unlocked()?;
    Ok(metadata::mod_meta(mod_path)?.tags)
}

pub fn dev_set_mod_tags(mod_path: &Path, tags: Vec<String>) -> Result<()> {
    unlocked()?;
    metadata::set_mod_meta(mod_path, ModMetaPatch { tags: Some(tags), ..Default::default() })
}

pub fn dev_copy_mod_info(source: &CopyModInfo) -> Result<CopiedModInfo> {
    unlocked()?;
    metadata::copy_mod_info(source)
}

pub fn dev_import_mod_info(mod_path: &Path) -> Result<ImportedModInfo> {
    unlocked()?;
    metadata::import_mod_info(mod_path)
}

pub fn get_mod_meta(mod_path: &Path) -> Result<ModMeta> {
    metadata::mod_meta(mod_path)
}

pub fn set_mod_meta(mod_path: &Path, patch: ModMetaPatch) -> Result<()> {
    metadata::set_mod_meta(mod_path, patch)
}

/// The cover of a Mod as a `data:` address.
pub fn dev_get_mod_preview(mod_folder: &Path) -> Result<Option<String>> {
    unlocked()?;
    publish::mod_preview(mod_folder)
}

pub fn dev_get_market_publish_key(
    mod_id: u64,
    game_id: Option<&str>,
    character_name: Option<&str>,
    mod_name: Option<&str>,
) -> Result<Vec<String>> {
    unlocked()?;
    publish::market_publish_keys(mod_id, game_id, character_name, mod_name)
}

/// Starts publishing and returns the task's id. Listen to [`PUBLISH`] before calling it.
pub fn dev_publish_mod(request: PublishRequest) -> Result<String> {
    unlocked()?;
    publish::publish(request)
}

pub fn dev_cancel_publish(task_id: &str) -> Result<()> {
    unlocked()?;
    publish::cancel(task_id)
}

pub fn dev_save_log(category: &str, mod_name: &str, content: &str) -> Result<PathBuf> {
    unlocked()?;
    export::save_log(category, mod_name, content)
}

pub fn dev_open_logs_folder() -> Result<()> {
    unlocked()?;
    export::open_logs_folder()
}

/// Starts a batch operation. Listen to [`BATCH_CLOUD`] before calling it.
pub fn dev_batch_cloud_op(request: BatchRequest) -> Result<()> {
    unlocked()?;
    cloud::start_batch(request)
}

pub fn dev_fill_missing_images(admin_key: &str, server_url: Option<&str>) -> Result<MissingImages> {
    unlocked()?;
    cloud::fill_missing_images(admin_key, server_url)
}

pub fn dev_ai_suggest(request: &SuggestRequest) -> Result<Suggestion> {
    unlocked()?;
    ai::suggest(request)
}

/// Suggests names and tags for a Mod and remembers them. `pool` has the names of the market's
/// tags, `cover` is what [`dev_get_mod_preview`] gave.
pub fn dev_suggest_names(target: &NamingTarget, pool: &[String], cover: Option<String>) -> Result<NamingAnswer> {
    unlocked()?;
    naming::suggest_names(target, pool, cover)
}

/// Suggests tags of the pool for a Mod, or says why there are none.
pub fn dev_suggest_tags(
    target: &NamingTarget,
    pool: &[String],
    cover: Option<String>,
) -> Result<(Vec<String>, Option<MissingTags>)> {
    unlocked()?;
    naming::suggest_tags(target, pool, cover)
}

/// The Mods of some characters, with those that were named already marked.
pub fn dev_naming_candidates(game_id: &str, characters: &[String]) -> Result<Vec<NamingCandidate>> {
    unlocked()?;
    Ok(naming_batch::candidates(game_id, characters))
}

/// Names one Mod of a batch and adds the suggested tags to it. Nothing when it was skipped for
/// having no picture.
pub fn dev_name_mod(target: &NamingTarget, pool: &[String], images_only: bool) -> Result<Option<NamedMod>> {
    unlocked()?;
    naming_batch::name_mod(target, pool, images_only)
}

pub fn dev_any_named() -> bool {
    naming_batch::any_named()
}

pub fn dev_forget_named() -> Result<()> {
    unlocked()?;
    naming_batch::forget_named();
    Ok(())
}

/// Sorts out Mods the market has already and Mods without a picture before an upload.
pub fn dev_check_uploads(
    mods: Vec<LocalMod>,
    published: &HashSet<String>,
    progress: impl Fn(usize, &LocalMod) + Sync,
) -> Result<UploadCheck> {
    unlocked()?;
    Ok(uploads::check(mods, published, progress))
}

/// Asks where to save and packs a Mod as a video. Nothing when the dialog was closed.
pub fn dev_export_encrypted_mod(mod_path: &Path, mod_name: &str) -> Result<Option<ExportedMod>> {
    unlocked()?;
    export::export_encrypted_mod(mod_path, mod_name)
}

pub fn dev_save_ai_tags(game_id: &str, character_name: &str, mod_name: &str, tags: SuggestedTags) -> Result<()> {
    unlocked()?;
    tags::save_suggested_tags(game_id, character_name, mod_name, tags)
}

pub fn dev_load_ai_tags(game_id: &str) -> Result<SuggestedTagsOfGame> {
    unlocked()?;
    Ok(tags::load_suggested_tags(game_id))
}

pub fn dev_save_ai_suggest_cache(mod_path: &Path, suggestions: ModSuggestions) -> Result<()> {
    unlocked()?;
    ai::save_suggestions(mod_path, suggestions)
}

pub fn dev_load_ai_suggest_cache(mod_path: &Path) -> Result<Option<ModSuggestions>> {
    unlocked()?;
    Ok(ai::suggestions(mod_path))
}
