//! Reads the texture headers of a game's Mods and estimates what the referenced ones take on the
//! graphics card. Nothing here writes.

use std::time::SystemTime;

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// The Mods that load at the next launch.
    #[default]
    Enabled,
    All,
}

/// The kinds of change the user can switch off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Steps {
    pub compress: bool,
    pub downscale: bool,
    pub mips: bool,
}

impl Default for Steps {
    fn default() -> Self {
        Self { compress: true, downscale: true, mips: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureKind {
    Dds,
    Png,
    Jpg,
}

/// Why a texture is marked, `settings.textures.flags.<name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flag {
    Huge,
    NoMips,
    Uncompressed,
    Oversized,
}

impl Flag {
    pub const ALL: [Self; 4] = [Self::Huge, Self::NoMips, Self::Uncompressed, Self::Oversized];
    pub fn label(self) -> String {
        todo!()
    }
}

/// Why a texture is not converted, `settings.textures.reasons.<name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    NothingToDo,
    NotDds,
    Layered,
    Precision,
    BlockSize,
    UnsupportedFormat,
    Truncated,
    Uncertain,
    Unreferenced,
    Pinned,
    DataUse,
    DataName,
    Unused,
    ReplacementPackage,
}

impl Reason {
    pub fn label(self) -> String {
        todo!()
    }
}

/// What a conversion produces. `format` is the DXGI name without its prefix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
}

/// What becomes of a texture with a choice of steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Nothing when it stays as it is.
    pub plan: Option<Plan>,
    /// Bytes less on the graphics card, negative when added mip levels cost more than is saved.
    pub saving: i64,
    pub reason: Option<Reason>,
}

/// What a file name says a texture is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Color,
    Normal,
    Material,
}

#[derive(Clone, Debug)]
pub struct Texture {
    pub path: PathBuf,
    /// The path inside the Mod.
    pub relative: String,
    pub loader: String,
    pub loader_label: String,
    pub character: String,
    /// The folder of the Mod.
    pub mod_name: String,
    pub mod_enabled: bool,
    pub kind: TextureKind,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    /// Nothing for a DDS format we do not know.
    pub format: Option<&'static str>,
    pub layered: bool,
    pub size: u64,
    pub modified: SystemTime,
    /// Counted in the estimate: something that loads uses it.
    pub counted: bool,
    pub role: Role,
    /// Bytes once loaded.
    pub vram: u64,
    pub flags: Vec<Flag>,
    pub blocked: Option<Reason>,
}

impl Texture {
    pub fn outcome(&self, _steps: Steps) -> Outcome {
        todo!()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub files: usize,
    pub counted: usize,
    pub vram: u64,
    pub disk: u64,
    pub uncounted: usize,
    pub uncounted_disk: u64,
    pub flagged: usize,
    /// What converting every convertible texture would free.
    pub saving: i64,
    pub optimizable: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    pub unreadable: usize,
    pub malformed: usize,
    pub unsupported: usize,
}

impl Problems {
    pub fn total(&self) -> usize {
        self.unreadable + self.malformed + self.unsupported
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterUse {
    pub character: String,
    pub vram: u64,
    pub files: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModUse {
    pub loader: String,
    pub loader_label: String,
    pub character: String,
    pub mod_name: String,
    pub vram: u64,
    pub files: usize,
}
