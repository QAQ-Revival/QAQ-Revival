//! Covers of characters.

use super::{directories::CharacterEntry, inventory::Listings};
use crate::prelude::*;

/// A picture a page can show. Cheap to copy around: the bytes stay where they are until
/// [`ImageSource::load`] reads them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", rename_all_fields = "camelCase")]
pub enum ImageSource {
    /// `version` changes with the contents.
    File { path: PathBuf, version: String },
    /// `cache` is where the picture is, or will be once it was downloaded.
    Remote { url: String, fallbacks: Vec<String>, cache: PathBuf },
    /// The picture a user chose for a Mod, kept in the Mods' database under `owner`.
    Mod { owner: String, version: String },
}

impl ImageSource {
    /// A file on disk, nothing when it is not there.
    pub fn file(path: impl Into<PathBuf>) -> Option<Self> {
        let _: PathBuf = path.into();
        todo!()
    }

    /// A picture of a site characters' pictures may come from, nothing for any other address.
    pub fn remote(url: &str, fallbacks: &[&str]) -> Option<Self> {
        let _ = (url, fallbacks);
        todo!()
    }

    /// The file to read now: a local picture, or a remote one that was downloaded before.
    pub fn local_path(&self) -> Option<PathBuf> {
        todo!()
    }

    /// Makes sure the picture is on disk, downloading it when needed, and returns the file.
    pub fn ensure(&self) -> Result<PathBuf> {
        todo!()
    }

    /// The encoded bytes, downloaded when needed. Works without a writable cache folder.
    pub fn load(&self) -> Result<Vec<u8>> {
        todo!()
    }
}

/// A picture the user chose, from a file or the clipboard.
#[derive(Clone, Debug)]
pub enum NewImage {
    File(PathBuf),
    Bytes { mime: String, bytes: Vec<u8> },
}

/// The folder of all characters' pictures.
pub fn images_dir() -> PathBuf {
    paths::profile_dir().join("images")
}

/// The pictures of one character of a game.
pub fn character_images_dir(character_name: &str, game_id: &str) -> Result<PathBuf> {
    let _ = (character_name, game_id);
    todo!()
}

/// The first `_cover` picture of a folder.
pub fn find_cover_in_dir(folder: &Path) -> Option<PathBuf> {
    let _ = folder;
    todo!()
}

/// `image/png` for `png` or `.png`; an unknown extension counts as JPEG.
pub fn image_mime_type(extension: &str) -> &'static str {
    match extension.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "tif" | "tiff" => "image/tiff",
        _ => "image/jpeg",
    }
}

/// A picture as a `data:` URL, for servers that take one.
pub fn image_data_url(path: &Path) -> Option<String> {
    let _ = path;
    todo!()
}

/// The picture a user gave a character, or one lying in its Mod folder.
pub fn find_character_cover_file(character_name: &str, game_id: &str, known: Option<&CharacterEntry>) -> Option<PathBuf> {
    let _ = (character_name, game_id, known);
    todo!()
}

/// The user's picture of a character, or its portrait from the catalogue.
pub fn character_cover(character_name: &str, game_id: &str) -> Option<ImageSource> {
    let _ = (character_name, game_id);
    todo!()
}

/// Covers of a whole list: the folders with pictures are read once for all characters.
pub struct CoverLookup<'a> {
    #[allow(dead_code)]
    listings: &'a Listings,
}

impl<'a> CoverLookup<'a> {
    pub fn new(game_id: &str, listings: &'a Listings) -> Self {
        let _ = (game_id, listings);
        todo!()
    }

    /// `aliases` are all names of the character.
    pub fn cover(&self, entry: &CharacterEntry, aliases: &[String]) -> Option<ImageSource> {
        let _ = (entry, aliases);
        todo!()
    }
}
