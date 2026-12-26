//! The pictures of a Mod and the one its card shows.
//!
//! A choice is kept in the store, never in the Mod's folder. Pasted and generated pictures are
//! kept in the store as well and shown as [`ImageSource::Mod`].

use std::collections::VecDeque;

use rusqlite::OptionalExtension as _;

use super::store::{self, StoreValue};
use crate::{characters::images::ImageSource, prelude::*, support::collate};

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

const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

fn is_image(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| EXTENSIONS.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|data| data.file_type().is_symlink())
}

/// The file behind a picture id, when it is a picture inside the Mod reached without links.
pub fn image_path(root: &Path, id: &str) -> Option<PathBuf> {
    if !is_image(id) || id.contains(['\\', ':']) || id.chars().any(|letter| letter < ' ') || is_link(root) {
        return None;
    }
    let mut file = root.to_owned();
    for part in id.split('/') {
        if part.is_empty() || part.starts_with('.') || part.ends_with(['.', ' ']) {
            return None;
        }
        file.push(part);
        if is_link(&file) {
            return None;
        }
    }
    file.is_file().then_some(file)
}

/// The choice of a card.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    Stored(ImageSource),
    File(PathBuf),
}

impl Choice {
    fn into_source(self) -> Option<ImageSource> {
        match self {
            Self::Stored(source) => Some(source),
            Self::File(file) => ImageSource::file(file),
        }
    }
}

/// The picture kept in the store. Its version comes from its size and its first bytes, so that a
/// long list does not read the pictures.
fn stored_source(owner: &str) -> Option<ImageSource> {
    store::text(owner, "mime").ok()?.filter(|format| !format.is_empty())?;
    let version = store::with(|connection| {
        let row: Option<i64> = connection
            .prepare_cached("SELECT rowid FROM preferences WHERE owner=? AND field='image' AND typeof(value)='blob'")?
            .query_row([owner], |row| row.get(0))
            .optional()?;
        let Some(row) = row else { return Ok(None) };
        let blob = connection.blob_open("main", "preferences", "value", row, true)?;
        let mut start = vec![0; blob.len().min(4096)];
        blob.read_at_exact(&mut start, 0)?;
        Ok((!blob.is_empty()).then(|| format!("{}-{}", blob.len(), &store::digest(&start)[..16])))
    });
    match version {
        Ok(version) => Some(ImageSource::Mod { owner: owner.to_owned(), version: version? }),
        Err(error) => {
            warn!("stored picture: {error:#}");
            None
        }
    }
}

/// The bytes behind an [`ImageSource::Mod`], by the owner it names.
pub fn stored_image(owner: &str) -> Result<Option<StoredImage>> {
    let format =
        store::text(owner, "mime")?.filter(|format| ["png", "jpeg", "webp", "gif", "bmp"].contains(&format.as_str()));
    let bytes = store::get(owner, "image")?.and_then(StoreValue::into_bytes).filter(|bytes| !bytes.is_empty());
    Ok(format.zip(bytes).map(|(format, bytes)| StoredImage { format, bytes }))
}

/// Keeps a picture for a Mod and chooses it. `extension` is `png`, `.jpg` and so on.
/// `arknights_preview` is the revision of a picture the manager drew itself.
pub fn set_custom_image(
    root: &Path,
    bytes: &[u8],
    extension: &str,
    arknights_preview: Option<f64>,
) -> Result<ImageSource> {
    let extension = extension.trim_start_matches('.').to_ascii_lowercase();
    ensure!(EXTENSIONS.contains(&extension.as_str()) && !bytes.is_empty(), "Unsupported image");
    let owner = store::owner(root);
    store::transaction(|| {
        store::set(&owner, "image", bytes)?;
        store::set(&owner, "mime", if extension == "jpg" { "jpeg" } else { &extension })?;
        store::set(&owner, "selection", CUSTOM)?;
        // A picture from the user replaces a drawn one, even while that is being refreshed.
        store::set(&owner, "arknightsPreview", arknights_preview)?;
        store::set(&owner, "previewPicked", StoreValue::Null)
    })?;
    stored_source(&owner).context("The picture was not saved")
}

fn chosen(root: &Path, options: &PreviewOptions) -> Option<Choice> {
    let owner = store::owner(root);
    match store::text(&owner, "selection").ok().flatten().filter(|id| !id.is_empty()) {
        Some(id) if id == CUSTOM => stored_source(&owner).map(Choice::Stored),
        Some(id) => image_path(root, &id).map(Choice::File),
        None => legacy_choice(root, options).map(Choice::File),
    }
}

fn legacy_choice(root: &Path, options: &PreviewOptions) -> Option<PathBuf> {
    #[derive(Deserialize)]
    struct State {
        version: Value,
        image: String,
    }
    let file = options.state_file.clone().unwrap_or_else(|| root.join(STATE_FILE));
    if !std::fs::symlink_metadata(&file).ok()?.is_file() {
        return None;
    }
    let state: State = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    if state.version == 1 { image_path(root, &state.image) } else { None }
}

/// Copies the chosen picture to another Mod, which may not have the file it came from. Pictures
/// the manager drew stay with the Mod they show.
pub fn copy_selected_image(root: &Path, destination: &Path) -> Result<()> {
    let owner = store::owner(root);
    if store::text(&owner, "selection")?.as_deref() == Some(CUSTOM) {
        let drawn = matches!(store::get(&owner, "arknightsPreview")?, Some(StoreValue::Number(_)));
        if !drawn && let Some(image) = stored_image(&owner)? {
            set_custom_image(destination, &image.bytes, &image.format, None)?;
        }
    } else if let Some(Choice::File(file)) = chosen(root, &PreviewOptions::default()) {
        let extension = file.extension().unwrap_or_default().to_string_lossy();
        set_custom_image(destination, &std::fs::read(&file)?, &extension, None)?;
    }
    Ok(())
}

/// True when a user of an older manager chose this picture.
pub fn has_legacy_choice(root: &Path, selection: Option<&str>) -> bool {
    if legacy_choice(root, &PreviewOptions::default()).is_some() {
        return true;
    }
    // An import keeps the original choice and takes the file out of the Mod.
    selection.is_some_and(|id| !id.is_empty())
        && store::with(|connection| {
            Ok(connection
                .prepare_cached("SELECT 1 FROM archive WHERE owner=? AND name=? LIMIT 1")?
                .exists([store::owner(root).as_str(), STATE_FILE])?)
        })
        .unwrap_or_default()
}

/// Sort only pictures and the folders to descend into. Texture and mesh files can outnumber
/// them by thousands, and a card only asks for pictures at the top.
fn entries(dir: &Path, recursive: bool) -> Vec<(String, std::fs::FileType)> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((entry.file_name().to_string_lossy().into_owned(), entry.file_type().ok()?)))
        .filter(|(name, kind)| {
            !name.starts_with('.') && !kind.is_symlink() && (recursive && kind.is_dir() || kind.is_file() && is_image(name))
        })
        .collect();
    let is_preview = |name: &str| name.get(..8).is_some_and(|start| start.eq_ignore_ascii_case("preview."));
    entries.sort_by(|(a, _), (b, _)| is_preview(b).cmp(&is_preview(a)).then_with(|| collate::compare_natural(a, b)));
    entries
}

fn shown(root: &Path, options: &PreviewOptions) -> Option<Choice> {
    chosen(root, options).or_else(|| {
        entries(root, false)
            .into_iter()
            .find_map(|(name, _)| image_path(root, &name))
            .map(Choice::File)
    })
}

/// The picture of a card: the choice, or the first one at the top of the Mod's folder. It never
/// reads the pictures themselves.
pub fn find_preview_image(root: &Path, options: &PreviewOptions) -> Option<ImageSource> {
    shown(root, options)?.into_source()
}

/// Every picture of a Mod, for its details.
pub fn list_images(root: &Path, options: &PreviewOptions) -> Gallery {
    let found = files_below(root);
    let selected = match chosen(root, options) {
        Some(Choice::File(file)) => found.iter().find(|(_, path)| *path == file).map(|(id, _)| id.clone()),
        Some(Choice::Stored(_)) => Some(CUSTOM.to_owned()),
        None => None,
    };
    let stored = stored_source(&store::owner(root)).map(|image| PreviewImage { id: CUSTOM.into(), image });
    let files = found.into_iter().filter_map(|(id, file)| Some(PreviewImage { id, image: ImageSource::file(file)? }));
    let images: Vec<PreviewImage> = stored.into_iter().chain(files).collect();
    let selected = selected
        .filter(|id| images.iter().any(|image| image.id == *id))
        .or_else(|| images.first().map(|image| image.id.clone()));
    Gallery { images, selected }
}

/// Ids and paths of the pictures below a Mod, the ones nearer to its folder first.
fn files_below(root: &Path) -> Vec<(String, PathBuf)> {
    const SKIPPED: [&str; 4] = ["logs", "dump", "node_modules", "shadercache"];
    let mut found = Vec::new();
    let mut folders = VecDeque::from([(String::new(), root.to_owned())]);
    while let Some((folder, dir)) = folders.pop_front() {
        if is_link(&dir) {
            continue;
        }
        for (name, kind) in entries(&dir, true) {
            let path = dir.join(&name);
            let id = if folder.is_empty() { name.clone() } else { format!("{folder}/{name}") };
            if kind.is_dir() {
                if !SKIPPED.iter().any(|other| name.eq_ignore_ascii_case(other)) {
                    folders.push_back((id, path));
                }
            } else {
                found.push((id, path));
            }
        }
    }
    found
}

pub fn select_image(root: &Path, id: &str) -> Result<ImageSource> {
    let owner = store::owner(root);
    let source = if id == CUSTOM { stored_source(&owner) } else { image_path(root, id).and_then(ImageSource::file) };
    let source = source.context("Preview image is missing or outside the Mod folder")?;
    store::transaction(|| {
        store::set(&owner, "selection", id)?;
        store::set(&owner, "arknightsPreview", StoreValue::Null)?;
        // Older Arknights imports also wrote `selection` when they guessed a resource.
        store::set(&owner, "previewPicked", 1)
    })?;
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const CHOSEN: &str = "gallery/选中的 # 图.webp";

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("DISABLED_多图 Mod");
        let names = ["preview.png", "图2.jpg", "图10.jpg", CHOSEN, ".history/old.png", "dump/capture.png"];
        for name in names.into_iter().chain(["Textures/normal.dds", "folder.png/in.jpg"]) {
            let file = root.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, name).unwrap();
        }
        (folder, root)
    }

    fn ids(root: &Path) -> Vec<String> {
        files_below(root).into_iter().map(|(id, _)| id).collect()
    }

    fn file_of(root: &Path) -> Option<PathBuf> {
        match shown(root, &PreviewOptions::default()) {
            Some(Choice::File(file)) => Some(file),
            _ => None,
        }
    }

    #[test]
    fn pictures_are_listed_near_ones_first_and_a_choice_follows_the_mod() {
        let (folder, root) = fixture();
        assert_eq!(ids(&root), ["preview.png", "图2.jpg", "图10.jpg", "folder.png/in.jpg", CHOSEN]);
        store::set(&store::owner(&root), "selection", CHOSEN).unwrap();
        assert_eq!(file_of(&root), Some(root.join("gallery").join("选中的 # 图.webp")));
        let renamed = folder.path().join("新名称");
        fs::rename(&root, &renamed).unwrap();
        store::move_owner(&root, &renamed).unwrap();
        assert_eq!(file_of(&renamed), Some(renamed.join("gallery").join("选中的 # 图.webp")));
        // A choice whose file is gone falls back to the first picture.
        fs::remove_file(renamed.join(CHOSEN)).unwrap();
        assert_eq!(file_of(&renamed), Some(renamed.join("preview.png")));
    }

    #[test]
    fn only_pictures_inside_the_mod_can_be_chosen() {
        let (folder, root) = fixture();
        let outside = folder.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.png"), "x").unwrap();
        let wrong = ["../outside.png", "C:/outside.png", "/outside.png", "gallery/../preview.png", "folder.png", ""];
        for id in wrong.into_iter().chain([".history/old.png", "missing.png", "Textures/normal.dds", "gallery\\选中的 # 图.webp"]) {
            assert_eq!(image_path(&root, id), None, "{id}");
        }
        let link = root.join("linked");
        let junction = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&outside).output();
        if junction.is_ok_and(|output| output.status.success()) {
            assert_eq!(image_path(&root, "linked/secret.png"), None);
            assert!(!ids(&root).iter().any(|id| id.starts_with("linked")));
        }
    }

    #[test]
    fn a_choice_of_an_older_manager_counts_until_a_picture_is_given() {
        let (folder, root) = fixture();
        let state_file = folder.path().join("eff.json");
        fs::write(&state_file, r#"{"version":1,"image":"图10.jpg"}"#).unwrap();
        let options = PreviewOptions { state_file: Some(state_file) };
        assert_eq!(shown(&root, &options), Some(Choice::File(root.join("图10.jpg"))));
        assert!(!has_legacy_choice(&root, None));

        let first = set_custom_image(&root, b"first", ".JPG", Some(3.)).unwrap();
        assert_eq!(shown(&root, &options), Some(Choice::Stored(first.clone())));
        let kept = |root: &Path| stored_image(&store::owner(root)).unwrap();
        assert_eq!(kept(&root), Some(StoredImage { format: "jpeg".into(), bytes: b"first".to_vec() }));
        let copy = folder.path().join("copy");
        copy_selected_image(&root, &copy).unwrap();
        assert_eq!(kept(&copy), None, "a drawn picture stays with its Mod");
        assert_ne!(set_custom_image(&root, b"other", "png", None).unwrap(), first);
        copy_selected_image(&root, &copy).unwrap();
        assert_eq!(kept(&copy).unwrap().bytes, b"other");
        assert!(set_custom_image(&root, b"x", "svg", None).is_err());
    }
}
