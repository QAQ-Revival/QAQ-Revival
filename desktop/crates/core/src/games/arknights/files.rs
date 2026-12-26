//! The files of an Arknights Mod: which count, what they are bound to, and what keeps them
//! out of the game's folder.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    thread,
    time::Duration,
};

use regex::Regex;
use sha2::{Digest, Sha256};

use super::{
    bundle_selection::is_loadable,
    resource_groups::logical_key,
    stat::{self, Kind},
};
use crate::{
    mods::store,
    prelude::*,
    support::{collate, js},
};

pub const RESOURCE_MANIFEST: &str = ".qaqr-resources.json";
/// The database field with the binding documents of a Mod.
pub const BINDING_FIELD: &str = "arknights-bindings";
const MAX_MANIFEST: u64 = 8 << 20;
const MAX_FILE: u64 = 512 << 20;
const MAX_DEPTH: usize = 24;

/// `.ab`, `.bundle`, `.unity3d`: a game bundle, which has to be converted. The extension is in
/// lower case with its dot.
pub fn is_bundle(extension: &str) -> bool {
    matches!(extension, ".ab" | ".bundle" | ".unity3d")
}

pub fn is_resource(extension: &str) -> bool {
    matches!(extension, ".png" | ".skel" | ".atlas" | ".wav" | ".txt" | ".json" | ".ini")
}

/// The extension in lower case with its dot, empty without one.
pub fn extension(name: &str) -> String {
    let hidden = name.len() - name.trim_start_matches('.').len();
    name[hidden..].rfind('.').map(|at| name[hidden + at..].to_lowercase()).unwrap_or_default()
}

fn prefix_length(name: &str) -> usize {
    let has = |prefix: &str| name.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix));
    ["DISABLED_", "DISABLE_"].into_iter().find(|prefix| has(prefix)).map_or(0, str::len)
}

/// Whether a folder's name says that it is switched off.
pub fn is_disabled(name: &str) -> bool {
    prefix_length(name) > 0
}

/// A folder's name without the mark that switches it off.
pub fn strip_disabled(name: &str) -> &str {
    &name[prefix_length(name)..]
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Names that are never a resource: hidden files, previews, notes and licences.
pub fn is_ignored(name: &str) -> bool {
    if name.starts_with('.') {
        return true;
    }
    let name = name.to_lowercase();
    let starts = |words: &[&str], next: &[char]| {
        words.iter().any(|word| name.strip_prefix(word).is_some_and(|rest| rest.is_empty() || rest.starts_with(next)))
    };
    matches!(name.as_str(), "logs" | "dump" | "tags.json" | "info.json" | "desktop.ini")
        || starts(&["preview", "_cover"], &['.', '_'])
        || starts(&["readme", "license", "licence", "copying"], &['.'])
}

/// True for the folder itself and for everything below it.
pub fn inside(file: &Path, root: &Path) -> bool {
    paths::is_inside(file, root)
}

/// Folders already checked for links, shared between the scans of one operation. Keep it no
/// longer than that: a rename or a new junction must be seen.
#[derive(Default)]
pub struct LinkChecks(Mutex<HashSet<PathBuf>>);

impl LinkChecks {
    /// Fails when the path or a folder above it is a link.
    pub fn check(&self, path: &Path) -> Result<()> {
        for folder in paths::resolve(path).ancestors() {
            if self.checked().contains(folder) {
                break;
            }
            if stat::read(folder)?.is_some_and(|stat| stat.kind == Kind::Link) {
                bail!(t!("arknights.errors.link"));
            }
            self.checked().insert(folder.to_path_buf());
        }
        Ok(())
    }

    fn checked(&self) -> std::sync::MutexGuard<'_, HashSet<PathBuf>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Fails when the path or a folder above it is a link.
pub fn assert_no_links(path: &Path) -> Result<()> {
    LinkChecks::default().check(path)
}

/// Fails for a link and for anything inside the game's folder.
pub fn assert_outside_game(path: &Path, game: Option<&Path>) -> Result<()> {
    assert_no_links(path)?;
    if game.and_then(Path::parent).is_some_and(|folder| inside(path, folder)) {
        bail!(t!("arknights.errors.gameWrite"));
    }
    Ok(())
}

/// Below `base`, with backslashes. The whole path when it is elsewhere.
pub fn relative(path: &Path, base: &Path) -> String {
    path.strip_prefix(base).unwrap_or(path).to_string_lossy().into_owned()
}

pub fn slashed(relative: &str) -> String {
    relative.replace('\\', "/")
}

/// A path written with slashes below a folder.
pub fn join(folder: &Path, relative: &str) -> PathBuf {
    let mut path = folder.to_path_buf();
    path.extend(relative.split('/'));
    path
}

fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// A modification time, or the digest that stands for one where a document has no file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Stamp {
    Time(f64),
    Digest(String),
}

/// One file of a Mod, with what deployments and caches know it by.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    pub path: PathBuf,
    /// Below the scanned folder, with backslashes.
    pub relative: String,
    pub name: String,
    /// In lower case, with its dot.
    pub extension: String,
    /// `mtimeMs` and `ctimeMs` with the size; zero in a scan without them.
    pub size: u64,
    pub modified: f64,
    pub changed: f64,
}

#[derive(Clone, Debug)]
pub struct Child {
    pub name: String,
    pub kind: Kind,
}

/// The entries of every folder one scan went through, in its order. Only for use by the
/// operation that made it.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub folders: Vec<(PathBuf, Vec<Child>)>,
    index: HashMap<PathBuf, usize>,
}

impl Listing {
    fn add(&mut self, folder: PathBuf, children: Vec<Child>) {
        self.index.insert(folder.clone(), self.folders.len());
        self.folders.push((folder, children));
    }

    pub fn get(&self, folder: &Path) -> Option<&[Child]> {
        self.index.get(folder).map(|at| self.folders[*at].1.as_slice())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WalkOptions {
    pub include_disabled: bool,
    pub max_bytes: u64,
    pub max_files: usize,
    /// Without sizes and times, for names and bindings alone.
    pub stats: bool,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self { include_disabled: false, max_bytes: 2 << 30, max_files: 20000, stats: true }
    }
}

impl WalkOptions {
    /// Names alone, without a question to Windows about each file.
    pub fn names() -> Self {
        Self { stats: false, ..Self::default() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Walked {
    pub files: Vec<FileEntry>,
    pub listing: Listing,
}

/// The files of a Mod, without ignored names and folders that are switched off.
pub fn walk(root: &Path, options: WalkOptions, checks: Option<&LinkChecks>) -> Result<Walked> {
    struct Walk<'a> {
        root: &'a Path,
        options: WalkOptions,
        bytes: u64,
        found: Walked,
    }
    fn too_large() -> Error {
        crate::error::anyhow!(t!("arknights.errors.tooLarge"))
    }
    fn visit(walk: &mut Walk<'_>, folder: &Path, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(too_large());
        }
        let children = read_folder(folder)?;
        walk.found.listing.add(folder.to_path_buf(), children.clone());
        for Child { name, kind } in children {
            if is_ignored(&name) || (!walk.options.include_disabled && is_disabled(&name)) {
                continue;
            }
            let path = folder.join(&name);
            match kind {
                Kind::Link => bail!(t!("arknights.errors.link")),
                Kind::Folder => visit(walk, &path, depth + 1)?,
                Kind::Other => {}
                Kind::File => {
                    let stat = if walk.options.stats { Some(stat::existing(&path)?) } else { None };
                    let size = stat.map_or(0, |stat| stat.size);
                    walk.bytes += size;
                    if size > MAX_FILE || walk.bytes > walk.options.max_bytes {
                        return Err(too_large());
                    }
                    walk.found.files.push(FileEntry {
                        relative: relative(&path, walk.root),
                        extension: extension(&name),
                        name,
                        path,
                        size,
                        modified: stat.map_or(0., |stat| stat.modified_ms()),
                        changed: stat.map_or(0., |stat| stat.changed_ms()),
                    });
                }
            }
            if walk.found.files.len() > walk.options.max_files {
                return Err(too_large());
            }
        }
        Ok(())
    }
    match checks {
        Some(checks) => checks.check(root)?,
        None => assert_no_links(root)?,
    }
    let root = paths::resolve(root);
    let mut walk = Walk { root: &root, options, bytes: 0, found: Walked::default() };
    visit(&mut walk, &root, 0)?;
    Ok(walk.found)
}

/// The entries of a folder in the order the disk returns them.
pub(super) fn read_folder(folder: &Path) -> io::Result<Vec<Child>> {
    fs::read_dir(folder)?
        .map(|entry| {
            let entry = entry?;
            let kind = entry.file_type()?;
            let kind = if kind.is_symlink() {
                Kind::Link
            } else if kind.is_dir() {
                Kind::Folder
            } else if kind.is_file() {
                Kind::File
            } else {
                Kind::Other
            };
            Ok(Child { name: entry.file_name().to_string_lossy().into_owned(), kind })
        })
        .collect()
}

/// The name a resource is known by to the loader, whatever way its file spells it.
pub fn resource_key(name: &str) -> String {
    let mut key = name.to_lowercase().replace(['#', '@'], "_");
    if let Some(stem) = key.strip_suffix(".png")
        && let Some(stem) = ["[alph]", "[alphe]", "_alpha"].iter().find_map(|mark| stem.strip_suffix(mark))
    {
        key = format!("{stem}[alpha].png");
    }
    match key.strip_prefix("illust_") {
        Some(rest) if rest.starts_with("char_") => rest.to_owned(),
        _ => key,
    }
}

fn invalid() -> Error {
    crate::error::anyhow!(t!("arknights.errors.invalidManifest"))
}

/// What a file replaces: a texture or model of one of the game's bundles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub bundle: String,
    pub target: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub appearance_aliases: Vec<String>,
}

/// Bindings by file, in the order of the documents they came from. Paths compare without case.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bindings {
    entries: Vec<(String, Binding)>,
    index: HashMap<String, usize>,
}

impl Bindings {
    pub fn get(&self, file: &Path) -> Option<&Binding> {
        self.index.get(&lower(file)).map(|at| &self.entries[*at].1)
    }

    /// False when the file has a binding already.
    pub fn insert(&mut self, file: &Path, binding: Binding) -> bool {
        let key = lower(file);
        if self.index.contains_key(&key) {
            return false;
        }
        self.index.insert(key.clone(), self.entries.len());
        self.entries.push((key, binding));
        true
    }

    /// The path of each file in lower case, and its binding.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Binding)> {
        self.entries.iter().map(|(file, binding)| (file.as_str(), binding))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// A binding document, from a file of the Mod or from the database.
#[derive(Clone, Debug)]
pub struct Manifest {
    pub path: PathBuf,
    pub relative: String,
    pub size: u64,
    pub modified: Stamp,
    pub changed: f64,
    pub content: Arc<str>,
    /// The Mod has this document as a file with the same content.
    pub physical: bool,
    document: Arc<Document>,
}

#[derive(Debug)]
struct Document {
    data: Value,
    /// The file each resource names, as [`Bindings`] knows it.
    files: Vec<String>,
}

/// Where the documents kept by the manager come from.
#[derive(Clone, Copy, Debug, Default)]
pub enum Managed<'a> {
    /// The database.
    #[default]
    Stored,
    /// This text, or none: independent of the database, for checks and staged imports.
    Given(Option<&'a str>),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReadOptions<'a> {
    /// The listing of a [`walk`] in the same operation, instead of listing the folders again.
    pub listing: Option<&'a Listing>,
    pub managed: Managed<'a>,
    /// Fails when a file differs from the document kept for it.
    pub strict: bool,
    /// Ignores the files, to check the kept documents alone.
    pub virtual_only: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ReadBindings {
    pub bindings: Bindings,
    pub manifests: Vec<Manifest>,
}

pub fn read_bindings(root: &Path, options: ReadOptions<'_>) -> Result<ReadBindings> {
    let root = paths::resolve(root);
    let stored = match options.managed {
        Managed::Stored => store::text(&store::owner(&root), BINDING_FIELD)?,
        Managed::Given(text) => text.map(str::to_owned),
    };
    let mut reader = Reader {
        saved: saved_documents(stored.as_deref())?,
        checked: options.listing.iter().flat_map(|all| &all.folders).map(|(folder, _)| folder.clone()).collect(),
        scanned: HashMap::new(),
        found: ReadBindings::default(),
        root: &root,
        options,
    };
    if !reader.checked.contains(&root) {
        assert_no_links(&root)?;
        reader.checked.insert(root.clone());
    }
    reader.visit(&root, 0)?;
    // A document of a folder that is not there belongs to nothing.
    if !reader.saved.is_empty() {
        return Err(invalid());
    }
    Ok(reader.found)
}

struct SavedDocument {
    content: String,
    modified: Option<Stamp>,
    changed: f64,
}

/// One entry of [`BINDING_FIELD`].
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct KeptDocument {
    pub relative: String,
    pub content: String,
    pub mtime_ms: Stamp,
    pub ctime_ms: f64,
}

/// The value of [`BINDING_FIELD`] for some documents.
pub(super) fn keep_documents(documents: Vec<KeptDocument>) -> String {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Kept {
        schema_version: u32,
        documents: Vec<KeptDocument>,
    }
    js::stringify(&Kept { schema_version: 2, documents })
}

/// Checks a path of a document: relative, with slashes, and nothing Windows would change.
fn relative_path(value: &Value) -> Result<&str> {
    let text = value.as_str().filter(|text| !text.is_empty()).ok_or_else(invalid)?;
    let forbidden = |character: char| matches!(character, '\\' | ':' | '\0'..='\x1f');
    if text.contains(forbidden) || text.split('/').any(|part| part.is_empty() || part.ends_with(['.', ' '])) {
        return Err(invalid());
    }
    Ok(text)
}

/// Version 1 is a single unmodified worker output. Version 2 keeps each document relative to
/// the package, so nested file names and bundle assets mean the same when deployed.
fn saved_documents(raw: Option<&str>) -> Result<HashMap<String, SavedDocument>> {
    let mut documents = HashMap::new();
    let Some(raw) = raw else { return Ok(documents) };
    let data: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
    if data["schemaVersion"] == 1 {
        let document = SavedDocument { content: raw.to_owned(), modified: None, changed: 0. };
        documents.insert(RESOURCE_MANIFEST.to_owned(), document);
        return Ok(documents);
    }
    let kept = data["documents"].as_array().filter(|all| data["schemaVersion"] == 2 && !all.is_empty());
    for document in kept.ok_or_else(invalid)? {
        let relative = relative_path(&document["relative"])?;
        let (folder, name) = relative.rsplit_once('/').unwrap_or(("", relative));
        let document = KeptDocument::deserialize(document).map_err(|_| invalid())?;
        // A digest in place of a time, which a document has that was cut out of another.
        let stamped = match &document.mtime_ms {
            Stamp::Time(_) => true,
            Stamp::Digest(text) => {
                document.ctime_ms == 0. && text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            }
        };
        let hidden = |part: &str| !part.is_empty() && (is_ignored(part) || is_disabled(part));
        if name != RESOURCE_MANIFEST || folder.split('/').any(hidden) || !stamped {
            return Err(invalid());
        }
        let saved = SavedDocument {
            content: document.content,
            modified: Some(document.mtime_ms),
            changed: document.ctime_ms,
        };
        if documents.insert(relative.to_lowercase(), saved).is_some() {
            return Err(invalid());
        }
    }
    Ok(documents)
}

struct Reader<'a> {
    root: &'a Path,
    options: ReadOptions<'a>,
    saved: HashMap<String, SavedDocument>,
    /// Folders known to be no links. A document can bind thousands of files in one folder.
    checked: HashSet<PathBuf>,
    /// The listing by path, made once a document asks for a file.
    scanned: HashMap<PathBuf, Kind>,
    found: ReadBindings,
}

impl Reader<'_> {
    /// Nothing for a file that does not exist.
    fn kind(&mut self, file: &Path) -> Result<Option<Kind>> {
        if let Some(parent) = file.parent()
            && !self.checked.contains(parent)
        {
            assert_no_links(parent)?;
            self.checked.insert(parent.to_path_buf());
        }
        if self.scanned.is_empty()
            && let Some(listing) = self.options.listing
        {
            let entries = listing.folders.iter().flat_map(|(folder, children)| {
                children.iter().map(move |child| (folder.join(&child.name), child.kind))
            });
            self.scanned = entries.collect();
        }
        let kind = match self.scanned.get(file) {
            Some(kind) => Some(*kind),
            None => stat::read(file)?.map(|stat| stat.kind),
        };
        if kind == Some(Kind::Link) {
            bail!(t!("arknights.errors.link"));
        }
        Ok(kind)
    }

    fn visit(&mut self, folder: &Path, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            bail!(t!("arknights.errors.tooLarge"));
        }
        let listed = self.options.listing.and_then(|listing| listing.get(folder));
        let children = match listed {
            Some(children) => children.to_vec(),
            None => read_folder(folder)?,
        };
        let file = folder.join(RESOURCE_MANIFEST);
        let saved = if self.saved.is_empty() {
            None
        } else {
            self.saved.remove(&slashed(&relative(&file, self.root)).to_lowercase())
        };
        // A file shadows only the document kept for its own folder.
        let physical = children.iter().find(|child| child.name == RESOURCE_MANIFEST && !self.options.virtual_only);
        match (physical, saved) {
            (Some(child), saved) => self.add_file(&file, child.kind, saved)?,
            (None, Some(saved)) => self.add_saved(&file, saved)?,
            (None, None) => {}
        }
        for child in children {
            if child.kind != Kind::Folder || is_ignored(&child.name) || is_disabled(&child.name) {
                continue;
            }
            let folder = folder.join(&child.name);
            self.checked.insert(folder.clone());
            self.visit(&folder, depth + 1)?;
        }
        Ok(())
    }

    fn add_file(&mut self, file: &Path, kind: Kind, saved: Option<SavedDocument>) -> Result<()> {
        let stat = stat::existing(file)?;
        if stat.kind == Kind::Link || kind == Kind::Link {
            bail!(t!("arknights.errors.link"));
        }
        if kind != Kind::File || stat.kind != Kind::File || stat.size > MAX_MANIFEST {
            return Err(invalid());
        }
        let content = String::from_utf8_lossy(&fs::read(file)?).into_owned();
        if self.options.strict && saved.is_some_and(|saved| saved.content != content) {
            bail!("Binding conflict: {}", relative(file, self.root));
        }
        self.add(file, content, true, (stat.size, Stamp::Time(stat.modified_ms()), stat.changed_ms()))
    }

    fn add_saved(&mut self, file: &Path, saved: SavedDocument) -> Result<()> {
        let size = saved.content.len() as u64;
        if size > MAX_MANIFEST {
            return Err(invalid());
        }
        let modified = saved.modified.unwrap_or_else(|| Stamp::Digest(store::digest(saved.content.as_bytes())));
        self.add(file, saved.content, false, (size, modified, saved.changed))
    }

    fn add(&mut self, path: &Path, content: String, physical: bool, stamp: (u64, Stamp, f64)) -> Result<()> {
        let data: Value = serde_json::from_str(&content).map_err(|_| invalid())?;
        let resources = data["resources"].as_array().filter(|all| data["schemaVersion"] == 1 && all.len() <= 20000);
        if !data.get("bundleAssets").is_none_or(Value::is_object) {
            return Err(invalid());
        }
        let folder = path.parent().unwrap_or(path);
        let mut files = Vec::new();
        for item in resources.ok_or_else(invalid)? {
            let file = join(folder, relative_path(&item["file"])?);
            let bundle = relative_path(&item["bundle"])?.to_lowercase();
            let target = relative_path(&item["target"])?;
            if !bundle.ends_with(".ab") || target.contains('/') || self.kind(&file)? != Some(Kind::File) {
                return Err(invalid());
            }
            let binding = Binding {
                bundle: logical_key(&bundle).unwrap_or_default(),
                target: target.to_owned(),
                appearance_aliases: aliases(&item["appearanceAliases"])?,
            };
            files.push(lower(&file));
            if !self.found.bindings.insert(&file, binding) {
                return Err(invalid());
            }
        }
        let (size, modified, changed) = stamp;
        self.found.manifests.push(Manifest {
            path: path.to_path_buf(),
            relative: relative(path, self.root),
            size,
            modified,
            changed,
            content: content.into(),
            physical,
            document: Arc::new(Document { data, files }),
        });
        Ok(())
    }
}

fn aliases(value: &Value) -> Result<Vec<String>> {
    if value.is_null() {
        return Ok(Vec::new());
    }
    let control = |character: char| character <= '\x1f';
    let valid = |alias: &&str| !alias.is_empty() && alias.encode_utf16().count() <= 512 && !alias.contains(control);
    let aliases = value.as_array().filter(|all| all.len() <= 32).ok_or_else(invalid)?;
    aliases.iter().map(|alias| alias.as_str().filter(valid).map(str::to_owned).ok_or_else(invalid)).collect()
}

struct BindingPlan {
    /// The new value of [`BINDING_FIELD`], nothing when there is no file to take over.
    value: Option<String>,
    physical: Vec<Manifest>,
}

fn plan_bindings(root: &Path, managed: Option<&str>) -> Result<BindingPlan> {
    let listing = walk(root, WalkOptions::names(), None)?.listing;
    let read = |managed, virtual_only| {
        let managed = Managed::Given(managed);
        read_bindings(root, ReadOptions { listing: Some(&listing), managed, strict: true, virtual_only })
    };
    let before = read(managed, false)?;
    let physical: Vec<_> = before.manifests.iter().filter(|manifest| manifest.physical).cloned().collect();
    if physical.is_empty() {
        return Ok(BindingPlan { value: None, physical });
    }
    let documents = before.manifests.iter().map(|manifest| KeptDocument {
        relative: slashed(&manifest.relative),
        content: manifest.content.to_string(),
        mtime_ms: manifest.modified.clone(),
        ctime_ms: manifest.changed,
    });
    let value = keep_documents(documents.collect());
    if read(Some(&value), true)?.bindings != before.bindings {
        return Err(invalid());
    }
    Ok(BindingPlan { value: Some(value), physical })
}

/// Moves the binding documents of a package into the database, under `owner_root`. Only for a
/// package that was selected or a private import stage. Returns their relative paths; the
/// caller removes the verified files.
pub fn store_bindings(root: &Path, owner_root: &Path) -> Result<Vec<String>> {
    let owner = store::owner(owner_root);
    store::transaction(|| {
        let plan = plan_bindings(root, store::text(&owner, BINDING_FIELD)?.as_deref())?;
        for manifest in &plan.physical {
            let bytes = fs::read(&manifest.path)?;
            if bytes != manifest.content.as_bytes() {
                return Err(invalid());
            }
            let hash = store::archive(&owner, &slashed(&manifest.relative), &bytes)?;
            if store::load_bytes(&hash)? != bytes {
                return Err(invalid());
            }
        }
        if let Some(value) = plan.value {
            store::set(&owner, BINDING_FIELD, value)?;
        }
        Ok(plan.physical.iter().map(|manifest| slashed(&manifest.relative)).collect())
    })
}

/// A document cut down to the files that are taken, given by their path in lower case. One that
/// stays whole keeps its bytes and its times, so that it is not deployed again. Nothing when no
/// file is left.
pub(super) fn project_manifest(
    manifest: &Manifest,
    selected: &HashSet<String>,
    bindings: &Bindings,
) -> Option<Manifest> {
    let Document { data, files } = &*manifest.document;
    let all = data["resources"].as_array()?;
    let (mut resources, mut bundles, mut changed) = (Vec::new(), HashSet::new(), false);
    for (item, file) in all.iter().zip(files) {
        let Some(binding) = bindings.index.get(file).filter(|_| selected.contains(file)) else { continue };
        let bundle = bindings.entries[*binding].1.bundle.as_str();
        let mut item = item.clone();
        if item["bundle"] != bundle {
            item["bundle"] = bundle.into();
            changed = true;
        }
        resources.push(item);
        bundles.insert(bundle);
    }
    if resources.is_empty() {
        return None;
    }
    let mut assets = Map::new();
    for (name, hints) in data["bundleAssets"].as_object().into_iter().flatten() {
        let bundle = logical_key(name).unwrap_or_default();
        let Some(hints) = hints.as_array().filter(|_| bundles.contains(bundle.as_str())) else {
            changed = true;
            continue;
        };
        changed |= bundle != *name;
        merge_hints(&mut assets, bundle, hints);
    }
    if !changed && resources.len() == all.len() {
        return Some(manifest.clone());
    }
    let mut data = data.clone();
    data["resources"] = resources.into();
    if data.get("bundleAssets").is_some() {
        data["bundleAssets"] = assets.into();
    }
    let content = js::stringify(&data);
    Some(Manifest {
        size: content.len() as u64,
        modified: Stamp::Digest(store::digest(content.as_bytes())),
        changed: 0.,
        content: content.into(),
        physical: false,
        ..manifest.clone()
    })
}

/// Adds asset paths to those of a bundle, each once.
fn merge_hints(assets: &mut Map<String, Value>, bundle: String, hints: &[Value]) {
    if let Value::Array(known) = assets.entry(bundle).or_insert_with(|| Value::Array(Vec::new())) {
        for hint in hints {
            if !known.contains(hint) {
                known.push(hint.clone());
            }
        }
    }
}

/// What a file is to the loader.
#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    pub key: String,
    /// Empty when nothing says which bundle the file is for.
    pub bundle: String,
    pub path: PathBuf,
    pub target: String,
    pub appearance_aliases: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModKind {
    /// It holds an unconverted game bundle.
    Bundle,
    Loose,
    Unknown,
}

/// Two files for one resource.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collision {
    pub key: String,
    pub files: [String; 2],
}

#[derive(Clone, Debug)]
pub struct Inspection {
    pub kind: ModKind,
    pub resources: Vec<FileEntry>,
    pub bundles: Vec<FileEntry>,
    pub manifests: Vec<Manifest>,
    pub identities: Vec<Identity>,
    pub collisions: Vec<Collision>,
}

pub fn inspect(root: &Path) -> Result<Inspection> {
    inspect_with(root, None, false)
}

/// With `loadable` only what a build takes: resources the PC client loads, and their bindings.
fn inspect_with(root: &Path, checks: Option<&LinkChecks>, loadable: bool) -> Result<Inspection> {
    let Walked { files, listing } = walk(root, WalkOptions::default(), checks)?;
    let read = read_bindings(root, ReadOptions { listing: Some(&listing), ..ReadOptions::default() })?;
    let taken = if loadable { is_loadable } else { is_resource };
    let bundles: Vec<_> = files.iter().filter(|file| is_bundle(&file.extension)).cloned().collect();
    let resources: Vec<_> = files.into_iter().filter(|file| taken(&file.extension)).collect();
    let manifests = if loadable {
        let selected = resources.iter().map(|file| lower(&file.path)).collect();
        read.manifests.iter().filter_map(|manifest| project_manifest(manifest, &selected, &read.bindings)).collect()
    } else {
        read.manifests
    };
    let voices = voice_folders(&resources);
    let (mut collisions, mut identities) = (Vec::new(), Vec::new());
    let mut seen: HashMap<String, &str> = HashMap::new();
    for file in &resources {
        if !loadable && matches!(file.extension.as_str(), ".ini" | ".txt" | ".json") && !is_model(&file.name) {
            continue;
        }
        let Binding { bundle, target, appearance_aliases } = match read.bindings.get(&file.path) {
            Some(binding) => binding.clone(),
            None => Binding { target: file.name.clone(), ..Binding::default() },
        };
        let mut key = resource_key(&target);
        if file.extension == ".wav"
            && let Some((_, voice)) = voices.iter().find(|(folder, _)| inside(&file.path, folder))
        {
            key = format!("audio:{voice}/{key}");
        }
        let identity = format!("{bundle}::{key}");
        match seen.get(&identity) {
            Some(first) => {
                let files = [(*first).to_owned(), file.relative.clone()];
                collisions.push(Collision { key: identity, files });
            }
            None => {
                seen.insert(identity, &file.relative);
            }
        }
        identities.push(Identity { key, bundle, path: file.path.clone(), target, appearance_aliases });
    }
    let kind = if !bundles.is_empty() {
        ModKind::Bundle
    } else if !resources.is_empty() {
        ModKind::Loose
    } else {
        ModKind::Unknown
    };
    Ok(Inspection { kind, bundles, manifests, identities, collisions, resources })
}

/// Text files that belong to a model rather than describe the Mod.
fn is_model(name: &str) -> bool {
    let name = name.to_lowercase();
    ["sp_dyn_", "dyn_", "entry_", "front_", "back_", "build_"].iter().any(|prefix| name.starts_with(prefix))
}

/// Folders of recordings with the group and operator their `mod.ini` names, the deepest first.
fn voice_folders(resources: &[FileEntry]) -> Vec<(PathBuf, String)> {
    static CHARACTER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?im)^[\s\u{feff}]*character\s*=\s*(char_[0-9]+_[0-9a-z_]+)").expect("a valid pattern")
    });
    static GROUP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?im)^[\s\u{feff}]*voice_group\s*=\s*([0-9a-z_]+)").expect("a valid pattern")
    });
    let mut folders = Vec::new();
    for file in resources.iter().filter(|file| file.name.eq_ignore_ascii_case("mod.ini")) {
        let Ok(bytes) = fs::read(&file.path) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        if let (Some(character), Some(group), Some(folder)) =
            (CHARACTER.captures(&text), GROUP.captures(&text), file.path.parent())
        {
            folders.push((folder.to_path_buf(), format!("{}/{}", &group[1], &character[1]).to_lowercase()));
        }
    }
    folders.sort_by_key(|(folder, _)| std::cmp::Reverse(folder.as_os_str().len()));
    folders
}

/// What a build takes of a Mod. Fails when it holds nothing loadable, an unconverted bundle or
/// two files for one resource.
pub fn assert_loadable(root: &Path, checks: Option<&LinkChecks>) -> Result<Inspection> {
    let found = inspect_with(root, checks, true)?;
    ensure!(found.bundles.is_empty(), t!("arknights.errors.convertFirst"));
    ensure!(!found.resources.is_empty(), t!("arknights.errors.noResources"));
    if let Some(collision) = found.collisions.first() {
        bail!(t!("arknights.errors.collision", name = collision.key));
    }
    Ok(found)
}

/// The documents of the database as the worker takes them, with paths below the Mod.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerBindings {
    pub bindings: Vec<Value>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub binding_assets: Map<String, Value>,
}

pub struct Snapshot {
    pub fingerprint: String,
    pub managed: Option<WorkerBindings>,
}

/// The worker reads the files of a package itself. It is only told what the database adds.
pub(super) fn worker_bindings(manifests: &[Manifest]) -> Option<WorkerBindings> {
    let mut found = WorkerBindings { bindings: Vec::new(), binding_assets: Map::new() };
    for manifest in manifests.iter().filter(|manifest| !manifest.physical) {
        let data = &manifest.document.data;
        let below = slashed(&manifest.relative);
        let folder = below.rsplit_once('/').map(|(folder, _)| folder);
        for item in data["resources"].as_array().into_iter().flatten() {
            let file = item["file"].as_str().unwrap_or_default();
            let mut binding = json!({
                "file": folder.map_or_else(|| file.to_owned(), |folder| format!("{folder}/{file}")),
                "target": item["target"], "bundle": item["bundle"],
            });
            if !item["appearanceAliases"].is_null() {
                binding["appearanceAliases"] = item["appearanceAliases"].clone();
            }
            found.bindings.push(binding);
        }
        for (bundle, hints) in data["bundleAssets"].as_object().into_iter().flatten() {
            if let Some(hints) = hints.as_array() {
                merge_hints(&mut found.binding_assets, bundle.to_lowercase(), hints);
            }
        }
    }
    (!found.bindings.is_empty()).then_some(found)
}

/// The content of a whole Mod, switched-off folders included.
pub fn source_snapshot(root: &Path, options: WalkOptions) -> Result<Snapshot> {
    let walked = walk(root, WalkOptions { include_disabled: true, ..options }, None)?;
    let options = ReadOptions { listing: Some(&walked.listing), ..ReadOptions::default() };
    let manifests = read_bindings(root, options)?.manifests;
    let files = walked.files.iter().map(|file| (file.relative.as_str(), file.path.as_path(), None));
    let kept = manifests.iter().map(|manifest| {
        let content = (!manifest.physical).then_some(&*manifest.content);
        (manifest.relative.as_str(), manifest.path.as_path(), content)
    });
    let mut records: Vec<_> = files.chain(kept).collect();
    records.sort_by(|left, right| collate::compare(left.0, right.0));
    let mut digest = Sha256::new();
    for (relative, path, content) in records {
        digest.update(relative);
        match content {
            Some(content) => digest.update(content),
            None => read_into(path, &mut digest)?,
        }
    }
    Ok(Snapshot { fingerprint: hexadecimal(&digest.finalize()), managed: worker_bindings(&manifests) })
}

fn read_into(path: &Path, digest: &mut Sha256) -> io::Result<()> {
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0; 1 << 20];
    loop {
        match io::Read::read(&mut file, &mut buffer)? {
            0 => return Ok(()),
            length => digest.update(&buffer[..length]),
        }
    }
}

pub(crate) fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The SHA-256 of a file in lower-case hexadecimal.
pub(super) fn file_digest(path: &Path) -> io::Result<String> {
    let mut digest = Sha256::new();
    read_into(path, &mut digest)?;
    Ok(hexadecimal(&digest.finalize()))
}

pub fn fingerprint(root: &Path) -> Result<String> {
    Ok(source_snapshot(root, WalkOptions::default())?.fingerprint)
}

/// Fails when a worker that was given bindings did not use them.
pub fn check_worker_bindings(managed: bool, answer: &Value) -> Result<()> {
    if managed && answer["managedBindingsVersion"] != 1 {
        bail!(t!("arknights.errors.componentInvalid"));
    }
    Ok(())
}

/// Renames a folder or a file, and tries again while Windows has it locked for a moment.
pub fn rename_directory(from: &Path, to: &Path) -> Result<()> {
    #[cfg(test)]
    if stops_here() {
        bail!("stopped");
    }
    retry_locked(|| fs::rename(from, to)).with_context(|| format!("{} → {}", from.display(), to.display()))
}

#[cfg(test)]
thread_local! {
    /// How many renames are left before the one that fails, and whether it was reached.
    static STOP: std::cell::Cell<(Option<usize>, bool)> = const { std::cell::Cell::new((None, false)) };
}

/// Lets the given rename of this thread fail, to see what an interruption leaves.
#[cfg(test)]
pub(super) fn stop_at_rename(count: Option<usize>) {
    STOP.set((count, false));
}

#[cfg(test)]
pub(super) fn has_stopped() -> bool {
    STOP.get().1
}

#[cfg(test)]
fn stops_here() -> bool {
    let (left, reached) = STOP.get();
    let now = left == Some(1);
    STOP.set((left.and_then(|left| left.checked_sub(1)), reached || now));
    now
}

/// Runs a file operation, and again up to five times while something has the file open.
pub(super) fn retry_locked<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    // Access denied, sharing violation, lock violation, invalid access to memory.
    const LOCKED: [i32; 4] = [5, 32, 33, 998];
    let mut attempt = 0;
    loop {
        match action() {
            Err(error) if attempt < 5 && error.raw_os_error().is_some_and(|code| LOCKED.contains(&code)) => {
                attempt += 1;
                thread::sleep(Duration::from_millis(25 * attempt));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        folder: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Self { folder: tempfile::tempdir().unwrap() }
        }

        fn root(&self) -> PathBuf {
            paths::resolve(self.folder.path())
        }

        fn write(&self, relative: &str, content: &str) -> PathBuf {
            let file = join(&self.root(), relative);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, content).unwrap();
            file
        }

        fn bind(&self, folder: &str, file: &str, bundle: &str) -> PathBuf {
            let target = file.rsplit('/').next().unwrap();
            let resource = json!({ "file": file, "target": target, "bundle": bundle, "appearanceAliases": ["A"] });
            let assets = json!({ bundle: ["char/test"], "other.ab": ["x"] });
            let manifest = json!({ "schemaVersion": 1, "bundleAssets": assets, "resources": [resource] });
            self.write(&format!("{folder}{RESOURCE_MANIFEST}"), &manifest.to_string())
        }

        fn bundles(&self) -> Vec<String> {
            let read = read_bindings(&self.root(), ReadOptions::default()).unwrap();
            read.bindings.iter().map(|(_, binding)| binding.bundle.clone()).collect()
        }
    }

    #[test]
    fn documents_move_to_the_database_and_mean_the_same_there() {
        let mod_folder = Fixture::new();
        mod_folder.write("images/a.png", "pixels");
        mod_folder.write("sub/images/b.png", "second");
        let manifests =
            [mod_folder.bind("", "images/a.png", "skinpack/a.0a1b2c.ab"), mod_folder.bind("sub/", "images/b.png", "nested.ab")];
        let root = mod_folder.root();
        let before = source_snapshot(&root, WalkOptions::default()).unwrap();
        let records = |found: &Inspection| {
            let rows = found.manifests.iter().map(|it| (it.relative.clone(), it.size, it.modified.clone(), it.changed));
            rows.collect::<Vec<_>>()
        };
        let deployed = records(&assert_loadable(&root, None).unwrap());
        assert!(before.managed.is_none(), "the worker reads files by itself");
        assert_eq!(store_bindings(&root, &root).unwrap(), [RESOURCE_MANIFEST, "sub/.qaqr-resources.json"]);
        for manifest in &manifests {
            fs::remove_file(manifest).unwrap();
        }
        let after = source_snapshot(&root, WalkOptions::default()).unwrap();
        assert_eq!(after.fingerprint, before.fingerprint);
        let managed = after.managed.unwrap();
        assert_eq!(managed.bindings[1]["file"], "sub/images/b.png");
        assert_eq!(managed.bindings[1]["appearanceAliases"], json!(["A"]));
        assert_eq!(managed.binding_assets["nested.ab"], json!(["char/test"]));
        // The times of the files are kept, so that an unchanged Mod is not deployed again.
        assert_eq!(records(&assert_loadable(&root, None).unwrap()), deployed);
        assert_eq!(mod_folder.bundles(), ["skinpack/a.ab", "nested.ab"]);
        // The Mod keeps its documents when it is switched off.
        let disabled = root.with_file_name(format!("DISABLED_{}", file_name(&root)));
        fs::rename(&root, &disabled).unwrap();
        assert_eq!(read_bindings(&disabled, ReadOptions::default()).unwrap().bindings.len(), 2);
        fs::rename(&disabled, &root).unwrap();
    }

    #[test]
    fn a_file_shadows_the_kept_document_of_its_own_folder_only() {
        let mod_folder = Fixture::new();
        mod_folder.write("images/a.png", "pixels");
        mod_folder.write("sub/b.png", "second");
        mod_folder.bind("", "images/a.png", "a.ab");
        let nested = mod_folder.bind("sub/", "b.png", "nested.ab");
        let root = mod_folder.root();
        store_bindings(&root, &root).unwrap();
        fs::remove_file(nested).unwrap();
        mod_folder.bind("", "images/a.png", "override.ab");
        assert_eq!(mod_folder.bundles(), ["override.ab", "nested.ab"]);
        assert!(store_bindings(&root, &root).is_err(), "a conflicting document is not replaced");
        mod_folder.bind("", "../outside.png", "a.ab");
        assert!(inspect(&root).is_err());
    }

    #[test]
    fn names_say_what_a_file_is() {
        assert_ne!(resource_key("front_char_4215_buddy.png"), resource_key("back_char_4215_buddy.png"));
        assert_eq!(resource_key("illust_char_4215_buddy[alphe].png"), resource_key("char_4215_buddy_alpha.png"));
        assert_eq!((extension("A.PNG"), extension(".png"), extension("a")), (".png".into(), String::new(), String::new()));
        assert_eq!((strip_disabled("disable_x"), strip_disabled("DISABLED_x"), is_disabled("DISABLEDx")), ("x", "x", false));
        for name in [".hidden", "Preview.png", "_cover", "README", "licence.txt", "Tags.json", "LOGS"] {
            assert!(is_ignored(name), "{name}");
        }
        for name in ["previews.png", "license_a.png", "a.png", "tags.png"] {
            assert!(!is_ignored(name), "{name}");
        }
    }

    #[test]
    fn a_junction_is_never_followed() {
        let mod_folder = Fixture::new();
        mod_folder.write("real/a.png", "pixels");
        let (link, real) = (mod_folder.root().join("mod").join("linked"), mod_folder.root().join("real"));
        fs::create_dir(link.parent().unwrap()).unwrap();
        let command = ["/d", "/c", "mklink", "/J"].map(std::ffi::OsString::from);
        let made = std::process::Command::new("cmd").args(command).args([&link, &real]).output().unwrap();
        assert!(made.status.success());
        assert!(walk(&link, WalkOptions::default(), None).is_err());
        assert!(walk(link.parent().unwrap(), WalkOptions::default(), None).is_err());
        assert!(assert_no_links(&link.join("a.png")).is_err());
        fs::remove_dir(link).unwrap();
    }
}
