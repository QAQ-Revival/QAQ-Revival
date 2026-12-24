//! What lies in the characters' folders, read once for a whole list.
//!
//! A library has thousands of folders. Each one is listed a single time, on several threads,
//! and nothing asks for the attributes of single files.

use std::collections::HashMap;

use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    File,
    /// A link or a junction. It is neither: no list follows it.
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: EntryKind,
    pub name: String,
    pub path: PathBuf,
}

/// The folder of a Mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModFolder {
    /// The folder's own name with a `DISABLED_` prefix. For Arknights the levels below the
    /// character joined by `›`, with the prefix in front.
    pub name: String,
    /// The same without the prefix.
    pub mod_name: String,
    pub path: PathBuf,
    pub enabled: bool,
}

/// What lies directly in a character's folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub mods: Vec<ModFolder>,
    /// Names of the files beside the Mods, such as covers.
    pub files: Vec<String>,
    pub links: usize,
}

/// Listings by the character's folder.
pub type Listings = HashMap<PathBuf, Listing>;

/// A folder to walk and how many levels to go down; 1 lists only the folder itself.
#[derive(Clone, Debug)]
pub struct TreeRoot {
    pub path: PathBuf,
    pub depth: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    /// 1 for what lies directly in the root.
    pub level: usize,
    pub entry: Entry,
}

/// The entries of one folder in the order the disk returns them.
pub fn read_folder(folder: &Path) -> std::io::Result<Vec<Entry>> {
    let _ = folder;
    todo!()
}

/// Lists many character folders at once. One that cannot be read has an empty listing.
pub fn scan_folders(folders: &[PathBuf]) -> Listings {
    let _ = folders;
    todo!()
}

/// Everything below some folders, per root and each folder right before what is in it. Folders
/// whose name starts with a dot are named but not entered.
pub fn scan_tree(roots: &[TreeRoot]) -> Vec<Vec<TreeEntry>> {
    let _ = roots;
    todo!()
}
