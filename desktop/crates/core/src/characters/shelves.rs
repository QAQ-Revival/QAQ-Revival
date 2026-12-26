//! Where the folders of a library lie. A library is sorted into tabs on disk, and the disk
//! decides:
//!
//! ```text
//! Mods/<Tab>/<Item>/<Mod>             a tab with items (a character, a weapon …) right below it
//! Mods/_<Tab>_/<Kind>/<Item>/<Mod>    a tab with kinds, each holding items
//! ```
//!
//! so anyone can add, rename or remove a tab or a kind in Explorer. The marker file says that a
//! library is sorted. One without it has the older flat layout, `Mods/<Item>/<Mod>`, which goes on
//! working until [`libraries`](super::libraries) has it sorted.
//!
//! Everything else in the manager knows an item by its name alone. A name found under two tabs
//! belongs to the first; the other is called `<name> (<Tab>)`. Arknights is the exception, see
//! [`library`](super::library). The Electron manager reads and writes the same folders.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
};

use icu_normalizer::ComposingNormalizerBorrowed;
use indexmap::IndexMap;

use super::inventory::{Entry, EntryKind, read_folder, without_disabled_prefix};
use crate::{prelude::*, support::collate};

pub const MARKER: &str = ".qaqr-layout.json";
pub const LAYOUT: u32 = 3;

/// The tab of every item whose name says nothing else.
pub const CHARACTERS: &str = "角色";
const WORLD: &str = "场景与载具";
const SCENES: &str = "大世界";

/// A folder items are kept in, by the names on disk.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub tab: String,
    /// The kind in a tab that has kinds.
    pub kind: Option<String>,
}

/// A tab of a library as the pages show it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryTab {
    pub name: String,
    /// Nothing for a tab with items right below it.
    pub kinds: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryShelves {
    pub tabs: Vec<LibraryTab>,
    /// The tabs are folders on disk. Until then items cannot be put elsewhere.
    pub sorted: bool,
}

impl Place {
    pub fn tab(tab: impl Into<String>) -> Self {
        Self { tab: tab.into(), kind: None }
    }
    pub fn kind(tab: impl Into<String>, kind: impl Into<String>) -> Self {
        Self { tab: tab.into(), kind: Some(kind.into()) }
    }
}

/// A place a library starts with.
struct Shelf {
    tab: &'static str,
    kind: Option<&'static str>,
    /// Folder names that speak for it.
    aliases: &'static [&'static str],
    /// The folders that stood for it before there were tabs.
    loose: &'static [&'static str],
}

const fn tab(tab: &'static str, aliases: &'static [&'static str], loose: &'static [&'static str]) -> Shelf {
    Shelf { tab, kind: None, aliases, loose }
}

const fn scenery(kind: &'static str, aliases: &'static [&'static str], loose: &'static [&'static str]) -> Shelf {
    Shelf { tab: WORLD, kind: Some(kind), aliases, loose }
}

/// Only a library that has something for it gets this tab.
const SHARED: &str = "公用";

const SHELVES: [Shelf; 10] = [
    tab(CHARACTERS, &[], &[]),
    tab("NPC", &["npc", "npcs", "非玩家角色", "剧情人物"], &["NPC"]),
    tab("武器", &["武器", "武器皮肤", "光锥", "weapon", "weapons", "light cones"], &["武器", "光锥"]),
    scenery(SCENES, &["大世界", "世界", "地图", "场景", "world", "environment"], &["大世界"]),
    scenery("滑翔翼", &["滑翔翼", "风之翼", "glider", "gliders"], &["滑翔翼"]),
    scenery("载具", &["载具", "vehicle", "vehicles"], &["载具"]),
    tab("界面", &["ui", "hud", "界面", "用户界面", "interface"], &["UI"]),
    tab(
        SHARED,
        &[
            "通用",
            "公用",
            "公共",
            "共享",
            "通用资源",
            "公用资源",
            "公共资源",
            "共享资源",
            "模块依赖",
            "依赖",
            "common",
            "shared",
            "dependencies",
            "modularfollow",
            "modularmenufocus",
            "modularpalette",
        ],
        &[],
    ),
    tab("功能", &["功能", "功能性", "工具", "功能模组", "utilities", "utility"], &["功能"]),
    tab("其他", &["其他", "其它", "杂项", "未分类", "other", "others", "misc"], &["其他"]),
];

/// The tabs a library starts with, in the order they are shown.
fn known_tabs() -> Vec<&'static str> {
    let mut tabs: Vec<&str> = SHELVES.iter().map(|shelf| shelf.tab).collect();
    tabs.dedup();
    tabs
}

/// The form names of items are compared in.
pub(super) fn normalize(name: &str) -> String {
    ComposingNormalizerBorrowed::new_nfkc().normalize(name.trim()).to_lowercase()
}

/// The place a folder's name speaks for. Without one it is a character. Only whole names count:
/// `UI-chan` stays a character.
pub fn place_of_name(name: &str) -> Option<Place> {
    let name = normalize(name);
    let shelf = SHELVES.iter().find(|shelf| shelf.aliases.contains(&name.as_str()))?;
    Some(Place { tab: shelf.tab.into(), kind: shelf.kind.map(str::to_owned) })
}

pub fn default_place(name: &str) -> Place {
    place_of_name(name).unwrap_or_else(|| Place::tab(CHARACTERS))
}

/// A folder from before there were tabs, when everything of one kind lay in one folder.
pub fn is_loose(name: &str) -> bool {
    SHELVES.iter().any(|shelf| shelf.loose.contains(&name))
}

/// The entries of a folder, none when it is not there.
pub(super) fn read(folder: &Path) -> io::Result<Vec<Entry>> {
    match read_folder(folder) {
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(Vec::new()),
        entries => entries,
    }
}

pub(super) fn folders(entries: &[Entry]) -> impl Iterator<Item = &Entry> {
    entries.iter().filter(|entry| entry.kind == EntryKind::Folder && !entry.name.starts_with('.'))
}

/// A folder with files like these at its top is a Mod someone dropped in, no tab and no item.
pub(super) fn is_mod(entries: &[Entry]) -> bool {
    const KINDS: [&str; 10] = ["ini", "pak", "utoc", "ucas", "buf", "ib", "vb", "dds", "efvk", "bem"];
    entries.iter().filter(|entry| entry.kind == EntryKind::File).any(|entry| {
        let name = entry.name.to_lowercase();
        let name = name.strip_suffix(".disabled").unwrap_or(&name);
        name.rsplit_once('.').is_some_and(|(_, kind)| KINDS.contains(&kind))
    })
}

pub fn is_sorted(mods_path: &Path) -> bool {
    mods_path.join(MARKER).exists()
}

/// `_<Tab>_`, the folder of a tab with kinds.
fn with_kinds(folder: &str) -> Option<&str> {
    folder.strip_prefix('_')?.strip_suffix('_').filter(|name| !name.is_empty())
}

pub struct Kind {
    pub name: String,
    pub directory: PathBuf,
}

/// A tab of a sorted library as it is on disk.
pub struct Tab {
    pub name: String,
    pub directory: PathBuf,
    pub kinds: Option<Vec<Kind>>,
    /// What lies in a tab without kinds.
    entries: Vec<Entry>,
}

/// The names the manager starts with first, then the others by name.
fn put_in_order<T>(items: &mut [T], known: &[&str], name: impl Fn(&T) -> &str) {
    let rank = |item: &T| known.iter().position(|known| *known == name(item)).unwrap_or(known.len());
    items.sort_by(|left, right| rank(left).cmp(&rank(right)).then_with(|| collate::compare(name(left), name(right))));
}

pub fn tabs(mods_path: &Path) -> io::Result<Vec<Tab>> {
    let mut found = Vec::new();
    for entry in folders(&read(mods_path)?) {
        // What is switched off as a whole at the top is a Mod or what a cleanup set aside.
        if without_disabled_prefix(&entry.name) != entry.name {
            continue;
        }
        let entries = read(&entry.path)?;
        if is_mod(&entries) {
            continue;
        }
        let Some(name) = with_kinds(&entry.name) else {
            found.push(Tab { name: entry.name.clone(), directory: entry.path.clone(), kinds: None, entries });
            continue;
        };
        let mut kinds: Vec<Kind> =
            folders(&entries).map(|kind| Kind { name: kind.name.clone(), directory: kind.path.clone() }).collect();
        let known: Vec<&str> =
            SHELVES.iter().filter(|shelf| shelf.tab == name).filter_map(|shelf| shelf.kind).collect();
        put_in_order(&mut kinds, &known, |kind| &kind.name);
        found.push(Tab {
            name: name.to_owned(),
            directory: entry.path.clone(),
            kinds: Some(kinds),
            entries: Vec::new(),
        });
    }
    put_in_order(&mut found, &known_tabs(), |tab| &tab.name);
    Ok(found)
}

/// An item of a library: a character, a weapon, … with its Mods right below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Unique in the library.
    pub name: String,
    pub root: PathBuf,
    /// Nothing in a flat library.
    pub place: Option<Place>,
}

pub fn items(mods_path: &Path) -> io::Result<Vec<Item>> {
    items_of(mods_path, is_sorted(mods_path))
}

/// The items of a package. One made from a sorted library can come without the marker.
pub fn package_items(folder: &Path) -> io::Result<Vec<Item>> {
    let sorted = is_sorted(folder)
        || folders(&read(folder)?).any(|entry| entry.name == CHARACTERS || with_kinds(&entry.name).is_some());
    items_of(folder, sorted)
}

fn items_of(mods_path: &Path, sorted: bool) -> io::Result<Vec<Item>> {
    if !sorted {
        let item = |entry: &Entry| Item { name: entry.name.clone(), root: entry.path.clone(), place: None };
        return Ok(folders(&read(mods_path)?).map(item).collect());
    }
    items_in(&tabs(mods_path)?)
}

/// The list and its tabs come from one reading, including tabs and kinds without items.
pub(super) fn contents(mods_path: &Path) -> io::Result<(Vec<Item>, Option<LibraryShelves>)> {
    if !is_sorted(mods_path) {
        return Ok((items_of(mods_path, false)?, None));
    }
    let tabs = tabs(mods_path)?;
    Ok((items_in(&tabs)?, Some(LibraryShelves::from_tabs(tabs))))
}

fn items_in(tabs: &[Tab]) -> io::Result<Vec<Item>> {
    let (mut taken, mut found) = (HashSet::new(), Vec::new());
    let mut add = |entries: &[Entry], place: Place| {
        for Entry { name, path, .. } in folders(entries) {
            let own = if taken.insert(normalize(name)) {
                name.clone()
            } else {
                let own = format!("{name} ({})", place.kind.as_ref().unwrap_or(&place.tab));
                taken.insert(normalize(&own));
                own
            };
            found.push(Item { name: own, root: path.clone(), place: Some(place.clone()) });
        }
    };
    for Tab { name, kinds, entries, .. } in tabs {
        match kinds {
            None => add(entries, Place::tab(name)),
            Some(kinds) => {
                for kind in kinds {
                    add(&read(&kind.directory)?, Place::kind(name, &kind.name));
                }
            }
        }
    }
    Ok(found)
}

/// The folders of items by name. For several names in a row the library is read once.
pub struct Finder(Folders);

enum Folders {
    Flat(PathBuf),
    Sorted(HashMap<String, PathBuf>),
}

impl Finder {
    pub fn new(mods_path: &Path) -> io::Result<Self> {
        if !is_sorted(mods_path) {
            return Ok(Self(Folders::Flat(mods_path.to_path_buf())));
        }
        let items = items_of(mods_path, true)?.into_iter().map(|item| (normalize(&item.name), item.root));
        Ok(Self(Folders::Sorted(items.collect())))
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        match &self.0 {
            Folders::Flat(mods_path) => Some(mods_path.join(name)).filter(|root| root.exists()),
            Folders::Sorted(roots) => roots.get(&normalize(name)).cloned(),
        }
    }
}

/// The folder of an item, when it has one.
pub fn root_of(mods_path: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    Ok(Finder::new(mods_path)?.find(name))
}

/// Where a place is on disk. A tab the user removed is made again only for something that has to
/// go there.
pub fn directory_of(mods_path: &Path, place: &Place) -> io::Result<PathBuf> {
    Ok(directory_in(mods_path, &tabs(mods_path)?, place))
}

fn directory_in(mods_path: &Path, tabs: &[Tab], place: &Place) -> PathBuf {
    let found = tabs.iter().find(|tab| tab.name == place.tab);
    match (found, &place.kind) {
        (Some(Tab { directory, kinds: None, .. }), _) => directory.clone(),
        (Some(Tab { directory, .. }), Some(kind)) => directory.join(kind),
        (Some(Tab { directory, kinds: Some(kinds), .. }), None) => {
            kinds.first().map_or_else(|| directory.join(SCENES), |kind| kind.directory.clone())
        }
        (None, Some(kind)) => mods_path.join(format!("_{}_", place.tab)).join(kind),
        (None, None) => mods_path.join(&place.tab),
    }
}

/// Creating a roster only adds item folders, so the tabs need not be read again for each name.
pub(super) fn default_roots(mods_path: &Path) -> io::Result<impl FnMut(&str) -> PathBuf + '_> {
    let tabs = tabs(mods_path)?;
    let mut roots: HashMap<_, _> =
        items_in(&tabs)?.into_iter().map(|item| (normalize(&item.name), item.root)).collect();
    Ok(move |name: &str| {
        roots
            .entry(normalize(name))
            .or_insert_with(|| directory_in(mods_path, &tabs, &default_place(name)).join(name))
            .clone()
    })
}

/// The folder an item has or gets: the existing one, or one at its place, which its name says
/// when none is given.
pub fn new_root(mods_path: &Path, name: &str, place: Option<&Place>) -> io::Result<PathBuf> {
    if let Some(root) = root_of(mods_path, name)? {
        return Ok(root);
    }
    if !is_sorted(mods_path) {
        return Ok(mods_path.join(name));
    }
    let folder = match place {
        Some(place) => directory_of(mods_path, place)?,
        None => directory_of(mods_path, &default_place(name))?,
    };
    Ok(folder.join(name))
}

/// The place an item has in one library, for its folder in another loader's.
pub fn place_of(mods_path: &Path, name: &str) -> io::Result<Option<Place>> {
    if !is_sorted(mods_path) {
        return Ok(None);
    }
    let name = normalize(name);
    Ok(items(mods_path)?.into_iter().find(|item| normalize(&item.name) == name).and_then(|item| item.place))
}

/// Mods that lie at the top of a sorted library instead of in an item.
pub fn strays(mods_path: &Path) -> io::Result<Vec<Entry>> {
    let mut found = Vec::new();
    for entry in folders(&read(mods_path)?) {
        if is_mod(&read(&entry.path)?) {
            found.push(entry.clone());
        }
    }
    Ok(found)
}

/// The levels of a path below a folder, none for the folder itself. Nothing for a path outside.
pub(crate) fn levels_below(folder: &Path, path: &Path) -> Option<Vec<String>> {
    if !paths::is_inside(path, folder) {
        return None;
    }
    let above = paths::resolve(folder).components().count();
    Some(paths::resolve(path).components().skip(above).map(|part| part.as_os_str().to_string_lossy().into()).collect())
}

/// Where a path inside a library belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    /// The item's name.
    pub name: String,
    pub root: PathBuf,
    /// The levels below the item's folder.
    pub rest: Vec<String>,
}

pub fn identify(mods_path: &Path, path: &Path) -> Option<Located> {
    let levels = levels_below(mods_path, path)?;
    let sorted = is_sorted(mods_path);
    let depth = if sorted { mod_depth(&levels, true) - 1 } else { 1 };
    if levels.len() < depth {
        return None;
    }
    let root = levels[..depth].iter().fold(mods_path.to_path_buf(), |root, level| root.join(level));
    let name = if sorted {
        items(mods_path).ok()?.into_iter().find(|item| paths::same(&item.root, &root))?.name
    } else {
        levels[0].clone()
    };
    Some(Located { name, root, rest: levels[depth..].to_vec() })
}

/// How many levels a path inside a library has down to its Mod's folder, for its first levels.
pub fn mod_depth(levels: &[impl AsRef<str>], sorted: bool) -> usize {
    let first = levels.first().map(AsRef::as_ref).unwrap_or_default();
    if sorted {
        return if with_kinds(first).is_some() { 4 } else { 3 };
    }
    if super::organization::is_legacy_container(first) { 3 } else { 2 }
}

/// Says that a library is sorted. `moved` says where the folders of the flat library went, for
/// whoever has to find one again.
pub(super) fn write_marker(mods_path: &Path, moved: Option<&IndexMap<String, String>>) -> io::Result<()> {
    let marker = match moved {
        Some(moved) => json!({ "version": LAYOUT, "moved": moved }),
        None => json!({ "version": LAYOUT }),
    };
    fs::write(mods_path.join(MARKER), format!("{marker}\n"))
}

/// The folders of the places a library starts with.
#[derive(Debug)]
pub(super) struct Arrangement(Vec<(Place, String)>);

impl Arrangement {
    /// `roster` is the game's bundled list, which names the kinds of scenery it has; `places` are
    /// those of the folders there are already. One kind alone needs no folder.
    pub fn new(roster: &[String], places: &[Place]) -> Self {
        let place = |shelf: &Shelf| Place { tab: shelf.tab.into(), kind: shelf.kind.map(str::to_owned) };
        let is_used = |shelf: &Shelf| places.contains(&place(shelf));
        let is_kept = |shelf: &&Shelf| match shelf.kind {
            None => shelf.tab != SHARED || is_used(shelf),
            Some(kind) => {
                kind == SCENES
                    || is_used(shelf)
                    || shelf.loose.iter().any(|name| roster.iter().any(|known| known == name))
            }
        };
        let kept: Vec<&Shelf> = SHELVES.iter().filter(is_kept).collect();
        let divided = kept.iter().filter(|shelf| shelf.kind.is_some()).count() > 1;
        let folder = |shelf: &Shelf| match shelf.kind {
            Some(kind) if divided => format!("_{}_/{kind}", shelf.tab),
            _ => shelf.tab.to_owned(),
        };
        Self(kept.into_iter().map(|shelf| (place(shelf), folder(shelf))).collect())
    }

    /// Relative to the library, with forward slashes.
    pub fn folders(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(_, folder)| folder.as_str())
    }

    pub fn folder_of<'a>(&'a self, place: &'a Place) -> &'a str {
        self.0.iter().find(|(known, _)| known == place).map_or(place.tab.as_str(), |(_, folder)| folder)
    }
}

/// The tabs a new library gets.
pub(super) fn create_tabs(mods_path: &Path, roster: &[String]) -> io::Result<()> {
    Arrangement::new(roster, &[]).folders().try_for_each(|folder| fs::create_dir_all(mods_path.join(folder)))
}

impl LibraryShelves {
    fn from_tabs(tabs: Vec<Tab>) -> Self {
        let tab = |tab: Tab| LibraryTab {
            name: tab.name,
            kinds: tab.kinds.map(|kinds| kinds.into_iter().map(|kind| kind.name).collect()),
        };
        Self { tabs: tabs.into_iter().map(tab).collect(), sorted: true }
    }

    /// The tabs with their kinds as the library shows them. A flat library that could not be sorted
    /// yet (its game is open, a folder is in use) already looks the same, by the names of its items.
    pub(super) fn read<'a>(
        mods_path: &Path,
        roster: &[String],
        names: impl IntoIterator<Item = &'a str>,
    ) -> io::Result<Self> {
        if is_sorted(mods_path) {
            return Ok(Self::from_tabs(tabs(mods_path)?));
        }
        let places: Vec<Place> = names.into_iter().map(default_place).collect();
        let mut tabs: Vec<LibraryTab> = Vec::new();
        for (place, folder) in &Arrangement::new(roster, &places).0 {
            let divided = folder.contains('/');
            match tabs.iter_mut().find(|tab| tab.name == place.tab) {
                None => {
                    let kinds = divided.then(|| place.kind.iter().cloned().collect());
                    tabs.push(LibraryTab { name: place.tab.clone(), kinds });
                }
                Some(tab) => tab.kinds.get_or_insert_default().extend(place.kind.clone()),
            }
        }
        Ok(Self { tabs, sorted: false })
    }

    /// Where an item of a library that is not sorted yet is shown.
    pub(super) fn default_place(&self, name: &str) -> Place {
        let place = default_place(name);
        let has_kinds = self.tabs.iter().any(|tab| tab.name == place.tab && tab.kinds.is_some());
        Place { kind: place.kind.filter(|_| has_kinds), ..place }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(files: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let mods = folder.path().join("Mods");
        for file in files {
            let path = mods.join(file);
            if file.ends_with('/') {
                fs::create_dir_all(path).unwrap();
            } else {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, file).unwrap();
            }
        }
        (folder, mods)
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_folders_on_disk_decide_the_tabs_their_kinds_and_the_items() {
        let (_folder, mods) = library(&[
            "角色/今汐/A/mod.ini",
            "武器/千古洑流/B/mod.ini",
            "_场景与载具_/滑翔翼/云海之翼/C/mod.ini",
            "_场景与载具_/大世界/",
            "_宠物_/猫/橘猫/D/mod.ini",
            "收藏/今汐/E/mod.ini",
            "散落/mod.ini",
            "DISABLED_loose-root-1/x/mod.ini",
            "说明.md",
            ".idea/x",
        ]);
        // Without the marker it is a flat library: every folder at the top is an item.
        assert_eq!(root_of(&mods, "武器").unwrap(), Some(mods.join("武器")));
        assert_eq!(new_root(&mods, "新角色", None).unwrap(), mods.join("新角色"));
        let packed = package_items(&mods).unwrap();
        assert_eq!(packed.iter().find(|item| item.name == "橘猫").unwrap().place, Some(Place::kind("宠物", "猫")));

        write_marker(&mods, None).unwrap();
        assert_eq!(fs::read_to_string(mods.join(MARKER)).unwrap(), "{\"version\":3}\n");
        let shelves = LibraryShelves::read(&mods, &[], []).unwrap();
        let tab = |name: &str, kinds: Option<&[&str]>| LibraryTab { name: name.into(), kinds: kinds.map(names) };
        let expected = [
            tab("角色", None),
            tab("武器", None),
            tab("场景与载具", Some(&["大世界", "滑翔翼"])),
            tab("宠物", Some(&["猫"])),
            tab("收藏", None),
        ];
        assert_eq!((shelves.tabs.as_slice(), shelves.sorted), (expected.as_slice(), true));
        let (items, layout) = contents(&mods).unwrap();
        assert_eq!(layout, Some(shelves));
        let found: Vec<_> = items.into_iter().map(|item| (item.name, item.place.unwrap())).collect();
        let expected = [
            ("今汐", Place::tab("角色")),
            ("千古洑流", Place::tab("武器")),
            ("云海之翼", Place::kind("场景与载具", "滑翔翼")),
            ("橘猫", Place::kind("宠物", "猫")),
            ("今汐 (收藏)", Place::tab("收藏")),
        ];
        assert_eq!(found, expected.map(|(name, place)| (name.to_owned(), place)));
        let find = |name: &str| root_of(&mods, name).unwrap();
        assert_eq!(find("今汐"), Some(mods.join("角色").join("今汐")));
        assert_eq!(find("今汐 (收藏)"), Some(mods.join("收藏").join("今汐")));
        assert_eq!(find("没有"), None);
        assert_eq!(strays(&mods).unwrap().into_iter().map(|entry| entry.name).collect::<Vec<_>>(), ["散落"]);

        // Where something new goes: by its name, or where it was asked for.
        let new = |name: &str, place: Option<Place>| new_root(&mods, name, place.as_ref()).unwrap();
        assert_eq!(new("新角色", None), mods.join("角色").join("新角色"));
        assert_eq!(new("载具", None), mods.join("_场景与载具_").join("载具").join("载具"));
        assert_eq!(new("黑猫", Some(Place::kind("宠物", "猫"))), mods.join("_宠物_").join("猫").join("黑猫"));
        assert_eq!(new("山", Some(Place::tab("场景与载具"))), mods.join("_场景与载具_").join("大世界").join("山"));
        let mut defaults = default_roots(&mods).unwrap();
        for name in ["今汐", "今汐 (收藏)", "橘猫", "新角色", "载具", "NPC"] {
            assert_eq!(defaults(name), new(name, None));
        }
        assert_eq!(defaults("ＡＢＣ"), defaults("abc"));
        let cat = mods.join("_宠物_").join("猫").join("橘猫");
        let located = Located { name: "橘猫".into(), root: cat.clone(), rest: names(&["D", "mod.ini"]) };
        assert_eq!(identify(&mods, &cat.join("D").join("mod.ini")), Some(located));
        assert_eq!(identify(&mods, &mods.join("..").join("x")), None);
        assert_eq!([mod_depth(&["角色", "今汐", "A"], true), mod_depth(&["_宠物_", "猫"], true)], [3, 4]);
        assert_eq!([mod_depth(&["今汐"], false), mod_depth(&["Characters"], false)], [2, 3]);
    }

    #[test]
    fn every_game_starts_with_the_same_tabs_and_only_the_kinds_of_scenery_it_has() {
        let games = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../runtime-resources/games");
        for (game, kinds) in [
            ("wuwa", ["大世界", "滑翔翼", "载具"].as_slice()),
            ("genshin-impact", &["大世界", "滑翔翼"]),
            ("neverness-to-everness", &["大世界", "载具"]),
            ("zzz", &[]),
            ("honkai-star-rail", &[]),
            ("endfield", &[]),
            ("silver-palace", &[]),
            ("azur-promilia", &[]),
        ] {
            let file = games.join(game).join("character-config.json");
            let config: super::super::catalog::CharacterConfig = crate::json_store::read(&file).unwrap();
            let roster = config.default_characters;
            let shelves =
                LibraryShelves::read(&games.join("none"), &roster, roster.iter().map(String::as_str)).unwrap();
            let tabs: Vec<_> = shelves.tabs.iter().map(|tab| tab.name.as_str()).collect();
            assert_eq!(tabs, ["角色", "NPC", "武器", "场景与载具", "界面", "功能", "其他"], "{game}");
            assert_eq!(shelves.tabs[3].kinds.clone().unwrap_or_default(), kinds, "{game}");
            let scenes = shelves.default_place("大世界");
            assert_eq!(scenes.kind.is_some(), !kinds.is_empty(), "{game}");
            assert_eq!(shelves.default_place("UI-chan"), Place::tab("角色"));
        }
        // A folder of a kind the roster does not name still gets its place.
        let arrangement = Arrangement::new(&names(&["大世界"]), &[Place::kind("场景与载具", "载具")]);
        let folders: Vec<_> = arrangement.folders().collect();
        assert_eq!(folders[3..5], ["_场景与载具_/大世界", "_场景与载具_/载具"]);
    }
}
