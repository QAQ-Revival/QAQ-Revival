//! What the launch button says and offers.

use crate::{
    games::{definitions, launch::LaunchRequest, settings::GameInfo},
    install::mi_forks::RuntimeBackend,
    prelude::*,
    view::loaders::{self, LaunchLoaders},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchOption {
    pub request: LaunchRequest,
    pub label: String,
    pub hint: String,
}

/// The ways to start a game: with what is on, and with the publisher's launcher.
pub fn options(game: &GameInfo) -> [LaunchOption; 2] {
    let (label, hint) = direct(game);
    [
        LaunchOption { request: LaunchRequest::Direct, label, hint },
        LaunchOption {
            request: LaunchRequest::Official,
            label: t!("games.launch.official"),
            hint: t!("games.launch.officialHint"),
        },
    ]
}

fn direct(game: &GameInfo) -> (String, String) {
    let on = LaunchLoaders::new(game);
    let hint = t!("games.launch.directHint");
    if on.primary_off {
        return match on.labels.is_empty() {
            true => (t!("games.launch.plain"), t!("games.launch.plainHint")),
            false => {
                (t!("games.launch.loaders", loaders = on.labels), t!("games.launch.loadersHint", loaders = on.labels))
            }
        };
    }
    let (label, hint) = match game.id.as_str() {
        definitions::ENDFIELD if game.primary_loader.as_deref() == Some("efmr") => {
            (t!("games.launch.efmr"), t!("games.launch.efmrHint"))
        }
        definitions::ENDFIELD if game.efmi_backend == Some(RuntimeBackend::Vulkan) => {
            (t!("games.launch.vulkanBridge"), t!("settings.efmiVulkan.vulkanHint"))
        }
        "wuthering-waves" if game.wuwa_dx12_enabled => (t!("games.launch.dx12"), t!("games.launch.dx12Hint")),
        definitions::ENDFIELD | "wuthering-waves" | "genshin-impact" | "zzz" | "honkai-star-rail" => {
            (t!("games.launch.dx11"), hint)
        }
        "azur-promilia" => (t!("games.launch.apmi"), t!("games.launch.apmiHint")),
        _ if loaders::uses_pak(game) => (t!("games.launch.pak"), t!("games.launch.pakHint")),
        _ => (t!("games.launch.mod"), hint),
    };
    match on.count > 1 {
        true => (label, t!("games.launch.loadersHint", loaders = on.labels)),
        false => (label, hint),
    }
}

fn key(game_id: &str) -> String {
    format!("qaqm.lastLaunchMode.{game_id}")
}

/// The way the game was started last. One the game no longer has, such as `XXMI`, counts as the first.
pub fn preferred(game_id: &str) -> LaunchRequest {
    match prefs::get(&key(game_id)).as_deref() {
        Some("OFFICIAL") => LaunchRequest::Official,
        _ => LaunchRequest::Direct,
    }
}

pub fn remember(game_id: &str, request: LaunchRequest) {
    prefs::set(&key(game_id), if request == LaunchRequest::Official { "OFFICIAL" } else { "DIRECT" });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::loaders::tests::loader;

    #[test]
    fn the_button_names_what_a_start_loads() {
        let game = |loaders| GameInfo {
            id: definitions::ENDFIELD.into(),
            primary_loader: Some("efmr".into()),
            mod_loaders: loaders,
            ..Default::default()
        };
        let direct = |loaders| direct(&game(loaders)).0;
        assert_eq!(direct(vec![loader("efmr", true, true), loader("eff", false, false)]), t!("games.launch.efmr"));
        let only_eff = direct(vec![loader("efmr", true, false), loader("eff", false, true)]);
        assert_eq!(only_eff, t!("games.launch.loaders", loaders = "EFF"));
        assert_eq!(direct(vec![loader("efmr", true, false), loader("eff", false, false)]), t!("games.launch.plain"));
    }
}
