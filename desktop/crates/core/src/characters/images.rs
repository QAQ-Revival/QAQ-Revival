//! Covers of characters.

use std::{borrow::Cow, collections::HashMap, fs, time::UNIX_EPOCH};

use base64::Engine as _;

use super::{
    catalog,
    catalog_source::image_url,
    directories::{self, CharacterEntry},
    image_cache::ImageCache,
    inventory::{self, EntryKind, Listings},
    shelves,
    skins::{assert_safe_path_segment, is_safe_path_segment},
};
use crate::{games, mods::preview_gallery, prelude::*};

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
        let path = path.into();
        let data = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
        let modified = data.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
        Some(Self::File { path, version: format!("{}-{}", modified.as_nanos(), data.len()) })
    }

    /// A picture of a site characters' pictures may come from, nothing for any other address.
    pub fn remote(url: &str, fallbacks: &[&str]) -> Option<Self> {
        let url = image_url(url)?;
        let mut others: Vec<String> = Vec::new();
        for fallback in fallbacks.iter().filter_map(|url| image_url(url)) {
            if fallback != url && !others.contains(&fallback) && others.len() < 2 {
                others.push(fallback);
            }
        }
        Some(Self::Remote { cache: ImageCache::shared().file(&url), url, fallbacks: others })
    }

    /// The file to read now: a local picture, or a remote one that was downloaded before.
    pub fn local_path(&self) -> Option<PathBuf> {
        match self {
            Self::File { path, .. } => Some(path.clone()),
            Self::Remote { cache, .. } => Some(cache.clone()).filter(|file| file.is_file()),
            Self::Mod { .. } => None,
        }
    }

    /// The encoded bytes, downloaded when needed. Works without a writable cache folder.
    pub fn load(&self) -> Result<Vec<u8>> {
        match self {
            Self::File { path, .. } => fs::read(path).with_context(|| path.display().to_string()),
            Self::Remote { url, fallbacks, .. } => {
                let bytes = ImageCache::shared().get(url, fallbacks)?;
                Ok(std::sync::Arc::unwrap_or_clone(bytes))
            }
            Self::Mod { owner, .. } => preview_gallery::stored_image(owner)?
                .map(|image| image.bytes)
                .with_context(|| t!("backend.characterImageCache.invalidCharacterImage")),
        }
    }

    /// Makes sure the picture is on disk, downloading it when needed, and returns the file. One
    /// kept in the Mods' database has none; [`load`](Self::load) reads every kind.
    pub fn ensure(&self) -> Result<PathBuf> {
        if let Self::Remote { url, fallbacks, .. } = self {
            ImageCache::shared().get(url, fallbacks)?;
        }
        self.local_path().with_context(|| t!("backend.characterImageCache.invalidCharacterImage"))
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
    let game = assert_safe_path_segment(game_id, &t!("backend.validation.gameId"))?;
    let name = assert_safe_path_segment(character_name, &t!("backend.validation.characterName"))?;
    Ok(images_dir().join(game).join(name))
}

fn is_cover(file_name: &str) -> bool {
    let extension = Path::new(file_name).extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    file_name.starts_with("_cover")
        && ["png", "jpg", "jpeg", "webp", "gif", "bmp"].iter().any(|known| extension.eq_ignore_ascii_case(known))
}

/// The first `_cover` picture of a folder.
pub fn find_cover_in_dir(folder: &Path) -> Option<PathBuf> {
    let entries = inventory::read_folder(folder).ok()?;
    entries.into_iter().find(|entry| entry.kind != EntryKind::Folder && is_cover(&entry.name)).map(|entry| entry.path)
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
    let bytes = fs::read(path).ok()?;
    let mime = image_mime_type(path.extension().and_then(|extension| extension.to_str()).unwrap_or_default());
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

impl NewImage {
    /// The picture in a `data:image/…;base64,` URL.
    pub fn from_data_url(url: &str) -> Option<Self> {
        let (mime, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?;
        Some(Self::Bytes { mime: mime.to_ascii_lowercase(), bytes })
    }

    /// The extension to save the picture with, a dot in front. Nothing for bytes of another kind.
    pub fn extension(&self) -> Option<Cow<'_, str>> {
        Some(match self {
            Self::File(path) => format!(".{}", path.extension()?.to_str()?.to_lowercase()).into(),
            Self::Bytes { mime, .. } => match mime.as_str() {
                "image/png" => ".png",
                "image/jpeg" => ".jpg",
                "image/gif" => ".gif",
                "image/webp" => ".webp",
                "image/bmp" => ".bmp",
                _ => return None,
            }
            .into(),
        })
    }

    pub fn write_to(&self, target: &Path) -> Result<()> {
        match self {
            Self::File(path) => fs::copy(path, target).map(|_| ()),
            Self::Bytes { bytes, .. } => fs::write(target, bytes),
        }
        .with_context(|| target.display().to_string())
    }
}

/// Makes a picture the cover in a folder. The old one stays when anything fails.
pub(super) fn replace_cover(folder: &Path, image: &NewImage) -> Result<ImageSource> {
    match image {
        NewImage::File(path) => ensure!(path.exists(), t!("backend.characters.skins.coverImageNotFound")),
        NewImage::Bytes { bytes, .. } => ensure!(!bytes.is_empty(), t!("backend.characters.skins.coverImageIsEmpty")),
    }
    let target = image.extension().map(|extension| format!("_cover{extension}")).filter(|name| is_cover(name));
    let target = folder.join(target.with_context(|| t!("backend.characters.skins.unsupportedCoverImageFormat"))?);
    fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    let operation = uuid::Uuid::new_v4();
    let temporary = folder.join(format!("._cover-{operation}.tmp"));
    let mut backups = Vec::new();
    let mut replace = || -> Result<()> {
        image.write_to(&temporary)?;
        ensure!(fs::metadata(&temporary)?.len() > 0, t!("backend.characters.skins.coverImageCouldNotBePrepared"));
        for entry in inventory::read_folder(folder)? {
            if entry.kind != EntryKind::Folder && is_cover(&entry.name) {
                let backup = folder.join(format!(".{}.backup-{operation}", entry.name));
                fs::rename(&entry.path, &backup)?;
                backups.push((entry.path, backup));
            }
        }
        Ok(fs::rename(&temporary, &target)?)
    };
    let replaced = replace();
    if replaced.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    for (original, backup) in backups.iter().rev() {
        let _ = if replaced.is_ok() { fs::remove_file(backup) } else { fs::rename(backup, original) };
    }
    replaced?;
    ImageSource::file(target).with_context(|| t!("backend.characters.skins.coverImageCouldNotBePrepared"))
}

/// A character has another picture, by game.
pub static COVERS_CHANGED: Topic<String> = Topic::new();

/// Gives a character of a game a picture of the user's.
pub fn save_character_cover(character_name: &str, game_id: &str, image: &NewImage) -> Result<ImageSource> {
    let cover = replace_cover(&character_images_dir(character_name, game_id)?, image)?;
    COVERS_CHANGED.emit(game_id.to_owned());
    Ok(cover)
}

/// A part of a picture as JPEG. `area` is x, y, width and height as parts of the picture as it is
/// seen: a photo is turned upright first.
pub fn crop_picture(bytes: &[u8], area: [f32; 4]) -> Result<Vec<u8>> {
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let orientation = image::ImageDecoder::orientation(&mut decoder)?;
    let mut picture = image::DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    let (width, height) = (picture.width(), picture.height());
    let start = |part: f32, length: u32| ((part.clamp(0., 1.) * length as f32).round() as u32).min(length - 1);
    let (x, y) = (start(area[0], width), start(area[1], height));
    let reach = |part: f32, length: u32, start: u32| ((part * length as f32).round() as u32).clamp(1, length - start);
    let part = picture.crop_imm(x, y, reach(area[2], width, x), reach(area[3], height, y));
    let mut jpeg = Vec::new();
    // JPEG has no transparency.
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&part.into_rgb8())?;
    Ok(jpeg)
}

/// The picture a user gave a character, or one lying in its Mod folder.
pub fn find_character_cover_file(
    character_name: &str,
    game_id: &str,
    known: Option<&CharacterEntry>,
) -> Option<PathBuf> {
    let mut names = catalog::alias_candidates(character_name, game_id, known);
    names.retain(|name| is_safe_path_segment(name));
    // Pictures of a time before games had folders of their own lie right in the folder of all.
    let own = [images_dir().join(game_id), images_dir()];
    let given = own.iter().flat_map(|root| names.iter().map(|name| root.join(name)));
    given.into_iter().find_map(|folder| find_cover_in_dir(&folder)).or_else(|| {
        let finder = shelves::Finder::new(&games::settings::mods_path(game_id)?).ok()?;
        names.iter().filter_map(|name| finder.find(name)).find_map(|folder| find_cover_in_dir(&folder))
    })
}

/// The user's picture of a character, or its portrait from the catalogue.
pub fn character_cover(character_name: &str, game_id: &str) -> Option<ImageSource> {
    let name = catalog::display_name(character_name, game_id);
    find_character_cover_file(&name, game_id, None)
        .and_then(ImageSource::file)
        .or_else(|| portrait(&name, game_id, || directories::resolve_character_path(&name, game_id)))
}

/// The portrait of a character in the catalogue. Temporary recruits of Arknights have none
/// there; one of their Mods shows them.
fn portrait(display_name: &str, game_id: &str, folder: impl FnOnce() -> Option<PathBuf>) -> Option<ImageSource> {
    if let Some(url) = catalog::character_config(game_id).character_images.get(display_name) {
        return ImageSource::remote(url, &[]);
    }
    if game_id != games::arknights::GAME || games::arknights::operators::extra(display_name).is_none() {
        return None;
    }
    let folder = folder()?;
    games::arknights::files::assert_no_links(&folder).ok()?;
    directories::mod_folders(&folder, game_id)
        .iter()
        .find_map(|version| preview_gallery::find_preview_image(&version.path, &Default::default()))
}

/// Covers of a whole list. Most names of a character have neither a picture nor a folder, so
/// the folders that exist are looked up once instead of trying every name.
pub struct CoverLookup<'a> {
    game_id: &'a str,
    listings: Option<&'a Listings>,
    /// Folders by lower-case name, in the order they are searched.
    roots: [HashMap<String, PathBuf>; 3],
}

impl<'a> CoverLookup<'a> {
    /// `library` are the folders of the library and what lies in them, when the caller has read them.
    pub fn new(game_id: &'a str, library: Option<(&[(String, PathBuf)], &'a Listings)>) -> Self {
        let folders = |root: PathBuf| -> HashMap<String, PathBuf> {
            let entries = inventory::read_folder(&root).unwrap_or_default();
            let folders = entries.into_iter().filter(|entry| entry.kind == EntryKind::Folder);
            folders.map(|entry| (entry.name.to_lowercase(), entry.path)).collect()
        };
        let own = match library {
            Some((folders, _)) => folders.iter().map(|(name, root)| (name.to_lowercase(), root.clone())).collect(),
            None => {
                let items = games::settings::mods_path(game_id).and_then(|library| shelves::items(&library).ok());
                items.unwrap_or_default().into_iter().map(|item| (item.name.to_lowercase(), item.root)).collect()
            }
        };
        Self {
            game_id,
            listings: library.map(|(_, listings)| listings),
            roots: [folders(images_dir().join(game_id)), folders(images_dir()), own],
        }
    }

    /// `aliases` are all names of the character and `folder` is where its Mods are.
    pub fn cover(
        &self,
        display_name: &str,
        aliases: &[String],
        folder: impl FnOnce() -> Option<PathBuf>,
    ) -> Option<ImageSource> {
        let names: Vec<_> =
            aliases.iter().filter(|name| is_safe_path_segment(name)).map(|name| name.trim().to_lowercase()).collect();
        let folders = self.roots.iter().flat_map(|root| names.iter().filter_map(|name| root.get(name)));
        folders
            .filter_map(|folder| match self.listings.and_then(|listings| listings.get(folder)) {
                Some(listing) => listing.files.iter().find(|name| is_cover(name)).map(|name| folder.join(name)),
                None => find_cover_in_dir(folder),
            })
            .find_map(ImageSource::file)
            .or_else(|| portrait(display_name, self.game_id, folder))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_begins_with_its_name_and_is_a_picture() {
        for (name, expected) in
            [("_cover.png", true), ("_cover-2.JPG", true), ("cover.png", false), ("_cover.txt", false)]
        {
            assert_eq!(is_cover(name), expected, "{name}");
        }
    }

    #[test]
    fn a_new_cover_replaces_the_old_one_whatever_its_kind_and_a_failure_keeps_it() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("_cover.png"), "old").unwrap();
        let new = |mime: &str, bytes: &[u8]| NewImage::Bytes { mime: mime.into(), bytes: bytes.to_vec() };
        for refused in [new("image/jpeg", b""), new("text/html", b"x"), NewImage::File("missing.png".into())] {
            assert!(replace_cover(folder.path(), &refused).is_err());
        }
        assert_eq!(find_cover_in_dir(folder.path()).unwrap().file_name().unwrap(), "_cover.png");
        let cover = replace_cover(folder.path(), &new("image/jpeg", b"new")).unwrap();
        assert_eq!(cover.load().unwrap(), b"new");
        let files: Vec<_> =
            inventory::read_folder(folder.path()).unwrap().into_iter().map(|entry| entry.name).collect();
        assert_eq!(files, ["_cover.jpg"]);
    }

    #[test]
    fn a_part_of_a_picture_is_cut_out() {
        let picture =
            image::RgbImage::from_fn(80, 40, |x, _| image::Rgb(if x < 40 { [250, 0, 0] } else { [0, 0, 250] }));
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let part = crop_picture(png.get_ref(), [0.5, 0., 0.375, 1.]).unwrap();
        let part = image::load_from_memory(&part).unwrap().into_rgb8();
        assert_eq!(part.dimensions(), (30, 40));
        assert!(part.get_pixel(15, 20).0[2] > 200);
        assert!(crop_picture(b"no picture", [0., 0., 1., 1.]).is_err());
    }

    #[test]
    fn a_source_reads_the_way_the_pages_saved_it() {
        let source =
            ImageSource::remote("https://enka.network/ui/a.png", &["file:///x", "https://api.encore.moe/a.png"])
                .unwrap();
        let ImageSource::Remote { fallbacks, cache, .. } = &source else { panic!() };
        assert_eq!(fallbacks, &["https://api.encore.moe/a.png"]);
        assert_eq!(cache.file_name().unwrap().len(), 68);
        let text = serde_json::to_string(&source).unwrap();
        assert!(text.starts_with(r#"{"kind":"remote","url":"#), "{text}");
        assert_eq!(serde_json::from_str::<ImageSource>(&text).unwrap(), source);
        let NewImage::Bytes { mime, bytes } = NewImage::from_data_url("data:image/png;base64,AAEC").unwrap() else {
            panic!()
        };
        assert_eq!((mime.as_str(), bytes.as_slice()), ("image/png", [0, 1, 2].as_slice()));
    }
}
