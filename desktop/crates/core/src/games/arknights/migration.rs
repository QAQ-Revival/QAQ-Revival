//! Brings a library of the older layout, <character>/<Mod>, into the layout by part. It runs by
//! itself when the manager opens such a library. Everything is moved within the volume, nothing is
//! copied. Each package is written to a journal before it is touched, so an interrupted run goes
//! on where it stopped, and the journal can take the library back.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Write as _},
};

use indexmap::IndexMap;

use super::{
    deployment::{MARKER as DEPLOYED, ModIds, now},
    files::{self, is_disabled, strip_disabled},
    filing::{self, Before, FileOptions, Filed, Folders},
    layout::{self, ModName, PENDING},
    names::Names,
    service::{LayoutBackup, LayoutFailure, LayoutRestored},
    stat::Kind,
    upkeep,
};
use crate::{
    mods::store::{self, StoreValue},
    prelude::*,
    support::{collate, js},
};

const BACKUP: &str = "LayoutBackup";
const JOURNAL: &str = "journal.jsonl";
const SETTINGS: &str = "settings.json";
const SUMMARY: &str = "summary.json";
/// The rows of packages that were cut are kept under this and the package's id.
const SAVED: &str = "arknights-layout/";
const SAVED_END: &str = "arknights-layout/\u{ffff}";
const BATCH: usize = 100;

/// The folders in a folder. None when it is missing.
fn folders(directory: &Path) -> Result<Vec<String>> {
    match files::read_folder(directory) {
        Ok(children) => {
            Ok(children.into_iter().filter(|child| child.kind == Kind::Folder).map(|child| child.name).collect())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error).with_context(|| directory.display().to_string()),
    }
}

fn backup_root(root: &Path) -> PathBuf {
    root.join(BACKUP)
}

/// A library is brought over once. One without any older folder only gets the mark.
pub fn is_needed(library: &Path) -> bool {
    library.exists() && !layout::is_current(library)
}

fn set_aside(library: &Path) -> Result<()> {
    let pending = library.join(PENDING);
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let result = (|| {
        for name in folders(library)?.into_iter().filter(|name| !name.starts_with('.')) {
            let (from, to) = (library.join(&name), pending.join(&name));
            files::assert_no_links(&from)?;
            fs::create_dir_all(&pending)?;
            files::rename_directory(&from, &to)?;
            moved.push((from, to));
        }
        Ok(())
    })();
    if result.is_err() {
        // Nothing has been filed yet: the library goes back to what it was.
        for (from, to) in moved.iter().rev() {
            files::rename_directory(to, from)?;
        }
    }
    result
}

/// One line of the journal.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Line {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<Filed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    done: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    switched: Option<(PathBuf, PathBuf)>,
}

#[derive(Default)]
struct Journal {
    /// By `character/folder` of the older layout.
    plans: IndexMap<String, Filed>,
    done: HashSet<String>,
}

impl Journal {
    fn read(root: &Path) -> Result<Self> {
        let mut journal = Self::default();
        let bytes = match fs::read(backup_root(root).join(JOURNAL)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(journal),
            Err(error) => return Err(error.into()),
        };
        for line in bytes.split_inclusive(|byte| *byte == b'\n') {
            let line = match serde_json::from_slice::<Line>(line) {
                Ok(line) => line,
                Err(error) => {
                    // The last line of an interrupted run can be cut short. Its package was not
                    // touched yet.
                    if line.ends_with(b"\n") {
                        warn!("Arknights library, a line of the journal: {error}");
                    }
                    continue;
                }
            };
            if let (Some(id), Some(plan)) = (line.id, line.plan) {
                journal.plans.insert(id, plan);
            }
            journal.done.extend(line.done.into_iter().flatten());
        }
        Ok(journal)
    }

    fn finished(&self) -> impl DoubleEndedIterator<Item = (&String, &Filed)> {
        self.plans.iter().filter(|(id, _)| self.done.contains(*id))
    }
}

fn write_line(log: &mut File, line: &Line) -> io::Result<()> {
    log.write_all(format!("{}\n", js::stringify(line)).as_bytes())
}

/// A version a package became, as the manager addresses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageVersion {
    pub name: ModName,
    pub key: String,
    pub path: PathBuf,
}

/// An older package and the versions made of it, for presets and other lists kept by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: ModName,
    pub versions: Vec<PackageVersion>,
    /// The parts that were switched on, when not all of them were.
    pub selection: Option<Vec<String>>,
}

#[derive(Debug, Default)]
pub struct Migrated {
    pub packages: Vec<Package>,
    pub failed: Vec<LayoutFailure>,
}

pub struct Options<'a> {
    pub library: &'a Path,
    pub root: &'a Path,
    /// The deployment, whose copies of packages that only moved are taken over.
    pub destination: Option<&'a Path>,
    pub names: &'a Names,
    /// Called as packages are filed, with their number and how many there are. An error stops
    /// the migration; it goes on from there the next time.
    pub progress: &'a mut dyn FnMut(usize, usize) -> Result<()>,
}

struct Waiting {
    id: String,
    character: String,
    folder: String,
    plan: Option<Filed>,
}

pub fn migrate(options: Options<'_>) -> Result<Migrated> {
    let Options { library, root, destination, names, progress } = options;
    files::assert_no_links(library)?;
    let backup = backup_root(root);
    let pending = library.join(PENDING);
    if layout::state(library).is_none_or(|mark| mark.state.is_none()) {
        if folders(library)?.iter().all(|name| name.starts_with('.')) && !pending.exists() {
            layout::mark(library, None)?;
            return Ok(Migrated::default());
        }
        set_aside(library)?;
        fs::create_dir_all(&backup)?;
        layout::mark(library, Some("filing"))?;
    }
    let journal = Journal::read(root)?;
    let mut count = journal.done.len();
    let queue = waiting(&pending, journal)?;
    let total = count + queue.len();
    let mut index = Folders::new(library)?;
    let mut log = File::options().append(true).create(true).open(backup.join(JOURNAL))?;
    let mut failed = Vec::new();
    let mut batch = Vec::new();
    for item in queue {
        match file_package(library, &pending, &item, &mut index, names, &mut log) {
            Ok(plan) => batch.push((item.id, plan)),
            // One unreadable package must not hold up the others. It stays where it was set aside.
            Err(error) => failed.push(LayoutFailure { name: item.id, error: error.to_string() }),
        }
        if batch.len() >= BATCH {
            commit(&mut batch, &mut log)?;
        }
        count += 1;
        progress(count, total)?;
    }
    commit(&mut batch, &mut log)?;
    // What the versions replace is known only after all records have been filed.
    upkeep::exclusive(&layout::all_versions(library)?, &mut |from, to| {
        let switched = Some((from.to_path_buf(), to.to_path_buf()));
        Ok(write_line(&mut log, &Line { switched, ..Line::default() })?)
    })?;
    drop(log);
    put_covers_back(library, &pending)?;
    let finished = Journal::read(root)?;
    if let Some(destination) = destination {
        take_over_deployment(library, destination, &finished)?;
    }
    let packages = packages(library, &finished);
    let summary = json!({ "finishedAt": now(), "packages": packages.len(), "failed": failed });
    fs::write(backup.join(SUMMARY), summary.to_string())?;
    // The lists kept by name still have the older names. Whoever converts them marks the library
    // as done.
    layout::mark(library, Some("settings"))?;
    Ok(Migrated { packages, failed })
}

/// The packages to file: planned ones first, then the others by name. The order stays the same
/// when two packages contribute to one part.
fn waiting(pending: &Path, journal: Journal) -> Result<Vec<Waiting>> {
    let mut rest = Vec::new();
    for character in folders(pending)? {
        for folder in folders(&pending.join(&character))? {
            let id = format!("{character}/{folder}");
            // Hidden folders are leftovers of an import, not packages.
            if !journal.plans.contains_key(&id) && !folder.starts_with('.') {
                let name = format!("{character}/{}", strip_disabled(&folder));
                rest.push((name, Waiting { id, character: character.clone(), folder, plan: None }));
            }
        }
    }
    rest.sort_by(|a, b| collate::compare(&a.0, &b.0));
    let Journal { plans, done } = journal;
    let planned = plans.into_iter().filter(|(id, _)| !done.contains(id)).map(|(id, plan)| {
        let (character, folder) = id.split_once('/').unwrap_or_default();
        Waiting { character: character.to_owned(), folder: folder.to_owned(), id: id.clone(), plan: Some(plan) }
    });
    Ok(planned.chain(rest.into_iter().map(|(_, item)| item)).collect())
}

fn file_package(
    library: &Path,
    pending: &Path,
    item: &Waiting,
    index: &mut Folders,
    names: &Names,
    log: &mut File,
) -> Result<Filed> {
    let plan = match &item.plan {
        Some(plan) => plan.clone(),
        None => {
            let former = library.join(&item.character).join(&item.folder);
            let owner = store::owner(&former);
            let options = FileOptions {
                enabled: !is_disabled(&item.folder),
                name: Some(strip_disabled(&item.folder)),
                owner: Some(&owner),
                ..FileOptions::new(names, &item.character)
            };
            let mut plan = filing::plan(&pending.join(&item.character).join(&item.folder), index, options)?;
            let before = |field| Ok::<_, Error>(store::text(&plan.owner, field)?.filter(|text| !text.is_empty()));
            plan.before = Some(Before { selection: before(filing::SELECTION)?, origin: before(filing::ORIGIN)? });
            plan.former = Some(former);
            write_line(log, &Line { id: Some(item.id.clone()), plan: Some(plan.clone()), ..Line::default() })?;
            plan
        }
    };
    filing::perform(&plan)?;
    for version in &plan.versions {
        index.learn(&version.target, &version.key, &version.item_id);
    }
    Ok(plan)
}

fn commit(batch: &mut Vec<(String, Filed)>, log: &mut File) -> Result<()> {
    if batch.is_empty() {
        return Ok(());
    }
    store::transaction(|| {
        for (id, plan) in batch.iter() {
            let Some(saved) = filing::record(plan, Some(format!("{SAVED}{id}")))? else { continue };
            // A picture drawn for the whole package would only take up space in the backup. It can
            // be drawn again.
            let drawn = store::text(&saved, "selection")?.as_deref() == Some(":custom");
            if drawn && store::get(&saved, "previewPicked")?.is_none() {
                for field in ["image", "mime", "selection", "arknightsPreview"] {
                    store::set(&saved, field, StoreValue::Null)?;
                }
            }
        }
        Ok(())
    })?;
    let done = batch.iter().map(|(id, _)| id.clone()).collect();
    write_line(log, &Line { done: Some(done), ..Line::default() })?;
    for (_, plan) in batch.drain(..) {
        filing::discard(&plan)?;
    }
    Ok(())
}

/// What lay beside the packages, such as an operator's own cover, goes with the operator.
fn put_covers_back(library: &Path, pending: &Path) -> Result<()> {
    for character in folders(pending)? {
        let (from, to) = (pending.join(&character), layout::operator_base(library).join(&character));
        for child in files::read_folder(&from)?.into_iter().filter(|child| child.kind == Kind::File) {
            let target = to.join(&child.name);
            if !target.exists() {
                fs::create_dir_all(&to)?;
                files::rename_directory(&from.join(&child.name), &target)?;
            }
        }
        // A package that could not be filed is still in it.
        let _ = fs::remove_dir(from);
    }
    let _ = fs::remove_dir(pending);
    Ok(())
}

fn packages(library: &Path, journal: &Journal) -> Vec<Package> {
    let found = journal.finished().map(|(id, plan)| {
        let (character, folder) = id.split_once('/').unwrap_or_default();
        let versions = plan.versions.iter().filter_map(|version| {
            let name = layout::identify(library, &version.target)?.name;
            Some(PackageVersion { name, key: version.key.clone(), path: version.target.clone() })
        });
        let selection = plan.before.as_ref().and_then(|before| before.selection.as_deref());
        Package {
            name: ModName::new(character, strip_disabled(folder)),
            versions: versions.collect(),
            selection: selection.and_then(|text| serde_json::from_str(text).ok()),
        }
    });
    found.collect()
}

/// The deployed copies of a package that only moved are still right. Their folders take the new
/// identity, so that the next launch copies and reads only the packages that were cut.
fn take_over_deployment(library: &Path, destination: &Path, journal: &Journal) -> Result<()> {
    struct Move<'a> {
        target: &'a Path,
        id: String,
    }
    let file = destination.join(DEPLOYED);
    let Some(mut marker) = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(&bytes).ok())
    else {
        return Ok(());
    };
    let Some(Value::Object(sources)) = marker.get_mut("sources").map(Value::take) else { return Ok(()) };
    let ids = ModIds::load(library);
    let deployed: HashSet<_> = sources.keys().filter_map(|file| file.split_once('\\').map(|(id, _)| id)).collect();
    let mut renamed: HashMap<String, Move<'_>> = HashMap::new();
    for (_, plan) in journal.finished().filter(|(_, plan)| plan.whole) {
        if let (Some(former), [version]) = (&plan.former, plan.versions.as_slice())
            && version.enabled
            && version.target.exists()
        {
            let target = version.target.as_path();
            let mut old = ids.of(former);
            if !deployed.contains(old.as_str()) {
                // An old layout may predate the first launch that records deployment aliases.
                old = store::digest(former.to_string_lossy().as_bytes())[..20].to_owned();
            }
            renamed.insert(old, Move { target, id: ids.of(target) });
        }
    }
    if renamed.is_empty() {
        return Ok(());
    }
    let moved = sources.into_iter().map(|(relative, mut stamp)| {
        let (folder, rest) = relative.split_once('\\').unwrap_or((&relative, ""));
        let Some(to) = renamed.get(folder) else { return (relative, stamp) };
        stamp[0] = files::relative(&to.target.join(rest), library).into();
        (format!("{}\\{rest}", to.id), stamp)
    });
    let sources: Map<String, Value> = moved.collect();
    for (old, to) in &renamed {
        let (from, to) = (destination.join(old), destination.join(&to.id));
        if from.exists() && !to.exists() {
            files::rename_directory(&from, &to)?;
        }
    }
    let order = marker.get("modOrder").and_then(Value::as_array).cloned().unwrap_or_default().into_iter();
    let order = order.map(|id| id.as_str().and_then(|id| renamed.get(id)).map_or(id.clone(), |to| to.id.as_str().into()));
    let order: Value = order.collect();
    marker.insert("sources".into(), sources.into());
    marker.insert("modOrder".into(), order);
    layout::write_new(&file, &js::stringify(&marker))
}

fn size(directory: &Path) -> u64 {
    let entries = walkdir::WalkDir::new(directory).into_iter().flatten();
    entries.filter(|entry| entry.file_type().is_file()).filter_map(|entry| entry.metadata().ok()).map(|it| it.len()).sum()
}

/// What is kept to take the library back.
pub fn backup_info(root: &Path) -> Option<LayoutBackup> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Summary {
        finished_at: String,
        packages: usize,
        failed: Vec<LayoutFailure>,
    }
    let directory = backup_root(root);
    let summary: Summary = serde_json::from_slice(&fs::read(directory.join(SUMMARY)).ok()?).ok()?;
    let rows = store::with(|database| {
        let query = "SELECT COALESCE(SUM(LENGTH(value)),0) FROM preferences WHERE owner >= ? AND owner < ?";
        Ok(database.query_row(query, [SAVED, SAVED_END], |row| row.get::<_, i64>(0))?)
    });
    let Summary { finished_at, packages, failed } = summary;
    Some(LayoutBackup { finished_at, packages, failed, bytes: size(&directory) + rows.unwrap_or(0) as u64 })
}

pub fn remove_backup(root: &Path) -> Result<()> {
    store::transaction(|| {
        store::with(|database| {
            for table in ["preferences", "archive"] {
                database.execute(&format!("DELETE FROM {table} WHERE owner >= ? AND owner < ?"), [SAVED, SAVED_END])?;
            }
            Ok(())
        })
    })?;
    match files::retry_locked(|| fs::remove_dir_all(backup_root(root))) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Keeps the presets and lists as they were, for going back. Written once, before they are
/// converted.
pub fn keep_settings(root: &Path, value: &Value) -> Result<()> {
    let folder = backup_root(root);
    let file = folder.join(SETTINGS);
    if folder.exists() && !file.exists() {
        layout::write_new(&file, &js::stringify(value))?;
    }
    Ok(())
}

pub fn saved_settings(root: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(backup_root(root).join(SETTINGS)).ok()?).ok()
}

/// Puts every package back where the journal took it from, for an older manager. Versions that
/// came after, and versions that were deleted since, are left as they are.
pub fn restore(library: &Path, root: &Path) -> Result<LayoutRestored> {
    let journal = Journal::read(root)?;
    let mut missing = Vec::new();
    let mut restored = 0;
    for (id, plan) in journal.finished().rev() {
        let Some(former) = &plan.former else { continue };
        if plan.whole {
            put_back(library, id, plan, former, &mut missing)?;
        } else {
            join(library, id, plan, former, &mut missing)?;
        }
        restored += 1;
    }
    match fs::remove_file(library.join(layout::MARKER)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    Ok(LayoutRestored { restored, missing })
}

fn existing(target: &Path) -> Option<PathBuf> {
    Some(filing::live(target)).filter(|at| at.exists())
}

fn prune_above(library: &Path, directory: &Path) {
    if let Some(parent) = directory.parent() {
        layout::prune(library, parent);
    }
}

fn put_back(library: &Path, id: &str, plan: &Filed, former: &Path, missing: &mut Vec<String>) -> Result<()> {
    let Some(version) = plan.versions.first() else { return Ok(()) };
    let Some(at) = existing(&version.target) else {
        missing.push(id.to_owned());
        return Ok(());
    };
    if let Some(parent) = former.parent() {
        fs::create_dir_all(parent)?;
    }
    files::rename_directory(&at, former)?;
    let before = plan.before.clone().unwrap_or_default();
    store::transaction(|| {
        filing::move_rows(&store::owner(&version.target), &plan.owner)?;
        for field in [filing::PART, filing::ITEM, filing::FOLDER] {
            store::set(&plan.owner, field, StoreValue::Null)?;
        }
        store::set(&plan.owner, filing::SELECTION, before.selection)?;
        store::set(&plan.owner, filing::ORIGIN, before.origin)
    })?;
    prune_above(library, &at);
    Ok(())
}

/// Joins the versions of a package that was cut.
fn join(library: &Path, id: &str, plan: &Filed, former: &Path, missing: &mut Vec<String>) -> Result<()> {
    for (position, version) in plan.versions.iter().enumerate() {
        let Some(at) = existing(&version.target) else {
            missing.push(format!("{id} · {}", version.key));
            continue;
        };
        let first = position == 0;
        let attachments = if first { plan.attachments.as_slice() } else { &[] };
        for relative in version.files.iter().flatten().chain(attachments) {
            let (from, to) = (files::join(&at, relative), files::join(former, relative));
            if from.exists() && !to.exists() {
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?;
                }
                files::rename_directory(&from, &to)?;
            }
        }
        if !first {
            for relative in &plan.shared {
                let _ = fs::remove_file(files::join(&at, relative));
            }
        }
        // Something that was added to it stays.
        filing::remove_empty_folders(&at)?;
        if !at.exists() {
            store::transaction(|| filing::remove_rows(&store::owner(&version.target)))?;
        }
        prune_above(library, &at);
    }
    store::transaction(|| filing::move_rows(&format!("{SAVED}{id}"), &plan.owner))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::arknights::{
        deployment,
        testing::{ALBUM, Library, OUTFIT, SKINPACK},
    };

    fn migrate_all(library: &Library, destination: Option<&Path>) -> Migrated {
        let options = Options {
            library: &library.mods,
            root: &library.root,
            destination,
            names: &library.names,
            progress: &mut |_, _| Ok(()),
        };
        migrate(options).unwrap()
    }

    #[test]
    fn an_older_library_is_cut_by_part_with_one_version_in_use_and_can_be_taken_back() {
        let library = Library::new();
        let package = |version: &str| format!("缪尔赛思/缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（{version}版）");
        let first = library.add(&package("A"), &OUTFIT);
        fs::write(first.join("readme.txt"), "作者 A").unwrap();
        store::set(&store::owner(&first), "metadata", r#"{"notes":"我的备注"}"#).unwrap();
        let second = library.add(&package("B"), &OUTFIT);
        let active = json!([format!("{SKINPACK}::battle::char_249_mlyss_boc#8")]);
        store::set(&store::owner(&second), filing::SELECTION, active.to_string()).unwrap();
        library.add("NPC/DISABLED_剧情立绘 · NPC 1234 · 1", &[("avg_npc_1234_1__texture_1.png", "avg/characters/avg_npc_1234_1.ab")]);
        library.add(
            "其他/剧情 CG · 图集 40（本地导入）",
            &[
                ("avg_img_40_0__texture_40_i01.png", ALBUM),
                ("avg_img_40_0__texture_40_i02.png", ALBUM),
                ("avg_img_40_0__texture_40_i02[alpha].png", ALBUM),
            ],
        );
        let card = library.add("名片/名片 · 移星桂冠", &[("[uc]nc_one__texture_bg.png", "arts/ui/namecardskin/[uc]nc_one.ab")]);
        let destination = library.root.join("Resources");
        let entry = |path: &Path| deployment::ModEntry {
            path: path.to_path_buf(),
            name: files::slashed(&files::relative(path, &library.mods)),
            character_ids: Vec::new(),
        };
        library.deploy(vec![entry(&second), entry(&card)], &destination);
        let (before, known) = (library.files(), library.rows());
        assert!(is_needed(&library.mods));
        let result = migrate_all(&library, Some(&destination));
        assert!(result.failed.is_empty(), "{:?}", result.failed);
        assert_eq!(
            library.names(),
            [
                "NPC/DISABLED_NPC 1234›立绘 1›版本 1",
                "剧情图集/图集 40 · 1（长夜临光）›CG 01›本地导入",
                "剧情图集/图集 40 · 1（长夜临光）›CG 02›本地导入",
                "名片/移星桂冠›版本 1",
                "缪尔赛思/DISABLED_漫步于黄金之梦 · 基建小人›B版",
                "缪尔赛思/DISABLED_漫步于黄金之梦 · 战斗小人›A版",
                "缪尔赛思/DISABLED_漫步于黄金之梦 · 立绘›B版",
                "缪尔赛思/漫步于黄金之梦 · 基建小人›A版",
                "缪尔赛思/漫步于黄金之梦 · 战斗小人›B版",
                "缪尔赛思/漫步于黄金之梦 · 立绘›A版",
            ]
        );
        // The lists kept by name are converted next; only then is the library done.
        assert_eq!(layout::state(&library.mods).unwrap().state.as_deref(), Some("settings"));
        assert_eq!(migrate_all(&library, Some(&destination)).packages, result.packages);
        layout::mark(&library.mods, None).unwrap();
        assert!(!is_needed(&library.mods));
        let art = files::join(&library.mods, "干员/缪尔赛思/漫步于黄金之梦 · 立绘/A版");
        let battle = files::join(&library.mods, "干员/缪尔赛思/漫步于黄金之梦 · 战斗小人/B版");
        assert_eq!(files::assert_loadable(&art, None).unwrap().resources.len(), 1);
        assert_eq!(files::assert_loadable(&battle, None).unwrap().resources.len(), 2);
        assert_eq!(fs::read_to_string(art.join("readme.txt")).unwrap(), "作者 A");
        assert_eq!(store::json::<Value>(&store::owner(&art), "metadata").unwrap()["notes"], "我的备注");
        // The name card only moved: its deployed copy is taken over, not made again.
        let marker: Value = serde_json::from_slice(&fs::read(destination.join(DEPLOYED)).unwrap()).unwrap();
        let card = files::join(&library.mods, "名片/移星桂冠/版本 1");
        let sources: Vec<_> = marker["sources"].as_object().unwrap().iter().collect();
        assert!(sources.iter().any(|(relative, stamp)| {
            let source = library.mods.join(stamp[0].as_str().unwrap());
            source.starts_with(&card) && source.exists() && destination.join(relative.as_str()).exists()
        }));
        let old = result.packages.iter().find(|package| package.name.mod_name.ends_with("（B版）")).unwrap();
        let mut made: Vec<_> = old.versions.iter().map(|version| version.name.id()).collect();
        made.sort();
        let parts = ["基建小人", "战斗小人", "立绘"].map(|part| format!("缪尔赛思/漫步于黄金之梦 · {part}›B版"));
        assert_eq!(made, parts);
        assert!(backup_info(&library.root).unwrap().bytes > 0);
        assert!(restore(&library.mods, &library.root).unwrap().missing.is_empty());
        assert_eq!(library.files(), before);
        assert_eq!(library.rows(), known);
        migrate_all(&library, Some(&destination));
        remove_backup(&library.root).unwrap();
        assert!(backup_info(&library.root).is_none());
        assert!(library.root.exists());
    }

    #[test]
    fn a_migration_that_stops_anywhere_goes_on_where_it_was() {
        let library = Library::new();
        for version in ["A", "B", "C"] {
            library.add(&format!("缪尔赛思/缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（{version}版）"), &OUTFIT);
        }
        // Every rename in turn is the one that never happens.
        for stop in 1..40 {
            files::stop_at_rename(Some(stop));
            let options = Options {
                library: &library.mods,
                root: &library.root,
                destination: None,
                names: &library.names,
                progress: &mut |_, _| {
                    ensure!(!files::has_stopped(), "stopped");
                    Ok(())
                },
            };
            let _ = migrate(options);
            files::stop_at_rename(None);
            if layout::state(&library.mods).is_some_and(|mark| mark.state.as_deref() == Some("settings")) {
                break;
            }
        }
        migrate_all(&library, None);
        let names = library.names();
        assert_eq!(names.len(), 9, "{names:?}");
        assert_eq!(names.iter().filter(|name| !name.contains("DISABLED_")).count(), 3);
        for version in layout::versions(&layout::character_root(&library.mods, "缪尔赛思")).unwrap() {
            let found = files::inspect(&version.path).unwrap();
            assert!(!found.identities.is_empty() && found.identities.iter().all(|identity| identity.bundle == SKINPACK));
        }
        assert!(!library.mods.join(PENDING).exists());
    }
}
