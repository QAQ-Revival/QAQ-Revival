use crate::prelude::*;

/// The old switch applied to every game. Copies it to each game once; games added later start
/// off. True when something changed.
pub fn migrate_persist_settings(config: &mut Config) -> bool {
    const VERSION: &str = "persistBridgeSettingsVersion";
    const BY_GAME: &str = "persistBridgeByGame";
    let current = config.number(VERSION) == Some(1.);
    let enabled = !current && config.flag("persistBridgeEnabled", false);
    let mut by_game: Map<String, Value> = config.get(BY_GAME);
    let mut changed = !config.value(BY_GAME).is_object();
    for game in config.games() {
        if !by_game.get(&game.id()).is_some_and(|own| own["enabled"].is_boolean()) {
            by_game.insert(game.id(), json!({ "enabled": enabled }));
            changed = true;
        }
    }
    if changed {
        config.set(BY_GAME, by_game);
    }
    if !current {
        config.set(VERSION, 1);
    }
    changed || !current
}
