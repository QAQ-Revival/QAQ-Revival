//! What files that are not Mods are, judged by their names.

use std::sync::LazyLock;

use regex::Regex;

use crate::{games::definitions, prelude::*};

/// What a chosen file or folder is installed as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstallContentType {
    #[default]
    Mod,
    /// Files for the folder of a loader, beside its `Mods`.
    GamePackageUpdate,
    /// A repair program.
    Fixer,
}

impl InstallContentType {
    pub const ALL: [Self; 3] = [Self::Mod, Self::GamePackageUpdate, Self::Fixer];

    /// The choice in the review of an import.
    pub fn label(self) -> String {
        match self {
            Self::Mod => t!("mods.managedInstall.asMod"),
            Self::GamePackageUpdate => t!("mods.managedInstall.updateGamePackage"),
            Self::Fixer => t!("mods.managedInstall.installFixer"),
        }
    }
}

/// The 3DMigoto importers whose packages are recognised by name, and the games they belong to.
pub const IMPORTER_GAMES: [(&str, &str); 5] = [
    ("GIMI", definitions::GENSHIN_IMPACT),
    ("EFMI", definitions::ENDFIELD),
    ("ZZMI", definitions::ZENLESS_ZONE_ZERO),
    ("WWMI", definitions::WUTHERING_WAVES),
    ("SRMI", definitions::STAR_RAIL),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InferredInstall {
    pub content_type: InstallContentType,
    pub game_id: String,
    pub importer: String,
}

/// Whether the token stands alone in a name, between spaces, dots, dashes and underscores.
fn has_token(name: &str, token: &str) -> bool {
    Regex::new(&format!(r"(?i)(?:^|[\s._-]){token}(?:$|[\s._-])")).is_ok_and(|token| token.is_match(name))
}

pub fn infer_from_name(source: &Path, active_game: &str) -> InferredInstall {
    static REPAIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[\s._-])fix(?:er|tool)?(?:$|[\s._-])|修复").unwrap());
    let name = source.file_name().unwrap_or_default().to_string_lossy();
    let archive = ["zip", "rar", "7z", "exe"].iter().any(|kind| {
        source.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(kind))
    });
    let stem = if archive { source.file_stem().unwrap_or_default().to_string_lossy() } else { name };
    if REPAIR.is_match(&stem) {
        let content_type = InstallContentType::Fixer;
        return InferredInstall { content_type, game_id: active_game.into(), importer: String::new() };
    }
    match IMPORTER_GAMES.into_iter().find(|(importer, _)| has_token(&stem, importer)) {
        Some((importer, game_id)) => InferredInstall {
            content_type: InstallContentType::GamePackageUpdate,
            game_id: game_id.into(),
            importer: importer.into(),
        },
        None => InferredInstall { game_id: active_game.into(), ..Default::default() },
    }
}

/// The folder of a loader, given its `Mods` folder.
pub fn package_root(mods: &Path) -> Option<PathBuf> {
    let mods = paths::resolve(mods);
    mods.file_name()?.eq_ignore_ascii_case("mods").then(|| mods.parent().map(Path::to_path_buf)).flatten()
}

/// Whether a relative path leads to the user's Mods or saved states, which no update may touch.
pub fn touches_mods(relative: &Path) -> bool {
    static KEPT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:mods|qaqm|qaqm_cache|d3dx_user\.ini|efmr-user\.ini|qaqm_state_.+\.ini)$").unwrap()
    });
    relative.to_string_lossy().split(['/', '\\']).any(|part| KEPT.is_match(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_are_recognised_by_whole_words() {
        let infer = |name: &str| {
            let found = infer_from_name(Path::new(name), "zzz");
            (found.content_type, found.game_id, found.importer)
        };
        let package = |game: &str, importer: &str| (InstallContentType::GamePackageUpdate, game.into(), importer.into());
        assert_eq!(infer("EFMI-Package-v1.5.zip"), package("endfield", "EFMI"));
        assert_eq!(infer("wwmi"), package("wuthering-waves", "WWMI"));
        assert_eq!(infer("Wuwa_Mod_Fixer.exe").0, InstallContentType::Fixer);
        assert_eq!(infer("鸣潮修复器 v2.7z").0, InstallContentType::Fixer);
        for name in ["Prefix-Encore.zip", "EFMIsh dress.zip", "安可.zip", "fixed.zip"] {
            assert_eq!(infer(name), (InstallContentType::Mod, "zzz".into(), String::new()), "{name}");
        }
    }

    #[test]
    fn what_the_user_keeps_is_never_part_of_an_update() {
        for path in ["Mods/a.ini", r"x\qaqm\y", "d3dx_user.ini", "a/qaqm_state_b1.ini"] {
            assert!(touches_mods(Path::new(path)), "{path}");
        }
        assert!(!touches_mods(Path::new("Core/ModsHelper/main.ini")));
        assert_eq!(package_root(Path::new(r"C:\XXMI\EFMI\mods")), Some(r"C:\XXMI\EFMI".into()));
        assert_eq!(package_root(Path::new(r"C:\XXMI\EFMI")), None);
    }
}
