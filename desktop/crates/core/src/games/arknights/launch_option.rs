//! Switches the loader applies when the manager starts the game. Each one is stored on the
//! Arknights entry of the configuration and needs a capability of the tools.

use super::{GAME, component, files};
use crate::{games::settings, prelude::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LaunchOption {
    OriginalHd,
    Window,
    Mouse,
}

impl LaunchOption {
    pub const ALL: [Self; 3] = [Self::OriginalHd, Self::Window, Self::Mouse];

    /// The field of the game's configuration.
    pub const fn field(self) -> &'static str {
        match self {
            Self::OriginalHd => "arknightsOriginalHD",
            Self::Window => "arknightsResizableWindow",
            Self::Mouse => "arknightsCoalesceMouse",
        }
    }

    pub const fn capability(self) -> &'static str {
        match self {
            Self::OriginalHd => "texture-hd-v1",
            Self::Window => "aspect-window-resize-v1",
            Self::Mouse => "raw-mouse-coalesce-v1",
        }
    }

    /// Where its texts are, `arknights.<name>`.
    const fn name(self) -> &'static str {
        match self {
            Self::OriginalHd => "originalHD",
            Self::Window => "window",
            Self::Mouse => "mouse",
        }
    }

    const fn argument(self) -> Option<&'static str> {
        match self {
            Self::OriginalHd => None,
            Self::Window => Some("--resizable-window"),
            Self::Mouse => Some("--coalesce-mouse"),
        }
    }

    pub fn is_enabled(self) -> bool {
        settings::game(GAME).is_some_and(|game| game.flag(self.field(), false))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptionStatus {
    pub game_path: PathBuf,
    pub enabled: bool,
    pub supported: bool,
    pub game_running: bool,
}

/// `Arknights.exe` as configured, when it is there and no link leads to it.
pub(super) fn configured_game() -> Result<PathBuf> {
    let text = settings::game(GAME).map(|game| game.text("gamePath")).unwrap_or_default();
    let path = PathBuf::from(text.trim());
    let named = path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Arknights.exe"));
    ensure!(path.is_absolute() && named && path.exists(), t!("arknights.errors.gameMissing"));
    files::assert_no_links(&path)?;
    Ok(paths::resolve(path))
}

pub fn status(option: LaunchOption) -> Result<LaunchOptionStatus> {
    let game_path = configured_game()?;
    let supported = component::package()?.has(option.capability());
    let running = component::is_running()?;
    Ok(LaunchOptionStatus { game_path, enabled: option.is_enabled(), supported, game_running: running })
}

/// `game_path` is the one the page showed; the change is refused when it is another by now.
pub fn set_enabled(option: LaunchOption, enabled: bool, game_path: &Path) -> Result<LaunchOptionStatus> {
    let before = status(option)?;
    let same = paths::same(game_path, &before.game_path) && paths::same(configured_game()?, &before.game_path);
    ensure!(game_path.is_absolute() && same, t!("arknights.errors.changed"));
    let text = |name: &str| t!(format!("arknights.{}.{name}", option.name()));
    ensure!(!before.game_running, text("gameRunning"));
    ensure!(!enabled || before.supported, text("unsupported"));
    settings::update_game(GAME, |game| game.set(option.field(), enabled))?;
    Ok(LaunchOptionStatus { enabled, ..before })
}

/// The loader's argument for an option that is on. Fails when the tools cannot do it.
pub fn argument(option: LaunchOption) -> Result<Option<&'static str>> {
    if !option.is_enabled() {
        return Ok(None);
    }
    let supported = component::package()?.has(option.capability());
    ensure!(supported, t!(format!("arknights.{}.unsupported", option.name())));
    Ok(option.argument())
}
