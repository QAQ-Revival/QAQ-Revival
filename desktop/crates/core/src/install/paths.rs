//! What files that are not Mods are, judged by their names.

use crate::prelude::*;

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

/// The importers and the games they belong to.
pub const IMPORTER_GAMES: [(&str, &str); 5] = [
    ("GIMI", "genshin-impact"),
    ("EFMI", "endfield"),
    ("ZZMI", "zzz"),
    ("WWMI", "wuthering-waves"),
    ("SRMI", "honkai-star-rail"),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InferredInstall {
    pub content_type: InstallContentType,
    pub game_id: String,
    pub importer: String,
}

pub fn infer_from_name(_source: &Path, _active_game: &str) -> InferredInstall {
    todo!()
}

/// The folder of a loader, given its `Mods` folder.
pub fn package_root(_mods: &Path) -> Option<PathBuf> {
    todo!()
}

/// Whether a relative path leads to the user's Mods or saved states, which no update may touch.
pub fn touches_mods(_relative: &Path) -> bool {
    todo!()
}
