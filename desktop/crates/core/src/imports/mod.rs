//! Bringing Mods into the library.
//!
//! An import from the interface runs in four steps: [`batch_scan`] lists what the chosen files
//! hold, [`plan`] turns the choices made in that list into items, [`batch::Preparation`] unpacks
//! them and asks for passwords, and [`batch::install`] files the result. [`local`] is the short
//! way for a source that is known to be one Mod or one integrated pack.

pub mod arknights_labels;
pub mod batch;
pub mod batch_scan;
mod folder;
pub mod integrated;
pub mod local;
pub mod plan;
pub mod shared_namespaces;
pub mod stage;
pub mod target;

use crate::{mods::appearance::AppearanceTarget, prelude::*};

pub use crate::{
    desktop::notifications::ALL_CHARACTERS,
    games::arknights::{layout::ModName, service::SkippedVersion},
    install::managed::ManagedTarget,
};

/// The character of Mods nothing else is known about. It is a folder name, not a text.
pub const OTHER_CHARACTER: &str = "其他";
/// The name of an integrated pack in results. It is stored in logs and histories, not a text.
pub const INTEGRATED_NAME: &str = "整合包";

/// What one source becomes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportMode {
    #[default]
    Single,
    /// Every folder inside is a Mod of the same character.
    Multiple,
    /// A whole `Mods` folder with a folder per character.
    Integrated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportKind {
    /// An archive or a resource file, named by its extension.
    #[default]
    File,
    /// A Mod disguised as a file without an extension.
    Disguised,
    Folder,
    /// A folder that can be read in several ways, see [`ImportItem::plan`].
    FolderPlan,
    IntegratedPackage,
    /// The folder around loose Unreal packages.
    PakFolder,
}

/// How much an integrated pack holds. All zero when it was recognised but not counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntegratedCounts {
    pub characters: usize,
    pub mods: usize,
    /// Mods and loose files: the steps of installing it.
    pub items: usize,
}

/// Something found by a scan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImportItem {
    pub name: String,
    pub path: PathBuf,
    pub kind: ImportKind,
    pub selected: bool,
    /// Whether the file is a disguised Mod. Nothing when the scan did not look.
    pub disguised: Option<bool>,
    pub file_size: u64,
    /// Too large to unpack here; the user has to do it first.
    pub large_archive: bool,
    /// The chosen Mod loader, empty for the one that fits.
    pub loader: String,
    pub mode: ImportMode,
    /// The scanned folder this item was taken from, and where in it the item is.
    pub plan_root: Option<PathBuf>,
    pub relative_path: String,
    /// Where the item comes from, for the interface.
    pub display_path: String,
    /// Present when the source holds a whole library.
    pub integrated: Option<IntegratedCounts>,
    /// The folder names fit a library as well as a single Mod.
    pub integrated_ambiguous: bool,
    /// The folders that could be Mods of their own. Empty when it is one Mod.
    pub multi_mods: Vec<String>,
    /// Present for a loader package or a repair program instead of a Mod.
    pub managed: Option<ManagedTarget>,
    pub plan: Option<Box<ImportPlan>>,
    /// The chosen entries of the plan, by index.
    pub split_option: Option<usize>,
    pub integrated_option: Option<usize>,
}

/// The ways one folder can be read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImportPlan {
    pub root: PathBuf,
    pub root_name: String,
    pub whole: ImportItem,
    pub default_mode: ImportMode,
    /// The folders of each level, outermost first.
    pub split_options: Vec<SplitOption>,
    pub default_split: Option<usize>,
    pub integrated_options: Vec<IntegratedOption>,
    pub default_integrated: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SplitOption {
    pub label: String,
    pub path_label: String,
    pub description: String,
    pub items: Vec<ImportItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntegratedOption {
    pub label: String,
    pub path_label: String,
    pub description: String,
    pub item: ImportItem,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreparedStatus {
    #[default]
    Ready,
    /// The archive needs a password, or the given one is wrong.
    NeedsPassword,
    /// An ordinary video, or an archive the user left locked.
    Skipped,
    /// The archive is too large to unpack here.
    TooLarge,
    Failed,
}

/// An item after its archive was unpacked and looked into.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreparedImport {
    pub source: PathBuf,
    /// The unpacked copy. Nothing for a folder, which is read where it is.
    pub prepared: Option<PathBuf>,
    /// The Mod's name as the package gives it.
    pub name: String,
    pub status: PreparedStatus,
    pub error: Option<String>,
    pub integrated: Option<IntegratedCounts>,
    pub integrated_ambiguous: bool,
    pub multi_mods: Vec<String>,
    pub managed: Option<ManagedTarget>,
}

/// One Mod or pack to install, as the review leaves it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImportRequest {
    pub source: PathBuf,
    pub prepared: Option<PathBuf>,
    pub character_name: String,
    pub mod_name: String,
    pub loader: String,
    pub mode: ImportMode,
    pub plan_root: Option<PathBuf>,
    /// The outfit the user chose. Without one the Mod's name decides.
    pub appearance_section_id: Option<String>,
    pub character_skin_id: Option<String>,
    pub disguised: Option<bool>,
    /// Steps the install will take, for the progress before it is known better.
    pub steps: usize,
}

/// One Mod of a source that was installed as several.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledMod {
    pub character_name: String,
    pub mod_name: String,
    pub target_path: PathBuf,
    /// The loader that took the Mod over, when that is not the one in use.
    pub framework: Option<String>,
    pub appearance_section_id: Option<String>,
}

/// The outcome for one source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImportResult {
    pub success: bool,
    pub error: Option<String>,
    pub character_name: String,
    pub mod_name: String,
    /// `d3d`, `pak`, `m4a`, `integrated`, or the id of the loader that took the Mod over.
    pub mod_mode: String,
    pub framework: Option<String>,
    pub target_path: Option<PathBuf>,
    pub appearance_section_id: Option<String>,
    /// Installed under another name because `duplicate_of` was taken.
    pub duplicate_of: Option<String>,
    pub integrated_package: bool,
    /// The scripts several Mods of one folder share, installed as one more Mod.
    pub shared_namespace: bool,
    pub multiple_mods: bool,
    pub mod_count: usize,
    pub character_count: usize,
    pub affected_characters: Vec<String>,
    pub installed_mod_dirs: Vec<PathBuf>,
    /// Those of `installed_mod_dirs` that are in the library of the loader in use.
    pub primary_mod_dirs: Vec<PathBuf>,
    pub installed_mods: Vec<InstalledMod>,
    /// Everything was already there and nothing was added.
    pub skipped: bool,
    /// The Arknights versions the source became.
    pub versions: Vec<ModName>,
    pub unavailable_versions: Vec<ModName>,
    pub skipped_versions: Vec<SkippedVersion>,
}

impl Default for ImportItem {
    fn default() -> Self {
        Self {
            name: String::new(),
            path: PathBuf::new(),
            kind: ImportKind::default(),
            selected: true,
            disguised: None,
            file_size: 0,
            large_archive: false,
            loader: String::new(),
            mode: ImportMode::default(),
            plan_root: None,
            relative_path: String::new(),
            display_path: String::new(),
            integrated: None,
            integrated_ambiguous: false,
            multi_mods: Vec::new(),
            managed: None,
            plan: None,
            split_option: None,
            integrated_option: None,
        }
    }
}

/// The chosen outfit as Mods are assigned to it.
fn appearance_target(section_id: &Option<String>, skin_id: &Option<String>) -> AppearanceTarget {
    let text = |value: &Option<String>| value.as_deref().unwrap_or_default().trim().to_owned();
    AppearanceTarget { section_id: text(section_id), skin_id: text(skin_id) }
}

/// The text without the first of the prefixes it starts with, in any case.
fn strip_prefix<'a>(text: &'a str, prefixes: &[&str]) -> &'a str {
    let rest = |prefix: &&str| {
        text.get(..prefix.len()).filter(|start| start.eq_ignore_ascii_case(prefix)).map(|_| &text[prefix.len()..])
    };
    prefixes.iter().find_map(rest).unwrap_or(text)
}
