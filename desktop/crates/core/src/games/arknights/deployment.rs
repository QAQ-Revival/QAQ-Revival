//! The copy of the enabled Mods that builds read, one folder for each Mod.
//!
//! Only the folders of Mods that changed are replaced. What stays is not touched at all, not
//! even linked: the tools know a file's content by what the file system records about it, and
//! would read every file of the library again.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    sync::{Arc, Mutex, PoisonError},
    thread,
};

use uuid::Uuid;

use super::{
    GAME,
    files::{self, Identity, Inspection, LinkChecks, Stamp},
    stat::{self, Kind, Stat},
};
use crate::{
    mods::store,
    prelude::*,
    support::{
        collate, js,
        logger::{self, Area, Level},
    },
};

pub const MARKER: &str = ".qaqr-m4a.json";
const OWNER: &str = "qaqr-arknights-v1";
const DEPLOYMENT_IDS: &str = "deployment-ids-v1";

/// An enabled Mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModEntry {
    pub path: PathBuf,
    /// `character/Mod`.
    pub name: String,
    pub character_ids: Vec<String>,
}

fn folder_id(key: &str) -> String {
    let mut id = store::digest(key.as_bytes());
    id.truncate(20);
    id
}

/// Bundle inputs and live patches name the deployed folder. Keep its name for Mods already
/// deployed under an absolute-path ID. New IDs depend only on the path below the library.
pub(super) struct ModIds<'a> {
    library: &'a Path,
    aliases: HashMap<String, String>,
}

impl<'a> ModIds<'a> {
    pub fn load(library: &'a Path) -> Self {
        let mut aliases: HashMap<String, String> = store::json(GAME, DEPLOYMENT_IDS).unwrap_or_default();
        aliases.retain(|_, id| Self::valid(id));
        Self { library, aliases }
    }

    fn valid(id: &str) -> bool {
        id.len() == 20 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }

    fn key(&self, directory: &Path) -> String {
        files::slashed(&files::relative(directory, self.library))
    }

    pub fn of(&self, directory: &Path) -> String {
        let key = self.key(directory);
        self.aliases.get(&key).cloned().unwrap_or_else(|| folder_id(&key))
    }

    /// Discover aliases from the existing marker on upgrade, including a library that has
    /// already moved. Nothing here looks up the old paths on disk.
    fn adopt(&mut self, marker: &Marker, plan: &Plan) -> bool {
        let mut seen = HashSet::new();
        let mut changed = false;
        let library = self.library;
        let keys = std::cell::LazyCell::new(|| {
            plan.entries
                .iter()
                .map(|(entry, _)| files::slashed(&files::relative(&entry.path, library)))
                .collect::<HashSet<_>>()
        });
        for (file, stamp) in marker.sources().into_iter().flatten() {
            let Some((id, tail)) = file.split_once('\\') else { continue };
            if !seen.insert(id) || !Self::valid(id) {
                continue;
            }
            let Some(path) = stamp[0].as_str().and_then(|path| path.strip_suffix(tail)).and_then(|path| path.strip_suffix('\\'))
            else {
                continue;
            };
            let folder = Path::new(path);
            let key = if folder.is_absolute() {
                if folder_id(path) != id {
                    continue;
                }
                if let Ok(relative) = folder.strip_prefix(self.library) {
                    files::slashed(&relative.to_string_lossy())
                } else {
                    let slashed = files::slashed(path);
                    let mut matches =
                        slashed.match_indices('/').map(|(i, _)| &slashed[i + 1..]).filter(|key| keys.contains(*key));
                    let Some(key) = matches.next() else { continue };
                    if matches.next().is_some() {
                        continue;
                    }
                    key.to_owned()
                }
            } else {
                files::slashed(path)
            };
            if folder_id(&key) != id && self.aliases.get(&key).is_none_or(|known| known != id) {
                self.aliases.insert(key, id.to_owned());
                changed = true;
            }
        }
        changed
    }
}

/// What reading a Mod found, kept for the next switch.
pub type Reports = HashMap<PathBuf, Arc<Inspection>>;

/// A resource two Mods supply with different content.
#[derive(Clone, Debug)]
pub struct Conflict {
    pub id: String,
    pub key: String,
    pub bundle: String,
    pub mods: [String; 2],
    pub files: [ConflictFile; 2],
}

#[derive(Clone, Debug)]
pub struct ConflictFile {
    pub path: PathBuf,
    pub mod_path: PathBuf,
    pub sha256: String,
}

pub struct Plan {
    pub entries: Vec<(ModEntry, Arc<Inspection>)>,
    /// In the order the builder lays the Mods over each other.
    pub conflicts: Vec<Conflict>,
    /// Mods whose report was taken over from the last plan.
    reused: HashSet<PathBuf>,
}

impl Plan {
    pub fn reports(&self) -> Reports {
        self.entries.iter().map(|(entry, report)| (entry.path.clone(), report.clone())).collect()
    }
}

/// The hash of a resource, kept while Windows says that the file is the same.
fn digest(file: &Path) -> io::Result<String> {
    static KNOWN: Mutex<Option<HashMap<PathBuf, (Stat, String)>>> = Mutex::new(None);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let now = stat::existing(file)?;
    if let Some((_, hash)) = known().get_or_insert_default().get(file).filter(|(stat, _)| *stat == now) {
        return Ok(hash.clone());
    }
    let hash = files::file_digest(file)?;
    let mut known = known();
    let known = known.get_or_insert_default();
    if known.len() > 10000 {
        known.clear();
    }
    known.insert(file.to_path_buf(), (now, hash.clone()));
    Ok(hash)
}

/// Threads for work on many Mods at once.
pub(super) fn threads() -> usize {
    thread::available_parallelism().map_or(4, usize::from).min(12)
}

/// Reads the Mods to deploy, apart from those `reuse` has a report of.
pub fn prepare(entries: Vec<ModEntry>, reuse: Option<&Reports>) -> Result<Plan> {
    let known = |entry: &ModEntry| reuse.and_then(|reports| reports.get(&entry.path)).cloned();
    let reused = entries.iter().filter(|entry| known(entry).is_some()).map(|entry| entry.path.clone()).collect();
    let checks = LinkChecks::default();
    let read = entries.iter().map(|entry| {
        let checks = &checks;
        move || known(entry).map_or_else(|| files::assert_loadable(&entry.path, Some(checks)).map(Arc::new), Ok)
    });
    let reports = task::parallel(read.collect(), threads()).into_iter().collect::<Result<Vec<_>>>()?;
    let entries: Vec<_> = entries.into_iter().zip(reports).collect();
    let conflicts = conflicts(&entries)?;
    Ok(Plan { conflicts, reused, entries })
}

/// Overlapping targets are normally resolved before deployment. What is left is told to the
/// builder with its content.
fn conflicts(entries: &[(ModEntry, Arc<Inspection>)]) -> Result<Vec<Conflict>> {
    let mut found = Vec::new();
    let mut keys: HashMap<&str, Vec<(&ModEntry, &Identity)>> = HashMap::new();
    for (entry, report) in entries {
        for identity in &report.identities {
            let others = keys.entry(&identity.key).or_default();
            for (owner, other) in others.iter() {
                let apart =
                    !identity.bundle.is_empty() && !other.bundle.is_empty() && identity.bundle != other.bundle;
                if apart || owner.name == entry.name {
                    continue;
                }
                let (left, right) = (digest(&other.path)?, digest(&identity.path)?);
                if left == right {
                    continue;
                }
                let mut sources = [(&owner.name, &other.bundle, &left), (&entry.name, &identity.bundle, &right)];
                sources.sort_by(|a, b| collate::compare(a.0, b.0));
                let bundle = if identity.bundle.is_empty() { &other.bundle } else { &identity.bundle };
                let file = |path: &Path, owner: &ModEntry, hash: &str| ConflictFile {
                    path: path.to_path_buf(),
                    mod_path: owner.path.clone(),
                    sha256: hash.to_owned(),
                };
                found.push(Conflict {
                    id: store::digest(js::stringify(&(&identity.key, sources)).as_bytes()),
                    key: identity.key.clone(),
                    bundle: bundle.clone(),
                    mods: [owner.name.clone(), entry.name.clone()],
                    files: [file(&other.path, owner, &left), file(&identity.path, entry, &right)],
                });
            }
            others.push((entry, identity));
        }
    }
    Ok(found)
}

/// The record of what a deployment holds.
#[derive(Clone, Debug, Default)]
pub struct Marker(pub Map<String, Value>);

impl Marker {
    fn field(&self, name: &str) -> &Value {
        self.0.get(name).unwrap_or(&Value::Null)
    }

    /// Every file with the path, size and times of its source.
    fn sources(&self) -> Option<&Map<String, Value>> {
        self.field("sources").as_object()
    }

    pub fn number(&self, name: &str) -> usize {
        self.field(name).as_u64().unwrap_or(0) as usize
    }

    pub fn updated_at(&self) -> Option<String> {
        self.field("updatedAt").as_str().map(str::to_owned)
    }

    /// A deployment holds what its marker lists: every file with the size and times its source
    /// had, the order of the Mods and the overlaps. Builds are told apart by that.
    pub fn fingerprint(&self) -> String {
        let parts = ["sources", "modOrder", "approvedResourcePairs"].map(|name| self.field(name));
        store::digest(js::stringify(&parts).as_bytes())
    }

    fn read(folder: &Path) -> Result<Self> {
        let file = folder.join(MARKER);
        files::assert_no_links(&file)?;
        let marker = fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        // An unreadable marker cannot establish ownership.
        marker.map(Self).filter(|marker| marker.field("owner") == OWNER).with_context(|| t!("arknights.errors.unowned"))
    }

    fn write(&self, folder: &Path) -> Result<()> {
        let beside = folder.join(format!("{MARKER}.new"));
        fs::write(&beside, js::stringify(&self.0))?;
        // Rapid switches can briefly leave the marker locked.
        files::rename_directory(&beside, &folder.join(MARKER))
    }
}

/// The fingerprint of what is deployed now.
pub fn fingerprint(destination: &Path) -> String {
    let marker = fs::read(destination.join(MARKER)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    Marker(marker.unwrap_or_default()).fingerprint()
}

#[derive(Clone, Copy)]
pub struct Deploy<'a> {
    pub library: &'a Path,
    pub destination: &'a Path,
    pub game: Option<&'a Path>,
    /// The Mod to copy again whatever its files say.
    pub changed: Option<&'a Path>,
    pub force: bool,
    /// Whether the build made from this fingerprint can be used, so that missing copies do not
    /// matter.
    pub can_reuse_build: Option<&'a (dyn Fn(&str) -> bool + Sync)>,
}

impl<'a> Deploy<'a> {
    pub fn new(library: &'a Path, destination: &'a Path, game: Option<&'a Path>) -> Self {
        Self { library, destination, game, changed: None, force: false, can_reuse_build: None }
    }
}

/// The changes to files that can fail halfway.
struct Disk<'a> {
    copy: &'a (dyn Fn(&Path, &Path) -> io::Result<()> + Sync),
    rename: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
}

const DISK: Disk<'static> = Disk { copy: &|from, to| fs::copy(from, to).map(drop), rename: &|from, to| fs::rename(from, to) };

/// A number as a file written by either manager gives it back.
fn number(value: f64) -> Value {
    if value.fract() == 0. && value.abs() < 9e15 { Value::from(value as i64) } else { Value::from(value) }
}

struct Deployed<'a> {
    id: String,
    entry: &'a ModEntry,
    report: &'a Inspection,
    own: Vec<(String, Value)>,
}

struct Wanted<'a> {
    mods: Vec<Deployed<'a>>,
    sources: Map<String, Value>,
    order: Value,
    pairs: Value,
}

impl<'a> Wanted<'a> {
    fn new(plan: &'a Plan, ids: &ModIds<'_>) -> Self {
        let mut sources = Map::new();
        let mods: Vec<_> = plan
            .entries
            .iter()
            .map(|(entry, report)| {
                let id = ids.of(&entry.path);
                let row = |path: &Path, relative: &str, size: u64, modified: Value, changed: f64| {
                    let stamp = json!([files::relative(path, ids.library), size, modified, number(changed)]);
                    (format!("{id}\\{relative}"), stamp)
                };
                let resources = report
                    .resources
                    .iter()
                    .map(|file| row(&file.path, &file.relative, file.size, number(file.modified), file.changed));
                let manifests = report.manifests.iter().map(|file| {
                    let modified = match &file.modified {
                        Stamp::Time(time) => number(*time),
                        Stamp::Digest(text) => Value::from(text.as_str()),
                    };
                    row(&file.path, &file.relative, file.size, modified, file.changed)
                });
                let own: Vec<_> = resources.chain(manifests).collect();
                sources.extend(own.iter().cloned());
                Deployed { id, entry, report, own }
            })
            .collect();
        let pairs = plan.conflicts.iter().map(|conflict| {
            let files = conflict.files.iter().map(|file| {
                let relative = files::slashed(&files::relative(&file.path, &file.mod_path));
                json!({ "file": format!("{}/{relative}", ids.of(&file.mod_path)), "sha256": file.sha256 })
            });
            Value::Array(files.collect())
        });
        Self {
            order: mods.iter().map(|it| it.id.as_str()).collect(),
            pairs: pairs.collect(),
            sources,
            mods,
        }
    }

    /// The order of the files counts: it is part of the fingerprint.
    fn is_deployed(&self, marker: &Marker) -> bool {
        marker.sources().is_some_and(|old| same_sources(old.iter(), self.sources.iter()))
            && *marker.field("modOrder") == self.order
            && *marker.field("approvedResourcePairs") == self.pairs
    }
}

/// A marker from before relative paths still identifies the same ordered inputs. Leave its
/// bytes and fingerprint alone until a real deployment change writes the relative form.
fn same_sources<'a>(
    old: impl ExactSizeIterator<Item = (&'a String, &'a Value)>,
    wanted: impl ExactSizeIterator<Item = (&'a String, &'a Value)>,
) -> bool {
    old.len() == wanted.len()
        && old.zip(wanted).all(|((name, stamp), (next, source))| {
            if name != next {
                return false;
            }
            if stamp == source {
                return true;
            }
            let (Some(old), Some(new)) = (stamp.as_array(), source.as_array()) else { return false };
            let (Some(path), Some(relative)) = (stamp[0].as_str(), source[0].as_str()) else { return false };
            let path = Path::new(path);
            path.is_absolute() && path.ends_with(relative) && old[1..] == new[1..]
        })
}

fn check_places(options: &Deploy<'_>) -> Result<()> {
    files::assert_outside_game(options.destination, options.game)?;
    files::assert_outside_game(options.library, options.game)?;
    let overlap = files::inside(options.destination, options.library) || files::inside(options.library, options.destination);
    ensure!(!overlap, t!("arknights.errors.overlap"));
    Ok(())
}

/// The marker when the deployment is up to date, without writing anything.
pub fn check(options: Deploy<'_>, plan: &Plan) -> Result<Option<Marker>> {
    check_places(&options)?;
    if !options.destination.exists() {
        return Ok(None);
    }
    let marker = Marker::read(options.destination)?;
    let mut ids = ModIds::load(options.library);
    ids.adopt(&marker, plan);
    let current = !options.force && options.changed.is_none() && Wanted::new(plan, &ids).is_deployed(&marker);
    Ok(current.then_some(marker))
}

/// Whether the copies of a Mod are all there. Looks at folders, once each, instead of asking
/// Windows about every file.
fn is_present(root: &Path, report: &Inspection) -> io::Result<bool> {
    let mut folders: HashMap<String, HashSet<String>> = HashMap::new();
    let resources = report.resources.iter().map(|file| file.relative.as_str());
    for relative in resources.chain(report.manifests.iter().map(|file| file.relative.as_str())) {
        let (folder, name) = relative.rsplit_once('\\').unwrap_or(("", relative));
        if !folders.contains_key(folder) {
            let children = match files::read_folder(&root.join(folder)) {
                Ok(children) => children,
                Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
                    return Ok(false);
                }
                Err(error) => return Err(error),
            };
            let names = children.into_iter().filter(|child| child.kind == Kind::File).map(|child| child.name);
            folders.insert(folder.to_owned(), names.collect());
        }
        if !folders[folder].contains(name) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn remove(folder: &Path) -> io::Result<()> {
    match files::retry_locked(|| fs::remove_dir_all(folder)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Brings the deployment up to date and returns its marker.
pub fn deploy(options: Deploy<'_>, plan: &Plan) -> Result<Marker> {
    deploy_on(&DISK, options, plan)
}

fn deploy_on(disk: &Disk<'_>, options: Deploy<'_>, plan: &Plan) -> Result<Marker> {
    check_places(&options)?;
    let destination = options.destination;
    let parent = destination.parent().unwrap_or(destination);
    let old = take_over(destination, &parent.join("DISABLE_QAQR_previous"))?.unwrap_or_default();
    let mut ids = ModIds::load(options.library);
    if ids.adopt(&old, plan) {
        store::set_json(GAME, DEPLOYMENT_IDS, &ids.aliases)?;
    }
    let wanted = Wanted::new(plan, &ids);
    let mut unique = HashSet::new();
    ensure!(wanted.mods.iter().all(|it| unique.insert(&it.id)), t!("arknights.errors.unowned"));
    let unchanged = !options.force && options.changed.is_none() && wanted.is_deployed(&old);
    // The game uses the bundles alone. Only a worker that will read the deployment needs
    // missing copies repaired, also after a failed verification.
    if unchanged && options.can_reuse_build.is_some_and(|can_reuse| can_reuse(&old.fingerprint())) {
        return Ok(old);
    }
    let owner_of = |relative: &str| relative.split('\\').next().unwrap_or_default().to_owned();
    let mut old_mods: HashMap<String, Vec<(&String, &Value)>> = HashMap::new();
    for (relative, stamp) in old.sources().into_iter().flatten() {
        old_mods.entry(owner_of(relative)).or_default().push((relative, stamp));
    }
    let mut replaced = Vec::new();
    for it in &wanted.mods {
        let same = |old: &Vec<(&String, &Value)>| {
            same_sources(old.iter().copied(), it.own.iter().map(|(name, stamp)| (name, stamp)))
        };
        let changed = options.force
            || options.changed == Some(it.entry.path.as_path())
            || !old_mods.get(&it.id).is_some_and(same)
            || (!plan.reused.contains(&it.entry.path) && !is_present(&destination.join(&it.id), it.report)?);
        if changed {
            replaced.push(it);
        }
    }
    if unchanged && replaced.is_empty() {
        return Ok(old);
    }
    let stage = Stage(parent.join(format!("DISABLE_QAQR_stage_{}", Uuid::new_v4())));
    // New copies are made first. Then the marker stops vouching for the old ones, and only then
    // are those removed.
    copy_to(&stage.0, &replaced, disk)?;
    if !destination.exists() {
        // A deployment is ours by its marker, so it appears with one.
        let first = Stage(parent.join(format!("DISABLE_QAQR_stage_{}", Uuid::new_v4())));
        fs::create_dir_all(&first.0)?;
        Marker(fields(json!({ "owner": OWNER, "sources": {} }))).write(&first.0)?;
        files::rename_directory(&first.0, destination)?;
    }
    let kept: HashSet<&str> = wanted.mods.iter().map(|it| it.id.as_str()).collect();
    let changed: HashSet<&str> = replaced.iter().map(|it| it.id.as_str()).collect();
    let folders = files::read_folder(destination)?.into_iter().filter(|child| child.kind == Kind::Folder);
    let leaving: HashSet<String> = folders
        .map(|child| child.name)
        .filter(|name| !kept.contains(name.as_str()) || changed.contains(name.as_str()))
        .collect();
    if !leaving.is_empty() {
        // Until the new marker is written, the old one lists only the Mods left as they were, so a
        // deployment that stops halfway brings the others in again.
        let mut marker = old.clone();
        let left = old.sources().into_iter().flatten().filter(|(relative, _)| !leaving.contains(&owner_of(relative)));
        let left: Map<_, _> = left.map(|(relative, stamp)| (relative.clone(), stamp.clone())).collect();
        marker.0.insert("owner".into(), OWNER.into());
        marker.0.insert("sources".into(), left.into());
        marker.write(destination)?;
    }
    for name in &leaving {
        remove(&destination.join(name))?;
    }
    for it in &replaced {
        files::retry_locked(|| (disk.rename)(&stage.0.join(&it.id), &destination.join(&it.id)))?;
    }
    let count: usize = wanted.mods.iter().map(|it| it.report.resources.len()).sum();
    let marker = Marker(fields(json!({
        "owner": OWNER,
        "modCount": wanted.mods.len(),
        "fileCount": count,
        "updatedAt": now(),
        "sources": wanted.sources,
        "approvedResourcePairs": wanted.pairs,
        "modOrder": wanted.order,
    })));
    marker.write(destination)?;
    if !replaced.is_empty() {
        let bytes = replaced.iter().map(|it| {
            let resources = it.report.resources.iter().map(|file| file.size);
            let manifests = it.report.manifests.iter().map(|file| if file.physical { file.size } else { file.content.len() as u64 });
            resources.chain(manifests).sum::<u64>()
        }).sum::<u64>();
        logger::event(
            Area::Mod,
            Level::Info,
            t!("desktop.arknights.deploymentStats"),
            json!({ "game": GAME, "copiedMods": replaced.len(), "deployedBytes": bytes }),
        );
    }
    Ok(marker)
}

/// `new Date().toISOString()`.
pub(super) fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

fn fields(value: Value) -> Map<String, Value> {
    if let Value::Object(fields) = value { fields } else { Map::new() }
}

/// The marker of the deployment that is there. Earlier versions replaced the whole deployment
/// and kept the one before it.
fn take_over(destination: &Path, previous: &Path) -> Result<Option<Marker>> {
    let old = if destination.exists() { Some(Marker::read(destination)?) } else { None };
    if !previous.exists() {
        return Ok(old);
    }
    let backup = Marker::read(previous)?;
    if old.is_some() {
        remove(previous)?;
        return Ok(old);
    }
    files::rename_directory(previous, destination)?;
    Ok(Some(backup))
}

/// A folder that is gone at the end, whatever happened.
struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        if self.0.exists()
            && let Err(error) = remove(&self.0)
        {
            log::warn!("{}: {error}", self.0.display());
        }
    }
}

fn copy_to(stage: &Path, replaced: &[&Deployed<'_>], disk: &Disk<'_>) -> Result<()> {
    let mut folders = HashSet::new();
    let mut work: Vec<Box<dyn FnOnce() -> Result<()> + Send + '_>> = Vec::new();
    let copy = disk.copy;
    for it in replaced {
        let root = stage.join(&it.id);
        let mut target = |relative: &str| {
            let file = root.join(relative);
            folders.extend(file.parent().map(Path::to_path_buf));
            file
        };
        for file in &it.report.resources {
            let target = target(&file.relative);
            work.push(Box::new(move || copy(&file.path, &target).with_context(|| file.path.display().to_string())));
        }
        for manifest in &it.report.manifests {
            let target = target(&manifest.relative);
            work.push(Box::new(move || {
                let written = if manifest.physical {
                    copy(&manifest.path, &target)
                } else {
                    fs::write(&target, &*manifest.content)
                };
                written.with_context(|| manifest.path.display().to_string())
            }));
        }
    }
    for folder in folders {
        fs::create_dir_all(folder)?;
    }
    task::parallel(work, threads()).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture {
        folder: tempfile::TempDir,
        library: PathBuf,
        destination: PathBuf,
    }

    const PICTURE: &str = "illust_char_4215_buddy_mh#2.png";

    impl Fixture {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let root = paths::resolve(folder.path());
            let (library, destination) = (root.join("library"), root.join("runtime").join("M4A-Mods"));
            let fixture = Self { folder, library, destination };
            fixture.write("first", PICTURE, "image");
            fixture
        }

        fn path(&self, name: &str) -> PathBuf {
            self.library.join("operator").join(name)
        }

        fn write(&self, name: &str, file: &str, content: &str) -> PathBuf {
            let path = files::join(&self.path(name), file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            path
        }

        fn plan(&self, mods: &[&str]) -> Result<Plan> {
            let entry = |name: &&str| ModEntry { path: self.path(name), name: format!("operator/{name}"), character_ids: Vec::new() };
            prepare(mods.iter().map(entry).collect(), None)
        }

        fn options(&self) -> Deploy<'_> {
            Deploy {
                library: &self.library,
                destination: &self.destination,
                game: None,
                changed: None,
                force: false,
                can_reuse_build: None,
            }
        }

        fn deploy(&self, mods: &[&str]) -> Marker {
            deploy(self.options(), &self.plan(mods).unwrap()).unwrap()
        }

        /// Deploys and returns the names of the files that were copied.
        fn copied(&self, mods: &[&str], options: Deploy<'_>) -> Vec<String> {
            let names = Mutex::new(Vec::new());
            let copy = |from: &Path, to: &Path| {
                names.lock().unwrap().push(files::file_name(from));
                fs::copy(from, to).map(drop)
            };
            deploy_on(&Disk { copy: &copy, ..DISK }, options, &self.plan(mods).unwrap()).unwrap();
            let mut names = names.into_inner().unwrap();
            names.sort();
            names
        }

        fn deployed(&self, name: &str, file: &str) -> PathBuf {
            files::join(&self.destination.join(ModIds::load(&self.library).of(&self.path(name))), file)
        }
    }

    fn text(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    /// Edits a file without changing its size or its modification time.
    fn edit_silently(path: &Path, content: &str) {
        let time = fs::metadata(path).unwrap().modified().unwrap();
        fs::write(path, content).unwrap();
        fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
    }

    #[test]
    fn a_check_never_writes_even_with_pending_changes() {
        let fixture = Fixture::new();
        let check = || check(fixture.options(), &fixture.plan(&["first"]).unwrap()).unwrap();
        assert!(check().is_none() && !fixture.destination.exists());
        let marker = fixture.deploy(&["first"]);
        assert_eq!(check().unwrap().0, marker.0);
        fixture.write("first", PICTURE, "updated image");
        assert!(check().is_none());
        assert_eq!(fingerprint(&fixture.destination), marker.fingerprint());
    }

    #[test]
    fn moving_the_library_preserves_a_new_deployment_and_its_fingerprint() {
        let mut fixture = Fixture::new();
        let mods = ["first"];
        let before = fixture.deploy(&mods);
        let id = folder_id("operator/first");
        let file = format!("{id}\\{PICTURE}");
        assert_eq!(before.sources().unwrap()[&file][0], format!("operator\\first\\{PICTURE}"));
        let moved = fixture.library.with_file_name("moved");
        fs::rename(&fixture.library, &moved).unwrap();
        fixture.library = moved;
        assert!(fixture.copied(&mods, fixture.options()).is_empty());
        assert_eq!(fingerprint(&fixture.destination), before.fingerprint());
    }

    #[test]
    fn absolute_ids_survive_a_move_without_copying_or_invalidating_the_last_build() {
        let _turn = crate::support::testing::exclusive();
        let mut fixture = Fixture::new();
        let name = "legacy";
        let mods = [name];
        let source = fixture.write(name, PICTURE, "legacy");
        let mut old = fixture.deploy(&mods);
        let id = folder_id(&fixture.path(name).to_string_lossy());
        let folder = fixture.destination.join(&id);
        fs::rename(fixture.deployed(name, PICTURE).parent().unwrap(), &folder).unwrap();
        let mut stamp = old.sources().unwrap().values().next().unwrap().clone();
        stamp[0] = json!(source);
        old.0.insert("sources".to_owned(), json!({ format!("{id}\\{PICTURE}"): stamp }));
        old.0.insert("modOrder".to_owned(), json!([id]));
        old.write(&fixture.destination).unwrap();
        let original = stat::existing(&folder.join(PICTURE)).unwrap();
        let moved = fixture.library.with_file_name("renamed library");
        fs::rename(&fixture.library, &moved).unwrap();
        fixture.library = moved;
        let known = store::get(GAME, DEPLOYMENT_IDS).unwrap();
        let checked = check(fixture.options(), &fixture.plan(&mods).unwrap()).unwrap().unwrap();
        assert_eq!(checked.fingerprint(), old.fingerprint());
        assert_eq!(store::get(GAME, DEPLOYMENT_IDS).unwrap(), known);
        let reusable = |value: &str| value == old.fingerprint();
        let options = Deploy { can_reuse_build: Some(&reusable), ..fixture.options() };
        assert!(fixture.copied(&mods, options).is_empty());
        assert_eq!(fingerprint(&fixture.destination), old.fingerprint());
        assert_eq!(stat::existing(&folder.join(PICTURE)).unwrap(), original);
        assert_eq!(ModIds::load(&fixture.library).of(&fixture.path(name)), id);
        // A live patch removing this Mod still needs the folder named in the launch index.
        fixture.deploy(&[]);
        assert_eq!(ModIds::load(&fixture.library).of(&fixture.path(name)), id);
        fixture.deploy(&mods);
        assert!(folder.join(PICTURE).exists());
        edit_silently(&fixture.path(name).join(PICTURE), "edited");
        assert_eq!(fixture.copied(&mods, fixture.options()), [PICTURE]);
        store::set(GAME, DEPLOYMENT_IDS, known.unwrap_or(store::StoreValue::Null)).unwrap();
    }

    #[test]
    fn notes_and_disabled_folders_stay_out_and_a_failed_copy_changes_nothing() {
        let fixture = Fixture::new();
        fixture.write("first", "preview.png", "preview");
        fixture.write("first", "tags.json", "{}");
        fixture.write("first", "DISABLED_variant/old.ab", "old bundle");
        let attempts = AtomicUsize::new(0);
        let rename = |from: &Path, to: &Path| match attempts.fetch_add(1, Ordering::SeqCst) {
            0 => Err(io::Error::from_raw_os_error(32)),
            _ => fs::rename(from, to),
        };
        let marker = deploy_on(&Disk { rename: &rename, ..DISK }, fixture.options(), &fixture.plan(&["first"]).unwrap()).unwrap();
        assert_eq!((marker.number("fileCount"), attempts.load(Ordering::SeqCst)), (1, 2));
        let before = text(&fixture.destination.join(MARKER));
        fixture.write("first", "new.png", "new");
        let full = |_: &Path, _: &Path| Err(io::Error::other("disk full"));
        assert!(deploy_on(&Disk { copy: &full, ..DISK }, fixture.options(), &fixture.plan(&["first"]).unwrap()).is_err());
        assert_eq!(text(&fixture.destination.join(MARKER)), before);
        assert_eq!(fixture.deploy(&[]).number("modCount"), 0);
        assert_eq!(fs::read_dir(&fixture.destination).unwrap().count(), 1);
        assert_eq!(fs::read_dir(fixture.destination.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn only_folders_of_changed_mods_are_replaced_and_every_other_file_stays_as_it_was() {
        let fixture = Fixture::new();
        let second = fixture.write("second", "char_002_other.png", "image of the second");
        fixture.write("third", "char_003_third.png", "image of the third");
        let all = ["first", "second", "third"];
        fixture.deploy(&all);
        let kept = [fixture.deployed("first", PICTURE), fixture.deployed("third", "char_003_third.png")];
        let identities = || kept.each_ref().map(|file| stat::read(file).unwrap());
        let before = identities();
        assert!(fixture.copied(&all, fixture.options()).is_empty());
        edit_silently(&second, "image of the SECOND");
        assert_eq!(fixture.copied(&all, fixture.options()), ["char_002_other.png"]);
        assert_eq!(text(&fixture.deployed("second", "char_002_other.png")), "image of the SECOND");
        assert_eq!(identities(), before);
        // A Mod that is switched off leaves, one that is switched on arrives, and the rest stays.
        assert!(fixture.copied(&all[..2], fixture.options()).is_empty());
        assert!(!kept[1].exists());
        assert_eq!(fixture.copied(&all, fixture.options()), ["char_003_third.png"]);
        assert_eq!(identities()[0], before[0]);
        // The Mod that is reloaded is copied again whatever its files say.
        let first = fixture.path("first");
        let options = Deploy { changed: Some(&first), ..fixture.options() };
        assert_eq!(fixture.copied(&all, options), [PICTURE]);
    }

    #[test]
    fn a_verified_build_does_without_missing_copies_and_a_new_one_repairs_them() {
        let fixture = Fixture::new();
        for name in ["a.png", "b.png", "c.png"] {
            fixture.write("first", &format!("nested/{name}"), name);
        }
        let known = fixture.deploy(&["first"]).fingerprint();
        let missing = fixture.deployed("first", "nested/c.png");
        fs::remove_file(&missing).unwrap();
        let reusable = |fingerprint: &str| fingerprint == known;
        let options = Deploy { can_reuse_build: Some(&reusable), ..fixture.options() };
        assert!(fixture.copied(&["first"], options).is_empty() && !missing.exists());
        assert_eq!(fixture.copied(&["first"], fixture.options()).len(), 4);
        assert_eq!(text(&missing), "c.png");
        fixture.write("first", "nested/a.png", "edited");
        fixture.copied(&["first"], options);
        assert_eq!(text(&fixture.deployed("first", "nested/a.png")), "edited");
    }

    #[test]
    fn a_deployment_that_stopped_halfway_is_completed_and_an_earlier_copy_is_removed() {
        let fixture = Fixture::new();
        let second = fixture.write("second", "char_002_other.png", "image");
        let both = ["first", "second"];
        fixture.deploy(&both);
        let kept = fixture.deployed("first", PICTURE);
        let before = stat::read(&kept).unwrap();
        fs::write(&second, "edited").unwrap();
        let stop = |_: &Path, _: &Path| Err(io::Error::other("stopped"));
        let plan = fixture.plan(&both).unwrap();
        assert!(deploy_on(&Disk { rename: &stop, ..DISK }, fixture.options(), &plan).is_err());
        // The marker no longer vouches for the Mod whose folder was taken away.
        let marker = Marker::read(&fixture.destination).unwrap();
        let listed: Vec<_> = marker.sources().unwrap().keys().cloned().collect();
        assert_eq!(listed, [format!("{}\\{PICTURE}", ModIds::load(&fixture.library).of(&fixture.path("first")))]);
        let previous = fixture.destination.with_file_name("DISABLE_QAQR_previous");
        fs::create_dir(&previous).unwrap();
        marker.write(&previous).unwrap();
        assert_eq!(fixture.copied(&both, fixture.options()), ["char_002_other.png"]);
        assert_eq!(text(&fixture.deployed("second", "char_002_other.png")), "edited");
        assert_eq!(stat::read(&kept).unwrap(), before);
        assert!(!previous.exists());
    }

    #[test]
    fn the_fingerprint_follows_edits_bindings_and_order() {
        let fixture = Fixture::new();
        let missing = fingerprint(&fixture.folder.path().join("missing"));
        assert_eq!(fingerprint(&fixture.destination), missing);
        let mut marker = fixture.deploy(&["first"]);
        let first = fingerprint(&fixture.destination);
        assert_ne!(first, missing);
        assert_eq!(marker.fingerprint(), first);
        fixture.deploy(&["first"]);
        assert_eq!(fingerprint(&fixture.destination), first);
        marker.0.insert("modOrder".into(), json!(["another"]));
        assert_ne!(marker.fingerprint(), first);
        edit_silently(&fixture.path("first").join(PICTURE), "other");
        let edited = fixture.deploy(&["first"]).fingerprint();
        assert_ne!(edited, first);
        let manifest = json!({ "schemaVersion": 1, "resources": [{ "file": PICTURE, "target": PICTURE, "bundle": "skinpack/char_4215_buddy.ab" }] });
        fixture.write("first", files::RESOURCE_MANIFEST, &manifest.to_string());
        assert_ne!(fixture.deploy(&["first"]).fingerprint(), edited);
    }

    #[test]
    fn overlaps_are_told_with_their_content_and_only_within_one_bundle() {
        let fixture = Fixture::new();
        fixture.write("second", "char_4215_buddy_mh_2.png", "different image");
        let both = ["first", "second"];
        let marker = fixture.deploy(&both);
        let pairs = marker.field("approvedResourcePairs").as_array().unwrap().clone();
        assert_eq!((marker.number("fileCount"), pairs.len(), pairs[0].as_array().unwrap().len()), (2, 1, 2));
        fixture.write("second", "char_4215_buddy_mh_2.png", "updated conflicting content");
        assert_ne!(fixture.deploy(&both).field("approvedResourcePairs")[0], pairs[0]);
        // The same content is no conflict.
        fixture.write("second", "char_4215_buddy_mh_2.png", "image");
        assert!(fixture.plan(&both).unwrap().conflicts.is_empty());
        fixture.write("second", "char_4215_buddy_mh_2.png", "other object");
        for (name, file, bundle) in [("first", PICTURE, "skinpack/a.ab"), ("second", "char_4215_buddy_mh_2.png", "skinpack/b.ab")] {
            let manifest = json!({ "schemaVersion": 1, "resources": [{ "file": file, "target": PICTURE, "bundle": bundle }] });
            fixture.write(name, files::RESOURCE_MANIFEST, &manifest.to_string());
        }
        assert!(fixture.plan(&both).unwrap().conflicts.is_empty());
        // The deployment holds the documents beside their resources.
        fixture.deploy(&both);
        let read = files::read_bindings(&fixture.destination, files::ReadOptions::default()).unwrap();
        assert_eq!(read.bindings.len(), 2);
    }

    #[test]
    fn game_folders_overlapping_libraries_links_and_foreign_folders_are_refused() {
        let fixture = Fixture::new();
        let plan = fixture.plan(&["first"]).unwrap();
        let game = paths::resolve(fixture.folder.path()).join("Arknights.exe");
        assert!(deploy(Deploy { game: Some(&game), ..fixture.options() }, &plan).is_err());
        let inside = fixture.library.join("output");
        assert!(deploy(Deploy { destination: &inside, ..fixture.options() }, &plan).is_err());
        fs::create_dir_all(&fixture.destination).unwrap();
        fs::write(fixture.destination.join("existing.png"), "user file").unwrap();
        assert!(deploy(fixture.options(), &plan).is_err());
        assert_eq!(text(&fixture.destination.join("existing.png")), "user file");
        fixture.write("first", "char_4215_buddy.ab", "UnityFS");
        assert!(fixture.plan(&["first"]).is_err());
    }
}
