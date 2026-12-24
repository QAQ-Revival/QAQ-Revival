//! Wuthering Waves: engine tuning, the DX12 add-on and the wish history.

pub mod dx12;
pub mod dx12_components;
pub mod dx12_launch;
pub mod gacha;
pub mod gacha_service;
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

/// `Number(text)`: empty text is zero, and text that is no number `NaN`.
fn number(text: &str) -> f64 {
    let text = text.trim();
    let digits = |prefix: [&str; 2]| prefix.iter().find_map(|prefix| text.strip_prefix(prefix));
    if text.is_empty() {
        0.
    } else if let Some(hex) = digits(["0x", "0X"]) {
        u64::from_str_radix(hex, 16).map_or(f64::NAN, |value| value as f64)
    } else if matches!(text, "Infinity" | "+Infinity") {
        f64::INFINITY
    } else if text == "-Infinity" {
        f64::NEG_INFINITY
    } else if text.bytes().all(|byte| byte.is_ascii_digit() || b"+-.eE".contains(&byte)) {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}
