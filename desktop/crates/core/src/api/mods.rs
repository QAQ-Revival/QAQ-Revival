//! Installed Mods: the list, switching, pictures, names, places.

pub use crate::mods::{
    actions::{MovedMod, ShownPreview},
    appearance::AppearanceTarget,
    conflicts::{CharacterConflicts, Conflict},
    hotkeys::{HOTKEYS_CHANGED, Hotkey, HotkeyAlternative, HotkeyGroup, HotkeysChanged},
    library::{ArchiveInfo, Mod, ModDetails, ModList, ModSwitch},
    loaders::{EffMod, LoaderInfo},
    preview_gallery::{CUSTOM as CUSTOM_PREVIEW, Gallery, PreviewImage},
    selection::{
        BUSY, Confirmed, QueueState, QueuedToggle, ReloadState, TOGGLE_QUEUE_CHANGED, ToggleQueueChanged, ToggleState,
        Toggled,
    },
};
use crate::{
    characters::images::ImageSource,
    mods::{actions, conflicts, library},
    prelude::*,
    support::operation_log::{Operation, choose, observe_as, run},
};

/// The input of an operation on one Mod.
fn on(character_name: &str, mod_name: &str) -> Value {
    json!({ "characterName": character_name, "modName": mod_name })
}

/// A character's Mods over all loaders of the current game.
pub fn get_mods(character_name: &str) -> Result<ModList> {
    run("get-mods", character_name, || library::list_mods(character_name))
}

/// The picture of one Mod of the current game.
pub fn mod_cover(character_name: &str, mod_name: &str) -> Result<Option<ImageSource>> {
    library::mod_cover(character_name, mod_name)
}

/// The pictures and keys of a Mod. With `refresh` other windows read its keys again too.
pub fn get_mod_details(character_name: &str, mod_name: &str, refresh: bool, game_id: Option<&str>) -> Result<ModDetails> {
    run("get-mod-details", on(character_name, mod_name), || library::mod_details(character_name, mod_name, refresh, game_id))
}

fn toggled(result: &Toggled) -> Value {
    json!({
        "success": true,
        "alreadyInState": (result.state == ToggleState::AlreadyInState).then_some(true),
        "loader": result.loader,
        "autoReloaded": result.reload.reloaded,
        "reloadError": result.reload.error,
    })
}

/// Switches a Mod as a page or the in-game window (`overlay`) asks. With `displace` the enabled
/// Mods it overlaps give way.
pub fn toggle_mod(character_name: &str, mod_name: &str, enable: bool, overlay: bool, displace: bool) -> Result<Toggled> {
    let input = json!({ "characterName": character_name, "modName": mod_name, "enable": enable });
    observe_as(if overlay { "overlay-toggle-mod" } else { "toggle-mod" }, input, toggled, || {
        library::toggle_mod(character_name, mod_name, enable, overlay, displace)
    })
}

/// Queues all switches at once, in this order, and waits for their batches. One result per switch.
pub fn toggle_mods(character_name: &str, switches: Vec<ModSwitch>, overlay: bool) -> Vec<Result<Toggled>> {
    let operation = Operation::start(if overlay { "overlay-toggle-mod" } else { "toggle-mod" });
    let input = |switch: &ModSwitch| json!({ "characterName": character_name, "modName": switch.mod_name, "enable": switch.enable });
    let inputs: Vec<Value> = switches.iter().map(input).collect();
    let results = library::toggle_mods(character_name, switches, overlay);
    for (input, result) in inputs.iter().zip(&results) {
        operation.note(input, result, toggled);
    }
    results
}

/// Enables the pending Mods of a character in spite of their conflicts.
pub fn confirm_mod_conflicts(character_name: &str, overlay: bool) -> Result<Confirmed> {
    run("confirm-mod-conflicts", json!({ "characterName": character_name }), || {
        library::confirm_mod_conflicts(character_name, overlay)
    })
}

/// The conflicts of one character of the current game, or of every character that has some.
pub fn detect_mod_conflicts(character_name: Option<&str>) -> Result<Vec<CharacterConflicts>> {
    run("detect-mod-conflicts", character_name, || conflicts::detect_mod_conflicts(character_name))
}

/// Pins a Mod to the top of its character's list, or changes it when `pinned` is not given.
/// Returns whether it is pinned now.
pub fn pin_mod(character_name: &str, mod_name: &str, pinned: Option<bool>) -> Result<bool> {
    run("pin-mod", on(character_name, mod_name), || actions::pin_mod(character_name, mod_name, pinned))
}

/// Shows one of a Mod's pictures on its card.
pub fn select_mod_preview(character_name: &str, mod_name: &str, image_id: &str, game_id: Option<&str>) -> Result<ShownPreview> {
    run("select-mod-preview", on(character_name, mod_name), || {
        actions::select_mod_preview(character_name, mod_name, image_id, game_id)
    })
}

/// Gives a Mod a picture from a file.
pub fn set_mod_preview(character_name: &str, mod_name: &str, image: &Path) -> Result<ShownPreview> {
    run("set-mod-preview", on(character_name, mod_name), || actions::set_mod_preview(character_name, mod_name, image))
}

/// Uses a dropped picture that is not a file.
pub fn set_mod_preview_from_data(character_name: &str, mod_name: &str, bytes: Vec<u8>) -> Result<ShownPreview> {
    run("set-mod-preview-from-data", on(character_name, mod_name), || {
        actions::set_mod_preview_from_data(character_name, mod_name, bytes)
    })
}

/// `None` when the clipboard holds no picture.
pub fn set_mod_preview_from_clipboard(character_name: &str, mod_name: &str) -> Result<Option<ShownPreview>> {
    choose("set-mod-preview-from-clipboard", on(character_name, mod_name), || {
        actions::set_mod_preview_from_clipboard(character_name, mod_name)
    })
}

/// Changes the title of a Mod. Its folder keeps its name, which presets and saved variables use,
/// except for Arknights versions. Returns the name to address the Mod with from now on.
pub fn rename_mod(character_name: &str, old_name: &str, new_name: &str) -> Result<String> {
    let input = json!({ "characterName": character_name, "oldName": old_name, "newName": new_name });
    run("rename-mod", input, || actions::rename_mod(character_name, old_name, new_name))
}

/// `target` is the outfit to sort it under; the Mod's name decides without one.
pub fn move_mod_to_character(
    source_character_name: &str,
    mod_name: &str,
    target_character_name: &str,
    target: Option<&AppearanceTarget>,
) -> Result<MovedMod> {
    let input = json!({
        "sourceCharacterName": source_character_name,
        "modName": mod_name,
        "targetCharacterName": target_character_name,
        "sectionId": target.map(|target| &target.section_id),
    });
    let moved = |moved: &MovedMod| json!({ "success": true, "modName": moved.mod_name, "path": moved.path, "sectionId": moved.section_id });
    observe_as("move-mod-to-character", input, moved, || {
        actions::move_mod_to_character(source_character_name, mod_name, target_character_name, target)
    })
}

/// Moves a Mod to the recycle bin. `part_key` guards an Arknights version that holds other
/// parts as well.
pub fn delete_mod(character_name: &str, mod_name: &str, part_key: Option<&str>) -> Result<()> {
    run("delete-mod", on(character_name, mod_name), || actions::delete_mod(character_name, mod_name, part_key))
}
