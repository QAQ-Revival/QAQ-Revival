//! Finding a game on the disk.

use super::{
    definitions::{
        ARKNIGHTS, AZUR_PROMILIA, ENDFIELD, GENSHIN_IMPACT, NEVERNESS, SILVER_PALACE, STAR_RAIL, WUTHERING_WAVES,
        ZENLESS_ZONE_ZERO,
    },
    genshin, neverness, official_launcher, promilia, silver_palace,
};
use crate::{
    prelude::*,
    system::registry::{Hive, Key},
};

/// Drives games are looked for on, the likeliest first.
const DRIVES: [&str; 5] = [r"G:\", r"C:\", r"D:\", r"E:\", r"F:\"];

/// The folder HoYoPlay recorded for a game.
fn hoyoplay_folder(vendor: &str, game: &str) -> Option<PathBuf> {
    Key::open(Hive::CurrentUser, &format!(r"SOFTWARE\{vendor}\HYP\1_1\{game}"))?.path("GameInstallPath")
}

fn on_drives(folders: &[&str]) -> Vec<PathBuf> {
    DRIVES.iter().flat_map(|drive| folders.iter().map(|folder| Path::new(drive).join(folder))).collect()
}

fn star_rail() -> Vec<PathBuf> {
    const NAMES: [&str; 4] = ["Star Rail Game", "Star Rail Games", "Honkai Star Rail Game", "Honkai Star Rail Games"];
    let recorded = [
        ("miHoYo", "hkrpg_cn"),
        ("miHoYo", "hkrpg_global"),
        ("Cognosphere", "hkrpg_global"),
        ("Cognosphere", "hkrpg_os"),
    ];
    let mut folders: Vec<PathBuf> =
        recorded.into_iter().filter_map(|(vendor, game)| hoyoplay_folder(vendor, game)).collect();
    for drive in DRIVES.map(Path::new) {
        for launcher in [r"miHoYo Launcher\games", r"HoYoPlay\games"] {
            folders.extend(NAMES.map(|name| drive.join(launcher).join(name)));
        }
        folders.extend([r"Honkai Star Rail\Games", r"Star Rail\Games"].map(|name| drive.join(name)));
        folders.extend(NAMES.map(|name| drive.join(name)));
        folders.extend(["崩坏星穹铁道", "崩坏：星穹铁道"].map(|name| drive.join(name)));
    }
    for programs in [r"C:\Program Files", r"C:\Program Files (x86)"] {
        folders.extend(NAMES.map(|name| Path::new(programs).join(r"HoYoPlay\games").join(name)));
    }
    folders.into_iter().map(|folder| folder.join("StarRail.exe")).collect()
}

/// Places the game's program may be, the likeliest first. Not every one exists. `None` when the game cannot be
/// looked for.
pub fn game_path_candidates(game_id: &str) -> Option<Vec<PathBuf>> {
    let in_folders =
        |folders: Vec<PathBuf>, program: &str| folders.into_iter().map(|folder| folder.join(program)).collect();
    Some(match game_id {
        ARKNIGHTS => in_folders(
            on_drives(&[r"Hypergryph Launcher\games\Arknights", r"Hypergryph Launcher\games\Arknights Game"]),
            "Arknights.exe",
        ),
        GENSHIN_IMPACT => genshin::catalog::game_path_candidates(
            |key, value| Key::open(Hive::CurrentUser, key.trim_start_matches(r"HKCU\"))?.string(value),
            &[],
        ),
        ENDFIELD => official_launcher::endfield_game_path_candidates(),
        ZENLESS_ZONE_ZERO => {
            let mut folders: Vec<_> = hoyoplay_folder("miHoYo", "nap_cn").into_iter().collect();
            folders.extend(on_drives(&[r"miHoYo Launcher\games\ZenlessZoneZero Game", "ZenlessZoneZero Game"]));
            in_folders(folders, "ZenlessZoneZero.exe")
        }
        WUTHERING_WAVES => in_folders(
            on_drives(&[
                r"Wuthering Waves\Wuthering Waves Game",
                r"Kuro Games\Wuthering Waves\Wuthering Waves Game",
                r"KRInstall\Wuthering Waves\Wuthering Waves Game",
            ]),
            "Wuthering Waves.exe",
        ),
        STAR_RAIL => star_rail(),
        NEVERNESS => neverness::paths::game_path_candidates(),
        SILVER_PALACE => silver_palace::paths::game_path_candidates(),
        AZUR_PROMILIA => promilia::paths::game_path_candidates(),
        _ => return None,
    })
}

/// The path to record for the file a user picked or a search found, nothing when the game cannot start from it. The
/// games the manager starts by itself know their own folders and accept any file of theirs.
pub fn resolve_game_path(game_id: &str, file: &Path) -> Option<PathBuf> {
    match game_id {
        NEVERNESS => neverness::paths::resolve_game_path(file),
        SILVER_PALACE => silver_palace::paths::resolve_game_path(file),
        AZUR_PROMILIA => promilia::paths::resolve_game_path(file),
        _ => Some(file.to_path_buf()),
    }
}
