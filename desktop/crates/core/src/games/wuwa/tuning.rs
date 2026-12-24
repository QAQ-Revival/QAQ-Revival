//! Presets for the distance at which characters are simplified and for texture streaming, and the
//! import of a `DeviceProfiles.ini`.
//!
//! Every change is recorded in `game-settings-backups/wuthering-waves/latest.json` with the files
//! as they were, so the last one can be undone.

use crate::prelude::*;

/// From this camera angle on, characters switch to a simplified mesh that Mods do not replace.
pub const FOV: &str = "r.Kuro.SkeletalMesh.DistanceLODBaseFOV";
pub const BASE_FOV: f64 = 165.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    Default,
    Community36,
    StableTextures,
    Legacy2024,
    /// The user's own `DeviceProfiles.ini`; see `import_device_profile`.
    DeviceProfile,
    /// Values none of the presets sets.
    Custom,
    /// Only in records: the change that undid another one.
    Restore,
}

/// A preset the page offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetInfo {
    pub id: Preset,
    pub name: String,
    pub description: String,
}

/// The values in the game's files now. `NaN` stands for text that is not a number.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TuningValues {
    pub fov: Option<f64>,
    pub distance: Option<f64>,
    pub fully_load: Option<f64>,
    pub hidden: Option<f64>,
    pub frames: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TuningPaths {
    pub user: PathBuf,
    pub engine: PathBuf,
    pub device: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    /// Names the files as they are. A change is refused when they are no longer the ones shown.
    pub revision: String,
    pub values: TuningValues,
    pub preset: Preset,
    pub presets: Vec<PresetInfo>,
    pub can_restore: bool,
    pub paths: TuningPaths,
    /// What to tell the user after a change.
    pub message: Option<String>,
}

/// The text of an INI file with what is needed to write it back in the same encoding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IniFile {
    pub text: String,
    bom: Vec<u8>,
    wide: bool,
}

impl IniFile {
    /// Reads UTF-8 or UTF-16 LE. No bytes is an empty UTF-8 file.
    pub fn decode(_bytes: Option<&[u8]>) -> Result<Self> {
        todo!()
    }
    /// `text` in this file's encoding.
    pub fn encode(&self, _text: &str) -> Vec<u8> {
        todo!()
    }
}

/// The keys to set in one section. No value takes the key out.
pub type IniSection<'a> = (&'a str, &'a [(&'a str, Option<f64>)]);

/// Sets console variables. Every named key is first taken out of all sections the engine reads
/// them from, so that no older value competes.
pub fn edit_ini(_text: &str, _sections: &[IniSection]) -> String {
    todo!()
}

/// The last value of a key, whatever section it is in.
pub fn ini_value(_text: &str, _key: &str) -> Option<f64> {
    todo!()
}
