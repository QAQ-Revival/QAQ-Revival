//! How a game's Mods folder is read and written. There is one rule: tabs, kinds, items and Mods,
//! and the folders on disk decide what they are ([`shelves`]).
//!
//! **Arknights is the one exception, on purpose; do not bring it under the rule.** Its tabs and
//! sections are worked out from the game files a Mod replaces, by the same rules as in AMR, its app
//! for phones. One portrait is shown by many stories and belongs to each of them, and an operator's
//! Mods are told apart by part: no folder can say that. Its folders only keep the files and never
//! decide what a page shows, see `games::arknights::{layout, placement}`.
//!
//! All that differs about its folders is behind `games::arknights::character_library`, which answers
//! the questions [`Shelved`] answers here. Code that works with a library asks [`library_of`] and
//! never which game it is.

use super::{
    directories::{CharacterEntry, CharacterParts},
    inventory::{self, DISABLED_PREFIX, Listing, Listings},
    organization,
    shelves::{self, Finder, Item, LibraryShelves, Place},
};
use crate::{
    games::arknights::{character_library::ArknightsLibrary, layout::Container},
    prelude::*,
};

/// A Mod's folder that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FoundMod {
    pub path: PathBuf,
    pub enabled: bool,
}

/// Every item of a library with what lies in it.
#[derive(Debug, Default)]
pub(crate) struct Contents {
    pub items: Vec<Item>,
    pub listings: Listings,
    /// The layout of a library already sorted on disk, including its empty tabs.
    pub shelves: Option<LibraryShelves>,
    /// Arknights only: the folders above the versions, for `upkeep`.
    pub containers: Vec<Container>,
}

/// Finds the folder of an item, or the one it would have.
pub(crate) type FindFolder = Box<dyn Fn(&str) -> Option<PathBuf>>;
/// The parts of an operator, by its entry and all its names.
pub(crate) type CountParts = Box<dyn Fn(&CharacterEntry, &[String]) -> Option<CharacterParts>>;

pub(crate) trait Library: Sync {
    /// The folders decide the tabs: they can be sorted, tidied, and items moved between them.
    fn folders_decide(&self) -> bool;
    /// Fails for a folder that cannot be a library of this game.
    fn assert_usable(&self, mods_path: &Path) -> Result<()>;
    /// Brings an older library over before it is read.
    fn ready(&self) -> Result<()>;

    /// The Mods of an item and the files beside them.
    fn listing(&self, root: &Path) -> Listing;
    /// The folder of a Mod by its name, which may carry the prefix of one that is off.
    fn mod_path(&self, root: &Path, name: &str) -> PathBuf;
    /// The Mod of that name there is, switched on or off.
    fn find_mod(&self, root: &Path, name: &str) -> Option<FoundMod>;
    /// What a list calls a Mod.
    fn mod_label<'a>(&self, name: &'a str) -> &'a str;
    /// Takes away what a deleted Mod leaves empty.
    fn mod_removed(&self, mods_path: &Path, mod_path: &Path);

    fn finder(&self, mods_path: &Path) -> Result<FindFolder>;
    /// The folder an item has or gets.
    fn new_root(&self, mods_path: &Path, name: &str, place: Option<&Place>) -> Result<PathBuf>;
    /// The folder an item gets with another name.
    fn renamed_root(&self, mods_path: &Path, root: &Path, name: &str) -> PathBuf;
    /// Where a package is unpacked when what it holds decides its place.
    fn incoming_root(&self, mods_path: &Path, name: &str) -> Option<PathBuf>;
    /// A name of the roster that is no item in this library.
    fn skips_default(&self, mods_path: &Path, name: &str) -> bool;

    fn contents(&self, mods_path: &Path) -> Result<Contents>;
    /// The tabs, where folders decide them. `names` are the items that are listed.
    fn shelves(&self, mods_path: &Path, roster: &[String], names: &[&str]) -> Result<Option<LibraryShelves>>;
    fn count_parts(&self, mods_path: &Path, listings: &Listings) -> Result<Option<CountParts>>;
}

/// The library of every game but Arknights.
struct Shelved;

pub(crate) fn library_of(game_id: &str) -> &'static dyn Library {
    if game_id == crate::games::arknights::GAME { &ArknightsLibrary } else { &Shelved }
}

impl Library for Shelved {
    fn folders_decide(&self) -> bool {
        true
    }
    fn assert_usable(&self, _: &Path) -> Result<()> {
        Ok(())
    }
    fn ready(&self) -> Result<()> {
        Ok(())
    }
    fn listing(&self, root: &Path) -> Listing {
        inventory::read_listing(root).unwrap_or_default()
    }
    fn mod_path(&self, root: &Path, name: &str) -> PathBuf {
        root.join(name)
    }
    fn find_mod(&self, root: &Path, name: &str) -> Option<FoundMod> {
        let names = [(name.to_owned(), true), (format!("{DISABLED_PREFIX}{name}"), false)];
        names
            .into_iter()
            .map(|(name, enabled)| FoundMod { path: root.join(name), enabled })
            .find(|found| found.path.exists())
    }
    fn mod_label<'a>(&self, name: &'a str) -> &'a str {
        name
    }
    fn mod_removed(&self, _: &Path, _: &Path) {}
    fn finder(&self, mods_path: &Path) -> Result<FindFolder> {
        let finder = Finder::new(mods_path)?;
        Ok(Box::new(move |name| finder.find(name)))
    }
    fn new_root(&self, mods_path: &Path, name: &str, place: Option<&Place>) -> Result<PathBuf> {
        Ok(shelves::new_root(mods_path, name, place)?)
    }
    /// An item stays under its tab.
    fn renamed_root(&self, _: &Path, root: &Path, name: &str) -> PathBuf {
        root.with_file_name(name)
    }
    fn incoming_root(&self, _: &Path, _: &str) -> Option<PathBuf> {
        None
    }
    /// In a sorted library the names of tabs in the game's roster are no items.
    fn skips_default(&self, mods_path: &Path, name: &str) -> bool {
        shelves::is_loose(name) && shelves::is_sorted(mods_path)
    }
    fn contents(&self, mods_path: &Path) -> Result<Contents> {
        let (mut items, shelves) = shelves::contents(mods_path).with_context(|| mods_path.display().to_string())?;
        items.retain(|item| !organization::is_legacy_container(&item.name));
        let roots: Vec<_> = items.iter().map(|item| item.root.clone()).collect();
        Ok(Contents { listings: inventory::scan_folders(&roots), items, shelves, containers: Vec::new() })
    }
    fn shelves(&self, mods_path: &Path, roster: &[String], names: &[&str]) -> Result<Option<LibraryShelves>> {
        Ok(Some(LibraryShelves::read(mods_path, roster, names.iter().copied())?))
    }
    fn count_parts(&self, _: &Path, _: &Listings) -> Result<Option<CountParts>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::games::definitions::{ARKNIGHTS, BUILTIN_GAMES};

    #[test]
    fn arknights_is_the_one_library_whose_folders_do_not_decide_its_tabs() {
        let games = BUILTIN_GAMES.iter().map(|game| game.id);
        let exceptions: Vec<_> = games.filter(|game_id| !library_of(game_id).folders_decide()).collect();
        assert_eq!(exceptions, [ARKNIGHTS]);
        // The code around the libraries never asks which game it is.
        for (file, text) in [
            ("directories", include_str!("directories.rs")),
            ("libraries", include_str!("libraries.rs")),
            ("editing", include_str!("editing.rs")),
            ("organization", include_str!("organization.rs")),
            ("cleanup", include_str!("cleanup.rs")),
            ("shelves", include_str!("shelves.rs")),
            ("shelf_migration", include_str!("shelf_migration.rs")),
            ("item_moves", include_str!("item_moves.rs")),
        ] {
            assert!(!text.contains("ARKNIGHTS") && !text.contains("arknights::GAME"), "{file}");
        }

        // Its folders keep their own form: an operator's parts, and categories at the top.
        let folder = tempfile::tempdir().unwrap();
        let mods = folder.path();
        let versions = [
            "干员/阿米娅/原皮 · 立绘 · 默认/A版",
            "干员/阿米娅/原皮 · 立绘 · 默认/DISABLED_B版",
            "剧情图集/图集 40/CG 01/本地导入",
        ];
        for version in versions {
            fs::create_dir_all(mods.join(version)).unwrap();
            fs::write(mods.join(version).join("x.png"), "").unwrap();
        }
        let own = library_of(ARKNIGHTS);
        let find = own.finder(mods).unwrap();
        let listed = own.listing(&find("阿米娅").unwrap()).mods.into_iter();
        let listed: Vec<_> = listed.map(|version| (version.mod_name, version.enabled)).collect();
        let part = |version: &str| format!("原皮 · 立绘 · 默认›{version}");
        assert_eq!(listed, [(part("A版"), true), (part("B版"), false)]);
        let found = own.find_mod(&find("剧情图集").unwrap(), "图集 40›CG 01›本地导入").unwrap();
        assert!(paths::same(&found.path, mods.join("剧情图集/图集 40/CG 01/本地导入")));
        assert_eq!(own.find_mod(&find("阿米娅").unwrap(), "没有›这个"), None);
        assert_eq!(own.shelves(mods, &[], &[]).unwrap(), None);
    }
}
