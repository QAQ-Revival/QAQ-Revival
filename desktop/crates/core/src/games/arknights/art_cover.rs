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
    let shown = |target: &str| match story {
        _ if card => art::card_part(picture(target, bundle)) != Some(CardPart::Extras),
        Some((id, images)) => album_stories(images, target).iter().any(|story| story == id),
        None => false,
    };
    let own = walked.files.into_iter().filter(|file| file.extension == ".png").filter_map(|file| {
        let binding = read.bindings.get(&file.path)?;
        (binding.bundle == bundle && shown(&binding.target)).then(|| (binding.target.as_str(), file.path))
    });
    Ok(own.min_by(|left, right| art::compare_art(picture(left.0, bundle), picture(right.0, bundle))).map(|(_, file)| file))
}

fn picture<'a>(target: &'a str, bundle: &'a str) -> Art<'a> {
    Art { name: target, bundle, image: true, category: "" }
}

/// A small copy of a picture, kept beside the pictures of parts.
pub fn thumbnail(file: &Path) -> Result<ImageSource> {
    preview::thumbnail(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_story_shows_the_picture_that_appears_in_it_unless_the_user_chose_one() {
        const CARD: &str = "arts/ui/namecardskin/[uc]nc_test.ab";
        const ALBUM: &str = "avg/imgs/avg_img_1_0.ab";
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("Art");
        std::fs::create_dir_all(&root).unwrap();
        let resources = ["camera", "bg", "avg_1_1", "bg_1_reflect"].into_iter().enumerate().map(|(at, name)| {
            let file = format!("actual{at}.png");
            std::fs::write(root.join(&file), "picture").unwrap();
            json!({ "file": file, "target": format!("demo__texture_{name}.png"), "bundle": if at < 2 { CARD } else { ALBUM } })
        });
        let document = json!({ "schemaVersion": 1, "resources": resources.collect::<Vec<_>>() });
        let owner = store::owner(&root);
        store::set(&owner, files::BINDING_FIELD, document.to_string()).unwrap();
        let images: Album = [("avg_1_1".into(), vec!["main_0".into()]), ("bg_1_reflect".into(), vec!["main_1".into()])].into();
        let cover = |bundle, story: Option<&str>| {
            let file = cover_file(&root, bundle, story.map(|story| (story, &images))).unwrap();
            file.map(|file| file.file_name().unwrap().to_string_lossy().into_owned())
        };
        assert_eq!(cover(CARD, None).as_deref(), Some("actual1.png"));
        assert_eq!(cover(ALBUM, Some("main_1")).as_deref(), Some("actual3.png"));
        assert_eq!(cover(ALBUM, Some("main_0")).as_deref(), Some("actual2.png"));
        assert_eq!((cover(ALBUM, Some("main_2")), cover(ALBUM, None)), (None, None));
        // A cover the manager drew does not count as a choice.
        store::set(&owner, "selection", gallery::CUSTOM).unwrap();
        store::set(&owner, "arknightsPreview", 5.).unwrap();
        assert!(cover(CARD, None).is_some());
        store::set(&owner, "arknightsPreview", None::<&str>).unwrap();
        assert_eq!(cover(CARD, None), None);
    }
}
