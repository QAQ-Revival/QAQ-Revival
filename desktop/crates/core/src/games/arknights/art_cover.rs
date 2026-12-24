//! Covers of single pictures: a name card, or the picture a story shows of an album.

use super::{
    art::{self, Art, CardPart},
    files::{self, ReadOptions, WalkOptions},
    preview,
    story_index::{Album, album_stories},
};
use crate::{
    characters::images::ImageSource,
    mods::{preview_gallery as gallery, store},
    prelude::*,
};

/// The file of a Mod that shows `bundle` best, for a story the one that appears in it. Nothing
/// when the user chose a cover or the bundle is no such picture.
pub fn cover_file(folder: &Path, bundle: &str, story: Option<(&str, &Album)>) -> Result<Option<PathBuf>> {
    let card = art::is_name_card(bundle);
    if !card && story.is_none() {
        return Ok(None);
    }
    let owner = store::owner(folder);
    let choice = store::text(&owner, "selection")?;
    let chosen = if choice.as_deref() == Some(gallery::CUSTOM) {
        // A cover the manager drew is none of the user's.
        !store::get(&owner, "arknightsPreview")?.is_some_and(|mark| mark.as_number().is_some())
    } else {
        store::get(&owner, "previewPicked")?.is_some() || gallery::has_legacy_choice(folder, choice.as_deref())
    };
    if chosen {
        return Ok(None);
    }
    // Only bindings that hold for the files of today.
    let walked = files::walk(folder, WalkOptions::names(), None)?;
    let read = files::read_bindings(folder, ReadOptions { listing: Some(&walked.listing), ..Default::default() })?;
    let art = |target| Art { name: target, bundle, image: true, category: "" };
    let shown = |target: &str| match story {
        _ if card => art::card_part(art(target)) != Some(CardPart::Extras),
        Some((id, images)) => album_stories(images, target).iter().any(|story| story == id),
        None => false,
    };
    let own = walked.files.into_iter().filter(|file| file.extension == ".png").filter_map(|file| {
        let binding = read.bindings.get(&file.path)?;
        (binding.bundle == bundle && shown(&binding.target)).then(|| (binding.target.as_str(), file.path))
    });
    Ok(own.min_by(|left, right| art::compare_art(art(left.0), art(right.0))).map(|(_, file)| file))
}

/// A small copy of a picture, kept beside the pictures of parts.
pub fn thumbnail(file: &Path) -> Result<ImageSource> {
    preview::thumbnail(file)
}
