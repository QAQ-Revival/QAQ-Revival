//! The library by what its Mods replace: the category and story pages.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
};

use regex::Regex;

use super::{
    GAME,
    appearance::{self, LibraryMod, ScanOptions, ScanStats, Subject, SubjectCategory, SubjectEntry},
    art_cover, files, service,
    story_index::{self, Snapshot, StoryCatalogue},
    thumbnails,
};
use crate::{
    characters::{
        catalog,
        directories::{self, Inventory},
        hidden,
        images::ImageSource,
    },
    mods::preview_gallery as gallery,
    prelude::*,
};

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub mods: Vec<LibraryMod>,
    /// The version of the game the story catalogue is for, empty without a game.
    pub story_version: String,
    pub scan: ScanStats,
    /// The story catalogue when it was already read. Otherwise [`super::story_index::read`]
    /// gives it.
    pub catalogue: Option<Arc<StoryCatalogue>>,
}

/// Which Mods to read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryRead<'a> {
    /// All of them from what was kept last time. Read again with [`LibraryRead::Verified`] when
    /// the answer is provisional.
    Quick,
    #[default]
    Verified,
    /// Those of one character.
    Character(&'a str),
}

/// Where a Mod of the last reading is and what it holds. Covers are only read from these: a page
/// asks by names.
struct Known {
    folder: PathBuf,
    subjects: Vec<Subject>,
}

#[derive(Default)]
struct Shelf {
    library: PathBuf,
    /// By character and Mod.
    mods: HashMap<(String, String), Known>,
}

fn shelf() -> MutexGuard<'static, Shelf> {
    static SHELF: LazyLock<Mutex<Shelf>> = LazyLock::new(Mutex::default);
    SHELF.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The Mods to look into, without those of hidden characters.
fn entries(library: &Path, only: Option<&str>) -> Result<Vec<SubjectEntry>> {
    static OPERATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i-u)^char_[0-9]+_").expect("a valid pattern"));
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i-u)^char_[0-9]+_[a-z0-9]+$").expect("a valid pattern"));
    let mut found = match only {
        Some(name) => Inventory {
            entries: directories::resolve_character_folder(name, GAME).into_iter().collect(),
            ..Default::default()
        },
        None => directories::read_character_inventory(library, GAME)?,
    };
    // Folders renamed, moved or added in Explorer are recognised before the library is shown.
    if only.is_none() && service::tend() {
        found = directories::read_character_inventory(library, GAME)?;
    }
    let mut entries = Vec::new();
    for character in &found.entries {
        let name = &character.display_name;
        if hidden::is_character_hidden(name, GAME) {
            continue;
        }
        let mods = match found.listings.remove(&character.root) {
            Some(listing) => listing.mods,
            None => {
                files::assert_no_links(&character.root)?;
                directories::mod_folders(&character.root, GAME)
            }
        };
        let aliases = catalog::alias_candidates(name, GAME, Some(character));
        let has_operator = !OPERATOR.is_match(name) && aliases.iter().any(|alias| ID.is_match(alias));
        entries.extend(mods.into_iter().map(|own| SubjectEntry {
            directory: own.path,
            has_operator,
            character_name: name.clone(),
            mod_name: own.mod_name,
            enabled: own.enabled,
        }));
    }
    Ok(entries)
}

pub fn read(what: LibraryRead<'_>) -> Result<Library> {
    service::ready()?;
    let library = service::paths().library;
    let (only, quick) = match what {
        LibraryRead::Quick => (None, true),
        LibraryRead::Verified => (None, false),
        LibraryRead::Character(name) => (Some(name), false),
    };
    if quick {
        // The scripts do not depend on the library. Without a kept index the tools start on them
        // while the folders are read.
        story_index::prepare();
    }
    let entries = entries(&library, only)?;
    let options = ScanOptions { library: only.is_none().then_some(&*library), fast: quick };
    let (mut mods, scan) = appearance::inspect_library_subjects(&entries, options)?;
    remember(&library, only, &entries, &mods);
    let Snapshot { key, index } = story_index::snapshot();
    if let Some(index) = &index {
        for own in &mut mods {
            let refs = story_index::subject_refs(index, &own.subjects, &own.bundles);
            for subject in &mut own.subjects {
                if let Some(found) = refs.get(&subject.key) {
                    subject.story_ids = Some(found.story_ids.clone());
                    subject.portrait_id = found.portrait_id.clone();
                    subject.operator_id = found.operator_id.clone();
                }
            }
        }
    }
    Ok(Library { mods, story_version: key, scan, catalogue: index.filter(|_| quick) })
}

fn remember(library: &Path, only: Option<&str>, entries: &[SubjectEntry], mods: &[LibraryMod]) {
    let folders: HashMap<_, _> =
        entries.iter().map(|entry| ((&entry.character_name, &entry.mod_name), &entry.directory)).collect();
    let mut shelf = shelf();
    if only.is_none() || shelf.library != library {
        shelf.mods.clear();
    } else {
        let character = entries.first().map(|entry| entry.character_name.as_str()).or(only);
        shelf.mods.retain(|(name, _), _| Some(name.as_str()) != character);
    }
    shelf.library = library.to_owned();
    for own in mods {
        if let Some(folder) = folders.get(&(&own.character_name, &own.mod_name)) {
            let known = Known { folder: (*folder).clone(), subjects: own.subjects.clone() };
            shelf.mods.insert((own.character_name.clone(), own.mod_name.clone()), known);
        }
    }
}

/// The cover of a Mod on a category page. For a picture the story shows, that picture. A Mod
/// without a cover gets one drawn.
pub fn cover(character_name: &str, mod_name: &str, key: &str, story_id: Option<&str>) -> Result<Option<ImageSource>> {
    let found = {
        let shelf = shelf();
        let own = shelf.mods.get(&(character_name.to_owned(), mod_name.to_owned()));
        let own = own.filter(|_| shelf.library == service::paths().library);
        own.map(|own| (own.folder.clone(), own.subjects.iter().find(|subject| subject.key == key).map(|own| own.category)))
    };
    let Some((folder, category)) = found else { return Ok(None) };
    files::assert_no_links(&folder)?;
    if matches!(category, Some(SubjectCategory::Cg | SubjectCategory::Interface)) {
        let index = story_index::snapshot().index;
        let images = index.as_ref().and_then(|index| index.albums.get(key));
        if let Some(file) = art_cover::cover_file(&folder, key, story_id.zip(images))? {
            return art_cover::thumbnail(&file).map(Some);
        }
    }
    // Only cards on screen come here, so one Mod is queued instead of the whole library.
    thumbnails::visible(&folder, character_name, mod_name);
    Ok(gallery::find_preview_image(&folder, &gallery::PreviewOptions::default()))
}
