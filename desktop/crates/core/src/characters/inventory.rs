//! What lies in the characters' folders, read once for a whole list.
//!
//! A library has thousands of folders. Each one is listed a single time, on several threads,
//! and nothing asks for the attributes of single files.

use std::{
    collections::HashMap,
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    thread,
};

use super::directories::ModCounts;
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

/// The prefix of a Mod that is switched off.
pub const DISABLED_PREFIX: &str = "DISABLED_";

/// A folder name without the prefix, in whatever case that is written.
pub fn without_disabled_prefix(name: &str) -> &str {
    match name.get(..DISABLED_PREFIX.len()) {
        Some(prefix) if prefix.eq_ignore_ascii_case(DISABLED_PREFIX) => &name[DISABLED_PREFIX.len()..],
        _ => name,
    }
}

impl ModFolder {
    /// The folder of a Mod in a library that keeps Mods right below their character.
    pub fn new(name: String, path: PathBuf) -> Self {
        Self {
            mod_name: without_disabled_prefix(&name).to_owned(),
            enabled: !name.starts_with(DISABLED_PREFIX),
            name,
            path,
        }
    }
}

impl Listing {
    pub fn counts(&self) -> ModCounts {
        ModCounts {
            mod_count: self.mods.len(),
            enabled_count: self.mods.iter().filter(|folder| folder.enabled).count(),
        }
    }
}

/// Windows keeps the kind in the listing. The name is already in an owned buffer.
fn read_entries(folder: &Path, mut visit: impl FnMut(EntryKind, String, PathBuf)) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let kind = if kind.is_dir() {
            EntryKind::Folder
        } else if kind.is_file() {
            EntryKind::File
        } else {
            EntryKind::Link
        };
        let name = entry.file_name();
        let path = folder.join(&name);
        let name = name.into_string().unwrap_or_else(|name| name.to_string_lossy().into_owned());
        visit(kind, name, path);
    }
    Ok(())
}

/// The entries of one folder in the order the disk returns them.
pub fn read_folder(folder: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    read_entries(folder, |kind, name, path| entries.push(Entry { kind, name, path }))?;
    Ok(entries)
}

/// Every folder of a character is a Mod, also one whose name starts with a dot.
pub fn read_listing(folder: &Path) -> std::io::Result<Listing> {
    let mut listing = Listing::default();
    read_entries(folder, |kind, name, path| match kind {
        EntryKind::Folder => listing.mods.push(ModFolder::new(name, path)),
        EntryKind::File => listing.files.push(name),
        EntryKind::Link => listing.links += 1,
    })?;
    Ok(listing)
}

/// Work several threads share out among themselves.
struct Shared<T, R> {
    items: Vec<T>,
    work: fn(&T) -> R,
    next: AtomicUsize,
    /// The results so far and how many items are finished.
    found: Mutex<(Vec<Option<R>>, usize)>,
    changed: Condvar,
}

impl<T, R> Shared<T, R> {
    /// Takes the next items until none are left.
    fn run(&self) {
        const PIECE: usize = 8;
        loop {
            let start = self.next.fetch_add(PIECE, Relaxed);
            let Some(piece) =
                self.items.get(start..(start + PIECE).min(self.items.len())).filter(|piece| !piece.is_empty())
            else {
                return;
            };
            let results = catch_unwind(AssertUnwindSafe(|| piece.iter().map(self.work).collect::<Vec<_>>()));
            let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
            for (place, result) in results.into_iter().flatten().enumerate() {
                found.0[start + place] = Some(result);
            }
            found.1 += piece.len();
            self.changed.notify_all();
        }
    }
}

/// Runs `work` for every item with the help of other threads. This thread does its share, and
/// what it waits for has begun: while a game keeps the processors busy a new thread may take
/// longer to start than the whole work.
pub(crate) fn spread<T: Send + Sync + 'static, R: Send + 'static>(items: Vec<T>, work: fn(&T) -> R) -> Vec<R> {
    let count = items.len();
    if count < 32 {
        return items.iter().map(work).collect();
    }
    let threads = thread::available_parallelism().map_or(4, usize::from).min(12).min(count / 32 + 1);
    let shared = Arc::new(Shared {
        items,
        work,
        next: AtomicUsize::new(0),
        found: Mutex::new(((0..count).map(|_| None).collect(), 0)),
        changed: Condvar::new(),
    });
    for _ in 1..threads {
        let shared = shared.clone();
        blocking::unblock(move || shared.run()).detach();
    }
    shared.run();
    let found = shared.found.lock().unwrap_or_else(PoisonError::into_inner);
    let mut found = shared.changed.wait_while(found, |found| found.1 < count).unwrap_or_else(PoisonError::into_inner);
    let results = std::mem::take(&mut found.0);
    results.into_iter().zip(&shared.items).map(|(result, item)| result.unwrap_or_else(|| work(item))).collect()
}

/// Lists many character folders at once. One that cannot be read has an empty listing.
pub fn scan_folders(folders: &[PathBuf]) -> Listings {
    let found = spread(folders.to_vec(), |folder| read_listing(folder).unwrap_or_default());
    folders.iter().cloned().zip(found).collect()
}

/// Everything below some folders, per root and each folder right before what is in it. Folders
/// whose name starts with a dot are named but not entered.
pub fn scan_tree(roots: &[TreeRoot]) -> Vec<Vec<TreeEntry>> {
    fn descend(entry: Entry, level: usize, depth: usize, found: &mut Vec<TreeEntry>) {
        let below = (level < depth && entry.kind == EntryKind::Folder && !entry.name.starts_with('.'))
            .then(|| read_folder(&entry.path).unwrap_or_default());
        found.push(TreeEntry { level, entry });
        for entry in below.into_iter().flatten() {
            descend(entry, level + 1, depth, found);
        }
    }
    // The roots differ a lot in size: one holds a thousand folders, another two. So the
    // folders right below them are what the threads share out.
    let tops = spread(roots.to_vec(), |root| read_folder(&root.path).unwrap_or_default());
    let mut folders = Vec::new();
    let mut owners = Vec::new();
    for (owner, (root, entries)) in roots.iter().zip(tops).enumerate() {
        owners.extend(entries.iter().map(|_| owner));
        folders.extend(entries.into_iter().map(|entry| (root.depth, entry)));
    }
    let below = spread(folders, |(depth, entry)| {
        let mut found = Vec::new();
        descend(entry.clone(), 1, *depth, &mut found);
        found
    });
    let mut trees: Vec<Vec<TreeEntry>> = roots.iter().map(|_| Vec::new()).collect();
    for (owner, found) in owners.into_iter().zip(below) {
        trees[owner].extend(found);
    }
    trees
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_lists_each_folder_before_its_own_entries_and_stops_at_the_depth_asked_for() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        fs::create_dir_all(root.join("立绘/DISABLED_甲/resources")).unwrap();
        fs::create_dir_all(root.join(".hidden/inside")).unwrap();
        let roots = [root.to_path_buf(), root.join("missing")].map(|path| TreeRoot { path, depth: 2 });
        let trees = scan_tree(&roots);
        let names: Vec<_> = trees[0].iter().map(|found| (found.level, found.entry.name.as_str())).collect();
        assert_eq!(names, [(1, ".hidden"), (1, "立绘"), (2, "DISABLED_甲")]);
        assert_eq!(trees[0][2].entry.path, root.join("立绘").join("DISABLED_甲"));
        assert!(trees[1].is_empty());
    }

    #[test]
    fn many_folders_keep_their_own_listings() {
        let folder = tempfile::tempdir().unwrap();
        let folders: Vec<_> = (0..200).map(|index| folder.path().join(format!("角色{index}"))).collect();
        for (index, path) in folders.iter().enumerate() {
            fs::create_dir_all(path.join(format!("DISABLED_{index}"))).unwrap();
            fs::write(path.join("info.json"), "{}").unwrap();
        }
        fs::remove_dir_all(&folders[7]).unwrap();
        let listings = scan_folders(&folders);
        assert_eq!(listings.len(), 200);
        assert_eq!(listings[&folders[7]], Listing::default());
        let listing = &listings[&folders[150]];
        assert_eq!(listing.counts(), ModCounts { mod_count: 1, enabled_count: 0 });
        assert_eq!(
            (listing.mods[0].mod_name.as_str(), listing.files.as_slice()),
            ("150", ["info.json".to_owned()].as_slice())
        );
    }
}
