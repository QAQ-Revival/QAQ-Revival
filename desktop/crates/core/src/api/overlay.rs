//! The in-game window and what is set for it. DLSS 5 in the window is
//! [`graphics::get_dlss5`](super::graphics::get_dlss5) and `set_dlss5`.

use crate::{
    characters::directories,
    developer::marked,
    games::{definitions, settings},
    mods::library,
    overlay::{activity, helper, hotkey_translation, keypress, mod_controls, quick_actions, window},
    persist,
    prelude::*,
    presets::service as presets,
};

pub use crate::{
    characters::directories::CharacterSummary,
    games::endfield::controls::{
        ControlGroup, ControlItem, ControlKind, ControlSource, ControlTarget, ControlUse, KeyTrigger, UseKind,
    },
    mods::{
        library::ModList,
        selection::{Confirmed, Toggled},
    },
    overlay::{
        activity::{ActiveMod, Activity, ActivityStatus},
        helper::{Reload, ReloadReport},
        hotkey_expression::HotkeyPayload,
        mod_controls::{ModControls, UsedControl},
        quick_actions::outfits::{Outfit, OutfitAction},
        quick_actions::{PauseMode, QuickOutcome, QuickStatus},
        window::{HotkeyState, ManagerTarget, OPEN_MANAGER_TARGET, SCALE_CHANGED},
    },
    presets::service::{PresetResults, PresetScope},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySettings {
    pub auto_reload_enabled: bool,
    pub preset_auto_reload_enabled: bool,
    pub clickable_hotkeys_enabled: bool,
    pub activity_enabled: bool,
    pub auto_locate_enabled: bool,
    pub overlay_scale: f64,
    pub compatibility_level: u8,
    /// Mod states of the current game are remembered.
    pub persist_bridge_enabled: bool,
}

/// Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlaySettingsUpdate {
    pub auto_reload_enabled: Option<bool>,
    pub preset_auto_reload_enabled: Option<bool>,
    pub clickable_hotkeys_enabled: Option<bool>,
    pub activity_enabled: Option<bool>,
    pub auto_locate_enabled: Option<bool>,
    pub persist_bridge_enabled: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayCharacters {
    pub game_id: String,
    pub characters: Vec<CharacterSummary>,
}

/// A preset that was used from the in-game window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivatedPreset {
    pub results: PresetResults,
    /// Nothing while the setting for it is off.
    pub reload: Option<Reload>,
}

pub fn get_overlay_hotkey() -> HotkeyState {
    window::hotkey()
}

/// Returns the key as it is stored.
pub fn set_overlay_hotkey(hotkey: &str) -> Result<String> {
    operation_log::run("set-overlay-hotkey", hotkey, || window::set_hotkey(hotkey))
}

/// Opens or closes the in-game window. The manager's own window minimizes itself first.
pub fn toggle_overlay_from_ui() {
    window::toggle();
}

/// Closes the in-game window and takes the pin out.
pub fn hide_overlay() {
    window::hide();
}

/// Keeps the in-game window open while another one is used.
pub fn toggle_pin(pinned: bool) {
    window::set_pinned(pinned);
}

pub fn get_settings() -> OverlaySettings {
    let persist_bridge_enabled = persist::tracking::is_persist_bridge_enabled(&settings::active_game_id());
    config::read(|config| OverlaySettings {
        auto_reload_enabled: config.flag("overlayAutoReloadEnabled", false),
        preset_auto_reload_enabled: config.flag("overlayPresetAutoReloadEnabled", false),
        clickable_hotkeys_enabled: config.flag("overlayClickableHotkeysEnabled", false),
        activity_enabled: config.flag("overlayActivityEnabled", true),
        auto_locate_enabled: config.flag("overlayAutoLocateEnabled", true),
        overlay_scale: window::scale(),
        compatibility_level: config::compatibility_level(),
        persist_bridge_enabled,
    })
}

pub fn update_settings(updates: OverlaySettingsUpdate) -> Result<OverlaySettings> {
    operation_log::run("overlay-update-settings", (), || {
        // The one change that can be refused comes first.
        if let Some(enabled) = updates.persist_bridge_enabled {
            persist::service::manager().set_enabled(&settings::active_game_id(), enabled)?;
        }
        let background_keys = keypress::wants_background_keypress();
        config::update(|config| {
            for (name, value) in [
                ("overlayAutoReloadEnabled", updates.auto_reload_enabled),
                ("overlayPresetAutoReloadEnabled", updates.preset_auto_reload_enabled),
                ("overlayClickableHotkeysEnabled", updates.clickable_hotkeys_enabled),
                ("overlayActivityEnabled", updates.activity_enabled),
                ("overlayAutoLocateEnabled", updates.auto_locate_enabled),
            ] {
                if let Some(value) = value {
                    config.set(name, value);
                }
            }
            Ok(())
        })?;
        match updates.activity_enabled {
            Some(true) => activity::prepare(None),
            Some(false) => activity::disable(),
            None => {}
        }
        if keypress::wants_background_keypress() != background_keys {
            keypress::set_background_keypress(!background_keys);
        }
        Ok(get_settings())
    })
}

/// Changes the size of the in-game window. Returns the scale that is used.
pub fn resize_overlay(scale: f64) -> Result<f64> {
    operation_log::run("overlay-resize-window", scale, || window::set_scale(scale))
}

/// The characters of the current game with their Mods counted. Also gets
/// [`get_activity`] ready to tell which of them are on screen.
pub fn get_characters() -> Result<OverlayCharacters> {
    operation_log::run("overlay-get-characters", (), || {
        let game_id = settings::active_game_id();
        let mods = settings::existing_mods_path(&game_id)?;
        let list = directories::read_character_list(&mods, &game_id)?;
        if settings::active_game_id() == game_id && settings::mods_path(&game_id).as_ref() == Some(&mods) {
            activity::prepare(Some(list.entries));
        }
        Ok(OverlayCharacters { game_id, characters: list.characters })
    })
}

pub fn get_activity() -> Activity {
    activity::read()
}

pub fn get_mods(character_name: &str) -> Result<ModList> {
    operation_log::run("overlay-get-mods", character_name, || library::list_mods(character_name))
}

/// Switches a Mod and reloads the game when the settings say so. With `displace` the enabled Mods it
/// overlaps give way.
pub fn toggle_mod(character_name: &str, mod_name: &str, enabled: bool, displace: bool) -> Result<Toggled> {
    super::mods::toggle_mod(character_name, mod_name, enabled, true, displace)
}

/// Enables the Mods that wait for their conflicts to be confirmed.
pub fn confirm_mod_conflicts(character_name: &str) -> Result<Confirmed> {
    super::mods::confirm_mod_conflicts(character_name, true)
}

/// Marks a Mod for publishing, or takes the mark away.
pub fn set_mod_marked(character_name: &str, mod_name: &str, is_marked: bool) -> Result<()> {
    operation_log::run("overlay-set-mod-marked", json!({ "characterName": character_name, "modName": mod_name }), || {
        let game_id = settings::active_game_id();
        let folder = directories::resolve_character_path(character_name, &game_id)
            .with_context(|| t!("backend.overlay.window.characterFolderMissing"))?;
        let disabled = format!("{}{mod_name}", definitions::DISABLED_PREFIX);
        let path = [mod_name, &disabled]
            .map(|name| directories::mod_folder_path(&folder, name, &game_id))
            .into_iter()
            .find(|path| path.exists())
            .with_context(|| t!("backend.developer.export.modFolderMissing"))?;
        if is_marked {
            marked::mark(&game_id, character_name, mod_name, &path, true)
        } else {
            marked::unmark(&game_id, character_name, mod_name, true)
        }
    })
}

/// Reloads the Mods of the running game.
pub fn trigger_reload() -> Result<Reload> {
    operation_log::run("overlay-trigger-reload", (), || helper::trigger_reload(None))
}

/// Presses a Mod's hotkey in the game.
pub fn apply_hotkey(hotkey: &HotkeyPayload) -> Result<()> {
    operation_log::run("overlay-apply-hotkey", (), || {
        // Without background keys the loader hears nothing while the overlay is in front.
        ensure!(
            config::read(|config| config.flag("overlayAutoReloadEnabled", false)),
            t!("backend.overlay.window.autoReloadRequired")
        );
        helper::apply_hotkey(hotkey)
    })
}

/// Shows a Mod in the manager's main window and hides the in-game one.
pub fn open_manager_view(target: ManagerTarget) {
    window::open_manager(target);
}

/// The presets of the current game, the built-in one first.
pub fn get_presets() -> PresetScope {
    let mut scope = presets::load_presets(&settings::active_game_id());
    scope.presets = presets::with_builtin_presets(scope.presets);
    scope
}

/// Uses a preset by its name, and reloads the game when the settings say so.
pub fn activate_preset(name: &str) -> Result<ActivatedPreset> {
    operation_log::run("overlay-activate-preset", name, || {
        let game_id = settings::active_game_id();
        let scope = presets::load_presets(&game_id);
        let preset = presets::find_preset_by_name(&scope, name)
            .with_context(|| t!("backend.overlay.window.presetMissing"))?;
        let results = presets::apply_preset(&preset, &game_id)?;
        let reload = config::read(|config| config.flag("overlayPresetAutoReloadEnabled", false))
            .then(|| helper::trigger_reload(Some(&game_id)))
            .transpose()?;
        // Read again: the preset may have been completed while it was applied.
        let mut scope = presets::load_presets(&game_id);
        scope.active_preset_id = Some(preset.id);
        presets::save_presets(&scope, &game_id)?;
        presets::notify_preset_applied(&game_id);
        Ok(ActivatedPreset { results, reload })
    })
}

/// Asks a running EFMR for its state, which takes a moment.
pub fn get_quick_status() -> Result<QuickStatus> {
    operation_log::run("overlay-quick-status", (), quick_actions::status)
}

/// Saved sets for one EFMR character, independent of team presets.
pub fn outfits(character: &str, action: &OutfitAction) -> Result<Vec<Outfit>> {
    let channel = match action {
        OutfitAction::List => "overlay-outfit-list",
        OutfitAction::Save(_) => "overlay-outfit-save",
        OutfitAction::Wear(_) => "overlay-outfit-wear",
        OutfitAction::Remove(_) => "overlay-outfit-remove",
    };
    operation_log::run(channel, character, || quick_actions::outfits::update(character, action))
}

/// Hides every Mod of the game, or shows them again.
pub fn toggle_quick_pause_all() -> Result<QuickOutcome> {
    operation_log::run("overlay-quick-toggle-all", (), quick_actions::toggle_all)
}

/// Puts a character back in its original look, or gives it its Mods again.
pub fn toggle_quick_character(character_name: &str) -> Result<QuickOutcome> {
    operation_log::run("overlay-quick-toggle-character", character_name, || {
        quick_actions::toggle_character(character_name)
    })
}

/// The menus and keys of the Mods in the running game. The error of a game that does not run has the
/// text for the empty panel.
pub fn get_mod_controls() -> Result<ModControls> {
    operation_log::run("overlay-mod-controls", (), mod_controls::list)
}

pub fn use_mod_control(action: &ControlUse) -> Result<UsedControl> {
    operation_log::run("overlay-mod-control-use", (), || mod_controls::use_control(action))
}

/// Translates the names of hotkeys into Chinese, in their order.
pub fn translate_hotkey_names(names: &[String]) -> Result<Vec<String>> {
    operation_log::run("overlay-translate-hotkey-names", (), || hotkey_translation::translate_names(names))
}
