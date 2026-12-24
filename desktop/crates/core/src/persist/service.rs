//! Remembering the values of Mod variables for the games of this manager.

use std::sync::OnceLock;

use super::{
    manager::{Host, PersistManager, SourceMod},
    tracking::is_persist_bridge_enabled,
};
use crate::{
    characters::{catalog, directories, libraries, shelves},
    games::settings,
    prelude::*,
};

#[derive(Clone, Debug)]
pub struct PrepareOptions {
    /// Mods that were just installed and have to be read.
    pub dirs: Vec<PathBuf>,
    /// Write the files the loader includes. Off while folders are about to be renamed.
    pub publish: bool,
}

impl Default for PrepareOptions {
    fn default() -> Self {
        Self { dirs: Vec::new(), publish: true }
    }
}

/// Saves what the game wrote since and gets the loader's files ready.
pub fn prepare(game_id: &str, options: PrepareOptions) -> Result<()> {
    manager().prepare(game_id, &options)
}

/// The remembered values of the games in the configuration.
pub(crate) fn manager() -> &'static PersistManager<Games> {
    // It reads scripts by their place in the library.
    libraries::settled();
    static MANAGER: OnceLock<PersistManager<Games>> = OnceLock::new();
    MANAGER.get_or_init(|| PersistManager::new(Games))
}

/// The games and Mods of this manager.
pub(crate) struct Games;

impl Host for Games {
    fn games(&self) -> Vec<GameConfig> {
        config::read(Config::games)
    }
    fn game(&self, game_id: &str) -> Result<GameConfig> {
        settings::settings_game(Some(game_id))
    }
    fn mods_path(&self, game_id: &str) -> Option<PathBuf> {
        settings::mods_path(game_id)
    }
    fn profile(&self) -> PathBuf {
        paths::profile_dir().to_owned()
    }
    fn is_enabled(&self, game_id: &str) -> bool {
        is_persist_bridge_enabled(game_id)
    }
    fn set_enabled(&self, game_id: &str, enabled: bool) -> Result<()> {
        config::update(|config| {
            let mut games: Map<String, Value> = config.get(super::settings::BY_GAME);
            games.insert(game_id.to_owned(), json!({ "enabled": enabled }));
            config.set(super::settings::BY_GAME, games);
            Ok(())
        })
    }
    fn mod_dir(&self, game_id: &str, character_name: &str, mod_name: &str) -> Option<PathBuf> {
        Some(directories::resolve_existing_mod(character_name, mod_name, game_id).ok()??.mod_path)
    }
    fn character_name(&self, game_id: &str, name: &str) -> String {
        catalog::display_name(name, game_id)
    }
    fn describe_source(&self, game_id: &str, mods: &Path, parts: &[&str]) -> SourceMod {
        let sorted = shelves::is_sorted(mods);
        let depth = shelves::mod_depth(parts, sorted);
        let [.., character, folder] = parts.get(..depth).unwrap_or_default() else { return SourceMod::default() };
        let character = if sorted {
            let file = parts.iter().fold(mods.to_path_buf(), |path, part| path.join(part));
            shelves::identify(mods, &file).map(|found| found.name)
        } else {
            Some((*character).to_owned())
        };
        let Some(character) = character.filter(|_| parts.len() > depth) else { return SourceMod::default() };
        SourceMod {
            character_name: Some(self.character_name(game_id, &character)),
            mod_name: Some(super::migration::without_prefixes(folder)),
        }
    }
}
