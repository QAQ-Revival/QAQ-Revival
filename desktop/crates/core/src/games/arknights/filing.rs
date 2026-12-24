//! Files a package into the library: its resources are cut by part, and each part becomes one
//! version in the folder of that part. Resources are moved, never copied, and what a user added
//! to the package goes with the versions.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    sync::LazyLock,
};

use regex::Regex;
use rusqlite::params;
use uuid::Uuid;

use super::{
    bundle_selection,
    files::{self, BINDING_FIELD, KeptDocument, Managed, ReadOptions, Stamp, WalkOptions, file_name, strip_disabled},
    layout,
    library::Category,
    names::Names,
    placement::{self, Place},
    resource_groups::merged_key,
    stat::{self, Kind},
};
use crate::{mods::store, prelude::*};

/// What a version remembers in the database: the part it is of, the item it belongs to, the
/// folder it is (so that a renamed or moved folder is known again) and the package it came with.
pub const PART: &str = "arknights-part";
pub const ITEM: &str = "arknights-item";
pub const FOLDER: &str = "arknights-folder";
pub const ORIGIN: &str = "arknights-split";
/// The parts a package of the older layout had switched on.
pub const SELECTION: &str = "arknights-bundles";

fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// A folder's volume and file number, which it keeps when it is renamed or moved.
pub fn identity(directory: &Path) -> Result<String> {
    Ok(stat::existing(directory)?.identity())
}

fn stored_fields(owner: &str, field: &str) -> Map<String, Value> {
    store::json(owner, field).unwrap_or_default()
}

/// The folders of the library by what they hold. A folder keeps its name for as long as it
/// exists, whatever the game or the user calls the thing later.
pub struct Folders {
    library: PathBuf,
    items: HashMap<String, PathBuf>,
    parts: HashMap<String, PathBuf>,
    /// What a folder, in lower case, holds: a part's key or an item's id.
    taken: HashMap<String, String>,
    /// Parts and items that have a folder on disk, apart from those only planned.
    settled: HashSet<String>,
}

impl Folders {
    pub fn new(library: &Path) -> Result<Self> {
        let mut folders = Self {
            library: library.to_path_buf(),
            items: HashMap::new(),
            parts: HashMap::new(),
            taken: HashMap::new(),
            settled: HashSet::new(),
        };
        let (parts, items) = (all_values(PART)?, all_values(ITEM)?);
        for version in layout::all_versions(library)? {
            let owner = store::owner(&version.path);
            if let Some(key) = parts.get(&owner) {
                folders.learn(&version.path, key, items.get(&owner).map_or("", String::as_str));
            }
        }
        Ok(folders)
    }

    pub fn library(&self) -> &Path {
        &self.library
    }

    pub fn is_settled(&self, key: &str) -> bool {
        self.settled.contains(key)
    }

    /// What a folder is known to hold.
    pub fn holds(&self, folder: &Path) -> Option<&str> {
        self.taken.get(&lower(folder)).map(String::as_str)
    }

    /// The folder of the item a version belongs to.
    fn item_of(&self, directory: &Path) -> PathBuf {
        let levels = layout::levels(&self.library, directory);
        self.library.join(levels.iter().take(2).collect::<PathBuf>())
    }

    /// Takes note of a version that is there.
    pub fn learn(&mut self, directory: &Path, key: &str, item_id: &str) {
        let part = directory.parent().unwrap_or(directory).to_path_buf();
        let item = self.item_of(directory);
        self.settled.extend([key.to_owned(), item_id.to_owned()]);
        self.taken.insert(lower(&part), key.to_owned());
        if !item_id.is_empty() {
            if item != part {
                self.taken.insert(lower(&item), item_id.to_owned());
            }
            learn_place(&mut self.items, item_id, item);
        }
        learn_place(&mut self.parts, key, part);
    }

    /// A free folder for a thing below `parent`: its name, its name with a detail, or numbered.
    fn choose(&self, parent: &Path, name: &str, id: &str, detail: &str) -> PathBuf {
        for candidate in [name.to_owned(), placement::safe_name(&format!("{name}（{detail}）"), "未命名")] {
            let folder = parent.join(candidate);
            if self.taken.get(&lower(&folder)).is_none_or(|owner| owner == id) {
                return folder;
            }
        }
        let numbered = (2..).map(|number| parent.join(placement::safe_name(&format!("{name} {number}"), "未命名")));
        numbered.into_iter().find(|folder| !self.taken.contains_key(&lower(folder))).unwrap_or_else(|| parent.join(name))
    }

    /// The folder a part is or will be kept in.
    fn folder_for(&mut self, key: &str, place: &Place) -> PathBuf {
        if let Some(known) = self.parts.get(key).filter(|folder| folder.exists()) {
            return known.clone();
        }
        let bundle = key.split("::").next().unwrap_or_default();
        let stem = bundle.rsplit('/').next().unwrap_or_default();
        let stem = stem.strip_suffix(".ab").unwrap_or(stem);
        let base = self.library.join(place.category.folder());
        let operator = place.category == Category::Operators;
        let known = self.items.get(&place.item_id).filter(|folder| folder.exists());
        let item = if operator {
            base.join(&place.item)
        } else if let Some(known) = known {
            known.clone()
        } else {
            let id = if place.part.is_none() { key } else { &place.item_id };
            self.choose(&base, &place.item, id, stem)
        };
        let folder = match &place.part {
            None => item.clone(),
            Some(part) => {
                let detail = key.split("::").skip(1).collect::<Vec<_>>().join(" ");
                let detail = without_operator(&detail);
                self.choose(&item, part, key, if detail.is_empty() { stem } else { &detail })
            }
        };
        self.parts.insert(key.to_owned(), folder.clone());
        self.taken.insert(lower(&folder), key.to_owned());
        if !operator {
            if item != folder {
                self.taken.insert(lower(&item), place.item_id.clone());
            }
            self.items.insert(place.item_id.clone(), item);
        }
        folder
    }
}

/// A folder that was only planned gives way to the one that is there.
fn learn_place(places: &mut HashMap<String, PathBuf>, id: &str, folder: PathBuf) {
    if !places.get(id).is_some_and(|known| known.exists()) {
        places.insert(id.to_owned(), folder);
    }
}

fn without_operator(detail: &str) -> String {
    static OPERATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^char_[0-9]+_").expect("a valid pattern"));
    OPERATOR.replace(detail, "").into_owned()
}

/// The text of one field of every owner that has it.
pub(super) fn all_values(field: &str) -> Result<HashMap<String, String>> {
    store::with(|database| {
        let mut rows = database.prepare_cached("SELECT owner,value FROM preferences WHERE field=? AND typeof(value)='text'")?;
        let rows = rows.query_map([field], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
}

fn has_rows(owner: &str) -> Result<bool> {
    store::with(|database| {
        Ok(database.prepare_cached("SELECT 1 FROM preferences WHERE owner=? LIMIT 1")?.exists([owner])?)
    })
}

/// A name for a version that neither a folder nor the database has. `own` is the name of the
/// version that is to be called something else.
pub fn available_name(folder: &Path, label: &str, reserved: &mut HashSet<String>, own: &str) -> Result<String> {
    let mut taken = reserved.clone();
    // A new folder has nothing in it.
    for child in files::read_folder(folder).unwrap_or_default() {
        let name = strip_disabled(&child.name);
        if name != own {
            taken.insert(lower(&folder.join(name)));
        }
    }
    for number in 1.. {
        let name = match (label, number) {
            ("", number) => format!("版本 {number}"),
            (label, 1) => label.to_owned(),
            (label, number) => format!("{label} ({number})"),
        };
        let directory = folder.join(&name);
        if !own.is_empty() && name.to_lowercase() == own.to_lowercase() {
            return Ok(name);
        }
        if !taken.contains(&lower(&directory)) && !has_rows(&store::owner(&directory))? {
            reserved.insert(lower(&directory));
            return Ok(name);
        }
    }
    unreachable!("every number is tried")
}

/// A version a package becomes. The journal of a migration has the plan as JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiledVersion {
    pub key: String,
    pub item_id: String,
    /// An unconverted bundle.
    pub raw: bool,
    /// The Electron manager also wrote an empty text for a part that was left off.
    #[serde(deserialize_with = "truth")]
    pub enabled: bool,
    pub target: PathBuf,
    /// Its resources below the package, with slashes. Nothing for a package that stays whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    /// The binding documents cut down to its resources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed: Option<String>,
}

fn truth<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<bool, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::Bool(value) => value,
        Value::String(text) => !text.is_empty(),
        value => !value.is_null(),
    })
}

impl FiledVersion {
    fn files(&self) -> &[String] {
        self.files.as_deref().unwrap_or_default()
    }

    fn bundle(&self) -> &str {
        self.key.split("::").next().unwrap_or_default()
    }
}

/// What a package of the older layout had in the database, for taking it back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Before {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

/// What filing a package does. It can be carried out again after an interruption.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filed {
    pub source: PathBuf,
    pub owner: String,
    /// The package is one version as it is.
    pub whole: bool,
    /// What the package was called.
    pub origin: String,
    pub versions: Vec<FiledVersion>,
    /// Everything that is no resource. It goes with the first version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
    /// Attachments each version gets a copy of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<String>,
    /// Binding documents among the files, which are in the database.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manifests: Vec<String>,
    /// Only in the journal of a migration, as is `former`: where the package was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Before>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub former: Option<PathBuf>,
}

#[derive(Clone, Copy)]
pub struct FileOptions<'a> {
    pub names: &'a Names,
    /// Whether the package was switched on, with the parts its older selection left on.
    pub enabled: bool,
    /// What the package is called, when its folder does not say it.
    pub name: Option<&'a str>,
    /// The operator it was imported for. Decides about resources that do not say what they are.
    pub hint: &'a str,
    /// Where the database has the package, when that is not its folder.
    pub owner: Option<&'a str>,
}

impl<'a> FileOptions<'a> {
    pub fn new(names: &'a Names, hint: &'a str) -> Self {
        Self { names, enabled: false, name: None, hint, owner: None }
    }
}

struct Piece {
    key: String,
    bundle: String,
    raw: bool,
    files: Vec<String>,
}

/// Plans what filing a package would do. Nothing is written.
pub fn plan(source: &Path, folders: &mut Folders, options: FileOptions<'_>) -> Result<Filed> {
    let own = || store::owner(source);
    let owner = options.owner.map_or_else(own, str::to_owned);
    let managed = store::text(&owner, BINDING_FIELD)?;
    let walked = files::walk(source, WalkOptions::names(), None)?;
    let reading = ReadOptions {
        listing: Some(&walked.listing),
        managed: Managed::Given(managed.as_deref()),
        strict: true,
        virtual_only: false,
    };
    let read = files::read_bindings(source, reading)?;
    let found = placement::partition(&walked.files, &read.bindings);
    let metadata = stored_fields(&owner, "metadata");
    let receipt = stored_fields(&owner, ORIGIN);
    let received = receipt.get("source").and_then(Value::as_str).unwrap_or_default();
    let folder_name = file_name(source);
    let title = options.name.filter(|name| !name.is_empty()).unwrap_or(strip_disabled(&folder_name));
    let active: Option<HashSet<String>> = match store::json::<Vec<String>>(&owner, SELECTION) {
        Some(keys) => Some(bundle_selection::normalize(&keys)?.into_iter().collect()),
        None => None,
    };
    let unknown = |name: &str| format!("?{name}");
    let slashed = |all: &[&files::FileEntry]| all.iter().map(|file| files::slashed(&file.relative)).collect::<Vec<_>>();
    let mut pieces: Vec<_> = found
        .parts
        .iter()
        .map(|part| Piece {
            key: if part.key.is_empty() { unknown(title) } else { part.key.clone() },
            bundle: part.bundle.clone(),
            raw: false,
            files: slashed(&part.files),
        })
        .collect();
    pieces.extend(found.raw.iter().map(|file| Piece {
        key: placement::raw_key(&file.relative)
            .unwrap_or_else(|| unknown(&file.name[..file.name.len() - file.extension.len()])),
        bundle: String::new(),
        raw: true,
        files: slashed(&[*file]),
    }));
    // A package without any resource (a note, a sound the PC client cannot load) is kept as it is.
    if pieces.is_empty() {
        pieces.push(Piece { key: unknown(title), bundle: String::new(), raw: false, files: Vec::new() });
    }
    let places: Vec<_> = pieces.iter().map(|piece| placement::place(&piece.key, options.names, options.hint)).collect();
    // A package for several outfits names them all. None of them tells its versions apart.
    let mut mentioned = vec![options.hint.to_owned()];
    for place in &places {
        mentioned.push(place.item.clone());
        mentioned.extend(place.part.clone());
    }
    let shown = metadata.get("displayName").and_then(Value::as_str).filter(|name| !name.trim().is_empty());
    let mut reserved = HashSet::new();
    let mut versions = Vec::new();
    for (piece, place) in pieces.into_iter().zip(&places) {
        let folder = folders.folder_for(&piece.key, place);
        let mut known = mentioned.clone();
        known.extend([file_name(&folder), folder.parent().map(file_name).unwrap_or_default()]);
        known.extend(placement::internal_names(&piece.key));
        let known: Vec<_> = known.iter().map(String::as_str).collect();
        let mut label = placement::version_name(shown.unwrap_or(title), &known);
        if label.is_empty() {
            label = placement::version_name(received, &known);
        }
        let was_on = |active: &HashSet<String>| {
            active.contains(&piece.key)
                || active.contains(&piece.bundle)
                || merged_key(&piece.key).is_some_and(|merged| active.contains(&merged))
        };
        let enabled =
            options.enabled && !piece.raw && !piece.files.is_empty() && active.as_ref().is_none_or(was_on);
        let name = available_name(&folder, &label, &mut reserved, "")?;
        let target = folder.join(if enabled { name } else { format!("{}{name}", layout::PREFIX) });
        let item_id = place.item_id.clone();
        let files = Some(piece.files);
        versions.push(FiledVersion { key: piece.key, item_id, raw: piece.raw, enabled, target, files, managed: None });
    }
    let origin = if received.is_empty() { strip_disabled(&folder_name) } else { received }.to_owned();
    let source = source.to_path_buf();
    if let [only] = versions.as_mut_slice() {
        only.files = None;
        return Ok(Filed {
            source,
            owner,
            whole: true,
            origin,
            versions,
            attachments: Vec::new(),
            shared: Vec::new(),
            manifests: Vec::new(),
            before: None,
            former: None,
        });
    }
    let owned: HashSet<String> =
        versions.iter().flat_map(FiledVersion::files).map(|relative| relative.to_lowercase()).collect();
    let attachments: Vec<_> = everything(&source)?
        .into_iter()
        .filter(|relative| {
            let name = relative.rsplit('/').next().unwrap_or_default();
            name != files::RESOURCE_MANIFEST && !owned.contains(&relative.to_lowercase())
        })
        .collect();
    for version in versions.iter_mut().filter(|version| !version.raw) {
        let selected = version.files().iter().map(|relative| lower(&files::join(&source, relative))).collect();
        let own = read.manifests.iter().filter_map(|manifest| {
            let manifest = files::project_manifest(manifest, &selected, &read.bindings)?;
            Some(KeptDocument {
                relative: files::slashed(&manifest.relative),
                mtime_ms: Stamp::Digest(store::digest(manifest.content.as_bytes())),
                content: manifest.content.to_string(),
                ctime_ms: 0.,
            })
        });
        let own: Vec<_> = own.collect();
        version.managed = (!own.is_empty()).then(|| files::keep_documents(own));
    }
    // What describes the package, and a cover the user chose, goes with each version.
    let cover = store::text(&owner, "selection")?;
    let shared = attachments.iter().filter(|relative| describes(relative) || Some(*relative) == cover.as_ref());
    let shared = shared.cloned().collect();
    let physical = read.manifests.iter().filter(|manifest| manifest.physical);
    let manifests = physical.map(|manifest| files::slashed(&manifest.relative)).collect();
    Ok(Filed {
        source,
        owner,
        whole: false,
        origin,
        versions,
        attachments,
        shared,
        manifests,
        before: None,
        former: None,
    })
}

/// Tags, notes and licences at the top of a package.
fn describes(relative: &str) -> bool {
    static DOCUMENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:tags\.json|info\.json|(?:readme|licen[cs]e|copying)(?:\.|$))").expect("a valid pattern")
    });
    DOCUMENT.is_match(relative)
}

/// Every file below a folder, hidden ones too, with slashes.
fn everything(root: &Path) -> Result<Vec<String>> {
    fn visit(folder: &Path, below: &str, found: &mut Vec<String>) -> Result<()> {
        for child in files::read_folder(folder)? {
            let relative = if below.is_empty() { child.name.clone() } else { format!("{below}/{}", child.name) };
            match child.kind {
                Kind::Link => bail!(t!("arknights.errors.link")),
                Kind::Folder => visit(&folder.join(&child.name), &relative, found)?,
                Kind::File => found.push(relative),
                Kind::Other => {}
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    visit(root, "", &mut found)?;
    Ok(found)
}

/// The folder of a version now: it may have been switched since it was planned.
pub fn live(target: &Path) -> PathBuf {
    let name = file_name(target);
    let prefix = if files::is_disabled(&name) { "" } else { layout::PREFIX };
    let other = target.with_file_name(format!("{prefix}{}", strip_disabled(&name)));
    if !target.exists() && other.exists() { other } else { target.to_path_buf() }
}

/// A file of a plan, which has to be below its folder.
fn below(root: &Path, relative: &str) -> Result<PathBuf> {
    let file = paths::resolve(files::join(root, relative));
    ensure!(files::inside(&file, root), t!("arknights.errors.invalidPath"));
    Ok(file)
}

/// One change made on disk.
pub enum Step {
    Moved(PathBuf, PathBuf),
    Copied(PathBuf),
}

/// Moves what the plan names. A step that was already done is left as it is, so that a plan from
/// the journal can be carried out from any point. Returns the steps done, for [`undo`]; when one
/// fails, those before it are undone.
pub fn perform(filed: &Filed) -> Result<Vec<Step>> {
    let mut done = Vec::new();
    match carry_out(filed, &mut done) {
        Ok(()) => Ok(done),
        Err(error) => {
            undo(&done);
            Err(error)
        }
    }
}

fn carry_out(filed: &Filed, done: &mut Vec<Step>) -> Result<()> {
    let changed = || crate::error::anyhow!(t!("arknights.errors.changed"));
    let mut move_to = |from: PathBuf, to: PathBuf| -> Result<()> {
        match (from.exists(), to.exists()) {
            (false, true) => Ok(()),
            (true, false) => {
                files::assert_no_links(&from)?;
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?;
                }
                files::rename_directory(&from, &to)?;
                done.push(Step::Moved(from, to));
                Ok(())
            }
            _ => Err(changed()),
        }
    };
    let targets: Vec<_> = filed.versions.iter().map(|version| live(&version.target)).collect();
    let first = targets.first().ok_or_else(changed)?;
    if filed.whole {
        return move_to(filed.source.clone(), first.clone());
    }
    let mut copied = Vec::new();
    let result = (|| {
        for target in &targets[1..] {
            for relative in &filed.shared {
                let (from, to) = (below(&filed.source, relative)?, below(target, relative)?);
                if to.exists() || !from.exists() {
                    continue;
                }
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(&from, &to)?;
                copied.push(to);
            }
        }
        for (version, target) in filed.versions.iter().zip(&targets) {
            for relative in version.files() {
                move_to(below(&filed.source, relative)?, below(target, relative)?)?;
            }
        }
        for relative in &filed.attachments {
            move_to(below(&filed.source, relative)?, below(first, relative)?)?;
        }
        Ok(())
    })();
    done.splice(0..0, copied.into_iter().map(Step::Copied));
    result
}

pub fn undo(done: &[Step]) {
    for step in done.iter().rev() {
        let (undone, to) = match step {
            Step::Copied(to) => (fs::remove_file(to).map_err(Error::from), to),
            Step::Moved(from, to) => {
                let parent = from.parent().map_or(Ok(()), fs::create_dir_all).map_err(Error::from);
                (parent.and_then(|()| files::rename_directory(to, from)), to)
            }
        };
        if let Err(error) = undone {
            log::error!("Arknights library, taking back {}: {error:#}", to.display());
        }
        // The folders made on the way go too: an empty one would be listed as a version.
        for folder in to.ancestors().skip(1) {
            if fs::remove_dir(folder).is_err() {
                break;
            }
        }
    }
}

/// Removes the emptied package folder. Only folders and the binding documents, which are in the
/// database, are left in it. Something that was added meanwhile stays where it is.
pub fn discard(filed: &Filed) -> Result<()> {
    if filed.whole || !filed.source.exists() {
        return Ok(());
    }
    remove_files(&filed.source, &filed.manifests)?;
    remove_empty_folders(&filed.source)?;
    Ok(())
}

fn remove_files(root: &Path, relatives: &[String]) -> Result<()> {
    for relative in relatives {
        match fs::remove_file(below(root, relative)?) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn remove_empty_folders(folder: &Path) -> io::Result<()> {
    for child in files::read_folder(folder)? {
        if child.kind == Kind::Folder {
            remove_empty_folders(&folder.join(child.name))?;
        }
    }
    let _ = fs::remove_dir(folder);
    Ok(())
}

/// Hands every row of one owner to another, whose own rows are dropped.
pub fn move_rows(from: &str, to: &str) -> Result<()> {
    if from == to {
        return Ok(());
    }
    store::with(|database| {
        for table in ["preferences", "archive"] {
            database.execute(&format!("DELETE FROM {table} WHERE owner=?"), [to])?;
            database.execute(&format!("UPDATE {table} SET owner=? WHERE owner=?"), [to, from])?;
        }
        Ok(())
    })
}

pub fn remove_rows(owner: &str) -> Result<()> {
    store::with(|database| {
        for table in ["preferences", "archive"] {
            database.execute(&format!("DELETE FROM {table} WHERE owner=?"), [owner])?;
        }
        Ok(())
    })
}

/// Writes down what a version is and which folder it has.
pub fn settle(owner: &str, key: &str, item_id: &str, directory: &Path) -> Result<()> {
    store::set(owner, PART, key)?;
    store::set(owner, ITEM, item_id)?;
    store::set(owner, FOLDER, identity(directory)?)
}

/// Hands what the database knows about the package to its versions, inside the caller's
/// transaction. The rows of a package that was cut are kept under `saved`, which is returned.
pub fn record(filed: &Filed, saved: Option<String>) -> Result<Option<String>> {
    let Filed { owner, versions, origin, .. } = filed;
    if let (true, Some(version)) = (filed.whole, versions.first()) {
        let target = store::owner(&version.target);
        // Carried out before, by a run that stopped right after.
        if store::text(&target, PART)?.as_ref() == Some(&version.key) && !has_rows(owner)? {
            return Ok(None);
        }
        move_rows(owner, &target)?;
        let mut receipt = stored_fields(&target, ORIGIN);
        receipt.insert("source".into(), origin.as_str().into());
        receipt.insert("bundle".into(), version.bundle().into());
        store::set_json(&target, ORIGIN, &receipt)?;
        settle(&target, &version.key, &version.item_id, &live(&version.target))?;
        store::set(&target, SELECTION, store::StoreValue::Null)?;
        return Ok(None);
    }
    if !has_rows(owner)? {
        let filed = |version: &FiledVersion| store::text(&store::owner(&version.target), PART).ok().flatten();
        if versions.iter().all(|version| filed(version).as_ref() == Some(&version.key)) {
            return Ok(None);
        }
    }
    let saved = saved.unwrap_or_else(|| format!("arknights-split/{}", Uuid::new_v4()));
    let receipt = stored_fields(owner, ORIGIN);
    // A generated picture of the whole package is no picture of one part. It is drawn again.
    let has = |field: &str| store::get(owner, field);
    let picked = match has("previewPicked")? {
        None | Some(store::StoreValue::Null) => false,
        Some(store::StoreValue::Text(text)) => !text.is_empty(),
        Some(store::StoreValue::Number(number)) => number != 0.,
        Some(store::StoreValue::Bytes(_)) => true,
    };
    let generated = !picked
        && matches!(has("arknightsPreview")?, Some(store::StoreValue::Number(_)))
        && store::text(owner, "selection")?.as_deref() == Some(":custom");
    let conversion: Option<Map<String, Value>> = store::json(owner, "conversion");
    for version in versions {
        let target = store::owner(&version.target);
        store::with(|database| {
            let copy = "INSERT OR REPLACE INTO preferences SELECT ?1,field,value FROM preferences WHERE owner=?2 \
                AND field NOT IN (?3,?4,?5,?6,?7,?8,'arknightsPreview','conversion') \
                AND NOT (?9 AND field IN ('selection','mime','image'))";
            database.execute(copy, params![target, owner, BINDING_FIELD, SELECTION, ORIGIN, PART, ITEM, FOLDER, generated])?;
            let tags = "INSERT OR IGNORE INTO archive SELECT ?1,name,hash,created FROM archive WHERE owner=?2 AND name='tags.json'";
            database.execute(tags, params![target, owner])?;
            Ok(())
        })?;
        if let Some(conversion) = &conversion {
            store::set_json(&target, "conversion", &conversion_of(conversion, version))?;
        }
        store::set(&target, BINDING_FIELD, version.managed.clone())?;
        let mut receipt = receipt.clone();
        receipt.insert("source".into(), origin.as_str().into());
        receipt.insert("saved".into(), saved.as_str().into());
        receipt.insert("bundle".into(), version.bundle().into());
        store::set_json(&target, ORIGIN, &receipt)?;
        settle(&target, &version.key, &version.item_id, &live(&version.target))?;
        store::set(&target, SELECTION, store::StoreValue::Null)?;
    }
    store::with(|database| {
        for table in ["preferences", "archive"] {
            database.execute(&format!("UPDATE {table} SET owner=? WHERE owner=?"), [&saved, owner])?;
        }
        Ok(())
    })?;
    Ok(Some(saved))
}

/// The record of a conversion, cut down to one version's resources.
fn conversion_of(conversion: &Map<String, Value>, version: &FiledVersion) -> Map<String, Value> {
    let names: HashSet<_> = version.files().iter().map(|relative| relative.to_lowercase()).collect();
    let plans = conversion.get("plans").and_then(Value::as_array).into_iter().flatten();
    let own: Vec<_> = plans
        .filter(|plan| plan["target"].as_str().is_some_and(|target| names.contains(&target.replace('\\', "/").to_lowercase())))
        .cloned()
        .collect();
    let mut conversion = conversion.clone();
    if conversion.get("selectedIds").is_some_and(|ids| !ids.is_null()) {
        conversion.insert("selectedIds".into(), own.iter().map(|plan| plan["id"].clone()).collect());
    }
    conversion.insert("plans".into(), own.into());
    conversion
}

/// A version a package was filed as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewVersion {
    pub key: String,
    pub raw: bool,
    pub enabled: bool,
    pub path: PathBuf,
}

/// Files one package now, all or nothing. Returns its versions in the plan's order.
pub fn file(source: &Path, folders: &mut Folders, options: FileOptions<'_>) -> Result<Vec<NewVersion>> {
    let filed = plan(source, folders, options)?;
    // Bindings written on disk by a converter move into the database with the package.
    if filed.whole {
        files::store_bindings(source, source)?;
    }
    let done = perform(&filed)?;
    if let Err(error) = store::transaction(|| record(&filed, None)) {
        undo(&done);
        return Err(error);
    }
    if let (true, Some(version)) = (filed.whole, filed.versions.first()) {
        let manifests = files::read_bindings(&version.target, ReadOptions::default())?.manifests;
        let physical = manifests.iter().filter(|manifest| manifest.physical);
        let physical: Vec<_> = physical.map(|manifest| files::slashed(&manifest.relative)).collect();
        remove_files(&version.target, &physical)?;
    }
    discard(&filed)?;
    for version in &filed.versions {
        folders.learn(&version.target, &version.key, &version.item_id);
    }
    if let Some(parent) = source.parent() {
        layout::prune(folders.library(), parent);
    }
    let versions = filed.versions.into_iter();
    Ok(versions.map(|it| NewVersion { key: it.key, raw: it.raw, enabled: it.enabled, path: it.target }).collect())
}

/// Switches one folder and returns where it is now. The caller checks for overlapping targets.
pub fn rename(directory: &Path, enabled: bool) -> Result<PathBuf> {
    let name = file_name(directory);
    let prefix = if enabled { "" } else { layout::PREFIX };
    let target = directory.with_file_name(format!("{prefix}{}", strip_disabled(&name)));
    if target != directory {
        ensure!(!target.exists(), t!("arknights.errors.invalidPath"));
        files::rename_directory(directory, &target)?;
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journal_of_the_electron_manager_is_read_whole() {
        let version = json!({ "key": "a.ab", "itemId": "x", "raw": false, "enabled": "", "target": "C:\\a", "files": ["b.png"] });
        let mut plan = json!({ "source": "C:\\s", "owner": "o", "whole": false, "origin": "n", "versions": [version],
            "attachments": ["readme.txt"], "shared": [], "manifests": [], "before": {}, "former": "C:\\f" });
        let filed = Filed::deserialize(&plan).unwrap();
        assert!(!filed.versions[0].enabled && filed.before.as_ref().unwrap().selection.is_none());
        plan["versions"][0]["enabled"] = true.into();
        assert!(Filed::deserialize(&plan).unwrap().versions[0].enabled);
    }
}
