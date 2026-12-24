//! Tools for people who publish Mods. Everything here but [`set_mod_meta`] needs the unlocked
//! developer kit and fails with a message otherwise.

pub use crate::developer::{
    LogLevel,
    access::DevPublishConfig,
    ai::{ChatMessage, ChatPart, ChatRole, ModSuggestions, NameGroup, NameSuggestion, SuggestRequest, Suggestion},
    cloud::{BATCH_CLOUD, BatchFailure, BatchMode, BatchRequest, BatchUpdate, CloudItem, ImageUpload, MissingImages},
    export::ExportedMod,
    marked::{MARKED_MODS_CHANGED, MarkedMod, MarkedModsChanged},
    marked_move::{MoveOutcome, MoveRecord, MovedMod, RestoreOutcome},
    metadata::{CopiedModInfo, CopyModInfo, ImportedModInfo, ModMetaPatch},
    naming::{MissingTags, NamingAnswer, NamingTarget},
    naming_batch::{NamedMod, NamingCandidate},
    publish::{PUBLISH, PublishLinks, PublishMode, PublishRequest, PublishStep, PublishUpdate, UploadMetrics, new_task_id},
    tags::SuggestedTags,
    uploads::UploadCheck,
};
use std::collections::{BTreeMap, HashSet};

use crate::{
    api::characters::LocalMod,
    developer::{access, ai, cloud, export, marked, marked_move, metadata, naming, naming_batch, publish, tags, uploads},
    prelude::*,
};

/// Runs work that needs the unlocked kit and records how it went, by the name it had as an IPC
/// channel.
fn unlocked<T>(channel: &'static str, input: impl Serialize, work: impl FnOnce() -> Result<T>) -> Result<T> {
    operation_log::run(channel, input, || {
        access::require_dev_kit_unlocked()?;
        work()
    })
}

/// Unlocks the kit until [`dev_lock`] or the end of the program.
pub fn dev_unlock(password: &str) -> Result<()> {
    operation_log::run("dev:unlock", (), || access::unlock(password))
}

pub fn dev_lock() {
    access::lock();
}

pub fn dev_get_publish_config() -> Result<DevPublishConfig> {
    unlocked("dev:get-publish-config", (), || Ok(access::publish_config()))
}

pub fn dev_save_publish_config(settings: DevPublishConfig) -> Result<()> {
    unlocked("dev:save-publish-config", (), || access::save_publish_config(settings))
}

/// Asks for a folder. Nothing when the dialog was closed.
pub fn mark_select_dest_folder() -> Result<Option<PathBuf>> {
    unlocked("mark:select-dest-folder", (), || Ok(marked_move::select_destination_folder()))
}

/// Moves Mods out of the library. Those that moved are not marked any more.
pub fn mark_move_mods(entries: Vec<MarkedMod>, destination: &Path) -> Result<Vec<MoveOutcome>> {
    unlocked("mark:move-mods", (), || {
        let outcomes = marked_move::move_mods(entries, destination)?;
        let mut moved: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
        for entry in outcomes.iter().filter(|outcome| outcome.result.is_ok()).map(|outcome| &outcome.entry) {
            moved.entry(&entry.game_id).or_default().push((entry.character_name.clone(), entry.name.clone()));
        }
        for (game_id, names) in moved {
            marked::forget(game_id, Some(&names))?;
        }
        Ok(outcomes)
    })
}

pub fn mark_restore_mods(moves: &[MovedMod]) -> Result<Vec<RestoreOutcome>> {
    unlocked("mark:restore-mods", (), || Ok(marked_move::restore_mods(moves)))
}

pub fn mark_get_move_record() -> Result<Option<MoveRecord>> {
    unlocked("mark:get-move-record", (), marked_move::move_record)
}

pub fn dev_mark_mod(game_id: &str, character_name: &str, mod_name: &str, mod_path: &Path) -> Result<()> {
    unlocked("dev:mark-mod", json!({ "gameId": game_id, "characterName": character_name, "modName": mod_name }), || {
        marked::mark(game_id, character_name, mod_name, mod_path, false)
    })
}

pub fn dev_unmark_mod(game_id: &str, character_name: &str, mod_name: &str) -> Result<()> {
    unlocked("dev:unmark-mod", json!({ "gameId": game_id, "characterName": character_name, "modName": mod_name }), || {
        marked::unmark(game_id, character_name, mod_name, false)
    })
}

pub fn dev_get_marked_mods(game_id: &str) -> Result<Vec<MarkedMod>> {
    unlocked("dev:get-marked-mods", json!({ "gameId": game_id }), || {
        marked::adopt_interface_marks(game_id)?;
        Ok(marked::marked_mods(game_id))
    })
}

/// Removes all marks of a game. The Mods stay.
pub fn dev_clear_marked_mods(game_id: &str) -> Result<()> {
    unlocked("dev:unmark-mod", json!({ "gameId": game_id }), || marked::forget(game_id, None))
}

pub fn dev_get_mod_tags(mod_path: &Path) -> Result<Vec<String>> {
    unlocked("dev:get-mod-tags", json!({ "modPath": mod_path }), || {
        Ok(crate::mods::metadata::read_mod_tags(mod_path))
    })
}

pub fn dev_set_mod_tags(mod_path: &Path, tags: Vec<String>) -> Result<()> {
    unlocked("dev:set-mod-tags", json!({ "modPath": mod_path }), || {
        metadata::set_mod_meta(mod_path, ModMetaPatch { tags: Some(tags), ..Default::default() })
    })
}

pub fn dev_copy_mod_info(source: &CopyModInfo) -> Result<CopiedModInfo> {
    let input = json!({ "modPath": source.mod_path, "modName": source.mod_name, "characterName": source.character_name });
    unlocked("dev:copy-mod-info", input, || {
        metadata::copy_mod_info(source)
    })
}

pub fn dev_import_mod_info(mod_path: &Path) -> Result<ImportedModInfo> {
    unlocked("dev:import-mod-info", json!({ "modPath": mod_path }), || metadata::import_mod_info(mod_path))
}

pub fn set_mod_meta(mod_path: &Path, patch: ModMetaPatch) -> Result<()> {
    operation_log::run("mod:set-meta", json!({ "modPath": mod_path }), || metadata::set_mod_meta(mod_path, patch))
}

/// The cover of a Mod as a `data:` address.
pub fn dev_get_mod_preview(mod_folder: &Path) -> Result<Option<String>> {
    unlocked("dev:get-mod-preview", (), || publish::mod_preview(mod_folder))
}

/// Starts publishing and returns the task's id. Listen to [`PUBLISH`] before calling it.
pub fn dev_publish_mod(request: PublishRequest) -> Result<String> {
    let input = json!({ "characterName": request.character_name, "modName": request.mod_name, "version": request.version });
    unlocked("dev:publish-mod", input, || {
        publish::publish(request)
    })
}

pub fn dev_cancel_publish(task_id: &str) -> Result<()> {
    unlocked("dev:cancel-publish", (), || publish::cancel(task_id))
}

pub fn dev_save_log(category: &str, mod_name: &str, content: &str) -> Result<PathBuf> {
    unlocked("dev:save-log", json!({ "modName": mod_name }), || export::save_log(category, mod_name, content))
}

pub fn dev_open_logs_folder() -> Result<()> {
    unlocked("dev:open-logs-folder", (), export::open_logs_folder)
}

/// Starts a batch operation. Listen to [`BATCH_CLOUD`] before calling it.
pub fn dev_batch_cloud_op(request: BatchRequest) -> Result<()> {
    unlocked("dev:batch-cloud-op", json!({ "gameId": request.game_id }), || cloud::start_batch(request))
}

pub fn dev_fill_missing_images(admin_key: &str, server_url: Option<&str>) -> Result<MissingImages> {
    unlocked("dev:fill-missing-images", (), || cloud::fill_missing_images(admin_key, server_url))
}

pub fn dev_ai_suggest(request: &SuggestRequest) -> Result<Suggestion> {
    unlocked("dev:ai-suggest", (), || ai::suggest(request))
}

/// Suggests names and tags for a Mod and remembers them. `pool` has the names of the market's
/// tags, `cover` is what [`dev_get_mod_preview`] gave.
pub fn dev_suggest_names(target: &NamingTarget, pool: &[String], cover: Option<String>) -> Result<NamingAnswer> {
    unlocked("dev:ai-suggest", json!({ "gameId": target.game_id, "characterName": target.character_name, "modName": target.mod_name }), || {
        naming::suggest_names(target, pool, cover)
    })
}

/// Suggests tags of the pool for a Mod, or says why there are none.
pub fn dev_suggest_tags(
    target: &NamingTarget,
    pool: &[String],
    cover: Option<String>,
) -> Result<(Vec<String>, Option<MissingTags>)> {
    unlocked("dev:ai-suggest", json!({ "gameId": target.game_id, "characterName": target.character_name, "modName": target.mod_name }), || {
        naming::suggest_tags(target, pool, cover)
    })
}

/// The Mods of some characters, with those that were named already marked.
pub fn dev_naming_candidates(game_id: &str, characters: &[String]) -> Result<Vec<NamingCandidate>> {
    unlocked("dev:list-local-mods", json!({ "gameId": game_id }), || {
        Ok(naming_batch::candidates(game_id, characters))
    })
}

/// Names one Mod of a batch and adds the suggested tags to it. Nothing when it was skipped for
/// having no picture.
pub fn dev_name_mod(target: &NamingTarget, pool: &[String], images_only: bool) -> Result<Option<NamedMod>> {
    unlocked("dev:ai-suggest", json!({ "gameId": target.game_id, "characterName": target.character_name, "modName": target.mod_name }), || {
        naming_batch::name_mod(target, pool, images_only)
    })
}

pub fn dev_any_named() -> bool {
    naming_batch::any_named()
}

pub fn dev_forget_named() -> Result<()> {
    unlocked("dev:save-ai-suggest-cache", (), || {
        naming_batch::forget_named();
        Ok(())
    })
}

/// Sorts out Mods the market has already and Mods without a picture before an upload.
pub fn dev_check_uploads(
    mods: Vec<LocalMod>,
    published: &HashSet<String>,
    progress: impl Fn(usize, &LocalMod) + Sync,
) -> Result<UploadCheck> {
    unlocked("dev:list-local-mods", (), || Ok(uploads::check(mods, published, progress)))
}

/// Asks where to save and packs a Mod as a video. Nothing when the dialog was closed.
pub fn dev_export_encrypted_mod(mod_path: &Path, mod_name: &str) -> Result<Option<ExportedMod>> {
    unlocked("dev:export-encrypted-mod", json!({ "modPath": mod_path, "modName": mod_name }), || {
        export::export_encrypted_mod(mod_path, mod_name)
    })
}

pub fn dev_save_ai_tags(game_id: &str, character_name: &str, mod_name: &str, tags: SuggestedTags) -> Result<()> {
    unlocked("dev:save-ai-tags", json!({ "gameId": game_id, "characterName": character_name, "modName": mod_name }), || {
        tags::save_suggested_tags(game_id, character_name, mod_name, tags)
    })
}

pub fn dev_save_ai_suggest_cache(mod_path: &Path, suggestions: ModSuggestions) -> Result<()> {
    unlocked("dev:save-ai-suggest-cache", json!({ "modPath": mod_path }), || {
        ai::save_suggestions(mod_path, suggestions)
    })
}

pub fn dev_load_ai_suggest_cache(mod_path: &Path) -> Result<Option<ModSuggestions>> {
    unlocked("dev:load-ai-suggest-cache", json!({ "modPath": mod_path }), || Ok(ai::suggestions(mod_path)))
}
