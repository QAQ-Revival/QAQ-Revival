//! The switch of each game, `persistBridgeByGame`.

use crate::prelude::*;

pub(super) const BY_GAME: &str = "persistBridgeByGame";
const VERSION: &str = "persistBridgeSettingsVersion";

/// The old switch applied to every game. Copies it to each game once; games added later start
/// off. True when something changed.
pub fn migrate_persist_settings(config: &mut Config) -> bool {
    let before = (config.value(BY_GAME).clone(), config.value(VERSION).clone());
    let mut games: Map<String, Value> = config.get(BY_GAME);
    let enabled = before.1 != 1 && config.flag("persistBridgeEnabled", false);
    for game in config.games() {
        if !games.get(&game.id()).is_some_and(|entry| entry["enabled"].is_boolean()) {
            games.insert(game.id(), json!({ "enabled": enabled }));
        }
    }
    config.set(BY_GAME, games);
    if before.1 != 1 {
        config.set(VERSION, 1);
    }
    before != (config.value(BY_GAME).clone(), config.value(VERSION).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_switch_goes_to_every_game_once() {
        for enabled in [true, false] {
            let Value::Object(fields) = json!({
                "persistBridgeEnabled": enabled, "games": [{ "id": "a" }, { "id": "b" }],
                "persistBridgeByGame": { "b": { "enabled": !enabled } },
            }) else {
                unreachable!()
            };
            let mut config = Config(fields);
            assert!(migrate_persist_settings(&mut config));
            let switches = json!({ "b": { "enabled": !enabled }, "a": { "enabled": enabled } });
            assert_eq!(config.value(BY_GAME), &switches);
            assert!(!migrate_persist_settings(&mut config));
            config.set("games", json!([{ "id": "a" }, { "id": "b" }, { "id": "new" }]));
            assert!(migrate_persist_settings(&mut config));
            assert_eq!(config.value(BY_GAME)["new"], json!({ "enabled": false }));
        }
    }
}
