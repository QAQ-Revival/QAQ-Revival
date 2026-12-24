//! Wuthering Waves: engine tuning, the DX12 add-on and the wish history.

pub mod dx12;
pub mod dx12_components;
pub mod dx12_launch;
pub mod gacha;
pub mod gacha_service;
mod gacha_url;
pub mod service;
pub mod tuning;

use crate::prelude::*;

pub const GAME_ID: &str = "wuthering-waves";
pub const LAUNCHER: &str = "Wuthering Waves.exe";
pub const CLIENT: &str = "Client-Win64-Shipping.exe";

/// The folder with `Wuthering Waves.exe`, found from it or from the client up to five folders below.
pub fn game_root(game_path: &Path) -> Option<PathBuf> {
    game_path.ancestors().skip(1).take(6).find(|folder| folder.join(LAUNCHER).is_file()).map(Path::to_path_buf)
}
