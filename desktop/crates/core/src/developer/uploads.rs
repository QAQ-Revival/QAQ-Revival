//! Which Mods are worth uploading: those with a picture that the market does not have yet.

use std::{
    collections::HashSet,
    sync::{Mutex, PoisonError},
};

use crate::{api::characters::LocalMod, mods::library, prelude::*};

const WORKERS: usize = 6;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UploadCheck {
    pub ready: Vec<LocalMod>,
    pub without_image: Vec<LocalMod>,
    pub published: Vec<LocalMod>,
}

/// `published` has the names of the market's Mods. `progress` gets the number of checked Mods and
/// the last one, from several threads.
pub fn check(mods: Vec<LocalMod>, published: &HashSet<String>, progress: impl Fn(usize, &LocalMod) + Sync) -> UploadCheck {
    check_with(mods, published, progress, |local| {
        library::mod_cover(&local.character_name, &local.mod_name).is_ok_and(|cover| cover.is_some())
    })
}

fn check_with(
    mods: Vec<LocalMod>,
    published: &HashSet<String>,
    progress: impl Fn(usize, &LocalMod) + Sync,
    has_image: impl Fn(&LocalMod) -> bool + Sync,
) -> UploadCheck {
    let checked = Mutex::new(0);
    let work = mods.iter().map(|local| {
        let (checked, progress, has_image) = (&checked, &progress, &has_image);
        move || {
            let known = published.contains(&local.mod_name);
            let has_image = !known && has_image(local);
            let mut count = checked.lock().unwrap_or_else(PoisonError::into_inner);
            *count += 1;
            progress(*count, local);
            (known, has_image)
        }
    });
    let answers = task::parallel(work.collect(), WORKERS);
    let mut result = UploadCheck::default();
    for (local, (known, has_image)) in mods.into_iter().zip(answers) {
        match (known, has_image) {
            (true, _) => result.published.push(local),
            (false, true) => result.ready.push(local),
            (false, false) => result.without_image.push(local),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_mods_and_mods_without_a_picture_are_left_out() {
        let local = |name: &str| LocalMod { character_name: "A".into(), mod_name: name.into(), folder_name: name.into(), mod_id: None };
        let mods = vec![local("known"), local("plain"), local("shown")];
        let seen = Mutex::new(Vec::new());
        let published = HashSet::from(["known".to_owned()]);
        let progress = |count: usize, _: &LocalMod| seen.lock().unwrap().push(count);
        let result = check_with(mods, &published, progress, |local| local.mod_name != "plain");
        assert_eq!((result.ready, result.published, result.without_image), (vec![local("shown")], vec![local("known")], vec![local("plain")]));
        assert_eq!(seen.into_inner().unwrap(), [1, 2, 3]);
    }
}
