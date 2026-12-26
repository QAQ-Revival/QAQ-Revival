//! Opening and unpacking sources, and the folders the results are kept in.

use std::{
    collections::BTreeMap,
    fs,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use indexmap::IndexMap;

use super::{
    flights::Flights,
    items::{self, art_of},
    source::{Resolved, digest, mod_source, text},
    *,
};
use crate::{
    characters::skins::AppearanceSection,
    games::arknights::{
        art::{self, CardPart},
        effective_preview::{self, Merge},
        files, game_bundles,
        names::Names,
        quality::{self, Quality},
        resource_groups::logical_key,
        stat,
    },
};

/// Results kept. A page of parts has a source in every row and in every version of the open one.
const KEEP: usize = 64;
/// Sources the user opened last, which stay whatever else is read: all versions of a part are on
/// screen together.
const SHOWN: usize = 16;
/// Memory for lists that were read, in bytes of their text.
const LISTS: usize = 12 << 20;

/// What previews ask of the rest of the manager.
pub(super) trait Host: Send + Sync {
    /// The folder of the results, the library and the game.
    fn paths(&self) -> Folders;
    fn is_supported(&self) -> bool;
    fn mod_folder(&self, character_name: &str, mod_name: &str) -> Result<PathBuf>;
    fn character_ids(&self, character_name: &str) -> Vec<String>;
    fn outfits(&self, character_name: &str) -> Vec<AppearanceSection>;
    fn game_version(&self, game: &Path) -> String;
    fn ask(&self, request: Value, priority: Priority) -> Result<Value>;
    fn enabled_mods(&self, bundles: &HashSet<String>) -> Result<Vec<EnabledMod>>;
    fn merge(&self, merge: Merge<'_>) -> Result<PathBuf>;
    fn quality(&self) -> Quality;
    /// The enhanced pictures of the game itself are on.
    fn original_hd(&self) -> bool;
    fn names(&self) -> Arc<Names>;
}

#[derive(Clone, Debug)]
pub(super) struct Folders {
    pub root: PathBuf,
    pub library: PathBuf,
    pub game: Option<PathBuf>,
}

/// A list as it is kept in `index.json`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Stored {
    items: Vec<PreviewItem>,
    bundles: Vec<String>,
    atlas_files: Vec<String>,
    warnings: Vec<Warning>,
    card_items: Option<Vec<String>>,
    /// Cropped copies of pictures, for comparisons only.
    companions: Vec<PreviewItem>,
}

struct Held {
    list: Arc<Stored>,
    bytes: usize,
    stamp: String,
}

/// Which views hold on to a source. Each shows one.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Reader {
    Mod,
    Game,
    Bundle,
    File,
    Card,
}

#[derive(Default)]
struct Kept {
    folder: PathBuf,
    /// When each result was last used. The age of those found on disk is read once.
    recent: HashMap<String, SystemTime>,
    listed: bool,
    readers: HashMap<Reader, String>,
    shown: Vec<String>,
    lists: IndexMap<String, Held>,
    bytes: usize,
    /// Removed results another program still had open.
    leftovers: Vec<PathBuf>,
}

/// What a page saw of the game with its Mods.
#[derive(Clone)]
struct Merged {
    key: String,
    items: Arc<Vec<PreviewItem>>,
    mods: Arc<Vec<EnabledMod>>,
    quality: Quality,
    original_hd: bool,
}

pub(super) struct Previews<H> {
    pub host: H,
    kept: Mutex<Kept>,
    merged: Mutex<IndexMap<String, Merged>>,
    scans: Flights<Resolved>,
    lists: Flights<Arc<Stored>>,
    unpacking: Flights<Arc<Value>>,
    merges: Flights<PathBuf>,
}

/// How a source is opened.
#[derive(Clone, Copy, Default)]
pub(super) struct Opening {
    pub priority: Priority,
    /// Lists the cropped copies of pictures as well.
    pub comparison: bool,
}

/// Which items to unpack, of a source that was found.
struct Group<'a> {
    source: &'a PreviewSource,
    resolved: &'a Resolved,
    ids: &'a [String],
    priority: Priority,
    repair: bool,
    enhance: bool,
}

fn error(name: &str) -> Error {
    crate::error::anyhow!(t!(format!("arknights.preview.errors.{name}")))
}

fn is_key(name: &str) -> bool {
    name.len() == 24 && name.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What identifies the contents of a list that is kept in memory.
fn stamp(file: &Path) -> Option<String> {
    let stat = stat::read(file).ok()??;
    Some(format!("{}:{}:{}:{}", stat.file, stat.size, stat.modified_ns, stat.changed_ns))
}

/// Marks a file or folder as used now.
pub(super) fn touch(path: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES};
    let options = fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path);
    // Only the order of removal depends on it.
    let _ = options.and_then(|file| file.set_modified(SystemTime::now()));
}

impl<H: Host> Previews<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            kept: Mutex::default(),
            merged: Mutex::default(),
            scans: Flights::default(),
            lists: Flights::default(),
            unpacking: Flights::default(),
            merges: Flights::default(),
        }
    }

    pub fn root(&self) -> PathBuf {
        self.host.paths().root.join("Preview")
    }

    fn scan(&self, folder: &Path, folders: &Folders, version: &str) -> Result<Resolved> {
        let name = format!("{}|{}|{}|{version}", folder.display(), folders.library.display(), text(folders.game.as_deref()));
        self.scans.once(&name, || mod_source(folder, &folders.library, folders.game.as_deref(), version))
    }

    /// Finds a source and names its results.
    pub fn resolve(&self, source: &PreviewSource) -> Result<Resolved> {
        let mut folders = self.host.paths();
        folders.game = folders.game.filter(|game| game.is_file());
        let game = folders.game.as_deref();
        let version = game.map(|game| self.host.game_version(game)).unwrap_or_default();
        let path = json!(text(game));
        let lower = json!(text(game).to_lowercase());
        let resolved = |key: &[Value], request: Value| {
            let request = if let Value::Object(request) = request { request } else { Map::new() };
            Resolved { key: digest(key), request, character_name: String::new(), bundle: None }
        };
        let mut found = match source {
            PreviewSource::Mod { character_name, mod_name } => {
                let folder = self.host.mod_folder(character_name, mod_name)?;
                let found = self.follow_rename(source, &folder, |folder| self.scan(folder, &folders, &version))?;
                Resolved { character_name: character_name.clone(), ..found }
            }
            PreviewSource::Game { character_name, .. } => {
                let ids = self.host.character_ids(character_name);
                if ids.is_empty() || game.is_none() {
                    return Err(error("noGame"));
                }
                let key = [json!("game"), json!(ids), lower, json!(version)];
                let found = resolved(&key, json!({ "gameCharacters": ids, "gamePath": path }));
                Resolved { character_name: character_name.clone(), ..found }
            }
            PreviewSource::Bundle { bundle, .. } => {
                let game = game.ok_or_else(|| error("noGame"))?;
                let bundle = logical_key(bundle).ok_or_else(|| error("noBundle"))?;
                let file = game_bundles::bundle_file(game, &bundle).ok_or_else(|| error("noBundle"))?;
                let theme = art::home_theme_id(&bundle);
                let effects = is_summon(&bundle);
                let kind = match &theme {
                    _ if effects => "token-effects-v1",
                    Some(_) => "theme-gallery",
                    None => "bundle",
                };
                let key = [json!(kind), json!(bundle), json!(file.size), json!(file.modified), lower, json!(version)];
                let mut found = resolved(&key, json!({ "source": file.path, "gamePath": path }));
                found.request.extend(bundle_hints(&bundle));
                Resolved { bundle: Some(bundle), ..found }
            }
            PreviewSource::File { path: file } => {
                let stat = stat::read(file)?.ok_or_else(|| error("invalid"))?;
                let name = file.to_string_lossy().to_lowercase();
                let key = [json!("file"), json!(name), json!(stat.size), json!(stat.modified_ms()), lower, json!(version)];
                resolved(&key, json!({ "source": file, "gamePath": path }))
            }
        };
        // The worker can outlive a game update. Use the same revision as the cache key.
        found.request.insert("gameVersion".into(), version.into());
        Ok(found)
    }

    /// A folder can be renamed while its reading waits. It is tried once more when the same Mod
    /// is somewhere else now.
    fn follow_rename<T>(&self, source: &PreviewSource, folder: &Path, read: impl Fn(&Path) -> Result<T>) -> Result<T> {
        let error = match read(folder) {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        let PreviewSource::Mod { character_name, mod_name } = source else { return Err(error) };
        if folder.exists() {
            return Err(error);
        }
        let current = self.host.mod_folder(character_name, mod_name)?;
        if current == folder { Err(error) } else { read(&current) }
    }

    fn ask(&self, source: &PreviewSource, resolved: &Resolved, operation: Value, priority: Priority) -> Result<Value> {
        let raw = operation["enhance"] == false;
        let send = |resolved: &Resolved| {
            let mut request = resolved.request.clone();
            if let Value::Object(operation) = operation.clone() {
                request.extend(operation);
            }
            let key = if raw { format!("{}-raw", resolved.key) } else { resolved.key.clone() };
            request.insert("cacheKey".into(), key.into());
            self.host.ask(Value::Object(request), priority)
        };
        let Some(folder) = resolved.source().map(PathBuf::from) else { return send(resolved) };
        self.follow_rename(source, &folder, |now| {
            if now == folder {
                return send(resolved);
            }
            let current = self.resolve(source)?;
            if current.key == resolved.key { send(&current) } else { Err(error("changed")) }
        })
    }

    fn kept(&self, folder: &Path) -> MutexGuard<'_, Kept> {
        let mut kept = lock(&self.kept);
        if kept.folder != folder {
            // The data folder is another one now.
            *kept = Kept { folder: folder.to_owned(), readers: kept.readers.clone(), shown: kept.shown.clone(), ..Kept::default() };
        }
        kept
    }

    /// Removes the oldest results beyond what is kept, except those something shows or writes.
    fn prune(&self, folder: &Path) {
        let mut kept = self.kept(folder);
        if !kept.listed {
            kept.listed = true;
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with(".removing-") {
                    let _ = fs::remove_dir_all(entry.path());
                }
                if is_key(&name) {
                    let used = fs::metadata(entry.path().join("index.json")).and_then(|stat| stat.modified());
                    kept.recent.entry(name).or_insert(used.unwrap_or(UNIX_EPOCH));
                }
            }
        }
        let excess = kept.recent.len().saturating_sub(KEEP);
        if excess == 0 {
            return;
        }
        let busy = [self.lists.keys(), self.unpacking.keys(), self.merges.keys()].concat();
        let busy = busy.iter().filter_map(|name| name.split(':').next()).map(str::to_owned);
        let held: HashSet<String> = kept.readers.values().chain(&kept.shown).cloned().chain(busy).collect();
        let mut oldest: Vec<_> = kept.recent.iter().filter(|(key, _)| !held.contains(*key)).map(|(key, used)| (*used, key.clone())).collect();
        oldest.sort();
        let mut removed = std::mem::take(&mut kept.leftovers);
        for (_, key) in oldest.into_iter().take(excess) {
            // Renamed, the results are gone at once for whoever asks next.
            let gone = folder.join(format!(".removing-{key}-{}", uuid::Uuid::new_v4().simple()));
            match fs::rename(folder.join(&key), &gone) {
                Ok(()) => removed.push(gone),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => continue,
            }
            kept.recent.remove(&key);
            kept.forget(&key);
        }
        drop(kept);
        removed.retain(|folder| fs::remove_dir_all(folder).is_err() && folder.exists());
        self.kept(folder).leftovers.extend(removed);
    }

    /// The list of a source from memory, from disk or from the tools.
    fn list(&self, source: &PreviewSource, resolved: &Resolved, priority: Priority) -> Result<Arc<Stored>> {
        let (root, key) = (self.root(), &resolved.key);
        let (folder, file) = (root.join(key), root.join(key).join("index.json"));
        self.lists.once(key, || {
            // Another program or a repair can have replaced the list.
            let mut now = stamp(&file);
            if let Some(list) = self.kept(&root).recall(key, now.as_deref()) {
                return Ok(list);
            }
            files::assert_outside_game(&folder, self.host.paths().game.as_deref())?;
            // Touch before reading. The access marker changes both timestamps in the cache key.
            if now.is_some() {
                let used = self.kept(&root).recent.get(key).copied();
                if used.is_none_or(|used| used.elapsed().is_ok_and(|age| age > Duration::from_secs(30))) {
                    touch(&file);
                    now = stamp(&file);
                }
            }
            let text = match fs::read(&file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
                text => text.unwrap_or_default(),
            };
            // A list that was cut short is read anew.
            if let Ok(list) = serde_json::from_slice(&text).map(Arc::new) {
                self.kept(&root).hold(key, &list, text.len(), now);
                return Ok(list);
            }
            let mut answer = self.ask(source, resolved, json!({ "action": "preview-index" }), priority)?;
            let mut stored = Map::new();
            for field in ["items", "bundles", "atlasFiles", "warnings", "cardItems", "companions"] {
                // An empty list says something. Only older tools leave the field out.
                match answer[field].take() {
                    list @ Value::Array(_) => stored.insert(field.into(), list),
                    _ if field == "atlasFiles" => stored.insert(field.into(), json!([])),
                    _ => None,
                };
            }
            let text = serde_json::to_vec(&stored)?;
            let list = Arc::new(Stored::deserialize(Value::Object(stored))?);
            fs::create_dir_all(&folder)?;
            fs::write(&file, &text)?;
            self.kept(&root).hold(key, &list, text.len(), stamp(&file));
            self.prune(&root);
            Ok(list)
        })
    }

    pub fn open(&self, source: &PreviewSource, opening: Opening) -> Result<PreviewListing> {
        if !self.host.is_supported() {
            return Err(error("component"));
        }
        let resolved = self.resolve(source)?;
        self.open_resolved(source, &resolved, opening)
    }

    /// Remembers what is on screen before waiting for the tools: a slower, earlier request must
    /// not take its place. Lists prepared ahead never do.
    fn remember(&self, source: &PreviewSource, key: &str, priority: Priority) {
        let mut kept = self.kept(&self.root());
        match priority {
            Priority::User => {
                let reader = match source {
                    PreviewSource::Mod { .. } => Reader::Mod,
                    PreviewSource::Game { .. } => Reader::Game,
                    PreviewSource::Bundle { .. } => Reader::Bundle,
                    PreviewSource::File { .. } => Reader::File,
                };
                kept.readers.insert(reader, key.to_owned());
                kept.shown.retain(|shown| shown != key);
                kept.shown.push(key.to_owned());
                if kept.shown.len() > SHOWN {
                    kept.shown.remove(0);
                }
            }
            Priority::Background => {
                kept.readers.insert(Reader::Card, key.to_owned());
            }
            Priority::Prefetch => {}
        }
    }

    pub fn open_resolved(&self, source: &PreviewSource, resolved: &Resolved, opening: Opening) -> Result<PreviewListing> {
        self.remember(source, &resolved.key, opening.priority);
        let list = self.list(source, resolved, opening.priority)?;
        let user = opening.priority == Priority::User;
        let mut items = list.items.clone();
        if user && !resolved.character_name.is_empty() {
            let character = &resolved.character_name;
            items::annotate(&mut items, &self.host.character_ids(character), &self.host.outfits(character));
        }
        let bundle = resolved.bundle.as_deref();
        if let Some(bundle) = bundle {
            // Some bundles hold nothing but textures. They are shown when there is no picture,
            // model or other content.
            let shown = |item: &PreviewItem| {
                !item.bundle_object || item.object == Some(ObjectType::Sprite) || item.kind == ItemKind::Audio
            };
            let raw_only = !items.iter().any(shown);
            for item in &mut items {
                // The tools name a file read on its own by its file name.
                item.bundle = bundle.to_owned();
                if raw_only && item.object == Some(ObjectType::Texture2D) && !items::is_mask(&item.name) {
                    item.bundle_object = false;
                    item.texture_only = true;
                }
            }
        }
        let mut listing = PreviewListing {
            key: resolved.key.clone(),
            card_items: card_items(&items, &list, resolved, source),
            bundles: list.bundles.clone(),
            atlas_files: list.atlas_files.clone(),
            warnings: list.warnings.clone(),
            ..Default::default()
        };
        let in_game = matches!(source, PreviewSource::Game { .. });
        for item in &items {
            // The game keeps much of its artwork as sprites, which are parts like any other. A
            // bundle's raw textures and text are not. A bundle read on its own lists its sounds
            // as clips.
            let own_sound = bundle.is_some() && item.kind == ItemKind::Audio;
            if item.bundle_object && item.object != Some(ObjectType::Sprite) && !own_sound {
                continue;
            }
            let place = if in_game { &item.source } else { &item.bundle };
            if let Some(bundle) = bundle.map(str::to_owned).or_else(|| logical_key(place)) {
                listing.part_keys.insert(item.id.clone(), items::preview_key(item, &bundle));
            }
        }
        if opening.comparison {
            for item in &list.companions {
                if let Some(part) = listing.part_keys.get(&item.companion_of).cloned() {
                    listing.part_keys.insert(item.id.clone(), part);
                }
                items.push(item.clone());
            }
        }
        if user && items.iter().any(items::is_member) {
            items::name_members(&mut items, &self.host.names());
        }
        listing.items = items;
        if source.is_effective() {
            self.mark_replaced(&mut listing, resolved)?;
        }
        Ok(listing)
    }

    /// Adds which Mods replace what, and a key that changes with them.
    fn mark_replaced(&self, listing: &mut PreviewListing, resolved: &Resolved) -> Result<()> {
        let bundles: Vec<String> = match &resolved.bundle {
            Some(bundle) => vec![bundle.clone()],
            None => listing.bundles.iter().filter_map(|bundle| logical_key(bundle)).collect(),
        };
        let mods = self.host.enabled_mods(&bundles.iter().cloned().collect())?;
        let mut items = listing.items.clone();
        if let Some(bundle) = &resolved.bundle {
            items.iter_mut().for_each(|item| item.source = bundle.clone());
        }
        listing.replacements = Some(items::replacements(&items, &bundles, &mods));
        let (quality, original_hd) = (self.host.quality(), self.host.original_hd());
        let folders = self.host.paths();
        let revisions: Vec<_> = mods
            .iter()
            .map(|own| {
                let found = self.scan(&own.entry.path, &folders, &resolved.key)?;
                Ok(json!([own.entry.name, found.key]))
            })
            .collect::<Result<_>>()?;
        listing.key = digest(&[json!("effective-v1"), json!(resolved.key), json!(revisions), json!(quality), json!(original_hd)]);
        let mut merged = lock(&self.merged);
        merged.shift_remove(&listing.key);
        let state = Merged { key: resolved.key.clone(), items: items.into(), mods: mods.into(), quality, original_hd };
        merged.insert(listing.key.clone(), state);
        if merged.len() > 48 {
            merged.shift_remove_index(0);
        }
        Ok(())
    }

    pub fn extract(&self, request: &ExtractRequest) -> Result<HashMap<String, ItemFiles>> {
        self.extract_with(request, None)
    }

    /// A single read can list and unpack a source without walking every file in it twice.
    pub(super) fn extract_with(&self, request: &ExtractRequest, known: Option<&Resolved>) -> Result<HashMap<String, ItemFiles>> {
        let ExtractRequest { source, key, ids, priority, repair, enhance } = request;
        if !is_key(key) || ids.is_empty() || ids.len() > 64 || !ids.iter().all(|id| is_id(id)) {
            return Err(error("invalid"));
        }
        let current;
        let resolved = match known {
            Some(resolved) => resolved,
            None => {
                current = self.resolve(source)?;
                &current
            }
        };
        if source.is_effective() {
            return self.extract_merged(request, resolved);
        }
        if resolved.key != *key {
            return Err(error("changed"));
        }
        let group = |enhance: bool, ids: &[String]| {
            if ids.is_empty() {
                return Ok(HashMap::new());
            }
            self.extract_group(&Group { source, resolved, ids, priority: *priority, repair: *repair, enhance })
        };
        if let Some(enhance) = enhance {
            return group(*enhance, ids);
        }
        let quality = self.host.quality();
        if !quality.enabled || (quality.disabled_operators.is_empty() && quality.disabled_parts.is_empty()) {
            return group(quality.enabled, ids);
        }
        let opening = Opening { priority: Priority::Prefetch, comparison: true };
        let parts = self.open_resolved(source, resolved, opening)?.part_keys;
        let whole = resolved.bundle.as_deref().unwrap_or_default();
        let (enhanced, raw): (Vec<String>, Vec<String>) =
            ids.iter().cloned().partition(|id| quality::permits(&quality, parts.get(id).map_or(whole, String::as_str)));
        let mut results = group(false, &raw)?;
        results.extend(group(true, &enhanced)?);
        Ok(results)
    }

    /// Unpacks what the game shows with its Mods: bundles nothing replaces from the game, the
    /// others from a merged copy.
    fn extract_merged(&self, request: &ExtractRequest, resolved: &Resolved) -> Result<HashMap<String, ItemFiles>> {
        let Some(state) = lock(&self.merged).get(&request.key).filter(|state| state.key == resolved.key).cloned() else {
            return Err(error("changed"));
        };
        let mut wanted = BTreeMap::<String, Vec<String>>::new();
        for id in &request.ids {
            let item = state.items.iter().find(|item| item.id == *id).ok_or_else(|| error("invalid"))?;
            wanted.entry(logical_key(&item.source).unwrap_or_default()).or_default().push(id.clone());
        }
        let mut results = HashMap::new();
        for (bundle, ids) in wanted {
            let mods: Vec<_> = state.mods.iter().filter(|own| own.parts.iter().any(|part| part.bundle == bundle)).collect();
            if mods.is_empty() {
                let own_art = bundle.starts_with("chararts/char_") || bundle.starts_with("skinpack/char_");
                results.extend(self.extract_with(&ExtractRequest {
                    source: request.source.original(),
                    key: resolved.key.clone(),
                    ids,
                    priority: request.priority,
                    repair: request.repair,
                    enhance: if state.original_hd && own_art { None } else { Some(false) },
                }, Some(resolved))?);
                continue;
            }
            let stamp = digest(&[json!("merged"), json!(request.key), json!(bundle)]);
            let folder = self.root().join(&stamp).join("bundle");
            let file = self.merges.once(&stamp, || {
                self.host.merge(Merge {
                    folder: &folder,
                    bundle: &bundle,
                    entries: mods.iter().map(|own| own.entry.clone()).collect(),
                    quality: &state.quality,
                    original_hd: state.original_hd,
                })
            })?;
            let mut fields = json!({
                "source": file, "gamePath": resolved.request["gamePath"], "gameVersion": resolved.request["gameVersion"],
            });
            if let Value::Object(fields) = &mut fields {
                fields.extend(bundle_hints(&bundle));
            }
            let Value::Object(fields) = fields else { unreachable!() };
            let merged = Resolved { key: stamp, request: fields, character_name: String::new(), bundle: Some(bundle.clone()) };
            let source = PreviewSource::Bundle { bundle: bundle.clone(), effective: false };
            let opening = Opening { priority: Priority::Prefetch, comparison: false };
            let listing = self.open_resolved(&source, &merged, opening)?;
            let own = state.items.iter().filter(|item| logical_key(&item.source).as_deref() == Some(&bundle));
            let places = effective_preview::match_items(own, &listing.items);
            let mapped: Vec<String> =
                ids.iter().map(|id| places.get(id.as_str()).map(|id| (*id).to_owned())).collect::<Option<_>>().ok_or_else(|| error("missing"))?;
            // The merge already followed the user's choice of quality.
            let mut loaded = self.extract_group(&Group {
                source: &source,
                resolved: &merged,
                ids: &mapped,
                priority: request.priority,
                repair: request.repair,
                enhance: false,
            })?;
            results.extend(ids.into_iter().zip(&mapped).filter_map(|(id, place)| Some((id, loaded.remove(place)?))));
        }
        Ok(results)
    }

    fn extract_group(&self, group: &Group<'_>) -> Result<HashMap<String, ItemFiles>> {
        let folder = self.root().join(&group.resolved.key);
        let folder = if group.enhance { folder } else { folder.join("raw") };
        let game = self.host.paths().game;
        files::assert_outside_game(&folder, game.as_deref())?;
        let marker = |id: &str| folder.join(id).join("result.json");
        let read = |id: &str| -> Option<ItemFiles> { serde_json::from_slice(&fs::read(marker(id)).ok()?).ok() };
        let mut found = HashMap::new();
        let mut expired = Vec::new();
        // A card and the detail view may ask for the same items in different
        // orders. Share one worker request and inspect each marker only once.
        let mut ids: Vec<_> = group.ids.iter().collect();
        ids.sort_unstable();
        ids.dedup();
        let mut missing = Vec::new();
        for id in ids {
            if group.repair {
                expired.push(id);
            } else if let Some(files) = read(id) {
                if !is_expired(&files) {
                    found.insert(id.clone(), files);
                    continue;
                }
                expired.push(id);
            }
            missing.push(id);
        }
        if !missing.is_empty() {
            let names = missing.iter().map(|id| id.as_str()).collect::<Vec<_>>().join(",");
            let name = format!("{}:{}:{names}", group.resolved.key, if group.enhance { "hd" } else { "raw" });
            let answer = self.unpacking.once(&name, || {
                // The tools trust the marker too. A file that cannot be read means that part of
                // the result is gone, so the item is written again.
                for id in &expired {
                    files::assert_outside_game(&marker(id), game.as_deref())?;
                    let _ = fs::remove_file(marker(id));
                }
                let operation =
                    json!({ "action": "preview-extract", "enhance": group.enhance, "output": folder, "items": missing });
                self.ask(group.source, group.resolved, operation, group.priority).map(Arc::new)
            })?;
            for id in missing {
                // Tools of today answer with what they wrote. Older ones only leave it on disk.
                let written = answer.get("results").and_then(|results| results.get(id));
                let files = written.and_then(|written| ItemFiles::deserialize(written).ok()).or_else(|| read(id));
                let files = files.unwrap_or_else(|| ItemFiles {
                    error: Some(t!("arknights.preview.errors.missing")),
                    ..Default::default()
                });
                found.insert(id.clone(), files);
            }
        }
        for (id, files) in &mut found {
            files.directory = folder.join(id);
        }
        Ok(found)
    }

    /// Starts the tools and has them read what every listing of the game needs.
    pub fn warm(&self) {
        if self.host.is_supported() {
            let game = self.host.paths().game.filter(|game| game.is_file());
            let version = game.as_deref().map(|game| self.host.game_version(game)).unwrap_or_default();
            let request = json!({ "action": "preview-warm", "gamePath": text(game.as_deref()), "gameVersion": version });
            let _ = self.host.ask(request, Priority::Prefetch);
        }
    }
}

impl PreviewSource {
    /// The same source without the enabled Mods.
    fn original(&self) -> Self {
        let mut source = self.clone();
        if let Self::Game { effective, .. } | Self::Bundle { effective, .. } = &mut source {
            *effective = false;
        }
        source
    }
}

/// Results that are not used again: an error older tools kept although the file was only being
/// renamed, models written before their pages were combined with their coverage, and portraits from
/// before the place of a face was scaled to the figure.
fn is_expired(files: &ItemFiles) -> bool {
    let error = files.error.as_deref().unwrap_or_default();
    ["[Errno 2]", "[WinError 2]", "[WinError 3]"].iter().any(|code| error.starts_with(code))
        || (files.model.is_some() && files.model_version.unwrap_or(0) == 0)
        || (files.variants.iter().any(|variant| !variant.expressions.is_empty()) && files.face_version.is_none())
}

fn is_summon(bundle: &str) -> bool {
    bundle.starts_with("skinpack/token_") || bundle.starts_with("chararts/token_")
}

/// What the tools have to know about a bundle they are given as a file.
fn bundle_hints(bundle: &str) -> Map<String, Value> {
    let mut hints = Map::new();
    if let Some(theme) = art::home_theme_id(bundle) {
        hints.insert("themeId".into(), theme.into());
    }
    if is_summon(bundle) {
        hints.insert("linkedEffects".into(), true.into());
    }
    hints
}

/// The items that make a cover, best first.
fn card_items(items: &[PreviewItem], list: &Stored, resolved: &Resolved, source: &PreviewSource) -> Option<Vec<String>> {
    let part = |item: &PreviewItem| art::card_part(art_of(item));
    // A card of the game opens on its main picture like a Mod's. Older lists rank the camera's
    // mask before the card itself.
    if (matches!(source, PreviewSource::Mod { .. }) || resolved.bundle.is_some()) && items.iter().any(|item| part(item).is_some()) {
        let mut covers: Vec<_> = items.iter().filter(|item| part(item).is_some_and(|part| part != CardPart::Extras)).collect();
        covers.sort_by(|a, b| art::compare_art(art_of(a), art_of(b)));
        return Some(covers.into_iter().map(|item| item.id.clone()).collect());
    }
    if resolved.request.contains_key("themeId") {
        let previews = items.iter().filter(|item| item.category == Some(ItemCategory::ThemePreview));
        return Some(previews.map(|item| item.id.clone()).collect());
    }
    list.card_items.clone()
}

impl Kept {
    fn forget(&mut self, key: &str) {
        if let Some(held) = self.lists.shift_remove(key) {
            self.bytes -= held.bytes;
        }
    }

    /// A list read before, unless the file changed since.
    fn recall(&mut self, key: &str, stamp: Option<&str>) -> Option<Arc<Stored>> {
        let held = self.lists.shift_remove(key)?;
        if stamp != Some(held.stamp.as_str()) {
            self.bytes -= held.bytes;
            return None;
        }
        let list = held.list.clone();
        self.lists.insert(key.to_owned(), held);
        self.recent.insert(key.to_owned(), SystemTime::now());
        Some(list)
    }

    /// Keeps a list in memory.
    fn hold(&mut self, key: &str, list: &Arc<Stored>, bytes: usize, stamp: Option<String>) {
        self.forget(key);
        if let Some(stamp) = stamp {
            self.bytes += bytes;
            self.lists.insert(key.to_owned(), Held { list: list.clone(), bytes, stamp });
            while self.lists.len() > KEEP || self.bytes > LISTS {
                let Some((_, held)) = self.lists.shift_remove_index(0) else { break };
                self.bytes -= held.bytes;
            }
        }
        self.recent.insert(key.to_owned(), SystemTime::now());
    }
}

/// The manager itself.
pub(super) struct Manager;

pub(super) static PREVIEWS: LazyLock<Previews<Manager>> = LazyLock::new(|| Previews::new(Manager));
