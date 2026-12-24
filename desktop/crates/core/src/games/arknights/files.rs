//! The files of an Arknights Mod: which count, what they are bound to, and what keeps them
//! out of the game's folder.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use super::stat::Kind;
use crate::prelude::*;

pub const RESOURCE_MANIFEST: &str = ".qaqr-resources.json";
/// The database field with the binding documents of a Mod.
pub const BINDING_FIELD: &str = "arknights-bindings";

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
pub fn is_ignored(_name: &str) -> bool {
    todo!()
}

/// True for the folder itself and for everything below it.
pub fn inside(file: &Path, root: &Path) -> bool {
    paths::is_inside(file, root)
}

/// Folders already checked for links, shared between the scans of one operation. Keep it no
/// longer than that: a rename or a new junction must be seen.
#[derive(Default)]
#[allow(dead_code)]
pub struct LinkChecks(Mutex<HashSet<PathBuf>>);

impl LinkChecks {
    /// Fails when the path or a folder above it is a link.
    pub fn check(&self, _path: &Path) -> Result<()> {
        todo!()
    }
}

/// Fails when the path or a folder above it is a link.
pub fn assert_no_links(path: &Path) -> Result<()> {
    LinkChecks::default().check(path)
}

/// Fails for a link and for anything inside the game's folder.
pub fn assert_outside_game(_path: &Path, _game: Option<&Path>) -> Result<()> {
    todo!()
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
pub fn walk(_root: &Path, _options: WalkOptions, _checks: Option<&LinkChecks>) -> Result<Walked> {
    todo!()
}

/// The name a resource is known by to the loader, whatever way its file spells it.
pub fn resource_key(_name: &str) -> String {
    todo!()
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
        self.index.get(&file.to_string_lossy().to_lowercase()).map(|at| &self.entries[*at].1)
    }

    /// False when the file has a binding already.
    pub fn insert(&mut self, file: &Path, binding: Binding) -> bool {
        let key = file.to_string_lossy().to_lowercase();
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
#[allow(dead_code)]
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
#[allow(dead_code)]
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

pub fn read_bindings(_root: &Path, _options: ReadOptions<'_>) -> Result<ReadBindings> {
    todo!()
}

/// Moves the binding documents of a package into the database, under `owner_root`. Returns
/// their relative paths; the caller removes the verified files.
pub fn store_bindings(_root: &Path, _owner_root: &Path) -> Result<Vec<String>> {
    todo!()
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

pub fn inspect(_root: &Path) -> Result<Inspection> {
    todo!()
}

/// What a build takes of a Mod. Fails when it holds nothing loadable, an unconverted bundle or
/// two files for one resource.
pub fn assert_loadable(_root: &Path, _checks: Option<&LinkChecks>) -> Result<Inspection> {
    todo!()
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

/// The content of a whole Mod, switched-off folders included.
pub fn source_snapshot(_root: &Path, _options: WalkOptions) -> Result<Snapshot> {
    todo!()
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
pub fn rename_directory(_from: &Path, _to: &Path) -> Result<()> {
    todo!()
}
