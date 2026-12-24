//! Switches the loader applies when the manager starts the game. Each one is stored on the
//! Arknights entry of the configuration and needs a capability of the tools.

use crate::prelude::*;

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

    const fn argument(self) -> Option<&'static str> {
        match self {
            Self::OriginalHd => None,
            Self::Window => Some("--resizable-window"),
            Self::Mouse => Some("--coalesce-mouse"),
        }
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

pub fn status(_option: LaunchOption) -> Result<LaunchOptionStatus> {
    todo!()
}

/// `game_path` is the one the page showed; the change is refused when it is another by now.
pub fn set_enabled(_option: LaunchOption, _enabled: bool, _game_path: &Path) -> Result<LaunchOptionStatus> {
    todo!()
}

/// The loader's argument for an option that is on. Fails when the tools cannot do it.
pub fn argument(option: LaunchOption) -> Result<Option<&'static str>> {
    let _ = option.argument();
    todo!()
}
