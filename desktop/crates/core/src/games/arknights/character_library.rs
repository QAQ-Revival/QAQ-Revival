//! The Arknights library in the form [`characters::library`](crate::characters::library) asks every
//! library in. It is the exception to the common rule that the folders decide the tabs; why is said
//! there. Here a character is an operator or the folder of a category, and a Mod is a version of a
//! part: its name is the path below the character, see [`layout`].

use super::{layout, part_counts::Roster, preview, service};
use crate::{
    characters::{
        inventory::{Listing, Listings},
        library::{Contents, CountParts, FindFolder, FoundMod, Library},
        shelves::{Item, LibraryShelves, Place},
    },
    prelude::*,
};

pub(crate) struct ArknightsLibrary;

impl Library for ArknightsLibrary {
    fn folders_decide(&self) -> bool {
        false
    }
    fn assert_usable(&self, mods_path: &Path) -> Result<()> {
        service::validate_library(mods_path, None)
    }
    fn ready(&self) -> Result<()> {
        service::ready()
    }
    fn listing(&self, root: &Path) -> Listing {
        Listing { mods: layout::versions(root).unwrap_or_default(), ..Default::default() }
    }
    fn mod_path(&self, root: &Path, name: &str) -> PathBuf {
        layout::folder_path(root, name)
    }
    fn find_mod(&self, root: &Path, name: &str) -> Option<FoundMod> {
        layout::resolve_mod(root, name).map(|version| FoundMod { path: version.path, enabled: version.enabled })
    }
    fn mod_label<'a>(&self, name: &'a str) -> &'a str {
        layout::version_label(name)
    }
    /// The part or item a version was the last of goes with it.
    fn mod_removed(&self, mods_path: &Path, mod_path: &Path) {
        if let Some(folder) = mod_path.parent() {
            layout::prune(mods_path, folder);
        }
    }
    fn finder(&self, mods_path: &Path) -> Result<FindFolder> {
        let mods_path = mods_path.to_path_buf();
        Ok(Box::new(move |name| Some(layout::character_root(&mods_path, name))))
    }
    fn new_root(&self, mods_path: &Path, name: &str, _: Option<&Place>) -> Result<PathBuf> {
        Ok(layout::character_root(mods_path, name))
    }
    fn renamed_root(&self, mods_path: &Path, _: &Path, name: &str) -> PathBuf {
        layout::operator_base(mods_path).join(name)
    }
    /// A package is unpacked beside the library first. What it holds decides where it is filed.
    fn incoming_root(&self, mods_path: &Path, name: &str) -> Option<PathBuf> {
        Some(mods_path.join(layout::INCOMING).join(name))
    }
    /// The roster also names the older folders for what is no operator. Those have categories now.
    fn skips_default(&self, _: &Path, name: &str) -> bool {
        name == "UI" || layout::is_category_folder(name)
    }
    fn contents(&self, mods_path: &Path) -> Result<Contents> {
        let layout::Inventory { characters, listings, containers } = layout::inventory(mods_path)?;
        let items = characters.into_iter().map(|folder| Item { name: folder.name, root: folder.root, place: None });
        Ok(Contents { items: items.collect(), listings, containers, shelves: None })
    }
    fn shelves(&self, _: &Path, _: &[String], _: &[&str]) -> Result<Option<LibraryShelves>> {
        Ok(None)
    }
    fn count_parts(&self, mods_path: &Path, listings: &Listings) -> Result<Option<CountParts>> {
        let (roster, originals) = (Roster::new(mods_path, listings)?, preview::operator_catalogue());
        Ok(Some(Box::new(move |entry, names| roster.parts(entry, names, &originals))))
    }
}
