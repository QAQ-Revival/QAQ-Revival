//! Aurora (https://github.com/Daturaxoxo/Aurora), the loader Pak Mods run on. Its licence allows neither repackaging
//! nor taking the engine out of it, so the manager starts the copy the player installed and ships none.

use std::{env, io};

use crate::{games::installed_programs, json_store, prelude::*};

pub const PAGE: &str = "https://github.com/Daturaxoxo/Aurora/releases/latest";
pub const EXECUTABLE: &str = "Aurora.exe";

/// The installer records its folder; a portable copy has to be picked.
pub fn find() -> Option<PathBuf> {
    installed_programs::install_folder("Aurora").map(|folder| folder.join(EXECUTABLE)).filter(|file| file.is_file())
}

/// Makes Aurora's quick start run a game. That start opens no window; it runs the game Aurora has selected, from the
/// folder it has on record, so both are set beforehand. Nothing else in its settings changes, and it need never have
/// been opened. Not to be called while Aurora runs: it keeps its settings in memory.
///
/// `game` is what Aurora calls the game.
pub fn select_game(game: &str, root: &Path) -> Result<()> {
    select_game_in(Path::new(&env::var_os("APPDATA").unwrap_or_default()), game, root)
}

fn select_game_in(app_data: &Path, game: &str, root: &Path) -> Result<()> {
    let file = app_data.join(r"Aurora\UserData\config.json");
    // A file that is there but cannot be read holds the player's settings.
    let mut config = match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str::<Map<String, Value>>(&text).with_context(|| file.display().to_string())?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Map::new(),
        Err(error) => return Err(error).with_context(|| file.display().to_string()),
    };
    let object = |value: Option<Value>| match value {
        Some(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    let mut games = object(config.get("games").cloned());
    let mut profile = object(games.get(game).cloned());
    let path = Value::from(root.to_string_lossy());
    if config.get("selected_game").and_then(Value::as_str) == Some(game) && profile.get("game_path") == Some(&path) {
        return Ok(());
    }
    profile.insert("game_path".into(), path);
    games.insert(game.into(), profile.into());
    config.insert("selected_game".into(), game.into());
    config.insert("games".into(), games.into());
    json_store::write_pretty(&file, &config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn aurora_is_given_the_game_without_losing_any_other_setting() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(r"Aurora\UserData\config.json");
        select_game_in(folder.path(), "sp", Path::new("D:/SP")).unwrap();
        assert_eq!(json_store::read::<Value>(&file).unwrap()["selected_game"], "sp");

        let theirs = json!({ "theme": "light", "selected_game": "nte",
            "games": { "nte": { "game_path": "N" }, "sp": { "engine_method": 2 } } });
        fs::write(&file, theirs.to_string()).unwrap();
        select_game_in(folder.path(), "sp", Path::new("D:/SP")).unwrap();
        assert_eq!(
            json_store::read::<Value>(&file).unwrap(),
            json!({ "theme": "light", "selected_game": "sp",
                "games": { "nte": { "game_path": "N" }, "sp": { "engine_method": 2, "game_path": "D:/SP" } } })
        );

        fs::write(&file, "{broken").unwrap();
        assert!(select_game_in(folder.path(), "sp", Path::new("D:/SP")).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{broken");
    }
}
