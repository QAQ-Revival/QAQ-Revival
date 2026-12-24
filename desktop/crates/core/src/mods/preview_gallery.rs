//! The pictures of a Mod and the one its card shows.
//!
//! A choice is kept in the store, never in the Mod's folder. Pasted and generated pictures are
//! kept in the store as well and shown as [`ImageSource::Mod`].

use crate::{characters::images::ImageSource, prelude::*};

/// The id of the picture kept in the store.
pub const CUSTOM: &str = ":custom";
/// Where older managers kept the choice, inside the Mod.
pub const STATE_FILE: &str = ".qaqr-preview.json";

/// Where the choice of a Mod is, for loaders that check the files beside their Mods.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewOptions {
    /// Read instead of [`STATE_FILE`] in the Mod's folder.
    pub state_file: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewImage {
    /// The path below the Mod with forward slashes, or [`CUSTOM`].
    pub id: String,
    pub image: ImageSource,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gallery {
    pub images: Vec<PreviewImage>,
    /// The id of the shown picture.
    pub selected: Option<String>,
}

impl Gallery {
    pub fn selected_image(&self) -> Option<&ImageSource> {
        let selected = self.selected.as_deref()?;
        self.images.iter().find(|image| image.id == selected).map(|image| &image.image)
    }
}

/// A picture kept in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredImage {
    /// `png`, `jpeg`, `webp`, `gif` or `bmp`.
    pub format: String,
    pub bytes: Vec<u8>,
}

/// The file behind a picture id, when it is a picture inside the Mod reached without links.
pub fn image_path(_root: &Path, _id: &str) -> Option<PathBuf> {
    todo!()
}

/// The bytes behind an [`ImageSource::Mod`], by the owner it names.
pub fn stored_image(_owner: &str) -> Result<Option<StoredImage>> {
    todo!()
}

/// Keeps a picture for a Mod and chooses it. `extension` is `png`, `.jpg` and so on.
/// `arknights_preview` is the revision of a picture the manager drew itself.
pub fn set_custom_image(_root: &Path, _bytes: &[u8], _extension: &str, _arknights_preview: Option<f64>) -> Result<ImageSource> {
    todo!()
}

/// Copies the chosen picture to another Mod, which may not have the file it came from. Pictures
/// the manager drew stay with the Mod they show.
pub fn copy_selected_image(_root: &Path, _destination: &Path) -> Result<()> {
    todo!()
}

/// True when a user of an older manager chose this picture.
pub fn has_legacy_choice(_root: &Path, _selection: Option<&str>) -> bool {
    todo!()
}

/// The picture of a card: the choice, or the first one at the top of the Mod's folder. It never
/// reads the pictures themselves.
pub fn find_preview_image(_root: &Path, _options: &PreviewOptions) -> Option<ImageSource> {
    todo!()
}

/// Every picture of a Mod, for its details.
pub fn list_images(_root: &Path, _options: &PreviewOptions) -> Gallery {
    todo!()
}

pub fn select_image(_root: &Path, _id: &str) -> Result<ImageSource> {
    todo!()
}
