//! How the actions look at and switch the Mods of this manager.

use anyhow::{Result, bail, ensure};

use super::{ControlResult, EFMR, Environment, Info, PausedMod, Runtime, Switched, has_several_primaries, loader_changed};
use crate::{
    characters::{
        directories::{self, CharacterEntry},
        hidden,
    },
    desktop::notifications,
    games::{
        definitions,
        endfield::{control_pipe::Control, eff_control, efmr_control, efmr_shortcuts::Shortcut, native_settings},
        settings,
    },
    mods::{
        library::{self, ModToggle},
        loaders,
        selection::{ToggleBatch, Toggled},
    },
    overlay::{helper, hotkey_expression::HotkeyPayload, window},
    persist::tracking,
    support::{
        dialogs::{self, Message, MessageKind},
        paths,
    },
};

pub(super) struct Manager;

impl Runtime for Control {
    fn hidden(&self) -> ControlResult<bool> {
        Ok(self.status()?.hidden)
    }
    fn set_hidden(&self, hidden: bool) -> ControlResult<bool> {
        Ok(Control::set_hidden(self, hidden)?.hidden)
    }
}

impl Manager {
    /// The enabled Mods of a character in the current loader and those beside it. A parked primary
    /// loader's Mods are listed on the Mods page too but are not in the game.
    fn character_mods(&self, game_id: &str, character: &CharacterEntry, owner: Option<&str>) -> Vec<PausedMod> {
        let folders = directories::mod_folders(&character.root, game_id);
        let named = |mod_name: &str, loader: Option<&str>| PausedMod {
            character_name: character.display_name.clone(),
            mod_name: mod_name.to_owned(),
            loader: loader.map(str::to_owned),
        };
        let taken = folders.iter().map(|folder| folder.mod_name.clone());
        let others = loaders::companion_mods(game_id, &character.display_name, Some(&character.root), taken);
        let own = folders.iter().filter(|folder| folder.enabled).map(|folder| named(&folder.mod_name, owner));
        own.chain(
            others
                .iter()
                .filter(|other| other.item.enabled && !other.parked)
                .map(|other| named(&other.name, owner.map(|_| other.loader_id.as_str()))),
        )
        .collect()
    }
}

/// How one Mod was addressed.
enum Addressed {
    Done,
    Missing,
    /// Renamed as part of the batch.
    Switched(Toggled),
}

impl Environment for Manager {
    type Runtime = Control;

    fn inspect(&self, game_id: &str) -> Info {
        let loader = settings::primary_loader(game_id);
        let mut info = Info {
            loader_id: loader.map(|loader| loader.id.to_owned()),
            keeps_state: game_id == definitions::ARKNIGHTS
                || definitions::is_pak_game(game_id)
                || tracking::is_persist_bridge_enabled(game_id),
            ..Default::default()
        };
        if let Some(root) = loader.filter(|loader| loader.id == EFMR).and_then(|loader| loader.data_root) {
            let root = paths::data_root().join(root);
            let options = native_settings::saved_shortcuts(&root);
            info.keeps_state = true;
            info.mods_key = (!options.read_only).then(|| options.shortcut(Shortcut::ModsKey).map(str::to_owned)).flatten();
            info.running = efmr_control::SPEC.game_process(&root).is_some();
        }
        info
    }

    fn enabled_mods(&self, game_id: &str, character_name: Option<&str>) -> Result<Vec<PausedMod>> {
        let owner = has_several_primaries(game_id).then(|| settings::primary_loader(game_id)).flatten();
        let characters = match character_name {
            Some(name) => directories::resolve_character_entry(name, game_id).into_iter().collect(),
            None => {
                let mut entries =
                    directories::list_character_directories(&settings::configured_mods_path(game_id)?, game_id);
                // A hidden character's Mods cannot be switched on again, so they are left as they are.
                entries.retain(|entry| !hidden::is_character_hidden(&entry.display_name, game_id));
                entries
            }
        };
        Ok(characters.iter().flat_map(|entry| self.character_mods(game_id, entry, owner.map(|owner| owner.id))).collect())
    }

    fn set_mods(&self, game_id: &str, mods: &[PausedMod], enable: bool, owner: Option<&str>) -> Result<Switched> {
        let mut batch = ToggleBatch::default();
        let (mut switched, mut renamed, mut companion_changed) = (Switched::default(), Vec::new(), false);
        let mut address = |item: &PausedMod, batch: &mut ToggleBatch| -> Result<Addressed> {
            let root = directories::resolve_character_path(&item.character_name, game_id);
            let route = loaders::route(game_id, &item.character_name, &item.mod_name, root.as_deref());
            let found = route.as_ref().map(|route| route.loader_id.as_str()).or(owner);
            let parked = route
                .as_ref()
                .is_some_and(|route| definitions::game_loader(game_id, &route.loader_id).is_some_and(|loader| loader.primary));
            ensure!(!parked && (item.loader.is_none() || item.loader.as_deref() == found), t!("mods.presets.quickMoved"));
            if let Some(route) = route {
                if route.item.enabled != enable {
                    route.service.set_character_mod_enabled(&route.item, enable)?;
                    companion_changed = true;
                }
                return Ok(Addressed::Done);
            }
            let disabled = format!("{}{}", definitions::DISABLED_PREFIX, item.mod_name);
            let exists = root.is_some_and(|root| {
                [&item.mod_name, &disabled].iter().any(|name| directories::mod_folder_path(&root, name, game_id).exists())
            });
            if !exists {
                return Ok(Addressed::Missing);
            }
            // Arknights reloads when the batch is committed; every other game once from the caller.
            let toggle = ModToggle {
                game_id: game_id.to_owned(),
                character_name: item.character_name.clone(),
                mod_name: item.mod_name.clone(),
                enable,
                auto_reload: game_id == definitions::ARKNIGHTS,
            };
            library::apply_mod_toggle(&toggle, Some(batch)).map(Addressed::Switched)
        };
        for item in mods {
            if owner.is_some() && settings::primary_loader(game_id).map(|loader| loader.id) != owner {
                bail!(loader_changed());
            }
            match address(item, &mut batch) {
                Ok(Addressed::Done) => switched.done.push(item.clone()),
                Ok(Addressed::Missing) => switched.missing.push(item.clone()),
                Ok(Addressed::Switched(result)) => renamed.push((item.clone(), result)),
                Err(error) => switched.failed.push((item.clone(), error)),
            }
        }
        library::commit_toggle_batch(&mut batch)?;
        for (item, result) in renamed {
            match batch.finish(result) {
                Ok(_) => switched.done.push(item),
                Err(error) => switched.failed.push((item, error)),
            }
        }
        if companion_changed {
            notifications::notify_all_mods_changed(notifications::ALL_CHARACTERS, game_id);
        }
        Ok(switched)
    }

    fn reload(&self, game_id: &str) -> Result<()> {
        if game_id != definitions::ARKNIGHTS {
            helper::trigger_reload_after(Some(game_id), &window::hand_focus_to_game)?;
        }
        Ok(())
    }

    fn press_key(&self, key: &str) -> Result<()> {
        // It has the same key code as the other Enter, which the game would take it for.
        ensure!(key != "NUMPAD_ENTER", t!("settings.efmrKeys.manualEnter"));
        window::hand_focus_to_game();
        helper::apply_hotkey(&HotkeyPayload::from_expression(&native_settings::helper_token(&key.to_lowercase())))
    }

    fn control(&self, game_id: &str) -> Option<Control> {
        efmr_control::control_for(game_id)
    }

    fn companion(&self, game_id: &str) -> Option<Control> {
        eff_control::control_for(game_id)
    }

    fn confirm_owner(&self, loader: &str, mods: &[PausedMod]) -> bool {
        let mut names: Vec<_> =
            mods.iter().take(8).map(|item| format!("{} / {}", item.character_name, item.mod_name)).collect();
        if mods.len() > names.len() {
            names.push("…".to_owned());
        }
        dialogs::show(Message {
            kind: MessageKind::Warning,
            message: t!("mods.presets.quickConfirm", loader = loader, count = mods.len()),
            detail: names.join("\n"),
            buttons: vec![t!("common.actions.cancel"), t!("mods.presets.quickRestore", loader = loader)],
            ..Default::default()
        }) == 1
    }

    fn now(&self) -> String {
        chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }
}
