//! Tools for people who publish Mods. Everything here but Mod metadata needs the unlocked
//! developer kit and fails with a message otherwise.

pub use crate::developer::{
    LogLevel,
    ai::{ChatMessage, ChatPart, ChatRole, ModSuggestions, NameGroup, NameSuggestion, SuggestRequest, Suggestion},
    cloud::{BATCH_CLOUD, BatchFailure, BatchMode, BatchRequest, BatchUpdate, CloudItem, ImageUpload, MissingImages},
    export::ExportedMod,
    marked::{MARKED_MODS_CHANGED, MarkedMod, MarkedModsChanged, MigratedMod, Migration},
    marked_move::{MoveOutcome, MoveRecord, MovedMod, RestoreOutcome},
    metadata::{CopiedModInfo, CopyModInfo, ImportedModInfo, ModMeta, ModMetaPatch},
    publish::{PUBLISH, PublishLinks, PublishMode, PublishRequest, PublishStep, PublishUpdate, new_task_id},
    tags::{SuggestedTags, SuggestedTagsOfGame},
};
use crate::{
    developer::{ai, cloud, export, marked, marked_move, metadata, publish, tags},
    prelude::*,
};

fn unlocked() -> Result<()> {
    todo!()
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

pub fn mark_move_mods(entries: Vec<MarkedMod>, destination: &Path) -> Result<Vec<MoveOutcome>> {
    unlocked()?;
    marked_move::move_mods(entries, destination)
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
    Ok(marked::marked_mods(game_id))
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
