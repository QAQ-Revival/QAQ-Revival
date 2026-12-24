//! The library can be tidied in Explorer: folders renamed, moved, copied, added and deleted. This
//! brings the manager's knowledge back in line. A folder it knows is recognised by its identity on
//! the volume, so a new name loses nothing. Compatible versions can share a folder.

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex, PoisonError},
};

use regex::Regex;

use super::{
    bundle_selection::available,
    files::{self, BINDING_FIELD, Managed, ReadOptions, WalkOptions, file_name, is_disabled, strip_disabled},
    filing::{self, FileOptions, Folders},
    layout::{self, Inventory, ModName, Version},
    library::targets_overlap,
    names::Names,
    resource_groups::{BundlePart, bundle_of},
    stat::{self, Kind},
};
use crate::{characters::inventory::EntryKind, mods::store, prelude::*, support::collate};

fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn part_folder(directory: &Path) -> &Path {
    directory.parent().unwrap_or(directory)
}

/// A file the game could load, now or once it is converted.
fn is_content(name: &str) -> bool {
    let extension = files::extension(name);
    files::is_bundle(&extension) || matches!(extension.as_str(), ".png" | ".skel" | ".atlas")
}

/// A folder that holds a package itself, not further levels of the library.
fn is_package(directory: &Path) -> bool {
    let list = |folder: &Path| files::read_folder(folder).unwrap_or_default();
    list(directory).iter().any(|entry| match entry.kind {
        Kind::File => is_content(&entry.name) && !files::is_ignored(&entry.name),
        Kind::Folder => {
            entry.name.eq_ignore_ascii_case("resources")
                || list(&directory.join(&entry.name))
                    .iter()
                    .any(|child| child.kind == Kind::File && files::is_bundle(&files::extension(&child.name)))
        }
        _ => false,
    })
}

/// A package outside the places versions are kept in.
struct Stray {
    directory: PathBuf,
    /// The folder it was found under, which may name its operator.
    hint: String,
}

fn strays(library: &Path, inventory: &Inventory) -> Vec<Stray> {
    let folders = |folder: &Path| {
        let children = files::read_folder(folder).unwrap_or_default().into_iter();
        children.filter(|child| child.kind == Kind::Folder).map(|child| child.name).collect::<Vec<_>>()
    };
    let mut found = Vec::new();
    for name in folders(library) {
        let top = library.join(&name);
        let incoming = name == layout::INCOMING;
        if !incoming && (name.starts_with('.') || name == layout::OPERATORS || layout::is_category_folder(&name)) {
            continue;
        }
        // A folder of the older layout, or a package dropped at the top.
        let groups = if incoming { folders(&top).iter().map(|group| top.join(group)).collect() } else { vec![top] };
        for group in groups {
            if !incoming && is_package(&group) {
                found.push(Stray { directory: group, hint: String::new() });
                continue;
            }
            for child in folders(&group).iter().filter(|child| !child.starts_with('.')) {
                let directory = group.join(child);
                if is_package(&directory) {
                    found.push(Stray { directory, hint: file_name(&group) });
                }
            }
        }
    }
    // Below a category, but not as deep as a version: its resources lie among the folders of the next level.
    for container in &inventory.containers {
        if container.level == 0 && container.directory.parent() == Some(library) {
            continue;
        }
        let holds = container.children.iter().any(|entry| match entry.kind {
            EntryKind::File => is_content(&entry.name) && !files::is_ignored(&entry.name),
            _ => entry.name.eq_ignore_ascii_case("resources"),
        });
        if holds {
            let named = container.level > 0 && !layout::is_category_folder(&container.name);
            let hint = if named { container.name.clone() } else { String::new() };
            found.push(Stray { directory: container.directory.clone(), hint });
        }
    }
    found
}

/// Folders without anything the game could load, by the time they were last changed. They are not
/// looked into again until something is put into them.
static IDLE: Mutex<Option<HashMap<PathBuf, i64>>> = Mutex::new(None);

fn changed_at(directory: &Path) -> i64 {
    stat::read(directory).ok().flatten().map_or(0, |stat| stat.modified_ns)
}

fn is_idle(directory: &Path) -> bool {
    let known = IDLE.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().get(directory).copied();
    known.is_some_and(|time| time == changed_at(directory))
}

fn leave(directory: &Path) {
    let time = changed_at(directory);
    IDLE.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(directory.to_path_buf(), time);
}

/// The names a version was addressed by, from its key in the database, which has no capitals.
fn formerly(library: &Path, owner: &str) -> Option<ModName> {
    let base = store::owner(&library.join("-"));
    let below = owner.strip_prefix(base.strip_suffix('-')?)?;
    let (top, rest) = below.split_once('/')?;
    let names = files::read_folder(library).unwrap_or_default().into_iter().map(|child| child.name);
    let category = std::iter::once(layout::OPERATORS.to_owned()).chain(names).find(|name| name.to_lowercase() == top)?;
    layout::identify(library, &files::join(&library.join(category), rest)).map(|found| found.name)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub from: ModName,
    pub to: ModName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The folder below the library.
    pub name: String,
    pub error: String,
}

/// What was taken over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tidied {
    pub recognised: usize,
    pub filed: usize,
    pub switched_off: usize,
    pub moved: Vec<Moved>,
    pub failed: Vec<Failure>,
    /// Folders above versions lost their prefix, and with it the names below them changed. The
    /// next pass goes on from a fresh listing.
    pub renamed: bool,
}

struct Findings<'a> {
    listed: Vec<&'a Version>,
    /// The identity of every folder the database knows.
    owners: HashMap<String, String>,
    unknown: Vec<&'a Version>,
    outside: Vec<Stray>,
    /// Folders above versions that carry the prefix, which only a version may.
    prefixed: Vec<PathBuf>,
}

fn look<'a>(library: &Path, inventory: &'a Inventory) -> Result<Findings<'a>> {
    let listed: Vec<_> = inventory.versions().collect();
    let owners = filing::all_values(filing::FOLDER)?;
    let new = |version: &&&Version| !owners.contains_key(&store::owner(&version.path)) && !is_idle(&version.path);
    let unknown = listed.iter().filter(new).copied().collect();
    let prefixed = inventory.containers.iter().filter(|it| it.level > 0 && is_disabled(&file_name(&it.directory)));
    let prefixed = prefixed.map(|it| it.directory.clone()).collect();
    Ok(Findings { unknown, outside: strays(library, inventory), prefixed, listed, owners })
}

/// Whether there is something to take over. `inventory` is a fresh one.
pub fn is_needed(library: &Path, inventory: &Inventory) -> Result<bool> {
    let found = look(library, inventory)?;
    Ok(!found.unknown.is_empty()
        || !found.outside.is_empty()
        || !found.prefixed.is_empty()
        || has_conflicts(&found.listed)?)
}

/// Takes over what was changed. `inventory` is a fresh one. Nothing when there was nothing to do.
pub fn tidy(library: &Path, inventory: &Inventory, names: &Names) -> Result<Option<Tidied>> {
    let Findings { listed, owners, unknown, outside, prefixed } = look(library, inventory)?;
    let mut result = Tidied::default();
    // On a folder above a version the prefix says that everything below is off.
    for directory in prefixed.into_iter().rev() {
        let plain = directory.with_file_name(strip_disabled(&file_name(&directory)));
        if plain.exists() {
            continue;
        }
        for version in listed.iter().filter(|version| version.enabled && files::inside(&version.path, &directory)) {
            filing::rename(&version.path, false)?;
        }
        files::rename_directory(&directory, &plain)?;
        result.renamed = true;
    }
    if result.renamed {
        return Ok(Some(result));
    }

    // A renamed or moved folder is still the same folder.
    let mut fresh = Vec::new();
    if !unknown.is_empty() {
        let present: HashSet<_> = listed.iter().map(|version| store::owner(&version.path)).collect();
        let by_identity: HashMap<_, _> = owners.iter().map(|(owner, identity)| (identity.as_str(), owner)).collect();
        store::transaction(|| {
            for version in unknown {
                let (identity, owner) = (filing::identity(&version.path)?, store::owner(&version.path));
                if let Some(known) = by_identity.get(identity.as_str()).filter(|known| !present.contains(**known)) {
                    filing::move_rows(known, &owner)?;
                    result.recognised += 1;
                    let from = formerly(library, known);
                    if let (Some(from), Some(to)) = (from, layout::identify(library, &version.path)) {
                        result.moved.push(Moved { from, to: to.name });
                    }
                } else if adopt_copy(&version.path, &owner, &identity)? {
                    result.recognised += 1;
                } else {
                    fresh.push(version);
                }
            }
            Ok(())
        })?;
    }
    if !fresh.is_empty() || !outside.is_empty() {
        let mut tidy = Tidy { library, names, folders: Folders::new(library)?, result };
        for version in fresh {
            if let Err(error) = tidy.settle(version) {
                tidy.fail(&version.path, &error);
            }
        }
        for Stray { directory, hint } in outside.iter().filter(|stray| stray.directory.exists()) {
            tidy.put(directory, hint);
        }
        result = tidy.result;
    }
    result.switched_off = if result.filed + result.recognised > 0 {
        exclusive(&layout::all_versions(library)?, &mut |_, _| Ok(()))?
    } else {
        exclusive(&listed.into_iter().cloned().collect::<Vec<_>>(), &mut |_, _| Ok(()))?
    };
    let changed = result.recognised + result.filed + result.switched_off + result.failed.len() > 0;
    Ok(changed.then_some(result))
}

struct Tidy<'a> {
    library: &'a Path,
    names: &'a Names,
    folders: Folders,
    result: Tidied,
}

impl Tidy<'_> {
    fn fail(&mut self, directory: &Path, error: &Error) {
        let name = files::relative(directory, self.library);
        self.result.failed.push(Failure { name, error: error.to_string() });
    }

    fn put(&mut self, directory: &Path, hint: &str) {
        match filing::file(directory, &mut self.folders, FileOptions::new(self.names, hint)) {
            Ok(_) => self.result.filed += 1,
            Err(error) => self.fail(directory, &error),
        }
    }

    /// A new folder at the right level stays where it was put, whatever its part and item are
    /// called there: if it holds one part, that part and item have no other folder, and it lies
    /// with what it is of.
    fn settle(&mut self, version: &Version) -> Result<()> {
        let levels = layout::levels(self.library, &version.path);
        let hint = if levels[0] == layout::OPERATORS { levels[1].clone() } else { String::new() };
        // Nothing the game could load: it is left as it is.
        if !files::walk(&version.path, WalkOptions::names(), None)?.files.iter().any(|file| is_content(&file.name)) {
            leave(&version.path);
            return Ok(());
        }
        let options = FileOptions { enabled: version.enabled, ..FileOptions::new(self.names, &hint) };
        let plan = filing::plan(&version.path, &mut self.folders, options)?;
        let Some(only) = plan.versions.first() else { return Ok(()) };
        let holds = self.folders.holds(part_folder(&version.path)).map(str::to_owned);
        let right = layout::levels(self.library, &only.target);
        let own_item = levels[0] != layout::OPERATORS && !self.folders.is_settled(&only.item_id);
        let belongs = levels[0] == right[0] && (levels[1] == right[1] || own_item);
        let free = !self.folders.is_settled(&only.key)
            && holds.as_deref().is_none_or(|holds| !self.folders.is_settled(holds));
        if plan.whole && belongs && (holds.as_ref() == Some(&only.key) || free) {
            files::store_bindings(&version.path, &version.path)?;
            let owner = store::owner(&version.path);
            store::transaction(|| filing::settle(&owner, &only.key, &only.item_id, &version.path))?;
            self.folders.learn(&version.path, &only.key, &only.item_id);
            self.result.recognised += 1;
            return Ok(());
        }
        self.put(&version.path, &hint);
        Ok(())
    }
}

/// A copied folder has no identity of its own yet. Its resources lie in a folder named when the
/// original was made, which finds the bindings they need.
fn adopt_copy(directory: &Path, owner: &str, identity: &str) -> Result<bool> {
    static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{16}$").expect("a valid pattern"));
    let folders = files::read_folder(&directory.join("resources")).unwrap_or_default().into_iter();
    for mark in folders.filter(|child| child.kind == Kind::Folder && MARK.is_match(&child.name)) {
        let source: Option<String> = store::with(|database| {
            use rusqlite::OptionalExtension as _;
            let query = "SELECT owner FROM preferences WHERE field=? AND INSTR(value, ?) > 0 LIMIT 1";
            let place = format!("resources/{}/", mark.name);
            Ok(database.query_row(query, [BINDING_FIELD, &place], |row| row.get(0)).optional()?)
        })?;
        let Some(source) = source.filter(|source| source != owner) else { continue };
        let managed = store::text(&source, BINDING_FIELD)?;
        let options = ReadOptions { managed: Managed::Given(managed.as_deref()), ..ReadOptions::default() };
        if files::read_bindings(directory, options).is_err() {
            continue;
        }
        store::with(|database| {
            let copy = "INSERT OR REPLACE INTO preferences SELECT ?,field,value FROM preferences WHERE owner=?";
            database.execute(copy, [owner, &source])?;
            let archive = "INSERT OR IGNORE INTO archive SELECT ?,name,hash,created FROM archive WHERE owner=?";
            database.execute(archive, [owner, &source])?;
            Ok(())
        })?;
        store::set(owner, filing::FOLDER, identity)?;
        return Ok(true);
    }
    Ok(false)
}

/// The part a version is of, or its folder when that is not known.
pub fn part_of(directory: &Path) -> Result<String> {
    let known = store::text(&store::owner(directory), filing::PART)?.filter(|key| !key.is_empty());
    Ok(known.unwrap_or_else(|| format!("?{}", lower(part_folder(directory)))))
}

#[derive(Clone, Debug)]
struct Rival {
    path: PathBuf,
    mod_name: String,
    key: String,
}

/// Compares only potential rivals. What it read lasts for one decision, so a manual edit or a
/// change to the bindings is seen on the next check.
#[derive(Default)]
struct Conflicts {
    /// Nothing for a version that may replace anything.
    seen: HashMap<PathBuf, Option<Vec<BundlePart>>>,
}

impl Conflicts {
    fn targets(&mut self, directory: &Path) -> Result<Option<&[BundlePart]>> {
        if !self.seen.contains_key(directory) {
            let found = available(directory, None)?;
            let known = (!found.loose && !found.bundles.is_empty()).then_some(found.bundles);
            self.seen.insert(directory.to_path_buf(), known);
        }
        Ok(self.seen[directory].as_deref())
    }

    fn overlap(&mut self, left: &Rival, right: &Rival) -> Result<bool> {
        let shared = lower(part_folder(&left.path)) == lower(part_folder(&right.path));
        if !shared && left.key != right.key {
            let bundles = (bundle_of(&left.key), bundle_of(&right.key));
            let (Some(a), Some(b)) = bundles else { return Ok(false) };
            // Two different parts of one bundle are apart, unless one of them is the whole bundle.
            if a != b || (left.key != a && right.key != b) {
                return Ok(false);
            }
        }
        let Some(own) = self.targets(&left.path)?.map(<[_]>::to_vec) else { return Ok(true) };
        let Some(others) = self.targets(&right.path)? else { return Ok(true) };
        let overlaps = |a: &BundlePart, b: &BundlePart| a.bundle == b.bundle && targets_overlap(&a.targets, &b.targets);
        Ok(own.iter().any(|a| others.iter().any(|b| overlaps(a, b))))
    }

    fn overlap_any(&mut self, version: &Rival, others: &[Rival]) -> Result<bool> {
        for other in others {
            if self.overlap(other, version)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The set a switch leads to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activation {
    pub r#use: Vec<PathBuf>,
    /// Enabled versions that make room.
    pub release: Vec<PathBuf>,
    /// Versions asked for that lose against a later one of the same request.
    pub skipped: Vec<PathBuf>,
}

/// Plans first. The confirmation must describe the final set, including competing versions in a
/// batch, without first switching any folder or touching the game.
pub fn activation_plan(library: &Path, directories: &[PathBuf]) -> Result<Activation> {
    let mut conflicts = Conflicts::default();
    let mut groups: Vec<(Vec<String>, Vec<Rival>)> = Vec::new();
    let mut seen = HashSet::new();
    for directory in directories.iter().filter(|directory| seen.insert(directory.as_path())) {
        let levels = layout::levels(library, directory).into_iter().take(2);
        let item: Vec<_> = levels.map(|level| level.to_lowercase()).collect();
        let row = Rival { path: directory.clone(), mod_name: String::new(), key: part_of(directory)? };
        match groups.iter_mut().find(|(known, _)| *known == item) {
            Some((_, rows)) => rows.push(row),
            None => groups.push((item, vec![row])),
        }
    }
    let mut plan = Activation::default();
    for (_, candidates) in groups {
        let mut kept: Vec<Rival> = Vec::new();
        for row in candidates.into_iter().rev() {
            if conflicts.overlap_any(&row, &kept)? {
                plan.skipped.push(row.path);
            } else {
                kept.push(row);
            }
        }
        plan.r#use.extend(kept.iter().rev().map(|row| row.path.clone()));
        let chosen: HashSet<_> = kept.iter().map(|row| lower(&row.path)).collect();
        for version in layout::item_versions(library, &kept[0].path)? {
            if !version.enabled || chosen.contains(&lower(&version.path)) {
                continue;
            }
            let row = Rival { key: part_of(&version.path)?, path: version.path, mod_name: String::new() };
            if conflicts.overlap_any(&row, &kept)? {
                plan.release.push(row.path);
            }
        }
    }
    Ok(plan)
}

/// The enabled versions one version cannot be used together with.
pub fn rivals(library: &Path, directory: &Path) -> Result<Vec<PathBuf>> {
    Ok(activation_plan(library, &[directory.to_path_buf()])?.release)
}

/// Enabled versions that may touch the same bundle, the one that wins first.
fn contested(versions: &[&Version]) -> Result<Vec<Vec<Rival>>> {
    let parts = filing::all_values(filing::PART)?;
    let mut by_bundle: Vec<Vec<Rival>> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for version in versions.iter().filter(|version| version.enabled) {
        let known = parts.get(&store::owner(&version.path)).filter(|key| !key.is_empty()).cloned();
        let key = known.unwrap_or_else(|| format!("?{}", lower(part_folder(&version.path))));
        let bundle = if key.starts_with('?') { key.clone() } else { bundle_of(&key).unwrap_or_default() };
        let at = *index.entry(bundle).or_insert_with(|| {
            by_bundle.push(Vec::new());
            by_bundle.len() - 1
        });
        by_bundle[at].push(Rival { path: version.path.clone(), mod_name: version.mod_name.clone(), key });
    }
    by_bundle.retain(|group| group.len() > 1);
    for group in &mut by_bundle {
        group.sort_by(|a, b| collate::compare(&b.mod_name, &a.mod_name));
    }
    Ok(by_bundle)
}

/// Calls `lost` for every version that overlaps one before it, until it returns false.
fn settle_conflicts(versions: &[&Version], mut lost: impl FnMut(&Rival) -> Result<bool>) -> Result<()> {
    let mut conflicts = Conflicts::default();
    for group in contested(versions)? {
        let mut kept: Vec<Rival> = Vec::new();
        for version in group {
            if !conflicts.overlap_any(&version, &kept)? {
                kept.push(version);
            } else if !lost(&version)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn has_conflicts(versions: &[&Version]) -> Result<bool> {
    let mut found = false;
    settle_conflicts(versions, |_| {
        found = true;
        Ok(false)
    })?;
    Ok(found)
}

/// Switches off versions that overlap a later one by name. Only conflicts introduced from outside
/// are repaired: disjoint edits survive. `switched` hears of each folder and its new place.
pub fn exclusive(versions: &[Version], switched: &mut dyn FnMut(&Path, &Path) -> Result<()>) -> Result<usize> {
    let mut count = 0;
    settle_conflicts(&versions.iter().collect::<Vec<_>>(), |version| {
        let target = filing::rename(&version.path, false)?;
        count += 1;
        switched(&version.path, &target)?;
        Ok(true)
    })?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::arknights::{
        migration::{self, Options},
        testing::{Library, OUTFIT},
    };
    use std::fs;

    #[test]
    fn a_library_tidied_by_hand_is_recognised() {
        let library = Library::new();
        library.add("缪尔赛思/缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（A版）", &OUTFIT);
        library.add("缪尔赛思/DISABLED_缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（B版）", &OUTFIT);
        let options = Options {
            library: &library.mods,
            root: &library.root,
            destination: None,
            names: &library.names,
            progress: &mut |_, _| Ok(()),
        };
        migration::migrate(options).unwrap();
        layout::mark(&library.mods, None).unwrap();
        assert_eq!(library.tidy(), None);
        let operator = files::join(&library.mods, "干员/缪尔赛思");
        let part = operator.join("漫步于黄金之梦 · 立绘");
        fs::rename(part.join("A版"), part.join("我最喜欢的")).unwrap();
        fs::rename(&part, operator.join("金色立绘")).unwrap();
        let battle = operator.join("漫步于黄金之梦 · 战斗小人");
        fs::rename(battle.join("DISABLED_B版"), battle.join("B版")).unwrap();
        let base = operator.join("漫步于黄金之梦 · 基建小人");
        for entry in walkdir::WalkDir::new(base.join("A版")).into_iter().map(Result::unwrap) {
            let target = base.join("DISABLED_改色").join(entry.path().strip_prefix(base.join("A版")).unwrap());
            if entry.file_type().is_dir() {
                fs::create_dir_all(target).unwrap();
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
        // A version in a folder of one's own naming stays where it was put, as long as it lies
        // with what it is of.
        library.add("干员/缪尔赛思/我的动态立绘/自制", &[("dyn_illust_char_249_mlyss.png", "arts/dynchars/char_249_mlyss_2.ab")]);
        library.add("干员/阿米娅/放错了/自制", &[("avg_npc_1234_1__texture_1.png", "avg/characters/avg_npc_1234_1.ab")]);
        // A loose folder dropped at the top, named the way the converted resources are.
        fs::create_dir(library.mods.join("新下载")).unwrap();
        fs::write(library.mods.join("新下载").join("illust_char_249_mlyss_boc#8.png"), "new").unwrap();
        let changed = library.tidy().unwrap();
        assert!(changed.failed.is_empty(), "{:?}", changed.failed);
        assert_eq!(changed.switched_off, 1);
        assert_eq!(changed.moved.len(), 2);
        assert_eq!(
            library.names(),
            [
                "NPC/DISABLED_NPC 1234›立绘 1›自制",
                "缪尔赛思/DISABLED_漫步于黄金之梦 · 基建小人›B版",
                "缪尔赛思/DISABLED_漫步于黄金之梦 · 基建小人›改色",
                "缪尔赛思/DISABLED_漫步于黄金之梦 · 战斗小人›A版",
                "缪尔赛思/DISABLED_金色立绘›B版",
                "缪尔赛思/DISABLED_金色立绘›新下载",
                "缪尔赛思/我的动态立绘›自制",
                "缪尔赛思/漫步于黄金之梦 · 基建小人›A版",
                "缪尔赛思/漫步于黄金之梦 · 战斗小人›B版",
                "缪尔赛思/金色立绘›我最喜欢的",
            ]
        );
        for version in layout::versions(&operator).unwrap() {
            assert!(!files::assert_loadable(&version.path, None).unwrap().resources.is_empty(), "{}", version.name);
        }
        assert_eq!(library.tidy(), None);
        // The prefix on a folder above the versions switches everything below it off.
        fs::rename(&battle, operator.join("DISABLED_漫步于黄金之梦 · 战斗小人")).unwrap();
        assert!(library.tidy().unwrap().renamed);
        let versions = layout::versions(&operator).unwrap();
        assert!(versions.iter().filter(|version| version.mod_name.contains("战斗小人")).all(|version| !version.enabled));
        assert_eq!(library.tidy(), None);
    }

    #[test]
    fn versions_of_one_part_are_used_together_only_when_they_replace_different_resources() {
        let library = Library::new();
        layout::mark(&library.mods, None).unwrap();
        let [picture, model, skeleton, _] = OUTFIT;
        library.add("缪尔赛思/立绘 A", &[picture]);
        library.add("缪尔赛思/立绘 B", &[picture]);
        library.add("缪尔赛思/小人 图", &[model]);
        library.add("缪尔赛思/小人 骨骼", &[skeleton]);
        assert_eq!(library.tidy().unwrap().filed, 4);
        let path = |label: &str| {
            let versions = layout::all_versions(&library.mods).unwrap();
            versions.into_iter().find(|version| version.mod_name.ends_with(label)).unwrap().path
        };
        let [first, second, texture, bones] = ["立绘›A", "立绘›B", "小人›图", "小人›骨骼"];
        let all = [first, second, texture, bones].map(path);
        let plan = activation_plan(&library.mods, &all).unwrap();
        // The later one of two rivals wins; the picture and the skeleton of one model fit together.
        assert_eq!(plan.skipped, [path(first)]);
        assert_eq!(plan.r#use, [path(second), path(texture), path(bones)]);
        for label in [first, texture, bones] {
            filing::rename(&path(label), true).unwrap();
        }
        assert_eq!(rivals(&library.mods, &path(second)).unwrap(), [path(first)]);
        assert!(rivals(&library.mods, &path(texture)).unwrap().is_empty());
        assert_eq!(library.tidy(), None);
        filing::rename(&path(second), true).unwrap();
        assert_eq!(library.tidy().unwrap().switched_off, 1);
        assert!(files::is_disabled(&file_name(&path(first))));
    }
}
